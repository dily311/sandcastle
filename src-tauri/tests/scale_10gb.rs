//! Opt-in 10 GiB real-data scale benchmark & stress test:
//! 1. Generates ~10.06 GiB (805 unique ~12.8 MiB PNGs + lorebooks + presets + regexes) of
//!    realistic SillyTavern files (unique per-file PRNG pixel data, zero dedup cheating).
//! 2. Parses and imports every file via real `tavern` + `story_core` + `sync_core::blobs`.
//! 3. Streams an encrypted ~10.06 GiB `SCBK` v2 backup (`XChaCha20-Poly1305` + `Argon2id`),
//!    validates it via `backup::read` (inspect), and restores it via `backup::replace` into
//!    a clean Device C while verifying DB counts and blob integrity.
//! 4. Runs full two-device E2EE `FolderTarget` sync across ~81 `SYNC_QUOTA_CONTINUE` resumable
//!    push rounds + ~81 resumable pull rounds, verifying zero partial commits and idempotent re-sync.
//!
//! Run in release mode (recommended for 10 GiB throughput):
//! `cargo test --release --manifest-path src-tauri/Cargo.toml --test scale_10gb -- --ignored --nocapture`

use std::{path::Path, sync::Arc, time::Instant};

use provider_core::InMemorySecretStore;
use serde_json::json;
use sha2::{Digest, Sha256};
use story_core::{
    append_event, create_person, create_story, install_pair_digest, library_upsert,
    AppendEventInput, CreatePersonInput, CreateStoryInput, LibraryInput, SchemaMigration,
    StoryDbActor, GENERATION_MIGRATION, LIBRARY_MIGRATION, MEMORY_OPS_MIGRATION, STORY_MIGRATION,
    SURFACES_MIGRATION, SYNC_BACKUP_MIGRATION,
};
use sync_core::{
    backup, blobs,
    config::{Context, Input},
    engine, sha,
};
use tempfile::tempdir;

fn open_db(dir: &Path) -> StoryDbActor {
    install_pair_digest(|bytes| Sha256::digest(bytes).into());
    StoryDbActor::open_file(
        dir.join("story.db"),
        vec![
            STORY_MIGRATION,
            SchemaMigration {
                id: 2,
                needs_fk_rebuild: false,
                name: "0002_memory_v1",
                sql: memory_core::SCHEMA_V1_SQL,
            },
            SchemaMigration {
                id: 3,
                needs_fk_rebuild: false,
                name: "0003_provider_meta_v1",
                sql: provider_core::SCHEMA_V1_SQL,
            },
            GENERATION_MIGRATION,
            LIBRARY_MIGRATION,
            MEMORY_OPS_MIGRATION,
            SURFACES_MIGRATION,
            SYNC_BACKUP_MIGRATION,
        ],
    )
    .expect("open_db failed")
}

fn make_device(dir: &Path) -> Context {
    Context {
        db: open_db(dir),
        data_dir: dir.to_path_buf(),
        secrets: Arc::new(InMemorySecretStore::default()),
    }
}

fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if (c & 1) != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    table
}

