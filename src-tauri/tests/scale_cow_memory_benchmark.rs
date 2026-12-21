//! Deep CoW fork chain & large-scale (20,000+ events, 5,000+ memories) query latency & memory benchmark.
//!
//! Run with:
//!   cargo test --manifest-path src-tauri\Cargo.toml --release --test scale_cow_memory_benchmark -- --ignored --nocapture

use std::time::Instant;

use memory_core::{
    list_authorized_memories, upsert_belief, upsert_short_term, upsert_world_fact,
    UpsertBeliefInput, UpsertShortTermNoteInput, UpsertWorldFactInput,
};
use sha2::{Digest, Sha256};
use story_core::{
    append_event, fork_story, search, timeline, AppendEventInput, SchemaMigration, StoryDbActor,
    MAX_FORK_CHAIN_DEPTH,
};

fn open_db(path: &std::path::Path) -> StoryDbActor {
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
    StoryDbActor::open_file(path.to_path_buf(), migrations).expect("open benchmark db")
}

#[cfg(target_os = "windows")]
fn current_rss_mib() -> f64 {
    let pid = std::process::id();
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!("(Get-Process -Id {pid}).WorkingSet64"),
        ])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout)
            .trim()
            .parse::<u64>()
            .map_or(0.0, |b| b as f64 / (1024.0 * 1024.0)),
        Err(_) => 0.0,
    }
}

#[cfg(not(target_os = "windows"))]
fn current_rss_mib() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<u64>().ok())
        })
        .map_or(0.0, |kb| kb as f64 / 1024.0)
}

fn stats_ms(samples: &mut [f64]) -> (f64, f64, f64) {
    samples.sort_by(|a, b| a.total_cmp(b));
    let n = samples.len();
    let p50 = samples[n / 2];
    let p95 = samples[((n * 95) / 100).min(n - 1)];
    let max = samples[n - 1];
    (p50, p95, max)
}

