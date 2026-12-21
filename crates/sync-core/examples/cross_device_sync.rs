//! Cross-device E2EE sync & conflict qualification runner (Windows x86_64 <-> Android ARM64).
//!
//! Commands:
//!   pc-init              <data_dir> <sync_dir> <passphrase>
//!   android-sync         <data_dir> <sync_dir> <passphrase>
//!   pc-diverge-and-merge <data_dir> <sync_dir> <passphrase>
//!   android-converge     <data_dir> <sync_dir> <passphrase>

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use base64::{engine::general_purpose::STANDARD, Engine};
use provider_core::{InMemorySecretStore, SecretStore};
use serde_json::Value;
use sha2::{Digest, Sha256};
use story_core::{
    append_event, set_era, story_bind_library, winner, AppendEventInput, SchemaMigration,
    StoryDbActor,
};
use sync_core::{
    config::{Context, Input},
    engine,
};

fn open_db(dir: &Path) -> Result<StoryDbActor, Box<dyn std::error::Error>> {
    story_core::install_pair_digest(|bytes| Sha256::digest(bytes).into());
    let migrations = vec![
        story_core::STORY_MIGRATION,
        SchemaMigration {
            needs_fk_rebuild: false,
            id: 2,
            name: "0002_memory_v1",
            sql: memory_core::SCHEMA_V1_SQL,
        },
        SchemaMigration {
            needs_fk_rebuild: false,
            id: 3,
            name: "0003_provider_meta_v1",
            sql: provider_core::SCHEMA_V1_SQL,
        },
        story_core::GENERATION_MIGRATION,
        story_core::LIBRARY_MIGRATION,
        story_core::MEMORY_OPS_MIGRATION,
        story_core::SURFACES_MIGRATION,
        story_core::SYNC_BACKUP_MIGRATION,
    ];
    Ok(StoryDbActor::open_file(dir.join("story.db"), migrations)?)
}

async fn make_ctx(
    data_dir: &Path,
    sync_dir: &Path,
    passphrase: &str,
) -> Result<Context, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(data_dir)?;
    std::fs::create_dir_all(sync_dir)?;
    let db = open_db(data_dir)?;
    let secrets: Arc<dyn SecretStore> = Arc::new(InMemorySecretStore::default());
    let ctx = Context {
        db,
        data_dir: data_dir.to_owned(),
        secrets,
    };
    let folder_str = sync_dir.to_string_lossy().into_owned();
    ctx.configure(Input {
        target_kind: "folder".into(),
        folder_path: Some(folder_str),
        passphrase: Some(passphrase.into()),
        ..Default::default()
    })
    .await?;
    Ok(ctx)
}

