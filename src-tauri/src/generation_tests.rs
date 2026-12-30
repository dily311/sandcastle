use super::*;
#[path = "generation_bgm_tests.rs"]
mod bgm;
#[path = "generation_caching_tests.rs"]
mod caching;
#[path = "generation_guidance_tests.rs"]
mod guidance;
#[path = "generation_host_tests.rs"]
mod host;
#[path = "generation_keep_tests.rs"]
mod keep_flow;
#[path = "generation_lists_tests.rs"]
mod lists;
#[path = "generation_outreach_tests.rs"]
mod outreach;
#[path = "generation_phase3_tests.rs"]
mod phase3;
#[path = "generation_phase4_tests.rs"]
mod phase4;
#[path = "generation_phase5_tests.rs"]
mod phase5;
#[path = "generation_phase6_tests.rs"]
mod phase6;
#[path = "generation_phone_tests.rs"]
mod phone;
#[path = "generation_reasoning_tests.rs"]
mod reasoning;
#[path = "generation_recall_tests.rs"]
mod recall_stage;
#[path = "generation_scale_tests.rs"]
mod scale;
#[path = "generation_scripts_tests.rs"]
mod scripts_flow;
#[path = "generation_search_tests.rs"]
mod search;
#[path = "generation_stage_tests.rs"]
mod stage;
use std::time::Duration;
use task_core::{FailpointHook, NoopEventSink, TaskManagerConfig, TaskStatus};
fn input(id: &str) -> GenerateTaskSpecV1 {
    GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        request_id: id.into(),
        story_id: "s".into(),
        channel: "scene".into(),
        profile_id: "p".into(),
        speaker_ids: vec!["y".into(), "m".into()],
        audience_ids: vec!["m".into(), "y".into()],
        user_message_literal: false,
        user_message_body: Some("hello".into()),
        group_secret_filter: false,
        model_override: None,
        user_actor_id: None,
        place: None,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
    }
}
struct Env {
    store: StoryStore,
    mgr: Arc<TaskManager>,
    dir: tempfile::TempDir,
}
impl Env {
    async fn new(failpoint: Option<FailpointHook>) -> Self {
        Self::with_sink(failpoint, Arc::new(NoopEventSink)).await
    }
    async fn with_sink(failpoint: Option<FailpointHook>, sink: Arc<dyn task_core::TaskEventSink>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mgr = TaskManager::open_file(
            dir.path().join("tasks.db"),
            sink,
            TaskManagerConfig {
                failpoint,
                max_concurrency: 1,
                max_pending: 1,
                ..Default::default()
            },
        )
        .unwrap();
        let store = StoryStore::open_file(dir.path()).unwrap();
        store.settings.update(crate::app_settings::AppSettingsPatchV1::remembering(true)).unwrap();
        store.db.execute_write(|tx|{
 tx.execute_batch("INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('y','Yuna','character',0,0),('m','Minji','character',0,0);
 INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('s','Book',0,0,0);
 INSERT INTO provider_profiles(id,name,provider_kind,default_model,max_context_tokens,max_output_tokens,created_at,updated_at) VALUES('p','demo','fake','demo',100000,100,0,0);")?;Ok(())
 }).await.unwrap();
        initialize(&mgr, &store).await.unwrap();
        Self { mgr, store, dir }
    }
    async fn start(&self, id: &str) -> TaskRecord {
        admit(&self.store, &self.mgr, input(id)).await.unwrap().task
    }
    async fn wait(&self, id: &str) -> TaskRecord {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if self.mgr.health_stats_sync().active_workers == 0 {
                    if let Some(t) = self
                        .mgr
                        .snapshot()
                        .await
                        .unwrap()
                        .tasks
                        .into_iter()
                        .find(|t| t.request_id == id && !matches!(t.status, TaskStatus::Running | TaskStatus::Pending))
                    {
                        return t;
                    }
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    }
    async fn count(&self, sql: &'static str) -> i64 {
        self.store
            .db
            .execute_control_read(move |tx| Ok(tx.query_row(sql, [], |r| r.get(0))?))
            .await
            .unwrap()
    }
    async fn sql(&self, sql: &'static str) {
        self.store
            .db
            .execute_write(move |tx| {
                tx.execute_batch(sql)?;
                Ok(())
            })
            .await
            .unwrap()
    }
    async fn close(&self) {
        let deadline = Duration::from_secs(4);
        self.mgr.shutdown(deadline).await;
        assert!(self.store.db.drain_and_close(deadline).await)
    }
}
#[tokio::test]
async fn preflight_stops_before_dispatch() {
    let env = Env::new(None).await;
    for (id, sql, error) in [
        ("tiny", "UPDATE provider_profiles SET max_context_tokens=101", "CONTEXT_LIMIT_EXCEEDED"),
        (
            "unknown",
            "UPDATE provider_profiles SET max_context_tokens=10000,provider_kind='vertex'",
            "MODEL_UNPRICED",
        ),
        ("missing", "UPDATE provider_profiles SET default_model='gemini-3.8-flash'", "SECRET_MISSING"),
    ] {
        env.sql(sql).await;
        env.start(id).await;
        let t = env.wait(id).await;
        assert_eq!(t.attempts[0].dispatch_state, DispatchState::NotDispatched);
        let err = t.error.unwrap();
        assert_eq!(err.code, error);
        assert!(!err.retryable);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger").await, 0);
    }
    env.close().await;
}
#[tokio::test]
async fn runtime_receipt_survives_finalizer_panic() {
    let env = Env::new(Some(Arc::new(|point| {
        if point == "after_generation_receipt" {
            panic!("simulated finalizer crash")
        }
    })))
    .await;
    let task = env.start("r").await;
    let done = env.wait("r").await;
    assert_eq!(done.status, TaskStatus::Completed);
    assert!(admit(&env.store, &env.mgr, input("r")).await.unwrap().deduplicated);
    assert_eq!(env.count("SELECT count(*) FROM event").await, 2);
    assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
    let _guard = guard_transition(&env.store, &env.mgr, &task.id).await.unwrap();
    assert!(matches!(
        env.mgr.cancel(&task.id, task.version).await.unwrap(),
        task_core::CancelOutcome::AlreadyTerminal {
            status: TaskStatus::Completed,
            ..
        }
    ));
    assert!(env.mgr.dismiss(&task.id, done.version).await.is_err());
    assert!(env.mgr.resume(&task.id, done.version, true).await.is_err());
    env.close().await;
}

fn pause(at: &'static str) -> (FailpointHook, Arc<tokio::sync::Notify>, std::sync::mpsc::Sender<()>) {
    let (release, rx) = std::sync::mpsc::channel();
    let rx = Mutex::new(rx);
    let entered = Arc::new(tokio::sync::Notify::new());
    let notice = entered.clone();
    let hook = Arc::new(move |point: &str| {
        if point == at {
            notice.notify_one();
            rx.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
        }
    });
    (hook, entered, release)
}
async fn entered(signal: &tokio::sync::Notify) {
    tokio::time::timeout(Duration::from_secs(4), signal.notified()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn rejection_never_writes_orphan_input() {
    let (hook, signal, release) = pause("after_dispatch_auth_before_send");
    let env = Env::new(Some(hook)).await;
    env.start("first").await;
    entered(&signal).await;
    let mut conflict = input("first");
    conflict.channel = "feed".into();
    conflict.user_message_body = Some("orphan".into());
    assert_eq!(admit(&env.store, &env.mgr, conflict).await.unwrap_err().code, "TASK_IDEMPOTENCY_CONFLICT");
    env.start("queued").await;
    let full = admit(&env.store, &env.mgr, input("overflow")).await.unwrap_err();
    assert_eq!(full.code, "TASK_QUEUE_FULL");
    assert!(full.retryable);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE uid='user:overflow' OR body='orphan'").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM event").await, 2);
    release.send(()).unwrap();
    release.send(()).unwrap();
    assert_eq!(env.wait("queued").await.status, TaskStatus::Completed);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn cancel_and_commit_have_a_total_order() {
    for commit in [false, true] {
        let (hook, signal, release) = pause(if commit { "after_generation_receipt" } else { "before_generation_finalize" });
        let env = Env::new(Some(hook)).await;
        let task = env.start("race").await;
        entered(&signal).await;
        let cancel = async {
            let _guard = guard_transition(&env.store, &env.mgr, &task.id).await.unwrap();
            env.mgr.cancel(&task.id, task.version + 1).await.unwrap()
        };
        tokio::pin!(cancel);
        if commit {
            assert!(tokio::time::timeout(Duration::from_millis(20), &mut cancel).await.is_err());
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
        let done = env.wait("race").await;
        assert_eq!(done.status, if commit { TaskStatus::Completed } else { TaskStatus::Cancelled });
        assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, i64::from(commit));
        assert_eq!(env.count("SELECT count(*) FROM generation_receipts").await, i64::from(commit));
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='reserved'").await, 0);
        env.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn snapshot_conflicts_settle_and_resolve_once() {
    for (change, reason) in [
        ("UPDATE story SET clock_paused=1", "clock_changed"),
        ("UPDATE story SET clock_anchor_real_at=12", "clock_changed"),
        ("UPDATE story SET cache_epoch=cache_epoch+1", "cache_epoch_changed"),
        ("UPDATE story SET deleted_at=1", "story_deleted"),
        ("UPDATE story SET purged=1", "story_deleted"),
        (
            "INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body) VALUES('s',2,'more',1,1,'scene','talk','hi')",
            "channel_advanced",
        ),
        ("UPDATE short_term_notes SET body='edited'", "memory_changed"),
        ("UPDATE short_term_notes SET suppressed=1", "memory_changed"),
    ] {
        let (hook, signal, release) = pause("before_generation_finalize");
        let env = Env::new(Some(hook)).await;
        env.store
            .db
            .execute_write(|tx| {
                ensure(tx, &input("snapshot"), true)?;
                memory_core::upsert_short_term(
                    tx,
                    memory_core::UpsertShortTermNoteInput {
                        story_id: "s".into(),
                        kind: "goal".into(),
                        note_key: "k".into(),
                        body: "goal".into(),
                        origin_seq: Some(1),
                        witness_ids: Some(vec!["m".into(), "y".into()]),
                        pinned: Some(true),
                    },
                )?;
                Ok(())
            })
            .await
            .unwrap();
        env.start("snapshot").await;
        entered(&signal).await;
        env.sql(change).await;
        release.send(()).unwrap();
        let task = env.wait("snapshot").await;
        assert_eq!(task.status, TaskStatus::Completed, "{change}: {:?}", task.error);
        let result: GenerateOutcomePayloadV1 = serde_json::from_str(&task.result_text.unwrap()).unwrap();
        let GenerateOutcomePayloadV1::HeldDraft { draft_id, conflict_reason, .. } = result else {
            panic!("no conflict: {change}")
        };
        assert_eq!(conflict_reason, reason);
        assert_eq!(env.count("SELECT count(*) FROM budget_ledger WHERE status='settled'").await, 1);
        assert_eq!(env.count("SELECT count(*) FROM generation_receipts WHERE outcome_kind='held_draft'").await, 1);
        assert_eq!(env.count("SELECT count(*) FROM cache_diagnostics").await, 1);
        env.store
            .db
            .execute_write(move |tx| {
                assert_eq!(s::list_held_drafts(tx, "s", false)?.len(), 1);
                let commit = reason != "story_deleted";
                let used: String = tx.query_row(
                    "SELECT memory_id FROM held_draft_memory_usages WHERE draft_id=? AND position=0",
                    [&draft_id],
                    |r| r.get(0),
                )?;
                assert_eq!(used, tx.query_row("SELECT id FROM short_term_notes", [], |r| r.get::<_, String>(0))?);
                let (d, e) = s::resolve_held_draft(tx, &draft_id, commit)?;
                assert!(!tx.prepare("SELECT 1 FROM held_draft_memory_usages")?.exists([])?);
                if let Some(event) = &e {
                    let refs = memory_core::recall::used_for_event(tx, "s", event.seq)?;
                    assert_eq!(refs.len(), 1);
                    assert_eq!(refs[0].memory_id, used);
                } else {
                    assert!(!tx.prepare("SELECT 1 FROM memory_generation_usages")?.exists([])?);
                }
                assert_eq!(d.status, if commit { "committed" } else { "discarded" });
                assert_eq!(e.map(|e| e.uid), commit.then(|| format!("draft:{draft_id}")));
                assert!(s::list_held_drafts(tx, "s", false)?.is_empty());
                assert_eq!(s::resolve_held_draft(tx, &draft_id, false).err().unwrap().code(), "HELD_DRAFT_ALREADY_RESOLVED");
                Ok(())
            })
            .await
            .unwrap();
        env.close().await;
    }
}

#[tokio::test]
async fn a_group_chat_holds_only_what_all_of_it_knows() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(move |tx| {
            let mut spec = input("privacy");
            spec.channel = "group:book".into();
            assert!(!spec.group_secret_filter);
            let mut private = event(&spec, "HIDDEN".into(), None);
            private.audience_ids = vec!["y".into()];
            s::append_event(tx, private.clone())?;
            private.channel = "dm:y".into();
            s::append_event(tx, private)?;
            memory_core::upsert_character_memory(
                tx,
                memory_core::CharacterMemoryInput {
                    story_id: "s".into(),
                    owner_id: "y".into(),
                    topic_key: "secret".into(),
                    summary: "HIDDEN".into(),
                    origin_seq: Some(2),
                    ..Default::default()
                },
            )?;
            for i in 0..21 {
                let mut msg = event(&spec, "public".into(), None);
                if i % 2 == 0 {
                    msg.kind = "assistant".into();
                }
                s::append_event(tx, msg)?;
            }
            for (owner, topic, value, seq) in [("y", "only", "HIDDEN", 2), ("y", "agree", "shared", 3), ("m", "agree", "shared", 3)] {
                memory_core::upsert_belief(
                    tx,
                    memory_core::UpsertBeliefInput {
                        story_id: "s".into(),
                        owner_id: owner.into(),
                        topic_key: topic.into(),
                        value: value.into(),
                        detail: "HIDDEN".into(),
                        source_kind: "witnessed".into(),
                        origin_fact_id: None,
                        origin_seq: Some(seq),
                        is_private: false,
                    },
                )?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let author = prepare(&env.store, input("author")).await.unwrap().request.zones;
    assert!(author.dynamic_context.contains("HIDDEN"), "the story itself is told by someone who knows");
    let mut spec = input("privacy");
    spec.channel = "group:book".into();
    let zones = prepare(&env.store, spec.clone()).await.unwrap().request.zones;
    assert!(zones.zone1_history[0].text.contains("[1970-01-01]"));
    assert!(!zones.fixed_system.contains("HIDDEN"));
    assert!(!zones.zone1_history.iter().chain(&zones.zone2_messages).any(|m| m.text.contains("HIDDEN")));
    assert!(!zones.dynamic_context.contains("HIDDEN"));
    assert!(zones.dynamic_context.contains("What everyone here believes:\n"));
    assert_eq!(zones.zone2_messages.iter().filter(|m| m.text.contains("public")).count(), 10);
    spec.speaker_ids.pop();
    let mut untrusted = spec.clone();
    untrusted.user_actor_id = Some("m".into());
    let zones = prepare(&env.store, untrusted).await.unwrap().request.zones;
    assert!(!zones.dynamic_context.contains("HIDDEN"));
    assert!(!zones.zone1_history.iter().chain(&zones.zone2_messages).any(|m| m.text.contains("HIDDEN")));
    env.close().await;
}

/// The instant at which the screens of this device show that day and hour.
fn shown(at: &str) -> i64 {
    let at: chrono::NaiveDateTime = at.parse().unwrap();
    at.and_local_timezone(chrono::Local).unwrap().timestamp_millis()
}

/// In Korea the model was told it is one in the afternoon when the screens say ten at night.
#[tokio::test]
async fn the_model_is_told_the_day_and_hour_on_the_screens() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let mut late = event(&input("old"), "막차가 끊겼어".into(), None);
            late.at_ms = Some(shown("2026-12-23T00:10:00"));
            s::append_event(tx, late)?;
            tx.execute("UPDATE story SET clock_at=?", [shown("2026-12-23T22:00:00")])?;
            Ok(())
        })
        .await
        .unwrap();
    let zones = prepare(&env.store, input("time")).await.unwrap().request.zones;
    let told = zones.dynamic_context.lines().next().unwrap();
    assert!(told.starts_with("Story time: 2026-12-23T22:00:00.000 ("), "{told}");
    let mut messages = zones.zone1_history.iter().chain(&zones.zone2_messages);
    assert!(messages.any(|m| m.text.starts_with("[2026-12-23] ") && m.text.contains("막차가 끊겼어")));
    env.close().await;
}

#[tokio::test]
async fn prefix_hash_stable_on_day_change() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            for _ in 0..12 {
                s::append_event(tx, event(&input("old"), "past".into(), None))?;
            }
            Ok(())
        })
        .await
        .unwrap();
    // Change only the clock, keeping confirmed history identical.
    for day in [0, 86400000] {
        env.store
            .db
            .execute_write(move |tx| {
                tx.execute("UPDATE story SET clock_at=?", [day])?;
                Ok(())
            })
            .await
            .unwrap();
        let prepared = prepare(&env.store, input("date")).await.unwrap();
        env.store
            .db
            .execute_write(move |tx| prepared.snapshot.diag.record(tx, "s", &s::new_id()).map_err(provider_error))
            .await
            .unwrap();
    }
    assert_eq!(env.count("SELECT count(*) FROM cache_diagnostics").await, 2);
    assert_eq!(env.count("SELECT count(DISTINCT prefix_hash) FROM cache_diagnostics").await, 1);
    env.close().await;
}

// Model a crash by leaving durable writes in story.db, interrupting the
// workers and reopening both databases without any runtime observer.
struct CrashWindow(StoryStore, Arc<tokio::sync::Semaphore>);
#[async_trait::async_trait]
impl TaskExecutor for CrashWindow {
    fn task_type(&self) -> &'static str {
        GENERATE
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        let id = task.id.clone();
        let request = task.request_id.clone();
        let attempt = ctx.attempt_id.clone();
        if request != "local" {
            ctx.authorize_dispatch().await.unwrap();
        }
        let won = if request == "won" {
            Some(prepare(&self.0, input("won")).await.unwrap().snapshot)
        } else {
            None
        };
        self.0
            .db
            .execute_control_write(move |tx| {
                BudgetLedger::reserve(tx, "p", &format!("attempt:{attempt}"), "main_generate", 1, Utc::now()).map_err(provider_error)?;
                if let Some(snap) = won {
                    snap.commit(
                        tx,
                        Completion {
                            dispatches: vec![],
                            group: id.clone(),
                            task: id,
                            attempt,
                            text: "durable".into(),
                            making: Making::default(),
                            amount: 1,
                            usage: None,
                            settings: Default::default(),
                        },
                        None,
                        &memory_core::MemoryMutationHook,
                    )?;
                }
                Ok(())
            })
            .await
            .unwrap();
        self.1.add_permits(1);
        ctx.cancel_token().cancelled().await;
        ExecutorOutcome::Cancelled
    }
}
#[tokio::test]
async fn startup_promotes_interrupted_receipt_and_classifies_orphans() {
    let env = Env::new(None).await;
    let timeout = Duration::from_secs(5);
    env.mgr.shutdown(timeout).await;
    let path = env.dir.path().join("tasks.db");
    let mgr = TaskManager::open_file_default(path.clone()).unwrap();
    let writes = Arc::new(tokio::sync::Semaphore::new(0));
    mgr.register_executor(Arc::new(CrashWindow(env.store.clone(), writes.clone())));
    for id in ["won", "local", "sent"] {
        admit(&env.store, &mgr, input(id)).await.unwrap();
    }
    tokio::time::timeout(timeout, writes.acquire_many(3)).await.unwrap().unwrap().forget();
    mgr.shutdown(timeout).await;
    assert!(env.store.db.drain_and_close(timeout).await);
    let mgr = TaskManager::open_file_default(path).unwrap();
    let before = mgr.snapshot().await.unwrap();
    assert!(before.tasks.iter().all(|t| t.status == TaskStatus::Interrupted));
    let ctrl = crate::lifecycle::LifecycleController::new(crate::diag::logger::DiagLogger::default());
    let store = crate::story_store::open_after_tasks(env.dir.path(), &mgr, &ctrl).await.unwrap();
    let tasks = mgr.snapshot().await.unwrap().tasks;
    let won = tasks.iter().find(|t| t.request_id == "won").unwrap();
    assert_eq!(won.status, TaskStatus::Completed);
    assert_eq!(won.attempts[0].dispatch_state, DispatchState::Confirmed);
    assert!(matches!(
        mgr.cancel(&won.id, 1).await.unwrap(),
        task_core::CancelOutcome::AlreadyTerminal {
            status: TaskStatus::Completed,
            ..
        }
    ));
    assert!(mgr.dismiss(&won.id, won.version).await.is_err());
    assert!(mgr.resume(&won.id, won.version, true).await.is_err());
    for task in tasks {
        let key = format!("attempt:{}", task.attempts[0].id);
        let status = store
            .db
            .execute_control_read(move |tx| Ok(tx.query_row("SELECT status FROM budget_ledger WHERE request_id=?", [key], |r| r.get::<_, String>(0))?))
            .await
            .unwrap();
        assert_eq!(
            status,
            match task.request_id.as_str() {
                "won" => "settled",
                "local" => "released",
                _ => "unresolved",
            }
        );
    }
    mgr.shutdown(timeout).await;
    assert!(store.db.drain_and_close(timeout).await);
}