#[tokio::test]
#[ignore = "heavy scale benchmark (20,000+ events, 5,000 memories, 32/64-level deep CoW forks)"]
async fn deep_cow_20k_events_5k_memories_latency_and_rss() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("scale_cow.db");
    let db = open_db(&db_path);
    let rss_start = current_rss_mib();

    const ROOT_EVENTS: usize = 20_000;
    const FORK_DEPTH_MID: usize = 32;
    const FORK_DEPTH_MAX: usize = MAX_FORK_CHAIN_DEPTH; // 64
    const WORLD_FACTS: usize = 2_000;
    const BELIEFS: usize = 2_000;
    const SHORT_TERMS: usize = 1_000;

    let t_seed = Instant::now();
    // Seed root story + 20,000 events in batches of 2,000 (keeps WAL clean and realistic)
    db.execute_write(|tx| {
        tx.execute_batch(
            "INSERT INTO person(id,kind,name,created_at,updated_at) VALUES
             ('me','persona','User',1000,1000),
             ('yuna','character','Yuna',1000,1000),
             ('minji','character','Minji',1000,1000);
             INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at)
             VALUES('root','Deep CoW Scale Story','me',1000,1000,1000);",
        )?;
        Ok(())
    })
    .await
    .unwrap();

    for batch in 0..(ROOT_EVENTS / 2_000) {
        db.execute_write(move |tx| {
            for offset in 0..2_000usize {
                let idx = batch * 2_000 + offset + 1;
                let marker = if idx % 1_000 == 0 {
                    "빨간 목도리 등대약속"
                } else {
                    "항구 순찰 기록"
                };
                let is_private = idx % 20 == 0;
                let audience = if is_private {
                    vec!["me".into(), "yuna".into()]
                } else {
                    vec!["me".into(), "yuna".into(), "minji".into()]
                };
                append_event(
                    tx,
                    AppendEventInput {
                        story_id: "root".into(),
                        uid: Some(format!("root-ev-{idx:06}")),
                        actor_id: Some(if idx % 2 == 1 { "me" } else { "yuna" }.into()),
                        channel: "scene".into(),
                        kind: if idx % 2 == 1 { "user" } else { "assistant" }.into(),
                        body: format!(
                            "사건 #{idx:05}: {marker} — Port Aurelia terraced pier log entry {idx} with coastal beacon status."
                        ),
                        audience_ids: audience,
                        at_ms: Some((idx as i64) * 60_000),
                        meta_json: None,
                        place: Some("Port Aurelia".into()),
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    }
    let seed_events_s = t_seed.elapsed().as_secs_f64();

    // Seed 5,000 memory rows across world_facts, character_beliefs, short_term_notes
    let t_mem = Instant::now();
    db.execute_write(|tx| {
        for i in 1..=WORLD_FACTS {
            upsert_world_fact(
                tx,
                UpsertWorldFactInput {
                    story_id: "root".into(),
                    kind: "event".into(),
                    fact_key: format!("world.topic.{i:04}"),
                    title: format!("World state value #{i} at Port Aurelia"),
                    detail: format!("Detailed chronicle note for world fact #{i}"),
                    status: Some("ongoing".into()),
                    origin_seq: Some((i * 5) as i64),
                    story_date: Some("2026-01-01".into()),
                    volatile: Some(false),
                    witness_ids: Some(if i % 10 == 0 {
                        vec!["me".into(), "yuna".into()]
                    } else {
                        vec!["me".into(), "yuna".into(), "minji".into()]
                    }),
                },
            )?;
        }
        for i in 1..=BELIEFS {
            upsert_belief(
                tx,
                UpsertBeliefInput {
                    story_id: "root".into(),
                    owner_id: if i % 2 == 0 { "yuna" } else { "minji" }.into(),
                    topic_key: format!("belief.topic.{i:04}"),
                    value: format!("Belief value #{i}"),
                    detail: format!("Private witness detail #{i}"),
                    source_kind: "witnessed".into(),
                    origin_fact_id: None,
                    origin_seq: Some((i * 5) as i64),
                    is_private: i % 4 == 0,
                },
            )?;
        }
        for i in 1..=SHORT_TERMS {
            upsert_short_term(
                tx,
                UpsertShortTermNoteInput {
                    story_id: "root".into(),
                    kind: if i % 2 == 0 { "intent" } else { "goal" }.into(),
                    note_key: format!("note.key.{i:04}"),
                    body: format!("Active promise/goal #{i} about coastal ledger"),
                    origin_seq: Some((i * 10) as i64),
                    witness_ids: Some(vec!["me".into(), "yuna".into(), "minji".into()]),
                    pinned: Some(i <= 5),
                },
            )?;
        }
        Ok(())
    })
    .await
    .unwrap();
    let seed_mem_s = t_mem.elapsed().as_secs_f64();

    // Build a 64-level deep CoW fork chain (recording fork latency & capturing depth-32 and depth-64 IDs)
    let mut fork_latencies_ms = Vec::with_capacity(FORK_DEPTH_MAX);
    let mut parent = "root".to_owned();
    let mut depth32_id = String::new();
    let mut depth64_id = String::new();
    let mut cur_tip = ROOT_EVENTS as i64;
    for depth in 1..=FORK_DEPTH_MAX {
        let p = parent.clone();
        let f_seq = cur_tip;
        let t0 = Instant::now();
        let child_id = db
            .execute_write(move |tx| {
                let child = fork_story(tx, &p, f_seq, &format!("Branch Depth {depth}"))?;
                // Append 5 new events on each branch level (64 * 5 = 320 branch events)
                for step in 1..=5 {
                    append_event(
                        tx,
                        AppendEventInput {
                            story_id: child.id.clone(),
                            uid: Some(format!("d{depth:02}-ev-{step}")),
                            actor_id: Some("yuna".into()),
                            channel: "scene".into(),
                            kind: "assistant".into(),
                            body: format!("Branch depth {depth} step {step}: 빨간 목도리 분기 진행"),
                            audience_ids: vec!["me".into(), "yuna".into(), "minji".into()],
                            at_ms: Some((f_seq + step as i64) * 60_000),
                            meta_json: None,
                            place: Some("Port Aurelia".into()),
                        },
                    )?;
                }
                Ok(child.id)
            })
            .await
            .unwrap();
        fork_latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        cur_tip += 5;
        if depth == FORK_DEPTH_MID {
            depth32_id = child_id.clone();
        }
        if depth == FORK_DEPTH_MAX {
            depth64_id = child_id.clone();
        }
        parent = child_id;
    }

    // Confirm O(1) CoW: total physical event rows MUST be ~20,320 (NOT 64 * 20,000 = 1,280,000!)
    let physical_rows: i64 = db
        .execute_read(|tx| Ok(tx.query_row("SELECT count(*) FROM event", [], |r| r.get(0))?))
        .await
        .unwrap();
    assert_eq!(physical_rows, (ROOT_EVENTS + FORK_DEPTH_MAX * 5) as i64);

    let rss_after_seed = current_rss_mib();
    let db_size_mib = std::fs::metadata(&db_path).unwrap().len() as f64 / (1024.0 * 1024.0);

    // Measure query latencies (10 iterations each)
    let mut tl32_recent_ms = Vec::new();
    let mut tl64_recent_ms = Vec::new();
    let mut fts32_ms = Vec::new();
    let mut mem32_single_ms = Vec::new();
    let mut mem32_group_ms = Vec::new();

    for _ in 0..10 {
        let id32 = depth32_id.clone();
        let t0 = Instant::now();
        let res = db
            .execute_read(move |tx| {
                timeline(tx, &id32, Some("scene"), &["me".into(), "yuna".into()], 50)
            })
            .await
            .unwrap();
        tl32_recent_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(res.events.len(), 50);

        let id64 = depth64_id.clone();
        let t0 = Instant::now();
        let res = db
            .execute_read(move |tx| {
                timeline(tx, &id64, Some("scene"), &["me".into(), "yuna".into()], 50)
            })
            .await
            .unwrap();
        tl64_recent_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(res.events.len(), 50);

        let id32 = depth32_id.clone();
        let t0 = Instant::now();
        let hits = db
            .execute_read(move |tx| {
                search(tx, &id32, "빨간 목도리", &["me".into(), "yuna".into()], 50)
            })
            .await
            .unwrap();
        fts32_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(!hits.is_empty());

        let id32 = depth32_id.clone();
        let t0 = Instant::now();
        let snap_s = db
            .execute_read(move |tx| {
                list_authorized_memories(
                    tx,
                    &id32,
                    &["me".into(), "yuna".into()],
                    false,
                    false,
                    &["me".into(), "yuna".into()],
                    true,
                )
            })
            .await
            .unwrap();
        mem32_single_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(!snap_s.world_facts.is_empty());

        let id32 = depth32_id.clone();
        let t0 = Instant::now();
        let snap_g = db
            .execute_read(move |tx| {
                list_authorized_memories(
                    tx,
                    &id32,
                    &["me".into(), "yuna".into(), "minji".into()],
                    true,
                    false,
                    &["me".into(), "yuna".into(), "minji".into()],
                    true,
                )
            })
            .await
            .unwrap();
        mem32_group_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(!snap_g.world_facts.is_empty());
    }

    let rss_after_queries = current_rss_mib();

    let (f_p50, f_p95, f_max) = stats_ms(&mut fork_latencies_ms);
    let (t32_p50, t32_p95, t32_max) = stats_ms(&mut tl32_recent_ms);
    let (t64_p50, t64_p95, t64_max) = stats_ms(&mut tl64_recent_ms);
    let (fts_p50, fts_p95, fts_max) = stats_ms(&mut fts32_ms);
    let (ms_p50, ms_p95, ms_max) = stats_ms(&mut mem32_single_ms);
    let (mg_p50, mg_p95, mg_max) = stats_ms(&mut mem32_group_ms);

    println!("=== DEEP CoW + SCALE BENCHMARK SUMMARY ===");
    println!(
        "Dataset: physical_events={physical_rows} (20,000 root + 64x5 CoW branches, 0 copied prefix rows), memories=5,000 (2k world_facts + 2k beliefs + 1k short_term), db_size={db_size_mib:.2} MiB"
    );
    println!(
        "Seed timings: 20k_events={seed_events_s:.2}s, 5k_memories={seed_mem_s:.2}s"
    );
    println!(
        "Memory RSS: start={rss_start:.2} MiB | after_seed={rss_after_seed:.2} MiB | after_queries={rss_after_queries:.2} MiB"
    );
    println!(
        "fork_story(+5 ev, depths 1..64): p50={f_p50:.2}ms p95={f_p95:.2}ms max={f_max:.2}ms"
    );
    println!(
        "timeline(depth=32, limit=50):    p50={t32_p50:.2}ms p95={t32_p95:.2}ms max={t32_max:.2}ms"
    );
    println!(
        "timeline(depth=64, limit=50):    p50={t64_p50:.2}ms p95={t64_p95:.2}ms max={t64_max:.2}ms"
    );
    println!(
        "FTS5 search(depth=32, 20k+ ev):  p50={fts_p50:.2}ms p95={fts_p95:.2}ms max={fts_max:.2}ms"
    );
    println!(
        "memory_list(depth=32, single):   p50={ms_p50:.2}ms p95={ms_p95:.2}ms max={ms_max:.2}ms"
    );
    println!(
        "memory_list(depth=32, group):    p50={mg_p50:.2}ms p95={mg_p95:.2}ms max={mg_max:.2}ms"
    );

    assert!(db.drain_and_close(std::time::Duration::from_secs(10)).await);
}
