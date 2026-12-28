use super::*;
use memory_core as m;
use memory_jobs::Job;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
};

fn extract(id: &str) -> Job {
    Job::Extract(ipc::StartMemoryExtractInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        story_id: "s".into(),
        request_id: id.into(),
        channel: "scene".into(),
        profile_id: "p".into(),
        model_override: None,
        start_seq: None,
        end_seq: None,
        include_episode: true,
    })
}
fn compress(id: &str, tier: u8) -> Job {
    Job::Compress(ipc::StartMemoryCompressInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        story_id: "s".into(),
        request_id: id.into(),
        channel: Some("scene".into()),
        profile_id: "p".into(),
        model_override: None,
        start_seq: "1".into(),
        end_seq: "1".into(),
        tier,
        title_hint: None,
    })
}
async fn submit(env: &Env, job: Job) -> TaskRecord {
    memory_jobs::admit(&env.store, &env.mgr, job).await.unwrap().task
}
fn private(id: &str) -> GenerateTaskSpecV1 {
    let mut spec = input(id);
    spec.speaker_ids = vec!["y".into()];
    spec.audience_ids = spec.speaker_ids.clone();
    spec
}

async fn seed(env: &Env, mode: &'static str) {
    env.store
        .db
        .execute_write(move |tx| {
            ensure(tx, &private("first"))?;
            if mode != "extract" {
                m::append_episode(
                    tx,
                    m::SummaryInput {
                        story_id: "s".into(),
                        lineage_id: "e".into(),
                        start_seq: 1,
                        end_seq: 1,
                        summary: "private source".into(),
                        source_seqs: vec![1],
                        witness_ids: None,
                    },
                    "episode",
                    "1970-01-01",
                )?;
            }
            if mode == "reuse" {
                let plan = m::compress::plan(
                    tx,
                    m::compress::Scope {
                        story: "s".into(),
                        tier: 2,
                        start: 1,
                        end: 1,
                        channel: Some("scene".into()),
                    },
                )?;
                plan.apply(tx, vec![m::compress::parse(r#"{"title":"witness only","summary":"private block"}"#)?])?;
            }
            Ok(())
        })
        .await
        .unwrap()
}

pub(super) async fn loopback(env: &Env) -> TcpListener {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());
    env.store
        .db
        .execute_write(move |tx| {
            tx.execute("UPDATE provider_profiles SET provider_kind='openai',base_url=?", [url])?;
            Ok(())
        })
        .await
        .unwrap();
    server
}
pub(super) async fn reply(server: &TcpListener, code: u16, content: &str) -> String {
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(pair) = server.accept() {
                return pair;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    socket.set_nonblocking(false).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut data = Vec::new();
    let mut buf = [0; 4096];
    loop {
        let n = socket.read(&mut buf).unwrap();
        assert_ne!(n, 0);
        data.extend_from_slice(&buf[..n]);
        if let Some(i) = data.windows(4).position(|s| s == b"\r\n\r\n") {
            let headers = String::from_utf8_lossy(&data[..i]).to_lowercase();
            let len = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            if data.len() >= i + 4 + len {
                break;
            }
        }
    }
    let frame = json!({"choices":[{"delta":{"content":format!("<think>hidden</think>{content}")}}],"usage":{"prompt_tokens":12,"completion_tokens":3}});
    let body = format!("data: {frame}\n\ndata: [DONE]\n\n");
    write!(
        socket,
        "HTTP/1.1 {code} Mock\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    String::from_utf8(data).unwrap()
}
const RESPONSE: &str = r#"{
"short_term_notes":[{"kind":"turn","note_key":"k","body":"current"}],
"world_facts":[{"kind":"promise","fact_key":"p","title":"remember"},{"kind":"feeling","fact_key":"q","title":"sad"}],
"character_beliefs":[{"topic_key":"k","owner_id":"y","value":"yes"}],
"character_memories":[{"owner_id":"y","topic_key":"m","summary":"private"},{"owner_id":"m","topic_key":"no","summary":"bad"}],
"episode":{"title":"trip","summary":"only Yuna","witness_ids":["m"],"end_seq":9}}"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn single_call_extraction_settlement_and_errors() {
    for case in ["success", "malformed", "changed", "429"] {
        let env = Env::new(None).await;
        seed(&env, "extract").await;
        env.store.db.execute_write(|tx| ensure(tx, &input("public"))).await.unwrap();
        let server = loopback(&env).await;
        let Job::Extract(mut mixed) = extract("bad") else { unreachable!() };
        mixed.end_seq = Some("2".into());
        assert_eq!(
            memory_jobs::admit(&env.store, &env.mgr, Job::Extract(mixed)).await.unwrap_err().code,
            "VALIDATION_ERROR"
        );
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
        submit(&env, extract(case)).await;
        if case == "changed" {
            tokio::time::timeout(Duration::from_secs(4), async {
                while env.count("SELECT count(*) FROM budget_ledger WHERE status='reserved'").await == 0 {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
            env.store
                .db
                .execute_write(|tx| s::mutate_event(tx, &m::MemoryMutationHook, "s", 1, s::EventMutation::EditBody("different".into())))
                .await
                .unwrap();
        }
        let sent = reply(
            &server,
            if case == "429" { 429 } else { 200 },
            if case == "malformed" { "bad" } else { RESPONSE },
        )
        .await;
        assert!(sent.contains("hello"));
        for told in ["people", "known", "Write in English"] {
            assert!(sent.contains(told), "{told}");
        }
        let task = env.wait(case).await;
        assert_eq!(task.attempts.len(), 1);
        assert_ne!(task.attempts[0].dispatch_state, DispatchState::NotDispatched);
        assert!(server.accept().is_err());
        if case == "429" {
            assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='unresolved'").await, 1);
        } else {
            assert_eq!(
                env.count("SELECT count(*) FROM budget_ledger WHERE status='settled' AND input_tokens=12 AND output_tokens=3")
                    .await,
                1
            );
        }
        if case == "success" {
            let result: ipc::MemoryExtractOutcomePayloadV1 = serde_json::from_str(&task.result_text.unwrap()).unwrap();
            assert_eq!(
                (
                    result.written_short_term,
                    result.written_world_facts,
                    result.written_beliefs,
                    result.written_character_memories,
                    result.written_episode,
                    result.dropped_invalid_owner,
                    result.dropped_items
                ),
                (1, 1, 1, 1, true, 1, 1)
            );
            assert_eq!(result.end_seq, "1");
            assert_eq!(env.count("SELECT count(*) FROM episode_witnesses WHERE person_id='y'").await, 1);
            assert!(memory_jobs::admit(&env.store, &env.mgr, extract(case)).await.unwrap().deduplicated);
        } else {
            let e = task.error.unwrap();
            assert_eq!(
                e.code,
                match case {
                    "changed" => "MEMORY_SOURCE_CHANGED",
                    "429" => "PROVIDER_HTTP_ERROR",
                    _ => "MEMORY_EXTRACT_PARSE_ERROR",
                }
            );
            assert!(!e.retryable);
            assert_eq!(env.count("SELECT count(*) FROM memory_versions").await, 0);
            assert_eq!(env.count("SELECT count(*) FROM memory_extraction_spans").await, 0);
            assert_eq!(env.count("SELECT count(*) FROM memory_job_receipts").await, 0);
        }
        env.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn an_unreadable_joined_summary_is_paid_once_and_leaves_nothing() {
    let env = Env::new(None).await;
    seed(&env, "paid").await;
    let server = loopback(&env).await;
    submit(&env, compress("bad", 2)).await;
    reply(&server, 200, "no summary today").await;
    let task = env.wait("bad").await;
    assert_eq!(task.error.unwrap().code, "MEMORY_EXTRACT_PARSE_ERROR");
    assert_eq!(task.attempts.len(), 1);
    assert!(server.accept().is_err());
    assert_eq!(
        env.count("SELECT count(*) FROM budget_ledger WHERE status='settled' AND input_tokens=12").await,
        1
    );
    assert_eq!(env.count("SELECT count(*) FROM arc_blocks").await, 0);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn paid_compression_and_zero_call_tier_reuse() {
    let env = Env::new(None).await;
    seed(&env, "paid").await;
    let server = loopback(&env).await;
    for tier in [2, 3] {
        let name = format!("paid{tier}");
        submit(&env, compress(&name, tier)).await;
        let request = reply(&server, 200, r#"{"title":"Secret gift","summary":"private summary"}"#).await;
        assert!(request.contains(if tier == 2 { "private source" } else { "private summary" }));
        let t = env.wait(&name).await;
        assert_eq!(t.status, TaskStatus::Completed, "{:?}", t.error);
        let fork = env.store.db.execute_write(|tx| Ok(s::fork_story(tx, "s", Some(1), "child")?.id)).await.unwrap();
        for story in ["s".to_owned(), fork] {
            let name = format!("reuse{tier}{story}");
            let Job::Compress(mut x) = compress(&name, tier) else { unreachable!() };
            x.story_id = story;
            submit(&env, Job::Compress(x)).await;
            let t = env.wait(&name).await;
            assert_eq!(t.status, TaskStatus::Completed, "{:?}", t.error);
            let r: ipc::MemoryCompressOutcomePayloadV1 = serde_json::from_str(&t.result_text.unwrap()).unwrap();
            assert_eq!((r.created_blocks, r.reused_blocks, r.settled_microusd), (0, 1, "0".into()));
            assert!(server.accept().is_err());
        }
    }
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 2);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 2);
    env.store
        .db
        .execute_read(|tx| {
            let list = |ids| ipc::phase4_commands::summaries(tx, "s".into(), ids, false);
            assert_eq!(list(vec![]).unwrap_err().code(), "VALIDATION_ERROR");
            let y = list(vec!["y".into()])?;
            assert_eq!(y.arcs.len(), 2);
            assert!(y.arcs.iter().all(|a| a.title == format!("Arc T{} #1-1", a.tier)));
            assert_eq!(y.arc_blocks.len(), 2);
            assert!(y.arc_blocks.iter().all(|a| a.title == "Secret gift"));
            for viewers in [vec!["m".into()], vec!["m".into(), "y".into()]] {
                let other = list(viewers)?;
                assert!(other.episodes.is_empty() && other.arcs.is_empty() && other.arc_blocks.is_empty());
            }
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn compression_revalidates_before_receipt_even_without_dispatch() {
    for mode in ["paid", "reuse"] {
        let (hook, signal, release) = pause("before_memory_job_finalize");
        let env = Env::new(Some(hook)).await;
        seed(&env, mode).await;
        submit(&env, compress(mode, 2)).await;
        entered(&signal).await;
        env.store
            .db
            .execute_write(|tx| {
                let id = tx.query_row("SELECT id FROM episodes", [], |r| r.get::<_, String>(0))?;
                m::mutate_item(tx, "s", "episode", &id, m::Mutation::Edit("new".into()))?;
                Ok(())
            })
            .await
            .unwrap();
        release.send(()).unwrap();
        assert_eq!(env.wait(mode).await.error.unwrap().code, "MEMORY_SOURCE_CHANGED");
        assert_eq!(env.count("SELECT count(*) FROM memory_job_receipts").await, 0);
        assert_eq!(
            env.count("SELECT count(*) FROM memory_extraction_watermarks WHERE last_compressed_seq>0").await,
            0
        );
        assert_eq!(env.count("SELECT count(*) FROM arc_blocks").await, i64::from(mode == "reuse"));
        assert_eq!(
            env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await,
            i64::from(mode == "paid")
        );
        env.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn memory_cancel_and_commit_are_serialized() {
    for mode in ["extract", "paid", "reuse"] {
        for commit in [false, true] {
            let (hook, signal, release) = pause(if commit { "after_memory_job_receipt" } else { "before_memory_job_finalize" });
            let env = Env::new(Some(hook)).await;
            seed(&env, mode).await;
            let task = submit(&env, if mode == "extract" { extract(mode) } else { compress(mode, 2) }).await;
            entered(&signal).await;
            let cancel = async {
                let _lock = guard_transition(&env.store, &env.mgr, &task.id).await.unwrap();
                env.mgr.cancel(&task.id, task.version + 1).await.unwrap()
            };
            tokio::pin!(cancel);
            if commit {
                assert!(tokio::time::timeout(Duration::from_millis(30), &mut cancel).await.is_err());
                release.send(()).unwrap();
                assert!(matches!(
                    cancel.await,
                    task_core::CancelOutcome::AlreadyTerminal {
                        status: TaskStatus::Completed,
                        ..
                    }
                ));
            } else {
                assert!(matches!(cancel.await, task_core::CancelOutcome::Cancelled { .. }));
                release.send(()).unwrap();
            }
            let done = env.wait(mode).await;
            assert_eq!(done.status, if commit { TaskStatus::Completed } else { TaskStatus::Cancelled });
            assert_eq!(env.count("SELECT count(*) FROM memory_job_receipts").await, i64::from(commit));
            assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, i64::from(mode != "reuse"));
            assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='reserved'").await, 0);
            env.close().await;
        }
    }
}

fn preview(spec: &GenerateTaskSpecV1) -> ipc::MemoryRecallPreviewInputV1 {
    ipc::MemoryRecallPreviewInputV1 {
        story_id: spec.story_id.clone(),
        channel: spec.channel.clone(),
        speaker_ids: spec.speaker_ids.clone(),
        audience_ids: spec.audience_ids.clone(),
        group_secret_filter: spec.group_secret_filter,
        request_id: Some(spec.request_id.clone()),
        user_message_body: spec.user_message_body.clone(),
        profile_id: Some(spec.profile_id.clone()),
        short_term_budget_tokens: None,
        recalled_budget_tokens: None,
    }
}
#[tokio::test]
async fn authenticated_listeners_singleton_groups_and_conflicts() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','Me','persona',0,0),('gone','Deleted','character',0,0);
            UPDATE story SET persona_id='me'; INSERT OR IGNORE INTO story_cast VALUES('s','me',0); UPDATE person SET deleted_at=1 WHERE id='gone'",
            )?;
            let mut dm = event(&private("x"), "HIDDEN".into(), None);
            dm.channel = "dm:y".into();
            s::append_event(tx, dm)?;
            m::upsert_belief(
                tx,
                m::UpsertBeliefInput {
                    story_id: "s".into(),
                    owner_id: "y".into(),
                    topic_key: "gift".into(),
                    value: "HIDDEN".into(),
                    detail: "HIDDEN".into(),
                    source_kind: "heard".into(),
                    origin_fact_id: None,
                    origin_seq: Some(1),
                    is_private: false,
                },
            )?;
            m::upsert_character_memory(
                tx,
                m::CharacterMemoryInput {
                    story_id: "s".into(),
                    owner_id: "y".into(),
                    topic_key: "gift".into(),
                    summary: "HIDDEN".into(),
                    is_private: true,
                    origin_seq: Some(1),
                    ..Default::default()
                },
            )?;
            let group = m::list_memories(tx, "s", &["y".into()], true, false)?;
            assert!(group.beliefs.is_empty() && group.shared_beliefs.is_empty() && group.character_memories.is_empty());
            assert!(m::list_memories(tx, "s", &[], true, false).is_err());
            Ok(())
        })
        .await
        .unwrap();
    for ids in [vec![], vec![" ".into()], vec!["y".into(), "y".into()], vec!["gone".into()], vec!["fake".into()]] {
        let mut x = preview(&private("x"));
        x.speaker_ids = ids.clone();
        x.audience_ids = ids.clone();
        assert_eq!(preview_recall(&env.store, x).await.unwrap_err().code(), "VALIDATION_ERROR");
        env.store
            .db
            .execute_read(move |tx| {
                assert_eq!(
                    ipc::phase4_commands::character_memories(tx, "s", &ids, false, true).unwrap_err().code(),
                    "VALIDATION_ERROR"
                );
                assert_eq!(
                    ipc::phase4_commands::summaries(tx, "s".into(), ids, true).unwrap_err().code(),
                    "VALIDATION_ERROR"
                );
                Ok(())
            })
            .await
            .unwrap();
    }
    let mut spec = private("private");
    let scene = prepare(&env.store, spec.clone()).await.unwrap();
    assert!(scene.request.zones.dynamic_context.contains("HIDDEN"), "the author knows");
    spec.channel = "group:g".into();
    // A private room without the persona as played now is refused before anything is read.
    assert_eq!(prepare(&env.store, spec.clone()).await.err().map(|e| e.code()), Some("VALIDATION_ERROR"));
    spec.audience_ids.push("me".into());
    assert!(!prepare(&env.store, spec.clone())
        .await
        .unwrap()
        .request
        .zones
        .dynamic_context
        .contains("HIDDEN"));
    spec.audience_ids.push("m".into());
    spec.user_actor_id = Some("m".into());
    let prepared = prepare(&env.store, spec.clone()).await.unwrap();
    assert!(!prepared.request.zones.dynamic_context.contains("HIDDEN"));
    assert!(!preview_recall(&env.store, preview(&spec)).await.unwrap().formatted_block.contains("HIDDEN"));
    env.store
        .db
        .execute_write(move |tx| {
            let mut dm = event(&spec, "other".into(), None);
            dm.channel = "dm:m".into();
            dm.audience_ids = vec!["m".into()];
            dm.actor_id = None;
            s::append_event(tx, dm)?;
            assert_eq!(prepared.snapshot.conflict(tx)?.0, Some("speaker_other_channel_advanced"));
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn scarf_recall_after_300_events_open_promises_and_stable_prefix() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            for i in 0..300 {
                let mut e = event(&input("history"), "weather".into(), None);
                e.at_ms = Some(i * 8640000);
                if i % 2 == 0 {
                    e.kind = "assistant".into();
                }
                s::append_event(tx, e)?;
            }
            for (seq, topic, text) in [(1, "scarf", "my red scarf"), (299, "weather", "a sunny day")] {
                m::upsert_character_memory(
                    tx,
                    m::CharacterMemoryInput {
                        story_id: "s".into(),
                        owner_id: "y".into(),
                        topic_key: topic.into(),
                        summary: text.into(),
                        origin_seq: Some(seq),
                        is_private: true,
                        story_date: "1970-01-01".into(),
                        ..Default::default()
                    },
                )?;
            }
            m::upsert_world_fact(
                tx,
                m::UpsertWorldFactInput {
                    story_id: "s".into(),
                    kind: "promise".into(),
                    fact_key: "return".into(),
                    title: "visit".into(),
                    detail: "meet up".into(),
                    status: None,
                    origin_seq: Some(1),
                    story_date: Some("1970-01-01".into()),
                    volatile: None,
                    witness_ids: None,
                },
            )?;
            m::upsert_short_term(
                tx,
                m::UpsertShortTermNoteInput {
                    story_id: "s".into(),
                    note_key: "now".into(),
                    kind: "turn".into(),
                    body: "today".into(),
                    origin_seq: Some(300),
                    witness_ids: None,
                    pinned: None,
                },
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let mut spec = private("scarf");
    spec.user_message_body = Some("RED scarf?".into());
    let first = preview_prompt(&env.store, spec.clone()).await.unwrap();
    assert!(first.zone2_dynamic_summary.contains("What Yuna remembers:\n1970-01-01 (today)\n- "));
    env.sql("UPDATE story SET clock_at=86400000").await;
    assert!(preview_prompt(&env.store, spec.clone())
        .await
        .unwrap()
        .zone2_dynamic_summary
        .contains("1 day ago"));
    env.sql("UPDATE story SET clock_at=2592000000").await;
    let late = preview_prompt(&env.store, spec.clone()).await.unwrap();
    assert_eq!(first.prefix_hash, late.prefix_hash);
    let remember = |on| crate::app_settings::AppSettingsPatchV1 {
        memory_summaries: Some(on),
        ..Default::default()
    };
    env.store.settings.update(remember(false)).unwrap();
    assert!(preview_recall(&env.store, preview(&spec)).await.unwrap().used_memories.is_empty());
    env.store.settings.update(remember(true)).unwrap();
    let recall = preview_recall(&env.store, preview(&spec)).await.unwrap();
    assert_eq!(
        recall.used_memories.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
        ["visit", "now", "scarf", "weather"]
    );
    assert!(recall.formatted_block.contains("30 days ago"));
    assert!(late.zone2_dynamic_summary.ends_with(&recall.formatted_block));
    let mut minji = spec.clone();
    minji.speaker_ids = vec!["m".into()];
    minji.audience_ids = minji.speaker_ids.clone();
    for mut x in [minji, input("group")] {
        x.channel = "group:g".into();
        assert!(!preview_recall(&env.store, preview(&x)).await.unwrap().formatted_block.contains("my red scarf"));
    }
    for status in ["done", "cancelled", "stale"] {
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE world_facts SET status=?", [status])?;
                Ok(())
            })
            .await
            .unwrap();
        assert!(!preview_recall(&env.store, preview(&spec)).await.unwrap().formatted_block.contains("visit"));
    }
    env.close().await;
}

#[tokio::test]
async fn preview_exact_indices_and_nested_purge_provenance() {
    let env = Env::new(None).await;
    let mut spec = private("parity");
    spec.user_message_body = Some("needle".into());
    let saved = spec.clone();
    env.store
        .db
        .execute_write(move |tx| {
            s::append_event(tx, event(&saved, "hello".into(), None))?;
            ensure(tx, &saved)?;
            for (key, pin) in [("rule", true), ("turn", false)] {
                m::upsert_short_term(
                    tx,
                    m::UpsertShortTermNoteInput {
                        story_id: "s".into(),
                        note_key: key.into(),
                        kind: key.into(),
                        body: key.into(),
                        origin_seq: Some(1),
                        witness_ids: None,
                        pinned: Some(pin),
                    },
                )?;
            }
            for (topic, text) in [("missing", "9".repeat(3000)), ("needle", "kept".into()), ("filler", "more".into())] {
                m::upsert_character_memory(
                    tx,
                    m::CharacterMemoryInput {
                        story_id: "s".into(),
                        owner_id: "y".into(),
                        topic_key: topic.into(),
                        summary: text,
                        origin_seq: Some(1),
                        ..Default::default()
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let mut request = preview(&spec);
    let profile = preview_recall(&env.store, request.clone()).await.unwrap();
    let prepared = prepare(&env.store, spec.clone()).await.unwrap();
    assert_eq!(prepared.snapshot.recall.into_preview(spec.story_id.clone()), profile);
    assert_eq!(profile.used_memories.len(), 4);
    assert_eq!(profile.used_memories[0].label, "rule");
    assert!(!profile.formatted_block.contains("missing"));
    let prompt = preview_prompt(&env.store, spec.clone()).await.unwrap();
    assert!(prompt.zone2_dynamic_summary.ends_with(&profile.formatted_block));
    request.profile_id = None;
    request.short_term_budget_tokens = Some(profile.short_term_budget_tokens);
    request.recalled_budget_tokens = Some(profile.recalled_budget_tokens);
    assert_eq!(preview_recall(&env.store, request.clone()).await.unwrap(), profile);
    request.short_term_budget_tokens = Some(0);
    request.recalled_budget_tokens = Some(0);
    assert_eq!(preview_recall(&env.store, request).await.unwrap().used_memories.len(), 1);
    admit(&env.store, &env.mgr, spec).await.unwrap();
    let task = env.wait("parity").await;
    assert_eq!(task.status, TaskStatus::Completed);
    env.store
        .db
        .execute_write(move |tx| {
            let expected = profile.used_memories;
            let used = |tx: &Tx<'_>, story: &str| -> s::Result<Vec<ipc::UsedMemoryRefV1>> {
                Ok(m::recall::used_for_event(tx, story, 3)?.into_iter().map(Into::into).collect())
            };
            assert_eq!(used(tx, "s")?, expected);
            let child = s::fork_story(tx, "s", Some(3), "child")?.id;
            let grand = s::fork_story(tx, &child, Some(3), "grand")?.id;
            assert_eq!(used(tx, &grand)?, expected);
            for branch in ["s", &child] {
                s::mutate_event(tx, &m::MemoryMutationHook, branch, 3, s::EventMutation::Purge)?;
                assert_eq!(m::recall::used_for_event(tx, branch, 3).unwrap_err().code(), "EVENT_NOT_FOUND");
                assert!(!tx
                    .prepare("SELECT 1 FROM memory_generation_usages WHERE story_id=? AND event_seq=3")?
                    .exists([branch])?);
                assert_eq!(used(tx, &grand)?, expected);
            }
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn revalidate_persisted_jobs_before_any_dispatch() {
    let env = Env::new(None).await;
    seed(&env, "paid").await;
    let Job::Extract(mut e) = extract("invalid_extract") else { unreachable!() };
    e.start_seq = Some("0".into());
    let Job::Compress(c) = compress("invalid_compress", 4) else { unreachable!() };
    for (kind, id, json) in [
        ("memory_extract_v1", e.request_id.clone(), json!(e)),
        ("memory_compress_v1", c.request_id.clone(), json!(c)),
    ] {
        env.mgr
            .submit_custom(id.clone(), kind.into(), "story:s:scene".into(), 1, json.to_string())
            .await
            .unwrap();
        let failed = env.wait(&id).await;
        assert_eq!(failed.error.unwrap().code, "VALIDATION_ERROR");
        env.mgr.resume(&failed.id, failed.version, false).await.unwrap();
        let done = env.wait(&id).await;
        assert_eq!(done.attempts.len(), 2);
        assert!(done.attempts.iter().all(|a| a.dispatch_state == DispatchState::NotDispatched));
        assert_eq!(done.error.unwrap().code, "VALIDATION_ERROR");
    }
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    env.close().await;
}

#[tokio::test]
async fn startup_and_transition_promote_only_the_receipted_attempt() {
    let env = Env::new(None).await;
    seed(&env, "paid").await;
    let off = crate::app_settings::AppSettingsPatchV1 {
        memory_summaries: Some(false),
        ..Default::default()
    };
    env.store.settings.update(off).unwrap();
    // Simulate tasks.db lagging behind two durable story.db completions.
    for job in [extract("guard"), compress("startup", 2)] {
        let task = submit(&env, job).await;
        let done = env.wait(&task.request_id).await;
        assert_eq!(done.error.unwrap().code, "MEMORY_OFF");
        let attempt = done.attempts[0].id.clone();
        env.store
            .db
            .execute_control_write(move |tx| {
                let kind = if task.request_id == "guard" { "memory_extract" } else { "memory_compress" };
                tx.execute(
                    "INSERT INTO memory_job_receipts VALUES(?,?,?,?,'s','{}',0)",
                    (task.id, task.request_id, attempt, kind),
                )?;
                Ok(())
            })
            .await
            .unwrap();
    }
    let guard = env.wait("guard").await;
    assert_eq!(guard.status, TaskStatus::Failed);
    {
        let _lock = guard_transition(&env.store, &env.mgr, &guard.id).await.unwrap();
        assert!(matches!(
            env.mgr.cancel(&guard.id, guard.version).await.unwrap(),
            task_core::CancelOutcome::AlreadyTerminal {
                status: TaskStatus::Completed,
                ..
            }
        ));
        assert!(env.mgr.resume(&guard.id, guard.version, true).await.is_err());
        assert!(env.mgr.dismiss(&guard.id, guard.version).await.is_err());
    }
    assert_eq!(env.wait("startup").await.status, TaskStatus::Failed);
    env.close().await;
    let mgr = TaskManager::open_file_default(env.dir.path().join("tasks.db")).unwrap();
    let store = StoryStore::open_file(env.dir.path()).unwrap();
    initialize(&mgr, &store).await.unwrap();
    let tasks = mgr.snapshot().await.unwrap().tasks;
    assert_eq!(tasks.len(), 2);
    for t in tasks {
        assert_eq!(t.status, TaskStatus::Completed);
        assert_eq!(t.result_text.as_deref(), Some("{}"));
        assert_eq!(t.attempts.len(), 1);
    }
    mgr.shutdown(Duration::from_secs(4)).await;
    assert!(store.db.drain_and_close(Duration::from_secs(4)).await);
}

#[tokio::test]
async fn observer_recovers_memory_receipt_after_finalizer_panic() {
    let env = Env::new(Some(Arc::new(|point| {
        if point == "after_memory_job_receipt" {
            panic!("crash after memory commit")
        }
    })))
    .await;
    seed(&env, "extract").await;
    submit(&env, extract("won")).await;
    assert_eq!(env.wait("won").await.status, TaskStatus::Completed);
    assert!(memory_jobs::admit(&env.store, &env.mgr, extract("won")).await.unwrap().deduplicated);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
    assert_eq!(env.count("SELECT count(*) FROM memory_job_receipts").await, 1);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn independent_partition_calls_and_partial_failure_are_atomic() {
    let env = Env::new(None).await;
    seed(&env, "paid").await;
    env.store
        .db
        .execute_write(|tx| {
            ensure(tx, &input("public"))?;
            m::append_episode(
                tx,
                m::SummaryInput {
                    story_id: "s".into(),
                    lineage_id: "other".into(),
                    start_seq: 2,
                    end_seq: 2,
                    summary: "public source".into(),
                    source_seqs: vec![2],
                    witness_ids: None,
                },
                "other",
                "",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    let server = loopback(&env).await;
    let Job::Compress(mut x) = compress("partition", 2) else { unreachable!() };
    x.end_seq = "2".into();
    submit(&env, Job::Compress(x)).await;
    let first = reply(&server, 200, r#"{"summary":"first block"}"#).await;
    let second = reply(&server, 200, "malformed").await;
    assert!(first.contains("public source") && !first.contains("private source"));
    assert!(second.contains("private source") && !second.contains("public source"));
    assert_eq!(env.wait("partition").await.status, TaskStatus::Failed);
    assert!(server.accept().is_err());
    assert_eq!(
        env.count("SELECT count(*) FROM budget_ledger WHERE status='settled' AND input_tokens=24 AND output_tokens=6")
            .await,
        1,
        "both answers came"
    );
    assert_eq!(env.count("SELECT count(*) FROM arc_blocks").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM memory_job_receipts").await, 0);
    env.close().await;
}

/// Opt-in live Phase 4 end-to-end test using free Google AI Studio (`GEMINI_API_KEY`, `gemini-3-flash-preview`):
/// verifies single-call 3-layer memory extraction, witness-isolated Tier 2 compression, 0-call reuse, and S1/S7 recall.
#[tokio::test]
#[ignore = "live real free Gemini AI Studio Phase 4 extraction & compression smoke test; run with --ignored --nocapture"]
async fn live_phase4_extract_and_compress_end_to_end() {
    let key = std::env::var("GEMINI_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .expect("GEMINI_API_KEY must be set for live Phase 4 test");
    let dir = tempfile::tempdir().unwrap();
    let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','User','persona',0,0),('yuna','Yuna','character',0,0),('minji','Minji','character',0,0);
                 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('live-p4','Live Phase 4','me',1766210400000,0,0);",
            )?;
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: "live-p4".into(),
                    uid: None,
                    channel: "dm:yuna".into(),
                    kind: "user".into(),
                    actor_id: Some("me".into()),
                    place: Some("Alley Bookstore".into()),
                    body: "Yuna, let's promise to meet at the bookstore at 5pm tomorrow. Keep it a secret from Minji—I want to buy her a red wool scarf for her birthday!".into(),
                    audience_ids: vec!["me".into(), "yuna".into()],
                    at_ms: Some(1_766_210_400_000),
                    meta_json: None,
                },
            )?;
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: "live-p4".into(),
                    uid: None,
                    channel: "dm:yuna".into(),
                    kind: "assistant".into(),
                    actor_id: Some("yuna".into()),
                    place: Some("Alley Bookstore".into()),
                    body: "Deal! I promise to meet you at 5pm at the bookstore, and I will keep the red wool scarf birthday gift a complete secret from Minji.".into(),
                    audience_ids: vec!["me".into(), "yuna".into()],
                    at_ms: Some(1_766_210_460_000),
                    meta_json: None,
                },
            )?;
            Ok(())
        })
        .await
        .unwrap();

    let secrets = store.secrets.clone();
    store
        .db
        .execute_write(move |tx| {
            let _ = provider_core::BudgetLedger::set_policy(
                tx,
                provider_core::BudgetPolicy {
                    daily_limit_microusd: Some(1_000_000),
                    monthly_limit_microusd: Some(5_000_000),
                    updated_at_ms: 0,
                },
            )
            .unwrap();
            let _ = provider_core::upsert_profile(
                tx,
                secrets.as_ref(),
                provider_core::UpsertProviderProfileInput {
                    id: Some("live-p4-gemini".into()),
                    name: "Live Phase 4 Gemini".into(),
                    provider_kind: "gemini".into(),
                    base_url: Some(String::new()),
                    default_model: "gemini-3-flash-preview".into(),
                    max_context_tokens: 128_000,
                    max_output_tokens: 2048,
                    enabled: true,
                },
            )
            .unwrap();
            Ok(())
        })
        .await
        .unwrap();
    let secrets2 = store.secrets.clone();
    let bound = store
        .db
        .execute_write(move |tx| Ok(provider_core::set_secret(tx, secrets2.as_ref(), "live-p4-gemini", Some(&key)).unwrap()))
        .await
        .unwrap();
    assert!(bound);
    initialize(&mgr, &store).await.unwrap();

    async fn wait_task(mgr: &TaskManager, req_id: &str) -> task_core::TaskRecord {
        tokio::time::timeout(Duration::from_secs(90), async {
            loop {
                if mgr.health_stats_sync().active_workers == 0 {
                    if let Some(t) = mgr
                        .snapshot()
                        .await
                        .unwrap()
                        .tasks
                        .into_iter()
                        .find(|t| t.request_id == req_id && !matches!(t.status, TaskStatus::Running | TaskStatus::Pending))
                    {
                        return t;
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("live Phase 4 task timed out")
    }

    // 1. Live single-call 3-layer extraction + Tier 1 episode
    let ext_in = ipc::StartMemoryExtractInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: "live-p4-ext-1".into(),
        story_id: "live-p4".into(),
        channel: "dm:yuna".into(),
        profile_id: "live-p4-gemini".into(),
        model_override: None,
        start_seq: Some("1".into()),
        end_seq: Some("2".into()),
        include_episode: true,
    };
    memory_jobs::admit(&store, &mgr, Job::Extract(ext_in)).await.unwrap();
    let ext_task = wait_task(&mgr, "live-p4-ext-1").await;
    assert_eq!(ext_task.status, TaskStatus::Completed, "extract failed: {:?}", ext_task.error);
    let ext_out: ipc::MemoryExtractOutcomePayloadV1 = serde_json::from_str(ext_task.result_text.as_deref().unwrap()).unwrap();
    println!("[LIVE PHASE 4 EXTRACT] PASS {:?}", ext_out);
    assert!(ext_out.written_episode, "live extraction must produce Tier 1 episode");

    // 2. Live Tier 2 witness-isolated compression
    let cmp_in = ipc::StartMemoryCompressInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: "live-p4-cmp-1".into(),
        story_id: "live-p4".into(),
        channel: Some("dm:yuna".into()),
        tier: 2,
        start_seq: "1".into(),
        end_seq: "2".into(),
        profile_id: "live-p4-gemini".into(),
        model_override: None,
        title_hint: None,
    };
    memory_jobs::admit(&store, &mgr, Job::Compress(cmp_in)).await.unwrap();
    let cmp_task = wait_task(&mgr, "live-p4-cmp-1").await;
    assert_eq!(cmp_task.status, TaskStatus::Completed, "compress failed: {:?}", cmp_task.error);
    let cmp_out: ipc::MemoryCompressOutcomePayloadV1 = serde_json::from_str(cmp_task.result_text.as_deref().unwrap()).unwrap();
    println!("[LIVE PHASE 4 COMPRESS] PASS {:?}", cmp_out);
    assert_eq!(cmp_out.created_blocks, 1);
    assert_eq!(cmp_out.reused_blocks, 0);

    // 3. Zero-call reuse on identical range
    let cmp_reuse = ipc::StartMemoryCompressInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: "live-p4-cmp-reuse".into(),
        story_id: "live-p4".into(),
        channel: Some("dm:yuna".into()),
        tier: 2,
        start_seq: "1".into(),
        end_seq: "2".into(),
        profile_id: "live-p4-gemini".into(),
        model_override: None,
        title_hint: None,
    };
    memory_jobs::admit(&store, &mgr, Job::Compress(cmp_reuse)).await.unwrap();
    let reuse_task = wait_task(&mgr, "live-p4-cmp-reuse").await;
    assert_eq!(reuse_task.status, TaskStatus::Completed, "reuse compress failed: {:?}", reuse_task.error);
    let reuse_out: ipc::MemoryCompressOutcomePayloadV1 = serde_json::from_str(reuse_task.result_text.as_deref().unwrap()).unwrap();
    println!("[LIVE PHASE 4 REUSE] PASS {:?}", reuse_out);
    assert_eq!(reuse_out.created_blocks, 0);
    assert_eq!(reuse_out.reused_blocks, 1);
    assert_eq!(reuse_out.settled_microusd, "0");

    // 4. Verify S1 zero-leakage for Minji vs recall for Yuna
    let (yuna_block, minji_block): (String, String) = store
        .db
        .execute_read(|tx| {
            let y = m::list_memories(tx, "live-p4", &["yuna".into()], false, false)?;
            let m_snap = m::list_memories(tx, "live-p4", &["minji".into()], false, false)?;
            Ok((serde_json::to_string(&y).unwrap(), serde_json::to_string(&m_snap).unwrap()))
        })
        .await
        .unwrap();
    assert!(!yuna_block.is_empty());
    assert!(!minji_block.to_lowercase().contains("scarf"), "Minji must have ZERO scarf memory leakage!");

    // Clean up temporary OS credential store entry.
    let secrets3 = store.secrets.clone();
    let _ = store
        .db
        .execute_write(move |tx| {
            let _ = provider_core::set_secret(tx, secrets3.as_ref(), "live-p4-gemini", None);
            Ok(())
        })
        .await;
    let _ = mgr.shutdown(Duration::from_secs(5)).await;
    let _ = store.db.drain_and_close(Duration::from_secs(5)).await;
}

/// The app may be closed before a paid reply is finished.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_reply_is_saved_while_it_is_written() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let task = env.start("half").await;
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(pair) = server.accept() {
                return pair;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    socket.set_nonblocking(false).unwrap();
    assert_ne!(socket.read(&mut [0; 4096]).unwrap(), 0);
    let frame = json!({"choices":[{"delta":{"content":"<think>hidden</think>half a reply"}}]});
    write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 9999\r\n\r\ndata: {frame}\n\n").unwrap();
    let saved = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let now = env.mgr.snapshot().await.unwrap().tasks.into_iter().find(|t| t.id == task.id).unwrap();
            if let Some(text) = now.attempts.last().and_then(|a| a.checkpoint_text.clone()) {
                return (now.status, text);
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(saved, (TaskStatus::Running, "half a reply".to_owned()));
    drop(socket);
    assert_eq!(env.wait("half").await.status, TaskStatus::Failed);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn cache_records_carry_the_input_the_provider_counted() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("counted").await;
    reply(&server, 200, "hello").await;
    assert_eq!(env.wait("counted").await.status, TaskStatus::Completed);
    let input = || async {
        let rows = env
            .store
            .db
            .execute_read(|tx| p::list_cache_diagnostics(tx, "s", 5).map_err(provider_error))
            .await
            .unwrap();
        rows.iter().map(|r| r.input_tokens).collect::<Vec<_>>()
    };
    assert_eq!(input().await, [Some(12)]);
    // Claude counts what the cache served apart from the rest.
    env.sql("UPDATE budget_ledger SET cached_tokens=5,cache_write_tokens=2; UPDATE provider_profiles SET provider_kind='claude'")
        .await;
    assert_eq!(input().await, [Some(19)]);
    env.sql("DELETE FROM budget_ledger").await;
    assert_eq!(input().await, [None]);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn pictures_are_sent_with_the_message_and_only_the_latest_stay() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let mut hashes = vec![];
    for data in ["QUFB", "QkJC", "Q0ND", "RERE", "RUVF"] {
        let blob = env.store.sync_context().blob_put("image/webp".into(), data.into()).await.unwrap();
        assert_eq!(env.store.sync_context().blob_images().await.unwrap()[0]["sha256"], blob["sha256"]);
        hashes.push(blob["sha256"].as_str().unwrap().to_owned());
    }
    let ask = |id: &str, attachments: &[String]| {
        let mut spec = input(id);
        spec.attachments = attachments.to_vec();
        spec
    };
    let code = |spec| async { admit(&env.store, &env.mgr, spec).await.unwrap_err().code };
    assert_eq!(code(ask("many", &hashes)).await, "VALIDATION_ERROR");
    assert_eq!(code(ask("lost", &["f".repeat(64)])).await, "BLOB_NOT_FOUND");
    let mut wordless = ask("wordless", &hashes[..1]);
    wordless.user_message_body = None;
    assert_eq!(code(wordless).await, "VALIDATION_ERROR");

    admit(&env.store, &env.mgr, ask("first", &hashes[..2])).await.unwrap();
    let sent = reply(&server, 200, "I see").await;
    assert!(sent.contains("data:image/webp;base64,QUFB") && sent.contains("base64,QkJC"));
    assert_eq!(env.wait("first").await.status, TaskStatus::Completed);
    assert_eq!(
        env.count("SELECT count(*) FROM event WHERE kind='user' AND json_array_length(meta_json,'$.attachments')=2")
            .await,
        1
    );

    admit(&env.store, &env.mgr, ask("second", &hashes[2..])).await.unwrap();
    let sent = reply(&server, 200, "more").await;
    assert!(["QkJC", "Q0ND", "RERE", "RUVF"].iter().all(|data| sent.contains(&format!("base64,{data}"))));
    assert!(!sent.contains("base64,QUFB") && sent.contains("no longer shown"));
    assert_eq!(env.wait("second").await.status, TaskStatus::Completed);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn another_reply_is_asked_for_without_showing_the_first() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("once").await;
    reply(&server, 200, "the first try").await;
    assert_eq!(env.wait("once").await.status, TaskStatus::Completed);
    let seq = env.count("SELECT max(seq) FROM event").await;
    let spec = ipc::GenerateActionInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: "again".into(),
        story_id: "s".into(),
        channel: "scene".into(),
        profile_id: "p".into(),
        model_override: None,
        speaker_ids: vec!["y".into(), "m".into()],
        audience_ids: vec!["m".into(), "y".into()],
        group_secret_filter: false,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        action: ipc::GenerateActionModeV1::Regenerate {
            target_event_seq: seq.to_string(),
        },
    };
    actions::admit_action(&env.store, &env.mgr, spec).await.unwrap();
    let sent = reply(&server, 200, "the second try").await;
    assert!(sent.contains("hello") && !sent.contains("the first try"), "{sent}");
    assert_eq!(env.wait("again").await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM event_swipes").await, 2);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE body='the second try'").await, 1);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_reply_that_never_left_its_reasoning_is_paid_once_and_kept_to_read() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("cut").await;
    reply(&server, 200, "<think>She would say").await;
    let task = env.wait("cut").await;
    assert_eq!(task.status, TaskStatus::Failed);
    assert_eq!(task.error.unwrap().code, "REPLY_UNANSWERED");
    assert_eq!(task.attempts[0].checkpoint_text.as_deref(), Some("hidden\n\nShe would say"));
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);

    env.start("whole").await;
    reply(&server, 200, "<thinking>hm</thinking>Hello").await;
    assert_eq!(env.wait("whole").await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant' AND body='Hello'").await, 1);
    env.close().await;
}