struct QueuedReservation(s::StoryDbActor, Arc<tokio::sync::Notify>, bool);
#[async_trait::async_trait]
impl TaskExecutor for QueuedReservation {
    fn task_type(&self) -> &'static str {
        "queued"
    }
    async fn execute(&self, _: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        use std::future::{poll_fn, Future};
        if self.2 {
            ctx.authorize_dispatch().await.unwrap();
        }
        let key = format!("attempt:{}", ctx.attempt_id);
        // Enqueue a real reserve, deliberately ignoring cancellation. The worker
        // must be aborted while its reply is pending.
        let reserve = self
            .0
            .execute_control_write(move |tx| BudgetLedger::reserve(tx, "p", &key, "main_generate", 1, Utc::now()).map_err(provider_error));
        tokio::pin!(reserve);
        poll_fn(|cx| {
            let status = reserve.as_mut().poll(cx);
            self.1.notify_one();
            status
        })
        .await
        .unwrap();
        panic!("reservation should still be blocked")
    }
}
#[tokio::test]
async fn forced_abort_reconciles_fifo_under_normal_saturation() {
    for sent in [true, false] {
        let env = Env::new(None).await;
        let db = &env.store.db;
        let (release, blocked) = std::sync::mpsc::channel();
        let (ready, started) = tokio::sync::oneshot::channel();
        let actor = db.clone();
        let blocker = tokio::spawn(async move {
            actor
                .execute_read(move |_| {
                    ready.send(()).unwrap();
                    blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                    Ok(())
                })
                .await
                .unwrap()
        });
        started.await.unwrap();
        let mut normal = vec![];
        for _ in 0..128 {
            let mut pending =
                Box::pin(db.execute_read(|tx| Ok(tx.query_row("SELECT count(*) FROM budget_ledger WHERE status='reserved'", [], |r| r.get::<_, i64>(0))?)));
            std::future::poll_fn(|cx| {
                assert!(std::future::Future::poll(pending.as_mut(), cx).is_pending());
                std::task::Poll::Ready(())
            })
            .await;
            normal.push(pending);
        }
        assert_eq!(db.execute_read(|_| Ok(())).await.unwrap_err().code(), "STORY_DB_QUEUE_FULL");
        let signal = Arc::new(tokio::sync::Notify::new());
        env.mgr.register_executor(Arc::new(QueuedReservation(db.clone(), signal.clone(), sent)));
        let t = env
            .mgr
            .submit_custom("queue".into(), "queued".into(), "s".into(), 1, "{}".into())
            .await
            .unwrap()
            .task;
        entered(&signal).await;
        env.mgr.cancel(&t.id, t.version + 1).await.unwrap();
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert_eq!(env.mgr.health_stats_sync().active_workers, 1);
        release.send(()).unwrap();
        blocker.await.unwrap();
        for n in normal {
            assert_eq!(n.await.unwrap(), 0);
        }
        assert_eq!(env.wait("queue").await.status, TaskStatus::Cancelled);
        let status = db
            .execute_read(|tx| Ok(tx.query_row("SELECT status FROM budget_ledger", [], |r| r.get::<_, String>(0))?))
            .await
            .unwrap();
        assert_eq!(status, if sent { "unresolved" } else { "released" });
        env.close().await;
    }
}

