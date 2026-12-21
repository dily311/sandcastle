use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use task_core::{TaskEvent, TaskEventSink};

#[tokio::test]
async fn context_full_overflow_preserves_zone1_prefix_across_trimming_and_rollovers() {
    let env = Env::new(None).await;

    // Deliberately tight context window (available = 11_000 bytes, Zone 1 cap = 60% = ~6_000 bytes)
    // so Zone 2 fills & trims quickly and Zone 1 ALSO hits its 60% cap on later rollovers.
    env.store
        .db
        .execute_write(|tx| {
            tx.execute(
                "UPDATE provider_profiles SET max_context_tokens=12000, max_output_tokens=1000 WHERE id='p'",
                [],
            )?;
            let lore_data = serde_json::json!({
                "entries": [
                    {
                        "uid": 1,
                        "keys": ["always"],
                        "content": format!("Constant world setting: {}", "C".repeat(600)),
                        "constant": true,
                        "enabled": true,
                        "order": 100
                    },
                    {
                        "uid": 2,
                        "keys": ["lighthouse"],
                        "content": format!("Dynamic lighthouse lore: {}", "K".repeat(400)),
                        "constant": false,
                        "enabled": true,
                        "order": 90
                    }
                ]
            })
            .to_string();
            let lore = s::library_upsert(
                tx,
                s::LibraryInput {
                    id: Some("lore-cache-test".into()),
                    kind: "lorebook".into(),
                    name: "Cache Test Lore".into(),
                    scope: "global".into(),
                    scope_id: None,
                    enabled: true,
                    sort_order: 0,
                    data_json: lore_data,
                    raw_json: None,
                },
            )?;
            s::story_bind_library(tx, "s", None, &[lore.id])?;
            tx.execute(
                "INSERT INTO short_term_notes(id,story_id,kind,note_key,body,status,pinned,user_override,suppressed,origin_seq,created_rev,created_at,updated_at)
                 VALUES('pin-1','s','rule','oath','Never break prompt cache prefix','active',1,0,0,0,1,0,0)",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();

    struct TurnSnapshot {
        turn: usize,
        epoch: i64,
        prefix_hash: String,
        prefix_tokens: u32,
        dynamic_tokens: u32,
        zone1_count: u32,
        raw_recent_bytes: usize,
        zone2_trimmed: bool,
    }

    let base_epoch = env
        .store
        .db
        .execute_read(|tx| Ok(s::story(tx, "s")?.cache_epoch))
        .await
        .unwrap();

    let mut snapshots: Vec<TurnSnapshot> = Vec::new();
    let mut epoch0_hash = None::<String>;
    let mut epoch1_hash = None::<String>;
    let mut epoch2_hash = None::<String>;

    // Run 20 full user+assistant generation rounds (= 40 events -> crosses 2 planned batch rollovers!).
    // Each user message is ~1,360 bytes so Zone 2 fills well before rollover #1 (~round 7) and stays
    // continuously full & trimming through all remaining rounds!
    for round in 1..=20usize {
        // Advance story clock every round (must NEVER break Zone 1 cache!)
        let clock_ms = (round as i64) * 3_600_000;
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE story SET clock_at=?", [clock_ms])?;
                Ok(())
            })
            .await
            .unwrap();

        // Trigger dynamic keyword lorebook on odd rounds only (must stay in Zone 2!)
        let keyword = if round % 2 == 1 { "lighthouse" } else { "harbor" };
        let body = format!(
            "Round {round:02} mentions {keyword} while discussing long archival notes: {}",
            "X".repeat(1_300)
        );
        let mut spec = input(&format!("cache-round-{round:02}"));
        spec.user_message_body = Some(body);

        // Inspect assembled prompt right before admitting to verify Zone 2 trimming explicitly
        let prepared = prepare(&env.store, spec.clone()).await.unwrap();
        let raw_recent_count = {
            let cutoff = prepared.rollover.unwrap_or(
                env.store
                    .db
                    .execute_read(|tx| Ok(s::library_binding(tx, "s")?.cutoff))
                    .await
                    .unwrap(),
            );
            env.store
                .db
                .execute_read(move |tx| {
                    Ok(tx.query_row(
                        "SELECT count(*), coalesce(sum(length(body)), 0) FROM event WHERE story_id='s' AND seq>?1 AND deleted=0 AND purged=0",
                        [cutoff],
                        |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)? as usize)),
                    )?)
                })
                .await
                .unwrap()
        };
        let zone2_trimmed = prepared.request.zones.zone2_messages.len() < raw_recent_count.0 + 1;
        let zone1_count = prepared.request.zones.zone1_history.len() as u32;
        assert!(
            prepared.snapshot.diag.prefix_tokens + prepared.snapshot.diag.dynamic_tokens <= 11_000,
            "round {round} exceeded available context budget"
        );

        let req_id = spec.request_id.clone();
        admit(&env.store, &env.mgr, spec).await.unwrap();
        let rec = env.wait(&req_id).await;
        assert_eq!(rec.status, TaskStatus::Completed, "round {round} failed: {:?}", rec.error);

        let diag = env
            .store
            .db
            .execute_read(|tx| p::list_cache_diagnostics(tx, "s", 1).map_err(provider_error))
            .await
            .unwrap()
            .into_iter()
            .next()
            .unwrap();

        let rel_epoch = diag.data.epoch - base_epoch;
        match rel_epoch {
            0 => match &epoch0_hash {
                None => epoch0_hash = Some(diag.data.prefix_hash.clone()),
                Some(h) => assert_eq!(
                    &diag.data.prefix_hash, h,
                    "epoch 0 prefix_hash broke unexpectedly on round {round} (trimmed={zone2_trimmed})"
                ),
            },
            1 => match &epoch1_hash {
                None => epoch1_hash = Some(diag.data.prefix_hash.clone()),
                Some(h) => assert_eq!(
                    &diag.data.prefix_hash, h,
                    "epoch 1 prefix_hash broke unexpectedly on round {round} (trimmed={zone2_trimmed})"
                ),
            },
            2 => match &epoch2_hash {
                None => epoch2_hash = Some(diag.data.prefix_hash.clone()),
                Some(h) => assert_eq!(
                    &diag.data.prefix_hash, h,
                    "epoch 2 prefix_hash broke unexpectedly on round {round} (trimmed={zone2_trimmed})"
                ),
            },
            other => panic!("unexpected extra cache_epoch rollover: {other} on round {round}"),
        }

        snapshots.push(TurnSnapshot {
            turn: round,
            epoch: rel_epoch,
            prefix_hash: diag.data.prefix_hash,
            prefix_tokens: diag.data.prefix_tokens,
            dynamic_tokens: diag.data.dynamic_tokens,
            zone1_count,
            raw_recent_bytes: raw_recent_count.1,
            zone2_trimmed,
        });
    }

    let epoch0_turns: Vec<_> = snapshots.iter().filter(|s| s.epoch == 0).collect();
    let epoch1_turns: Vec<_> = snapshots.iter().filter(|s| s.epoch == 1).collect();
    let epoch2_turns: Vec<_> = snapshots.iter().filter(|s| s.epoch == 2).collect();

    assert!(epoch0_turns.len() >= 10, "expected >=10 frozen turns in epoch 0, got {}", epoch0_turns.len());
    assert!(epoch1_turns.len() >= 4, "expected >=4 frozen turns in epoch 1, got {}", epoch1_turns.len());
    assert!(!epoch2_turns.is_empty(), "expected rollover into epoch 2");
    assert_ne!(epoch0_hash, epoch1_hash, "rollover 0->1 must advance Zone 1 prefix");
    assert_ne!(epoch1_hash, epoch2_hash, "rollover 1->2 must advance Zone 1 prefix");

    // Verify Zone 2 genuinely overflowed and trimmed during frozen cache epochs (without breaking prefix!)
    let trimmed_in_epoch0 = epoch0_turns.iter().filter(|s| s.zone2_trimmed).count();
    let trimmed_in_epoch1 = epoch1_turns.iter().filter(|s| s.zone2_trimmed).count();
    assert!(
        trimmed_in_epoch0 >= 1,
        "expected Zone 2 trimming while epoch 0 stayed frozen (raw_recent_bytes max={})",
        epoch0_turns.iter().map(|s| s.raw_recent_bytes).max().unwrap_or(0)
    );
    assert!(
        trimmed_in_epoch1 >= 1,
        "expected Zone 2 trimming while epoch 1 stayed frozen (zone1_count={})",
        epoch1_turns[0].zone1_count
    );
    assert!(epoch1_turns[0].zone1_count > 0, "epoch 1 must carry frozen Zone 1 history");

    // Total distinct prefix_hash values across all 20 full-context rounds MUST equal exact rollover count (3 epochs)!
    let distinct = env.count("SELECT count(DISTINCT prefix_hash) FROM cache_diagnostics").await;
    assert_eq!(distinct, 3, "expected exactly 3 prefix hashes across 20 rounds (only at planned rollovers)");

    for s in &snapshots {
        println!(
            "[CACHE BENCH] round={:02} epoch={} z1_msgs={} prefix_tok={} dyn_tok={} trimmed={} hash={}..",
            s.turn,
            s.epoch,
            s.zone1_count,
            s.prefix_tokens,
            s.dynamic_tokens,
            s.zone2_trimmed,
            &s.prefix_hash[..12]
        );
    }

    env.close().await;
}