fn crc32(table: &[u32; 256], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

fn b64_encode(input: &[u8]) -> String {
    const LUT: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(LUT[((n >> 18) & 63) as usize] as char);
        out.push(LUT[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            LUT[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            LUT[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn push_png_chunk(out: &mut Vec<u8>, table: &[u32; 256], kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let c = crc32(table, &out[start..]);
    out.extend_from_slice(&c.to_be_bytes());
}

fn build_tavern_png(
    idx: usize,
    idat_len: usize,
    crc_table: &[u32; 256],
    buf: &mut Vec<u8>,
    idat: &mut Vec<u8>,
) {
    buf.clear();
    buf.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    // IHDR: 1024x1024 RGB 8-bit
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&1024u32.to_be_bytes());
    ihdr[4..8].copy_from_slice(&1024u32.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    push_png_chunk(buf, crc_table, b"IHDR", &ihdr);

    // Realistic V2 SillyTavern Character Card JSON with embedded lorebook & alternate greetings
    let card_json = json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "data": {
            "name": format!("Tavern Hero #{idx:04}"),
            "description": format!("Detailed character profile #{idx} for 10 GiB Sandcastle scale benchmark."),
            "personality": "Observant, resilient, sharp-witted.",
            "scenario": format!("Harbor district episode #{idx} at twilight."),
            "first_mes": format!("Welcome back to Pier {idx}. Ready to check the archive?"),
            "alternate_greetings": [
                format!("Alternate greeting A for Hero #{idx}."),
                format!("Alternate greeting B for Hero #{idx}.")
            ],
            "mes_example": "<START>\n{{user}}: Status?\n{{char}}: All systems green.",
            "system_prompt": "Stay in character and preserve timeline continuity.",
            "post_history_instructions": "Reply concisely.",
            "creator_notes": "Generated for 10 GiB scale verification.",
            "character_book": {
                "name": format!("Hero #{idx:04} Lorebook"),
                "entries": [
                    {
                        "keys": [format!("pier-{idx}"), "harbor"],
                        "content": format!("Lore entry #{idx}: hidden lighthouse vault."),
                        "enabled": true,
                        "insertion_order": 100
                    }
                ]
            }
        }
    })
    .to_string();

    let mut text_chunk = Vec::with_capacity(6 + card_json.len() * 4 / 3 + 4);
    text_chunk.extend_from_slice(b"chara\0");
    text_chunk.extend_from_slice(b64_encode(card_json.as_bytes()).as_bytes());
    push_png_chunk(buf, crc_table, b"tEXt", &text_chunk);

    // Deterministic unique per-card image payload (zero dedup cheating)
    idat.resize(idat_len, 0);
    let mut state = 0x9E37_79B9_7F4A_7C15u64 ^ ((idx as u64 + 1).wrapping_mul(0xBF58_476D_1CE4_E5B9));
    for word in idat.as_chunks_mut::<8>().0 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *word = state.to_le_bytes();
    }
    push_png_chunk(buf, crc_table, b"IDAT", idat);
    push_png_chunk(buf, crc_table, b"IEND", &[]);
}

async fn count_table(db: &StoryDbActor, table: &str) -> u64 {
    let sql = format!("SELECT count(*) FROM {table}");
    db.execute_read(move |tx| Ok(tx.query_row(&sql, [], |r| r.get::<_, i64>(0))? as u64))
        .await
        .expect("count_table")
}

#[tokio::test]
#[ignore = "10 GiB real-data SillyTavern import, streaming encrypted backup/restore, and FolderTarget resumable sync benchmark (~30 GB temporary disk space required)"]
async fn scale_10gb_tavern_import_streaming_backup_and_resumable_sync() {
    const CARD_COUNT: usize = 805;
    const IDAT_BYTES: usize = 13_410_000; // ~12.79 MiB/card -> 805 * 12.79 MiB = ~10.06 GiB (10.80 GB)
    const STANDALONE_LOREBOOKS: usize = 20;
    const STANDALONE_PRESETS: usize = 10;
    const STANDALONE_REGEXES: usize = 10;

    let root = tempdir().expect("tempdir root");
    let dev_a_dir = root.path().join("device_a");
    let dev_b_dir = root.path().join("device_b");
    let dev_c_dir = root.path().join("device_c");
    let sync_folder = root.path().join("sync_folder");
    let backup_dir = root.path().join("backup_out");
    for d in [&dev_a_dir, &dev_b_dir, &dev_c_dir, &sync_folder, &backup_dir] {
        std::fs::create_dir_all(d).expect("mkdir");
    }

    let dev_a = make_device(&dev_a_dir);
    let dev_b = make_device(&dev_b_dir);
    let crc_table = crc32_table();

    println!("================================================================");
    println!("[10GB BENCH] Stage 1: Generate & Import ~10.06 GiB SillyTavern data");
    println!("================================================================");
    let t_import = Instant::now();
    let mut total_tavern_bytes = 0u64;
    let mut png_buf = Vec::with_capacity(IDAT_BYTES + 8192);
    let mut idat_buf = Vec::with_capacity(IDAT_BYTES);
    let mut spot_check_hashes: Vec<(String, usize, Vec<u8>)> = Vec::new();

    // Seed persona + sample story & events on Device A
    dev_a
        .db
        .execute_write(|tx| {
            let persona = create_person(
                tx,
                CreatePersonInput {
                    id: Some("persona-bench".into()),
                    kind: "persona".into(),
                    name: "Benchmark User".into(),
                    card_json: None,
                    meta_json: None,
                },
            )?;
            let story = create_story(
                tx,
                CreateStoryInput {
                    id: Some("story-bench".into()),
                    title: "10 GiB Scale Benchmark Story".into(),
                    persona_id: Some(persona.id.clone()),
                    clock_driver: "manual".into(),
                    initial_clock_at_ms: 1_766_275_200_000,
                    clock_cap_hours: None,
                    meta_json: None,
                },
            )?;
            for i in 1..=20 {
                append_event(
                    tx,
                    AppendEventInput {
                        story_id: story.id.clone(),
                        uid: Some(format!("bench-evt-{i:03}")),
                        actor_id: Some(persona.id.clone()),
                        channel: "scene".into(),
                        kind: "user".into(),
                        body: format!("Benchmark narrative turn #{i} verifying FTS5 and event timeline."),
                        audience_ids: vec![persona.id.clone()],
                        at_ms: None,
                        meta_json: None,
                        place: Some("Harbor".into()),
                    },
                )?;
            }
            Ok(())
        })
        .await
        .expect("seed persona & story");

    // Import 805 unique ~12.79 MiB SillyTavern V2 PNG Character Cards
    for i in 0..CARD_COUNT {
        build_tavern_png(i, IDAT_BYTES, &crc_table, &mut png_buf, &mut idat_buf);
        total_tavern_bytes += png_buf.len() as u64;

        // Parse via real `crates/tavern` pipeline
        assert_eq!(tavern::detect(&png_buf).expect("detect png"), tavern::Kind::Character);
        let card = tavern::parse_card(&png_buf).expect("parse_card");
        assert_eq!(card.alternate_greetings.len(), 2);

        // Stage raw PNG into content-addressed blob store
        let hash = sha(&png_buf);
        let byte_len = png_buf.len();
        blobs::stage(&dev_a_dir, &hash, &png_buf).expect("stage png blob");
        if i == 0 || i == CARD_COUNT / 2 || i == CARD_COUNT - 1 {
            spot_check_hashes.push((hash.clone(), byte_len, png_buf[..256].to_vec()));
        }

        // Persist person + embedded lorebook + sync_blobs row in Device A story.db
        let card_name = card.name.clone();
        let card_json = serde_json::to_string(&card).expect("card json");
        let lore_json = card
            .character_book
            .as_ref()
            .map(|b| serde_json::to_string(b).expect("lore json"));
        let created_at = story_core::now_ms();
        dev_a
            .db
            .execute_write(move |tx| {
                let p = create_person(
                    tx,
                    CreatePersonInput {
                        id: None,
                        kind: "character".into(),
                        name: card_name.clone(),
                        card_json: Some(card_json),
                        meta_json: None,
                    },
                )?;
                if let Some(lore) = lore_json {
                    library_upsert(
                        tx,
                        LibraryInput {
                            id: None,
                            kind: "lorebook".into(),
                            name: format!("{card_name} Lore"),
                            scope: "character".into(),
                            scope_id: Some(p.id),
                            enabled: true,
                            sort_order: 0,
                            data_json: lore,
                            raw_json: None,
                        },
                    )?;
                }
                tx.execute(
                    "INSERT INTO sync_blobs(sha256,mime_type,byte_len,created_at) VALUES(?,'image/png',?,?)",
                    (hash, byte_len as i64, created_at),
                )?;
                Ok(())
            })
            .await
            .expect("persist imported card");

        if (i + 1) % 100 == 0 || i + 1 == CARD_COUNT {
            let gib = total_tavern_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            println!(
                "  [Import] {}/{} PNG cards ({:.2} GiB) in {:.1}s",
                i + 1,
                CARD_COUNT,
                gib,
                t_import.elapsed().as_secs_f64()
            );
        }
    }

    // Also import standalone SillyTavern Lorebooks, Presets, and Regex Scripts
    for i in 0..STANDALONE_LOREBOOKS {
        let raw = json!({
            "entries": {
                "0": {
                    "keys": [format!("world-key-{i}")],
                    "content": format!("Standalone SillyTavern lorebook #{i} content."),
                    "enabled": true,
                    "order": 100
                }
            }
        })
        .to_string();
        assert_eq!(tavern::detect(raw.as_bytes()).expect("detect lore"), tavern::Kind::Lorebook);
        let parsed = tavern::parse_lorebook(raw.as_bytes()).expect("parse lore");
        let data_json = serde_json::to_string(&parsed).expect("lore json");
        dev_a
            .db
            .execute_write(move |tx| {
                library_upsert(
                    tx,
                    LibraryInput {
                        id: None,
                        kind: "lorebook".into(),
                        name: format!("Standalone Lore #{i}"),
                        scope: "global".into(),
                        scope_id: None,
                        enabled: true,
                        sort_order: i as i32,
                        data_json,
                        raw_json: Some(raw),
                    },
                )?;
                Ok(())
            })
            .await
            .expect("persist lorebook");
    }
    for i in 0..STANDALONE_PRESETS {
        let raw = json!({
            "prompts": [
                {
                    "identifier": "main",
                    "name": format!("Preset #{i} Main"),
                    "role": "system",
                    "content": "Write immersive prose.",
                    "enabled": true
                }
            ],
            "prompt_order": [{ "character_id": 100001, "order": [{ "identifier": "main", "enabled": true }] }]
        })
        .to_string();
        assert_eq!(tavern::detect(raw.as_bytes()).expect("detect preset"), tavern::Kind::Preset);
        let parsed = tavern::parse_preset(raw.as_bytes()).expect("parse preset");
        let data_json = serde_json::to_string(&parsed).expect("preset json");
        dev_a
            .db
            .execute_write(move |tx| {
                library_upsert(
                    tx,
                    LibraryInput {
                        id: None,
                        kind: "preset".into(),
                        name: format!("Preset #{i}"),
                        scope: "global".into(),
                        scope_id: None,
                        enabled: true,
                        sort_order: i as i32,
                        data_json,
                        raw_json: Some(raw),
                    },
                )?;
                Ok(())
            })
            .await
            .expect("persist preset");
    }
    for i in 0..STANDALONE_REGEXES {
        let raw = json!([{
            "scriptName": format!("Cleanup #{i}"),
            "findRegex": "/\\bfoo\\b/g",
            "replaceString": "bar",
            "placement": [1, 2],
            "disabled": false
        }])
        .to_string();
        assert_eq!(tavern::detect(raw.as_bytes()).expect("detect regex"), tavern::Kind::Regex);
        let parsed = tavern::parse_regex_scripts(raw.as_bytes()).expect("parse regex");
        let data_json = serde_json::to_string(&parsed).expect("regex json");
        dev_a
            .db
            .execute_write(move |tx| {
                library_upsert(
                    tx,
                    LibraryInput {
                        id: None,
                        kind: "regex".into(),
                        name: format!("Regex #{i}"),
                        scope: "global".into(),
                        scope_id: None,
                        enabled: true,
                        sort_order: i as i32,
                        data_json,
                        raw_json: Some(raw),
                    },
                )?;
                Ok(())
            })
            .await
            .expect("persist regex");
    }

    let import_secs = t_import.elapsed().as_secs_f64();
    let total_gib = total_tavern_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    assert!(total_gib >= 10.0, "expected >= 10.0 GiB, got {total_gib:.3}");
    println!(
        "[10GB BENCH] Stage 1 PASS: {:.2} GiB ({} PNG cards + {} lorebooks + {} presets + {} regexes) in {:.2}s ({:.1} MiB/s)",
        total_gib,
        CARD_COUNT,
        STANDALONE_LOREBOOKS,
        STANDALONE_PRESETS,
        STANDALONE_REGEXES,
        import_secs,
        (total_tavern_bytes as f64 / (1024.0 * 1024.0)) / import_secs
    );

    // Free large PNG generation scratch buffers before Stage 2
    drop(png_buf);
    drop(idat_buf);

    println!("================================================================");
    println!("[10GB BENCH] Stage 2: Streaming Encrypted Backup Export -> Inspect -> Replace Restore");
    println!("================================================================");
    let backup_path = backup_dir.join("scale-10gb.scbackup");
    let backup_pass = Some("scale-10gb-e2ee-passphrase");

    let t_exp = Instant::now();
    let snap = dev_a.db.execute_read(backup::snapshot).await.expect("backup snapshot");
    let exported = backup::export(snap, &dev_a_dir, &backup_path, backup_pass).expect("backup export");
    let exp_secs = t_exp.elapsed().as_secs_f64();
    assert_eq!(exported.manifest.format_version, 2, "must auto-select streaming SCBK v2");
    assert!(exported.manifest.encrypted);
    assert_eq!(exported.manifest.blobs_count, CARD_COUNT as u32);
    assert_eq!(exported.manifest.people_count, (CARD_COUNT + 1) as u32);
    println!(
        "[10GB BENCH] Backup Export PASS: {:.2} GiB SCBK v2 encrypted in {:.2}s ({:.1} MiB/s)",
        exported.byte_len as f64 / (1024.0 * 1024.0 * 1024.0),
        exp_secs,
        (exported.byte_len as f64 / (1024.0 * 1024.0)) / exp_secs
    );

    let t_insp = Instant::now();
    let archive = backup::read(&dev_c_dir, &backup_path, backup_pass).expect("backup read/inspect");
    let insp_secs = t_insp.elapsed().as_secs_f64();
    assert_eq!(archive.manifest.format_version, 2);
    assert_eq!(archive.manifest.blobs_count, CARD_COUNT as u32);
    println!(
        "[10GB BENCH] Backup Inspect PASS: validated {:.2} GiB SCBK v2 in {:.2}s ({:.1} MiB/s)",
        exported.byte_len as f64 / (1024.0 * 1024.0 * 1024.0),
        insp_secs,
        (exported.byte_len as f64 / (1024.0 * 1024.0)) / insp_secs
    );

    let t_rest = Instant::now();
    let dev_c = make_device(&dev_c_dir);
    archive.stage(&dev_c_dir).expect("archive stage blobs");
    let restored = dev_c
        .db
        .execute_write(move |tx| backup::replace(tx, archive))
        .await
        .expect("backup replace");
    let rest_secs = t_rest.elapsed().as_secs_f64();
    assert_eq!(restored.people_restored, (CARD_COUNT + 1) as u32);
    assert_eq!(restored.blobs_restored, CARD_COUNT as u32);
    assert_eq!(restored.events_restored, 20);
    assert_eq!(
        count_table(&dev_c.db, "library_items").await,
        (CARD_COUNT + STANDALONE_LOREBOOKS + STANDALONE_PRESETS + STANDALONE_REGEXES) as u64
    );
    for (hash, expected_len, prefix) in &spot_check_hashes {
        let restored_bytes = blobs::read(&dev_c_dir, hash).expect("spot check restored blob");
        assert_eq!(restored_bytes.len(), *expected_len);
        assert_eq!(&restored_bytes[..256], prefix.as_slice());
    }
    println!(
        "[10GB BENCH] Backup Restore PASS: staged & restored {} blobs ({:.2} GiB) in {:.2}s ({:.1} MiB/s)",
        restored.blobs_restored,
        total_gib,
        rest_secs,
        (total_tavern_bytes as f64 / (1024.0 * 1024.0)) / rest_secs
    );

    // Reclaim Device C + backup archive (~20 GiB) BEFORE Stage 3 so disk usage stays <= 30 GiB peak!
    drop(dev_c);
    std::fs::remove_dir_all(&dev_c_dir).expect("cleanup dev_c");
    std::fs::remove_file(&backup_path).expect("cleanup backup file");

    println!("================================================================");
    println!("[10GB BENCH] Stage 3: Two-Device E2EE FolderTarget Sync (~10.06 GiB resumable)");
    println!("================================================================");
    let sync_pass = "scale-10gb-sync-passphrase".to_owned();
    let folder_str = sync_folder.to_string_lossy().into_owned();
    for ctx in [&dev_a, &dev_b] {
        ctx.configure(Input {
            target_kind: "folder".into(),
            folder_path: Some(folder_str.clone()),
            passphrase: Some(sync_pass.clone()),
            ..Default::default()
        })
        .await
        .expect("configure sync");
    }

    // 3A) Device A Resumable Push Loop (128 MiB/run quota -> ~81 rounds)
    let t_push = Instant::now();
    let cfg_a = dev_a.current().await.expect("cfg_a");
    let mut push_rounds = 0u32;
    let push_outcome = loop {
        push_rounds += 1;
        let init_remote = push_rounds == 1;
        match engine::prepare(&dev_a, &cfg_a, "push_only", init_remote, async { Ok(()) }).await {
            Ok(prepared) => {
                break dev_a
                    .db
                    .execute_write(move |tx| prepared.apply(tx, "bench-push-final"))
                    .await
                    .expect("apply push");
            }
            Err(e) if e.code() == "SYNC_QUOTA_CONTINUE" => {
                if push_rounds.is_multiple_of(20) {
                    println!(
                        "  [Push] round {} (SYNC_QUOTA_CONTINUE) elapsed={:.1}s",
                        push_rounds,
                        t_push.elapsed().as_secs_f64()
                    );
                }
                assert!(push_rounds < 120, "push loop exceeded expected rounds");
            }
            Err(e) => panic!("unexpected push error on round {push_rounds}: {e}"),
        }
    };
    let push_secs = t_push.elapsed().as_secs_f64();
    assert!(push_outcome["pushedBundleSha256"].is_string());
    println!(
        "[10GB BENCH] Sync Push PASS: {} resumable rounds ({:.2} GiB E2EE) in {:.2}s ({:.1} MiB/s)",
        push_rounds,
        total_gib,
        push_secs,
        (total_tavern_bytes as f64 / (1024.0 * 1024.0)) / push_secs
    );

    // 3B) Device B Resumable Pull Loop (128 MiB/run quota -> ~81 rounds)
    let t_pull = Instant::now();
    let cfg_b = dev_b.current().await.expect("cfg_b");
    let mut pull_rounds = 0u32;
    let pull_outcome = loop {
        pull_rounds += 1;
        match engine::prepare(&dev_b, &cfg_b, "pull_only", false, async { Ok(()) }).await {
            Ok(prepared) => {
                break dev_b
                    .db
                    .execute_write(move |tx| prepared.apply(tx, "bench-pull-final"))
                    .await
                    .expect("apply pull");
            }
            Err(e) if e.code() == "SYNC_QUOTA_CONTINUE" => {
                // Verify 0 partial domain DB writes while blobs are still staging!
                if pull_rounds == 1 || pull_rounds.is_multiple_of(20) {
                    assert_eq!(count_table(&dev_b.db, "person").await, 0);
                    println!(
                        "  [Pull] round {} (SYNC_QUOTA_CONTINUE, domain rows=0) elapsed={:.1}s",
                        pull_rounds,
                        t_pull.elapsed().as_secs_f64()
                    );
                }
                assert!(pull_rounds < 120, "pull loop exceeded expected rounds");
            }
            Err(e) => panic!("unexpected pull error on round {pull_rounds}: {e}"),
        }
    };
    let pull_secs = t_pull.elapsed().as_secs_f64();
    assert_eq!(pull_outcome["eventsMerged"], 20);
    assert_eq!(count_table(&dev_b.db, "person").await, (CARD_COUNT + 1) as u64);
    assert_eq!(count_table(&dev_b.db, "sync_blobs").await, CARD_COUNT as u64);
    assert_eq!(
        count_table(&dev_b.db, "library_items").await,
        (CARD_COUNT + STANDALONE_LOREBOOKS + STANDALONE_PRESETS + STANDALONE_REGEXES) as u64
    );
    for (hash, expected_len, prefix) in &spot_check_hashes {
        let synced_bytes = blobs::read(&dev_b_dir, hash).expect("spot check synced blob");
        assert_eq!(synced_bytes.len(), *expected_len);
        assert_eq!(&synced_bytes[..256], prefix.as_slice());
    }
    println!(
        "[10GB BENCH] Sync Pull PASS: {} resumable rounds ({:.2} GiB E2EE -> 806 people, 845 library items, 20 events, 805 blobs) in {:.2}s ({:.1} MiB/s)",
        pull_rounds,
        total_gib,
        pull_secs,
        (total_tavern_bytes as f64 / (1024.0 * 1024.0)) / pull_secs
    );

    // 3C) Idempotent re-sync produces 0 changes
    let t_idem = Instant::now();
    let prep_idem = engine::prepare(&dev_b, &cfg_b, "pull_only", false, async { Ok(()) })
        .await
        .expect("idempotent pull");
    let idem_out = dev_b
        .db
        .execute_write(move |tx| prep_idem.apply(tx, "bench-idem"))
        .await
        .expect("apply idem");
    assert_eq!(idem_out["eventsMerged"], 0);
    assert_eq!(idem_out["blobsDownloaded"], 0);
    assert_eq!(idem_out["idempotentSkips"], 1);
    println!(
        "[10GB BENCH] Idempotent Re-Sync PASS: 0 changes in {:.2}s",
        t_idem.elapsed().as_secs_f64()
    );
    println!("================================================================");
    println!("[10GB BENCH] ALL STAGES PASSED! Cleaning up temporary 10 GiB workspace...");
    println!("================================================================");
}