// Leave the manager without a supervisor observer to exercise the independent
// IPC recovery path when the attempt has already failed.
#[tokio::test]
async fn transition_guard_repairs_failed_commit_without_observer() {
    let env = Env::new(None).await;
    let mgr = TaskManager::open_file(
        env.dir.path().join("isolated.db"),
        Arc::new(NoopEventSink),
        TaskManagerConfig {
            failpoint: Some(Arc::new(|p| {
                if p == "after_generation_receipt" {
                    panic!("after story commit")
                }
            })),
            ..Default::default()
        },
    )
    .unwrap();
    mgr.register_executor(Arc::new(GenerateTaskExecutor(env.store.clone())));
    let task = admit(&env.store, &mgr, input("guard")).await.unwrap().task;
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            if mgr.snapshot().await.unwrap().tasks[0].status == TaskStatus::Failed {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let _guard = guard_transition(&env.store, &mgr, &task.id).await.unwrap();
    let done = mgr.snapshot().await.unwrap().tasks.remove(0);
    assert_eq!(done.status, TaskStatus::Completed);
    assert!(matches!(
        mgr.cancel(&task.id, task.version).await.unwrap(),
        task_core::CancelOutcome::AlreadyTerminal {
            status: TaskStatus::Completed,
            ..
        }
    ));
    assert!(mgr.resume(&task.id, done.version, true).await.is_err());
    assert!(mgr.dismiss(&task.id, done.version).await.is_err());
    assert_eq!(env.count("SELECT count(*) FROM event WHERE kind='assistant'").await, 1);
    mgr.shutdown(Duration::from_secs(3)).await;
    env.close().await;
}

#[tokio::test]
#[ignore = "live real Vertex AI gemini-3.8-flash smoke test; run with --ignored --nocapture"]
async fn live_vertex_gemini_3_8_flash_end_to_end() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use task_core::{TaskEvent, TaskEventSink};

    struct CountingSink(Arc<AtomicUsize>);
    impl TaskEventSink for CountingSink {
        fn emit(&self, event: TaskEvent) {
            if matches!(event, TaskEvent::ProgressUpdated { .. }) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    let creds_path = std::env::var("GOOGLE_APPLICATION_CREDENTIALS").expect("GOOGLE_APPLICATION_CREDENTIALS must be set for live Vertex test");
    let sa_json = std::fs::read_to_string(&creds_path).expect("failed to read GOOGLE_APPLICATION_CREDENTIALS file");

    let dir = tempfile::tempdir().unwrap();
    let progress_count = Arc::new(AtomicUsize::new(0));
    let mgr = TaskManager::open_file(
        dir.path().join("tasks.db"),
        Arc::new(CountingSink(progress_count.clone())),
        TaskManagerConfig::default(),
    )
    .unwrap();
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO person(id,name,kind,created_at,updated_at) VALUES('me','User','persona',0,0),('yuna','Yuna','character',0,0);
                 INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('live-s','Live Vertex Test','me',1766210400000,0,0);",
            )?;
            Ok(())
        })
        .await
        .unwrap();

    let secrets = store.secrets.clone();
    store
        .db
        .execute_write(move |tx| {
            let _ = provider_core::upsert_profile(
                tx,
                secrets.as_ref(),
                provider_core::UpsertProviderProfileInput {
                    id: Some("live-vertex".into()),
                    name: "Live Vertex 3.8 Flash".into(),
                    provider_kind: "vertex".into(),
                    base_url: Some("global".into()),
                    default_model: "gemini-3.8-flash".into(),
                    max_context_tokens: 1_048_576,
                    max_output_tokens: 128,
                    enabled: true,
                },
            )
            .unwrap();
            Ok(())
        })
        .await
        .unwrap();

    let secrets2 = store.secrets.clone();
    let has_secret = store
        .db
        .execute_write(move |tx| Ok(provider_core::set_secret(tx, secrets2.as_ref(), "live-vertex", Some(&sa_json)).unwrap()))
        .await
        .unwrap();
    assert!(has_secret, "Windows generational CredMan secret must store Vertex SA JSON");

    // Ensure temp CredMan entry is ALWAYS cleaned up even if assertions panic below.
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

    initialize(&mgr, &store).await.unwrap();

    // 1. Live list_models check
    let models = models(&store, "live-vertex".into()).await;
    match &models {
        Ok(list) => println!(
            "[LIVE VERTEX] list_models PASS: {} models (has gemini-3.8-flash={})",
            list.len(),
            list.iter().any(|m| m == "gemini-3.8-flash")
        ),
        Err(e) => println!("[LIVE VERTEX] list_models note: {}", e),
    }

    // 2. Live streaming generate_v1 end-to-end call to gemini-3.8-flash
    let req = GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        narrator: None,
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        request_id: "live-vertex-req-1".into(),
        story_id: "live-s".into(),
        channel: "scene".into(),
        profile_id: "live-vertex".into(),
        model_override: None,
        speaker_ids: vec!["yuna".into()],
        audience_ids: vec!["me".into(), "yuna".into()],
        user_message_literal: false,
        user_message_body: Some("안녕! 다른 말 없이 '샌드캐슬 v3 버텍스 연결 성공'이라고 한 줄만 답해줘.".into()),
        user_actor_id: Some("me".into()),
        place: None,
        group_secret_filter: false,
        temperature_milli: Some(200),
        thinking_level: Some("low".into()),
    };
    let submitted = admit(&store, &mgr, req).await.unwrap();
    assert!(!submitted.deduplicated);

    let done = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if mgr.health_stats_sync().active_workers == 0 {
                if let Some(t) = mgr
                    .snapshot()
                    .await
                    .unwrap()
                    .tasks
                    .into_iter()
                    .find(|t| t.request_id == "live-vertex-req-1" && !matches!(t.status, TaskStatus::Running | TaskStatus::Pending))
                {
                    return t;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("live Vertex generation timed out after 60s");

    let (assistant_body, ledger_summary, diag_summary): (Option<String>, String, String) = store
        .db
        .execute_control_read(|tx| {
            let body: Option<String> = tx
                .query_row(
                    "SELECT body FROM event WHERE story_id='live-s' AND kind='assistant' ORDER BY seq DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .ok();
            let ledger: String = tx
                .query_row(
                    "SELECT status || ' settled_microusd=' || coalesce(settled_microusd,-1) || ' in=' || coalesce(input_tokens,0) || ' out=' || coalesce(output_tokens,0) || ' cached=' || coalesce(cached_tokens,0) FROM budget_ledger ORDER BY created_at DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| "none".into());
            let diag: String = tx
                .query_row(
                    "SELECT 'epoch=' || epoch || ' prefix_tokens=' || prefix_tokens || ' dynamic_tokens=' || dynamic_tokens || ' actual_cached=' || coalesce(actual_cached_tokens,-1) FROM cache_diagnostics ORDER BY created_at DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| "none".into());
            Ok((body, ledger, diag))
        })
        .await
        .unwrap();

    println!(
        "[LIVE VERTEX] status={:?} progress_events={} error={:?} result={:?}",
        done.status,
        progress_count.load(Ordering::SeqCst),
        done.error,
        done.result_text
    );
    println!("[LIVE VERTEX] assistant_body={:?}", assistant_body);
    println!("[LIVE VERTEX] budget_ledger={}", ledger_summary);
    println!("[LIVE VERTEX] cache_diagnostics={}", diag_summary);

    // Always clean up temp CredMan entry before asserting!
    Cleanup {
        store: store.clone(),
        profile_id: "live-vertex".into(),
    }
    .run()
    .await;
    mgr.shutdown(Duration::from_secs(3)).await;
    let _ = store.db.drain_and_close(Duration::from_secs(3)).await;

    assert_eq!(done.status, TaskStatus::Completed, "live Vertex generation failed: {:?}", done.error);
    assert!(progress_count.load(Ordering::SeqCst) > 0, "expected SSE streaming progress events");
    assert!(assistant_body.as_deref().is_some_and(|s| !s.trim().is_empty()));
    assert!(ledger_summary.starts_with("settled "));
}

#[tokio::test]
async fn script_literal_is_pinned_in_envelopes_and_request_reuse() {
    let env = Env::new(None).await;
    let mut spec = input("literal-reuse");
    spec.user_message_literal = true;
    let json = serde_json::to_string(&spec).unwrap();
    let (version, body) = task_envelope::encode(&env.store, json).unwrap();
    let decoded = task_envelope::decode(version, &body).unwrap().1;
    let mut spec: GenerateTaskSpecV1 = serde_json::from_str(&decoded).unwrap();
    assert!(spec.user_message_literal);
    env.store
        .db
        .execute_write(move |tx| {
            ensure(tx, &spec, true)?;
            ensure(tx, &spec, true)?;
            assert!(s::literal_draft(&s::winner(tx, "s", 1)?.meta_json));
            spec.user_message_literal = false;
            assert!(ensure(tx, &spec, true).is_err());
            assert!(
                !serde_json::from_str::<GenerateTaskSpecV1>(&serde_json::to_string(&spec).unwrap())
                    .unwrap()
                    .user_message_literal
            );
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}

#[tokio::test]
async fn script_literal_writer_never_extracts_notes_or_recall() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            let f = s::VisibilityFence::capture(tx)?;
            for kind in ["user", "assistant", "system", "variables"] {
                let msg = ipc::SendUserMessageInputV1 {
                    story_id: "s".into(),
                    channel: "scene".into(),
                    kind: kind.into(),
                    actor_id: (kind == "assistant").then(|| "y".into()),
                    audience_ids: vec!["y".into(), "m".into()],
                    attachments: vec![],
                    literal_draft: true,
                    body: "Hi <note kind='goal' key='p'>no</note><recall>no</recall>{{setvar::secret::1}}".into(),
                    expected_visibility_epoch: f.visibility_epoch.unwrap().to_string(),
                    expected_restore_generation: f.restore_generation.unwrap().to_string(),
                };
                if kind == "variables" {
                    assert!(msg.execute(tx, None, true).is_err());
                    continue;
                }
                let e = msg.execute(tx, None, true)?;
                assert!(s::literal_draft(&e.meta_json));
                assert_eq!(memory_core::apply_event_notes(tx, &e)?, 0);
                assert!(prompt::recall_request(&e).is_none());
                let e = s::mutate_event(
                    tx,
                    &memory_core::MemoryMutationHook,
                    "s",
                    e.seq,
                    s::EventMutation::EditBody(format!("more {}", e.body)),
                )?;
                assert!(prompt::recall_request(&e).is_none());
            }
            assert_eq!(tx.query_row("SELECT count(*) FROM short_term_notes", [], |r| r.get::<_, i64>(0))?, 0);
            assert!(
                crate::variables::replay_for_viewers(tx, "s", &[], crate::variables::VisibilityScope::SceneAll, None)?
                    .state
                    .values
                    .is_empty()
            );
            Ok(())
        })
        .await
        .unwrap();
    env.close().await;
}