#[tokio::test]
#[ignore = "live real Vertex AI gemini-3.8-flash context-full prompt caching test; run with --ignored --nocapture"]
async fn live_vertex_context_full_prompt_cache_hit() {
    struct CountingSink(Arc<AtomicUsize>);
    impl TaskEventSink for CountingSink {
        fn emit(&self, event: TaskEvent) {
            if matches!(event, TaskEvent::ProgressUpdated { .. }) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    let creds_path = std::env::var("GOOGLE_APPLICATION_CREDENTIALS")
        .expect("GOOGLE_APPLICATION_CREDENTIALS must be set for live Vertex caching test");
    let sa_json = std::fs::read_to_string(&creds_path)
        .expect("failed to read GOOGLE_APPLICATION_CREDENTIALS file");

    let dir = tempfile::tempdir().unwrap();
    let progress_count = Arc::new(AtomicUsize::new(0));
    let mgr = TaskManager::open_file(
        dir.path().join("tasks.db"),
        Arc::new(CountingSink(progress_count)),
        TaskManagerConfig::default(),
    )
    .unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();

    // Build a realistic ~4,500-token (~18,500 English bytes) frozen Zone 1 worldbook + history
    // so Gemini 3.8 Flash's implicit server-side prefix cache triggers reliably, while setting
    // max_context_tokens tight enough (30_256 bytes) that Zone 2 is ALREADY 100% FULL and
    // trimming old Zone 2 turns on every single live request!
    let mut world_lore = String::from(
        "The Coastal Archives of Port Aurelia form an intricate civic network built across seven terraced piers. ",
    );
    for chapter in 1..=85 {
        world_lore.push_str(&format!(
            "Record {chapter:02}: Keeper Yuna cataloged lantern ledger #{chapter}, noting tide height, brass barometer drift, salt-glass lens calibration, harbor bell intervals, and courier vessel arrivals from the northern shoals. "
        ));
    }

    let secrets = store.secrets.clone();
    store
        .db
        .execute_write(move |tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','User','persona',0,0),('yuna','Yuna','character',0,0);
                 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('live-cache','Live Cache Story','me',1766210400000,0,0);",
            )?;
            let _ = provider_core::upsert_profile(
                tx,
                secrets.as_ref(),
                provider_core::UpsertProviderProfileInput {
                    id: Some("live-vertex-cache".into()),
                    name: "Live Vertex 3.8 Flash Tight Context".into(),
                    provider_kind: "vertex".into(),
                    base_url: Some("global".into()),
                    default_model: "gemini-3.8-flash".into(),
                    max_context_tokens: 30_256,
                    max_output_tokens: 256,
                    enabled: true,
                },
            )
            .unwrap();
            let lore_data = serde_json::json!({
                "entries": [{
                    "uid": 1,
                    "keys": ["archive"],
                    "content": world_lore,
                    "constant": true,
                    "enabled": true,
                    "order": 100
                }]
            })
            .to_string();
            let lore = s::library_upsert(
                tx,
                s::LibraryInput {
                    id: Some("live-lore-const".into()),
                    kind: "lorebook".into(),
                    name: "Port Aurelia Constant Lore".into(),
                    scope: "global".into(),
                    scope_id: None,
                    enabled: true,
                    sort_order: 0,
                    data_json: lore_data,
                    raw_json: None,
                },
            )?;
            s::story_bind_library(tx, "live-cache", None, &[lore.id])?;

            // Seed 2 frozen Zone 1 history events (seq 1..=2) and freeze zone1_cutoff_seq = 2
            for (kind, actor, body) in [
                ("user", "me", "Yuna, open ledger #01 and verify the coastal beacon inventory."),
                ("assistant", "yuna", "Ledger #01 is open. All seven terraced piers report normal glass pressure."),
            ] {
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: "live-cache".into(),
                        uid: None,
                        channel: "scene".into(),
                        kind: kind.into(),
                        actor_id: Some(actor.into()),
                        place: Some("Port Aurelia".into()),
                        body: body.into(),
                        audience_ids: vec!["me".into(), "yuna".into()],
                        at_ms: None,
                        meta_json: None,
                    },
                )?;
            }
            tx.execute(
                "UPDATE story_library_links SET zone1_cutoff_seq=2 WHERE story_id='live-cache'",
                [],
            )?;

            // Seed 6 large Zone 2 turns (~2,000 bytes each = ~12,000 bytes > remaining ~9,000 byte Zone 2 budget)
            // so context is ALREADY 100% FULL and trimming Zone 2 on every single live turn!
            for idx in 1..=6 {
                let kind = if idx % 2 == 1 { "user" } else { "assistant" };
                let actor = if idx % 2 == 1 { "me" } else { "yuna" };
                let filler = format!(
                    "Recent patrol log entry #{idx}: checking pier {idx} storeroom crates, ropes, oil lamps, and signal flags. {}",
                    "Patrol note verified. ".repeat(85)
                );
                s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: "live-cache".into(),
                        uid: None,
                        channel: "scene".into(),
                        kind: kind.into(),
                        actor_id: Some(actor.into()),
                        place: Some("Port Aurelia".into()),
                        body: filler,
                        audience_ids: vec!["me".into(), "yuna".into()],
                        at_ms: None,
                        meta_json: None,
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();

    let secrets2 = store.secrets.clone();
    assert!(store
        .db
        .execute_write(move |tx| {
            Ok(provider_core::set_secret(tx, secrets2.as_ref(), "live-vertex-cache", Some(&sa_json)).unwrap())
        })
        .await
        .unwrap());

    struct Cleanup {
        store: StoryStore,
        profile_id: String,
    }
    impl Cleanup {
        async fn run(self) {
            let secrets = self.store.secrets.clone();
            let id = self.profile_id.clone();
            let _ = self
                .store
                .db
                .execute_write(move |tx| {
                    let _ = provider_core::set_secret(tx, secrets.as_ref(), &id, None);
                    Ok(())
                })
                .await;
        }
    }
    let cleanup = Cleanup {
        store: store.clone(),
        profile_id: "live-vertex-cache".into(),
    };

    initialize(&mgr, &store).await.unwrap();

    let res: std::result::Result<(), String> = async {
        let mut hashes = Vec::new();
        let mut max_cached = 0u32;

        for turn in 1..=4usize {
            // Advance clock each turn so dynamic context changes every turn!
            let clock = 1_766_210_400_000 + (turn as i64) * 600_000;
            store
                .db
                .execute_write(move |tx| {
                    tx.execute("UPDATE story SET clock_at=? WHERE id='live-cache'", [clock])?;
                    Ok(())
                })
                .await
                .map_err(|e| format!("clock update: {e}"))?;

            let req_id = format!("live-cache-turn-{turn}");
            let spec = GenerateTaskSpecV1 {
                request_id: req_id.clone(),
                story_id: "live-cache".into(),
                channel: "scene".into(),
                profile_id: "live-vertex-cache".into(),
                speaker_ids: vec!["yuna".into()],
                audience_ids: vec!["me".into(), "yuna".into()],
                user_message_body: Some(format!(
                    "Turn {turn}: Reply in one short sentence confirming the status of pier {turn}. {}",
                    "Additional live context padding. ".repeat(40)
                )),
                group_secret_filter: false,
                model_override: None,
                user_actor_id: Some("me".into()),
                temperature_milli: Some(100),
                thinking_level: Some("low".into()),
            };

            let prep = prepare(&store, spec.clone())
                .await
                .map_err(|e| format!("prepare turn {turn}: {e}"))?;
            let raw_z2 = store
                .db
                .execute_read(|tx| {
                    Ok(tx.query_row(
                        "SELECT count(*) FROM event WHERE story_id='live-cache' AND seq>2 AND deleted=0 AND purged=0",
                        [],
                        |r| r.get::<_, i64>(0),
                    )?)
                })
                .await
                .map_err(|e| format!("count z2: {e}"))? as usize;
            let trimmed = prep.request.zones.zone2_messages.len() < raw_z2 + 1;
            if !trimmed {
                return Err(format!(
                    "turn {turn} expected Zone 2 trimming under full context (kept={} of raw={})",
                    prep.request.zones.zone2_messages.len(),
                    raw_z2 + 1
                ));
            }

            admit(&store, &mgr, spec)
                .await
                .map_err(|e| format!("admit turn {turn}: {e:?}"))?;

            let rec = tokio::time::timeout(Duration::from_secs(60), async {
                loop {
                    if mgr.health_stats_sync().active_workers == 0 {
                        if let Some(t) = mgr
                            .snapshot()
                            .await
                            .unwrap()
                            .tasks
                            .into_iter()
                            .find(|t| {
                                t.request_id == req_id
                                    && !matches!(t.status, TaskStatus::Running | TaskStatus::Pending)
                            })
                        {
                            return t;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .map_err(|_| format!("turn {turn} timed out"))?;

            if rec.status != TaskStatus::Completed {
                return Err(format!("turn {turn} failed: {:?}", rec.error));
            }

            let diag = store
                .db
                .execute_read(|tx| p::list_cache_diagnostics(tx, "live-cache", 1).map_err(provider_error))
                .await
                .map_err(|e| format!("diag read: {e}"))?
                .into_iter()
                .next()
                .ok_or_else(|| "missing cache diagnostic".to_owned())?;

            println!(
                "[LIVE VERTEX CACHE] turn={} epoch={} trimmed={} prefix_tok={} dyn_tok={} actual_cached_tokens={:?} hash={}..",
                turn,
                diag.data.epoch,
                trimmed,
                diag.data.prefix_tokens,
                diag.data.dynamic_tokens,
                diag.data.actual_cached_tokens,
                &diag.data.prefix_hash[..12]
            );
            hashes.push(diag.data.prefix_hash);
            if turn >= 2 {
                max_cached = max_cached.max(diag.data.actual_cached_tokens.unwrap_or(0));
            }
            // Brief spacing for Vertex implicit cache propagation
            tokio::time::sleep(Duration::from_secs(2)).await;
        }

        if hashes.windows(2).any(|w| w[0] != w[1]) {
            return Err(format!("prefix_hash broke across full-context turns: {hashes:?}"));
        }
        if max_cached == 0 {
            return Err("Vertex AI reported 0 cachedContentTokenCount across all follow-up turns".into());
        }
        println!(
            "[LIVE VERTEX CACHE] PASS: 4/4 full-context trimmed turns preserved identical prefix_hash and hit real Vertex cache (max actual_cached_tokens={max_cached})!"
        );
        Ok(())
    }
    .await;

    cleanup.run().await;
    let _ = mgr.shutdown(Duration::from_secs(5)).await;
    let _ = store.db.drain_and_close(Duration::from_secs(5)).await;
    if let Err(err) = res {
        panic!("live Vertex context-full prompt caching test failed: {err}");
    }
}