async fn run_sync(
    ctx: &Context,
    mode: &str,
    initialize: bool,
) -> Result<Value, Box<dyn std::error::Error>> {
    let cfg = ctx.current().await?;
    let prep = engine::prepare(ctx, &cfg, mode, initialize, async { Ok(()) }).await?;
    let run_id = story_core::new_id();
    let out = ctx
        .db
        .execute_control_write(move |tx| prep.apply(tx, &run_id))
        .await?;
    Ok(out)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 5 {
        return Err("usage: cross_device_sync <cmd> <data_dir> <sync_dir> <passphrase>".into());
    }
    let cmd = args[1].as_str();
    let data_dir = PathBuf::from(&args[2]);
    let sync_dir = PathBuf::from(&args[3]);
    let passphrase = args[4].as_str();
    let arch = format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH);

    match cmd {
        "pc-init" => {
            let ctx = make_ctx(&data_dir, &sync_dir, passphrase).await?;
            let payload: Vec<u8> = (0..(1024 * 1024)).map(|i| ((i * 31) % 251) as u8).collect();
            let blob = ctx
                .blob_put("image/png".into(), STANDARD.encode(&payload))
                .await?;
            let sha_hex = blob["sha256"]
                .as_str()
                .ok_or("missing sha256")?
                .to_owned();
            let sha_for_db = sha_hex.clone();
            ctx.db
                .execute_write(move |tx| {
                    let card = serde_json::json!({
                        "name": "Yuna",
                        "avatar_blob": sha_for_db
                    })
                    .to_string();
                    tx.execute(
                        "INSERT INTO person(id,kind,name,card_json,created_at,updated_at) VALUES('p-me','persona','User','{}',1000,1000),('p-yuna','character','Yuna',?,1000,1000)",
                        [card],
                    )?;
                    tx.execute(
                        "INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s-cross','Cross-Device Story','p-me',1000,1000,1000)",
                        [],
                    )?;
                    set_era(tx, "s-cross", "modern", "{}")?;
                    story_bind_library(tx, "s-cross", None, &[])?;
                    append_event(
                        tx,
                        AppendEventInput {
                            story_id: "s-cross".into(),
                            uid: Some("ev-common-1".into()),
                            actor_id: Some("p-me".into()),
                            channel: "scene".into(),
                            kind: "user".into(),
                            body: "Common opening written on Windows PC.".into(),
                            audience_ids: vec!["p-me".into(), "p-yuna".into()],
                            at_ms: Some(1_000),
                            meta_json: None,
                            place: None,
                        },
                    )?;
                    Ok(())
                })
                .await?;
            let out = run_sync(&ctx, "full", true).await?;
            println!(
                "[CROSS-SYNC][{arch}] pc-init OK: out={out} blob_sha={}..",
                &sha_hex[..12]
            );
            assert_eq!(out["blobsUploaded"].as_u64(), Some(1));
            assert_eq!(out["editConflictsRecorded"].as_u64(), Some(0));
            assert_eq!(out["autoForksCreated"].as_u64(), Some(0));
        }
        "android-sync" => {
            let ctx = make_ctx(&data_dir, &sync_dir, passphrase).await?;
            let out1 = run_sync(&ctx, "full", false).await?;
            assert_eq!(out1["editConflictsRecorded"].as_u64(), Some(0));
            assert_eq!(out1["autoForksCreated"].as_u64(), Some(0));
            assert_eq!(out1["blobsDownloaded"].as_u64(), Some(1));
            assert_eq!(out1["eventsMerged"].as_u64(), Some(1));

            // Re-save identical empty/default values on Android -> 0 false conflicts!
            ctx.db
                .execute_write(|tx| {
                    set_era(tx, "s-cross", "modern", "{}")?;
                    story_bind_library(tx, "s-cross", None, &[])?;
                    Ok(())
                })
                .await?;
            let out_empty = run_sync(&ctx, "full", false).await?;
            assert_eq!(
                out_empty["editConflictsRecorded"].as_u64(),
                Some(0),
                "empty/default re-save must produce 0 conflicts"
            );

            // Offline divergence on Galaxy A34 Android: write seq 2 + seq 3 and push
            ctx.db
                .execute_write(|tx| {
                    append_event(
                        tx,
                        AppendEventInput {
                            story_id: "s-cross".into(),
                            uid: Some("ev-android-2".into()),
                            actor_id: Some("p-yuna".into()),
                            channel: "scene".into(),
                            kind: "assistant".into(),
                            body: "Offline reply written on Galaxy A34 Android.".into(),
                            audience_ids: vec!["p-me".into(), "p-yuna".into()],
                            at_ms: Some(2_000),
                            meta_json: None,
                            place: None,
                        },
                    )?;
                    append_event(
                        tx,
                        AppendEventInput {
                            story_id: "s-cross".into(),
                            uid: Some("ev-android-3".into()),
                            actor_id: Some("p-me".into()),
                            channel: "scene".into(),
                            kind: "user".into(),
                            body: "Android follow-up message seq 3.".into(),
                            audience_ids: vec!["p-me".into(), "p-yuna".into()],
                            at_ms: Some(3_000),
                            meta_json: None,
                            place: None,
                        },
                    )?;
                    Ok(())
                })
                .await?;
            let out2 = run_sync(&ctx, "full", false).await?;
            assert_eq!(out2["editConflictsRecorded"].as_u64(), Some(0));
            println!(
                "[CROSS-SYNC][{arch}] android-sync OK: pull={out1} empty_resync={out_empty} push={out2}"
            );
        }
        "pc-diverge-and-merge" => {
            let ctx = make_ctx(&data_dir, &sync_dir, passphrase).await?;
            ctx.db
                .execute_write(|tx| {
                    set_era(tx, "s-cross", "modern", "{}")?;
                    story_bind_library(tx, "s-cross", None, &[])?;
                    append_event(
                        tx,
                        AppendEventInput {
                            story_id: "s-cross".into(),
                            uid: Some("ev-windows-2".into()),
                            actor_id: Some("p-yuna".into()),
                            channel: "scene".into(),
                            kind: "assistant".into(),
                            body: "Offline reply written on Windows PC.".into(),
                            audience_ids: vec!["p-me".into(), "p-yuna".into()],
                            at_ms: Some(2_500),
                            meta_json: None,
                            place: None,
                        },
                    )?;
                    Ok(())
                })
                .await?;
            let out1 = run_sync(&ctx, "full", false).await?;
            let out2 = run_sync(&ctx, "full", false).await?;
            let (fork_id, seq1_physical_rows, conflict_kinds): (String, i64, Vec<String>) = ctx
                .db
                .execute_read(|tx| {
                    let fork: String = tx.query_row(
                        "SELECT id FROM story WHERE id LIKE 'syncfork-%' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )?;
                    let seq1_rows: i64 = tx.query_row(
                        "SELECT count(*) FROM event WHERE seq=1",
                        [],
                        |r| r.get(0),
                    )?;
                    let mut st = tx.prepare("SELECT kind FROM sync_merge_records ORDER BY kind")?;
                    let kinds = st
                        .query_map([], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    let root2 = winner(tx, "s-cross", 2)?;
                    let fork2 = winner(tx, &fork, 2)?;
                    assert_ne!(root2.body, fork2.body);
                    let root1 = winner(tx, "s-cross", 1)?;
                    let fork1 = winner(tx, &fork, 1)?;
                    assert_eq!(root1.uid, fork1.uid);
                    Ok((fork, seq1_rows, kinds))
                })
                .await?;
            assert_eq!(out1["autoForksCreated"].as_u64(), Some(1));
            assert_eq!(out2["eventsMerged"].as_u64(), Some(0));
            assert_eq!(out2["autoForksCreated"].as_u64(), Some(0));
            assert_eq!(out2["editConflictsRecorded"].as_u64(), Some(0));
            assert_eq!(seq1_physical_rows, 1);
            assert_eq!(conflict_kinds, vec!["auto_fork".to_owned()]);
            println!(
                "[CROSS-SYNC][{arch}] pc-diverge-and-merge OK: fork={fork_id} seq1_rows={seq1_physical_rows} conflict_kinds={conflict_kinds:?} out1={out1} resync={out2}"
            );
        }
        "android-converge" => {
            let ctx = make_ctx(&data_dir, &sync_dir, passphrase).await?;
            let out1 = run_sync(&ctx, "full", false).await?;
            let out2 = run_sync(&ctx, "full", false).await?;
            let (fork_id, seq1_rows, conflict_kinds): (String, i64, Vec<String>) = ctx
                .db
                .execute_read(|tx| {
                    let fork: String = tx.query_row(
                        "SELECT id FROM story WHERE id LIKE 'syncfork-%' LIMIT 1",
                        [],
                        |r| r.get(0),
                    )?;
                    let seq1_rows: i64 = tx.query_row(
                        "SELECT count(*) FROM event WHERE seq=1",
                        [],
                        |r| r.get(0),
                    )?;
                    let mut st = tx.prepare("SELECT kind FROM sync_merge_records ORDER BY kind")?;
                    let kinds = st
                        .query_map([], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    Ok((fork, seq1_rows, kinds))
                })
                .await?;
            assert_eq!(seq1_rows, 1);
            assert_eq!(out2["eventsMerged"].as_u64(), Some(0));
            assert_eq!(out2["autoForksCreated"].as_u64(), Some(0));
            assert_eq!(out2["editConflictsRecorded"].as_u64(), Some(0));
            assert!(
                !conflict_kinds.iter().any(|k| k == "entity_lww_resolved"),
                "must have 0 false empty-value entity_lww_resolved conflicts, got {conflict_kinds:?}"
            );
            println!(
                "[CROSS-SYNC][{arch}] android-converge OK: fork={fork_id} seq1_rows={seq1_rows} conflict_kinds={conflict_kinds:?} out1={out1} resync={out2}"
            );
        }
        other => return Err(format!("unknown command: {other}").into()),
    }
    Ok(())
}
