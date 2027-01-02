use super::phase4::loopback;
use super::*;
use crate::generation::{frontier, keep};
use ipc::{stage12_contract::GenerateActionInputV1, GenerateActionModeV1 as Mode};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
};
use task_core::TaskQuery;

#[derive(PartialEq)]
enum End {
    Done,
    /// The connection drops partway: the try fails after it may have been billed.
    Break,
    /// The connection stays open until the test lets go.
    Hang,
}
async fn answer(server: &TcpListener, content: &str, end: End) -> Option<TcpStream> {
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
            let len: usize = headers.lines().find_map(|s| s.strip_prefix("content-length: ")).unwrap().parse().unwrap();
            if data.len() >= i + 4 + len {
                break;
            }
        }
    }
    let body = if end == End::Done {
        let frame = json!({"choices":[{"delta":{"content":content}}],"usage":{"prompt_tokens":12,"completion_tokens":3}});
        format!("data: {frame}\n\ndata: [DONE]\n\n")
    } else {
        format!("data: {}\n\n", json!({"choices":[{"delta":{"content":content}}]}))
    };
    let declared = if end == End::Done { body.len() } else { body.len() + 4096 };
    write!(socket, "HTTP/1.1 200 Mock\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n{body}").unwrap();
    socket.flush().unwrap();
    (end == End::Hang).then_some(socket)
}
pub(super) async fn break_off(server: &TcpListener, content: &str) {
    answer(server, content, End::Break).await;
}
async fn until(env: &Env, sql: &'static str) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while env.count(sql).await == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}
async fn task(env: &Env, request: &str) -> TaskRecord {
    env.mgr.query(TaskQuery::Requests(vec![request.into()])).await.unwrap().pop().unwrap()
}
async fn cancel(env: &Env, request: &str) {
    let t = task(env, request).await;
    let _guard = guard_transition(&env.store, &env.mgr, &t.id).await.unwrap();
    env.mgr.cancel(&t.id, t.version).await.unwrap();
}
async fn fence(env: &Env) -> s::VisibilityFence {
    s::VisibilityFence {
        visibility_epoch: Some(env.store.refresh_visibility_epoch().await),
        restore_generation: Some(env.store.gate.current() as i64),
    }
}
async fn keep_of(env: &Env, t: TaskRecord) -> Option<ipc::KeepEligibilityV1> {
    let id = t.id.clone();
    env.store.task_access(vec![t]).await.remove(&id).and_then(|a| a.keep)
}
pub(super) async fn accept(env: &Env, attempt: &str) -> Result<(s::EventRecord, String), IpcErrorV1> {
    let fence = fence(env).await;
    keep::accept(&env.store, &env.mgr, attempt.into(), fence).await
}
async fn eligible(env: &Env) -> Vec<ipc::EligiblePartialReplyV1> {
    ipc::phase2_commands::eligible_partial_replies(&env.store, &env.mgr, "s".into(), "scene".into())
        .await
        .unwrap()
}
async fn fail_before_dispatch(env: &Env) {
    env.sql("UPDATE provider_profiles SET max_context_tokens=101").await;
}
fn action(id: &str, action: Mode) -> GenerateActionInputV1 {
    let base = input(id);
    GenerateActionInputV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: base.request_id,
        story_id: base.story_id,
        channel: base.channel,
        profile_id: base.profile_id,
        model_override: None,
        speaker_ids: base.speaker_ids,
        audience_ids: base.audience_ids,
        group_secret_filter: false,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        action,
    }
}
fn retry(id: &str, of: &str, acknowledge: bool) -> GenerateTaskSpecV1 {
    let mut spec = input(id);
    spec.user_message_request_id = Some("a".into());
    spec.retry_of_attempt_id = Some(of.into());
    spec.acknowledge_unresolved_dispatch = Some(acknowledge);
    spec
}
/// "a" fails partway through its first try, which leaves these words.
pub(super) async fn broken(env: &Env, server: &TcpListener, words: &str) -> TaskRecord {
    env.start("a").await;
    answer(server, words, End::Break).await;
    let t = env.wait("a").await;
    assert_eq!(t.status, TaskStatus::Failed);
    t
}
async fn first_reply(env: &Env, server: &TcpListener, words: &str) -> i64 {
    env.start("first").await;
    answer(server, words, End::Done).await;
    assert_eq!(env.wait("first").await.status, TaskStatus::Completed);
    env.count("SELECT max(seq) FROM event WHERE kind='assistant'").await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_failed_reply_is_kept_once_and_its_task_completes() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let failed = broken(&env, &server, "Half a sen").await;
    let attempt = failed.attempts[0].id.clone();
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE reply_classification='reply_text' AND reply_text='Half a sen'")
            .await,
        1
    );
    let eligibility = keep_of(&env, failed.clone()).await.unwrap();
    assert!(eligibility.can_keep);
    assert_eq!((eligibility.attempt_id.as_str(), eligibility.mode.as_str()), (attempt.as_str(), "reply"));
    assert_eq!(eligible(&env).await[0].attempt_id, attempt);

    let mut stale = fence(&env).await;
    stale.visibility_epoch = stale.visibility_epoch.map(|e| e + 1);
    assert!(keep::accept(&env.store, &env.mgr, attempt.clone(), stale).await.is_err());
    assert_eq!(env.count("SELECT count(*) FROM generation_group_claims").await, 0);

    let (event, result) = accept(&env, &attempt).await.unwrap();
    assert_eq!(event.body, "Half a sen");
    assert!(result.contains("committed"));
    assert_eq!(task(&env, "a").await.status, TaskStatus::Completed);
    assert_eq!(env.count("SELECT count(*) FROM generation_group_claims WHERE status='accepted'").await, 1);
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE consumed_at IS NOT NULL").await,
        1
    );
    assert_eq!(accept(&env, &attempt).await.unwrap_err().code, "PARTIAL_REPLY_UNAVAILABLE");
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 1);
    assert!(eligible(&env).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn cancelled_continuation_and_regeneration_keep_their_boundaries() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let seq = first_reply(&env, &server, "Prose <sm").await;
    let target = seq.to_string();

    actions::admit_action(
        &env.store,
        &env.mgr,
        action(
            "more",
            Mode::Continue {
                target_event_seq: target.clone(),
            },
        ),
    )
    .await
    .unwrap();
    answer(&server, "s to=\"y\">private</sms>. More", End::Break).await;
    let more = env.wait("more").await;
    assert_eq!(more.status, TaskStatus::Failed);
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE mode='continue' AND consumed_prev_prefix_bytes=3 AND reply_text NOT LIKE '%private%'")
            .await,
        1
    );
    let (event, _) = accept(&env, &more.attempts[0].id).await.unwrap();
    assert!(event.body.starts_with("Prose ") && event.body.ends_with("More"), "{}", event.body);
    assert!(!event.body.contains("private") && !event.body.contains("<sm"));
    let journal: serde_json::Value = serde_json::from_str(&event.meta_json).unwrap();
    let ends: Vec<i64> = journal["continuationJournal"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| j["bodyEndByte"].as_i64().unwrap())
        .collect();
    assert_eq!(ends.last().copied(), Some(event.body.len() as i64));
    assert!(ends.windows(2).all(|w| w[0] <= w[1]));

    actions::admit_action(&env.store, &env.mgr, action("again", Mode::Regenerate { target_event_seq: target }))
        .await
        .unwrap();
    let _open = answer(&server, "Another way.", End::Hang).await;
    until(
        &env,
        "SELECT count(*) FROM partial_reply_acceptances WHERE mode='regenerate' AND reply_text<>''",
    )
    .await;
    cancel(&env, "again").await;
    let again = env.wait("again").await;
    assert_eq!(again.status, TaskStatus::Cancelled);
    assert_eq!(
        frontier::resume(&env.store, &env.mgr, &again.id, again.version, true).await.unwrap_err().code,
        "TASK_INVALID_TRANSITION"
    );
    assert_eq!(env.count("SELECT count(*) FROM generation_group_reservations WHERE status='reserved'").await, 0);
    assert_eq!(keep_of(&env, again.clone()).await.unwrap().mode, "regenerate");
    let (event, result) = accept(&env, &again.attempts[0].id).await.unwrap();
    assert_eq!(event.body, "Another way.");
    assert!(result.contains("swipeAppended"));
    assert_eq!(task(&env, "again").await.status, TaskStatus::Cancelled);
    assert!(accept(&env, &again.attempts[0].id).await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn only_reply_words_are_kept_even_when_they_only_set_a_value() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    env.start("thinking").await;
    answer(&server, "<think>pondering", End::Break).await;
    let thinking = env.wait("thinking").await;
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE reply_classification='reasoning_only'")
            .await,
        1
    );
    assert!(keep_of(&env, thinking.clone()).await.is_none());
    assert_eq!(accept(&env, &thinking.attempts[0].id).await.unwrap_err().code, "PARTIAL_REPLY_UNAVAILABLE");

    let seq = first_reply(&env, &server, "Hello.").await;
    actions::admit_action(
        &env.store,
        &env.mgr,
        action(
            "set",
            Mode::Continue {
                target_event_seq: seq.to_string(),
            },
        ),
    )
    .await
    .unwrap();
    answer(&server, "{{setvar::hp::90}}", End::Break).await;
    let set = env.wait("set").await;
    assert_eq!(set.status, TaskStatus::Failed);
    let (event, _) = accept(&env, &set.attempts[0].id).await.unwrap();
    assert!(event.body.starts_with("Hello.") && event.body.ends_with("{{setvar::hp::90}}"), "{}", event.body);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_changed_room_or_a_replaced_store_is_never_kept_into() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let failed = broken(&env, &server, "Before anything changed").await;
    let attempt = failed.attempts[0].id.clone();
    env.store
        .db
        .execute_write(|tx| {
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: "s".into(),
                    uid: None,
                    channel: "scene".into(),
                    kind: "user".into(),
                    actor_id: None,
                    audience_ids: vec!["m".into(), "y".into()],
                    body: "meanwhile".into(),
                    place: None,
                    at_ms: None,
                    meta_json: None,
                },
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(accept(&env, &attempt).await.unwrap_err().code, "PARTIAL_REPLY_STALE");
    assert_eq!(env.count("SELECT count(*) FROM generation_group_claims").await, 0);

    env.sql("UPDATE story_meta SET restore_generation=2").await;
    env.store.gate.generation.store(2, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(accept(&env, &attempt).await.unwrap_err().code, "RESTORE_GENERATION_MISMATCH");
    assert!(eligible(&env).await.is_empty());
    assert!(keep_of(&env, failed).await.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_stopped_reply_is_found_beyond_the_task_window() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let failed = broken(&env, &server, "Still here").await;
    for i in 0..=task_core::model::MAX_SNAPSHOT_TASKS {
        let spec = task_core::FakeTaskSpec {
            spec_version: 1,
            scope_key: "fake:window".into(),
            behavior: task_core::FakeBehavior::Succeed {
                delay_ms: 0,
                result_text: "ok".into(),
                dispatch_first: false,
            },
        };
        let id = task_envelope::submit_fake(&env.store, &env.mgr, format!("w{i}"), spec).await.unwrap().task.id;
        while env.mgr.get_task(&id).await.unwrap().unwrap().status != TaskStatus::Completed {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
    assert!(env.mgr.snapshot().await.unwrap().tasks.iter().all(|t| t.id != failed.id));
    let found = eligible(&env).await;
    assert_eq!((found.len(), found[0].text.as_str()), (1, "Still here"));
    assert_eq!(accept(&env, &found[0].attempt_id).await.unwrap().0.body, "Still here");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn retries_and_resumes_stand_on_the_one_current_try() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let a = broken(&env, &server, "Half").await;
    let a1 = a.attempts[0].id.clone();
    assert_eq!(a.attempts[0].dispatch_state, DispatchState::MayHaveDispatched);

    fail_before_dispatch(&env).await;
    frontier::resume(&env.store, &env.mgr, &a.id, a.version, true).await.unwrap();
    let a = env.wait("a").await;
    assert_eq!((a.status, a.attempts.len()), (TaskStatus::Failed, 2));
    let a2 = a.attempts[1].id.clone();
    assert_eq!(a.attempts[1].dispatch_state, DispatchState::NotDispatched);
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE retired_reason='resumed' AND retired_at IS NOT NULL")
            .await,
        1
    );

    assert_eq!(admit(&env.store, &env.mgr, retry("b1", &a1, true)).await.unwrap_err().code, "FRONTIER_MOVED");
    assert_eq!(
        admit(&env.store, &env.mgr, retry("b2", &a2, false)).await.unwrap_err().code,
        "TASK_RISK_ACKNOWLEDGMENT_REQUIRED"
    );
    admit(&env.store, &env.mgr, retry("b3", &a2, true)).await.unwrap();
    assert_eq!(env.wait("b3").await.status, TaskStatus::Failed);
    assert_eq!(
        frontier::resume(&env.store, &env.mgr, &a.id, a.version, true).await.unwrap_err().code,
        "FRONTIER_MOVED"
    );
    assert_eq!(env.count("SELECT count(*) FROM generation_group_reservations WHERE status='reserved'").await, 0);
    assert_eq!(
        env.count("SELECT count(DISTINCT generation_group_id) FROM generation_group_reservations").await,
        1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_try_that_began_and_was_stopped_unseen_retires_the_one_before_it() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let a = broken(&env, &server, "Half").await;
    let a1 = a.attempts[0].id.clone();
    assert!(keep_of(&env, a.clone()).await.is_some());
    fail_before_dispatch(&env).await;
    env.mgr.resume(&a.id, a.version, true).await.unwrap();
    let a = env.wait("a").await;
    assert_eq!(a.attempts.len(), 2);
    assert_eq!(env.count("SELECT count(*) FROM partial_reply_acceptances WHERE retired_at IS NULL").await, 1);
    assert!(keep_of(&env, a.clone()).await.is_none());
    assert_eq!(accept(&env, &a1).await.unwrap_err().code, "PARTIAL_REPLY_UNAVAILABLE");
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE retired_reason='resumed'").await,
        1
    );
    let current = a.attempts[1].id.clone();
    let now = env
        .store
        .db
        .execute_read(move |tx| Ok(s::frontier_of_task(tx, &a.id)?.unwrap().attempt_id))
        .await
        .unwrap();
    assert_eq!(now, current);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn resends_get_the_answer_they_first_had() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let a = broken(&env, &server, "Half").await;
    let a1 = a.attempts[0].id.clone();
    let b = admit(&env.store, &env.mgr, retry("b", &a1, true)).await.unwrap();
    answer(&server, "Whole.", End::Done).await;
    assert_eq!(env.wait("b").await.status, TaskStatus::Completed);
    let again = admit(&env.store, &env.mgr, retry("b", &a1, true)).await.unwrap();
    assert!(again.deduplicated);
    assert_eq!(again.task.id, b.task.id);
    let mut changed = retry("b", &a1, true);
    changed.user_message_body = Some("something else".into());
    assert_eq!(admit(&env.store, &env.mgr, changed).await.unwrap_err().code, "TASK_IDEMPOTENCY_CONFLICT");
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 1);

    env.start("hang").await;
    until(&env, "SELECT count(*) FROM budget_ledger WHERE status='reserved'").await;
    env.start("wait").await;
    assert_eq!(admit(&env.store, &env.mgr, input("full")).await.unwrap_err().code, "TASK_QUEUE_FULL");
    assert_eq!(
        env.count("SELECT count(*) FROM generation_group_reservations WHERE op_id='full' AND status='released'")
            .await,
        1
    );
    cancel(&env, "wait").await;
    let full = admit(&env.store, &env.mgr, input("full")).await.unwrap();
    assert!(!full.deduplicated);
    assert_eq!(
        env.count("SELECT count(*) FROM generation_group_reservations WHERE op_id='full' AND status='registered'")
            .await,
        1
    );
    cancel(&env, "full").await;
    cancel(&env, "hang").await;
    env.wait("hang").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_restart_settles_halfway_operations_and_rebuilds_lost_frontiers() {
    let env = Env::new(None).await;
    let server = loopback(&env).await;
    let a = broken(&env, &server, "Half").await;
    let a1 = a.attempts[0].id.clone();
    fail_before_dispatch(&env).await;
    // The resume reached tasks.db, then the app stopped before the group heard of it.
    env.mgr.resume_once(&a.id, a.version, true, Some("resume:landed")).await.unwrap();
    let a = env.wait("a").await;
    let (id, attempt) = (a.id.clone(), a1.clone());
    env.store
        .db
        .execute_write(move |tx| {
            for op in ["resume:landed", "resume:lost"] {
                tx.execute(
                    "INSERT INTO generation_group_reservations(op_id,op_kind,generation_group_id,story_id,predecessor_attempt_id,task_id,status,created_at)
                     VALUES(?,'resume','a','s',?,?,'reserved',1)",
                    s::rusqlite::params![op, attempt, id],
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    frontier::recover(&env.store, &env.mgr).await.unwrap();
    assert_eq!(
        env.count("SELECT count(*) FROM generation_group_reservations WHERE op_id='resume:landed' AND status='registered'")
            .await,
        1
    );
    assert_eq!(
        env.count("SELECT count(*) FROM generation_group_reservations WHERE op_id='resume:lost' AND status='released'")
            .await,
        1
    );
    assert_eq!(
        env.count("SELECT count(*) FROM partial_reply_acceptances WHERE retired_reason='resumed'").await,
        1
    );

    env.sql("UPDATE provider_profiles SET max_context_tokens=100000").await;
    env.start("hang").await;
    until(&env, "SELECT count(*) FROM budget_ledger WHERE status='reserved'").await;
    let waiting = env.start("wait").await;
    env.sql("DELETE FROM generation_group_frontiers").await;
    frontier::recover(&env.store, &env.mgr).await.unwrap();
    let (latest, pending) = (a.attempts[1].id.clone(), s::pending_attempt(&waiting.id));
    env.store
        .db
        .execute_read(move |tx| {
            assert_eq!(s::frontier(tx, "a")?.unwrap().attempt_id, latest);
            assert_eq!(s::frontier(tx, "wait")?.unwrap().attempt_id, pending);
            Ok(())
        })
        .await
        .unwrap();
    cancel(&env, "wait").await;
    cancel(&env, "hang").await;
    env.wait("hang").await;
}
