use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use task_core::{
    CancelOutcome, DispatchState, FakeBehavior, FakeTaskSpec, ShutdownDrainOutcome, TaskCoreError,
    TaskEvent, TaskEventSink, TaskManager, TaskManagerConfig, TaskRecord, TaskStatus,
};

struct RecordingSink {
    events: Arc<Mutex<Vec<TaskEvent>>>,
}

impl RecordingSink {
    fn new() -> (Arc<Self>, Arc<Mutex<Vec<TaskEvent>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        (
            Arc::new(Self {
                events: events.clone(),
            }),
            events,
        )
    }
}

impl TaskEventSink for RecordingSink {
    fn emit(&self, event: TaskEvent) {
        self.events.lock().unwrap().push(event);
    }
}

async fn wait_for_status(
    mgr: &TaskManager,
    task_id: &str,
    pred: impl Fn(TaskStatus) -> bool,
) -> TaskRecord {
    for _ in 0..200 {
        let snap = mgr.snapshot().await.unwrap();
        if let Some(t) = snap.tasks.into_iter().find(|t| t.id == task_id) {
            if pred(t.status) {
                return t;
            }
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    panic!("timed out waiting for task {task_id} status");
}

#[tokio::test]
async fn idempotent_burst_executes_once_and_rejects_mismatched_input() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("tasks.db");
    let mgr = TaskManager::open_file_default(db).unwrap();
    assert!(mgr.meta().pragmas_verified);

    let spec = FakeTaskSpec {
        spec_version: 1,
        scope_key: "burst".into(),
        behavior: FakeBehavior::Succeed {
            delay_ms: 40,
            result_text: "hello".into(),
            dispatch_first: true,
        },
    };

    let mut handles = Vec::new();
    for _ in 0..20 {
        let m = Arc::clone(&mgr);
        let s = spec.clone();
        handles.push(tokio::spawn(async move {
            m.submit_fake("same-req-id".into(), s).await.unwrap()
        }));
    }

    let mut non_dedup = 0;
    let mut task_id = String::new();
    for h in handles {
        let res = h.await.unwrap();
        if !res.deduplicated {
            non_dedup += 1;
        }
        if task_id.is_empty() {
            task_id = res.task.id.clone();
        } else {
            assert_eq!(task_id, res.task.id);
        }
    }
    assert_eq!(non_dedup, 1, "exactly one submit should create the task");

    let done = wait_for_status(&mgr, &task_id, |s| s == TaskStatus::Completed).await;
    assert_eq!(done.attempts.len(), 1);
    assert_eq!(done.attempts[0].dispatch_state, DispatchState::Confirmed);
    assert!(!done.has_unresolved_effect);

    // Same request_id with different spec must fail deterministically.
    let diff_spec = FakeTaskSpec {
        spec_version: 1,
        scope_key: "burst".into(),
        behavior: FakeBehavior::Succeed {
            delay_ms: 10,
            result_text: "different".into(),
            dispatch_first: false,
        },
    };
    let conflict = mgr.submit_fake("same-req-id".into(), diff_spec).await;
    assert!(matches!(conflict, Err(TaskCoreError::IdempotencyConflict)));

    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn checkpoint_vs_cancel_race_never_orphans_running_task() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("race.db");
    let mgr = TaskManager::open_file_default(db).unwrap();

    let mut cancelled_count = 0;
    let mut completed_count = 0;

    for i in 0..25 {
        let spec = FakeTaskSpec {
            spec_version: 1,
            scope_key: "race".into(),
            behavior: FakeBehavior::Stream {
                chunks: vec!["a".into(), "b".into(), "c".into(), "d".into()],
                chunk_delay_ms: 8,
                dispatch_before_chunk: Some(0),
            },
        };
        let sub = mgr.submit_fake(format!("race-{i}"), spec).await.unwrap();
        // Wait until Running (version 2)
        let running = wait_for_status(&mgr, &sub.task.id, |s| {
            matches!(s, TaskStatus::Running | TaskStatus::Completed)
        })
        .await;
        if running.status == TaskStatus::Running {
            // Stagger slightly so checkpoints and cancel collide across iterations.
            tokio::time::sleep(Duration::from_millis((i % 4) * 7)).await;
            let outcome = mgr.cancel(&running.id, running.version).await.unwrap();
            match outcome {
                CancelOutcome::Cancelled { .. } => cancelled_count += 1,
                CancelOutcome::AlreadyTerminal {
                    status: TaskStatus::Completed,
                    ..
                } => completed_count += 1,
                other => panic!("unexpected cancel outcome: {other:?}"),
            }
        } else {
            completed_count += 1;
        }
    }

    // Allow all worker supervisors to clean up permits.
    tokio::time::sleep(Duration::from_millis(120)).await;
    let snap = mgr.snapshot().await.unwrap();
    for t in &snap.tasks {
        assert!(
            matches!(t.status, TaskStatus::Completed | TaskStatus::Cancelled),
            "orphaned non-terminal task found: {:?}",
            t.status
        );
    }
    assert!(cancelled_count + completed_count == 25);
    assert_eq!(mgr.health_stats().await.available_permits, 4);
    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn completion_first_and_cancellation_first_deterministic_schedules() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sched.db");
    let mgr = TaskManager::open_file_default(db).unwrap();

    // 1. Completion-first: task finishes before cancel arrives -> AlreadyTerminal(Completed).
    let fast = FakeTaskSpec {
        spec_version: 1,
        scope_key: "det".into(),
        behavior: FakeBehavior::Succeed {
            delay_ms: 5,
            result_text: "fast-done".into(),
            dispatch_first: false,
        },
    };
    let s1 = mgr
        .submit_fake("det-complete-first".into(), fast)
        .await
        .unwrap();
    let done = wait_for_status(&mgr, &s1.task.id, |s| s == TaskStatus::Completed).await;
    let res1 = mgr.cancel(&done.id, done.version).await.unwrap();
    assert!(matches!(
        res1,
        CancelOutcome::AlreadyTerminal {
            status: TaskStatus::Completed,
            ..
        }
    ));

    // 2. Cancellation-first (non-cooperative yielding worker): cancelled + aborted + permit released.
    let hang = FakeTaskSpec {
        spec_version: 1,
        scope_key: "det".into(),
        behavior: FakeBehavior::HangUntilCancel {
            dispatch_first: true,
            cooperative: false,
        },
    };
    let s2 = mgr
        .submit_fake("det-cancel-first".into(), hang)
        .await
        .unwrap();
    let running = wait_for_status(&mgr, &s2.task.id, |s| s == TaskStatus::Running).await;
    // Wait briefly so dispatch_first commits MayHaveDispatched.
    tokio::time::sleep(Duration::from_millis(40)).await;
    let res2 = mgr.cancel(&running.id, running.version).await.unwrap();
    match res2 {
        CancelOutcome::Cancelled { task, .. } => {
            assert_eq!(task.status, TaskStatus::Cancelled);
            assert!(
                task.has_unresolved_effect,
                "cancelling after dispatch must preserve MayHaveDispatched warning"
            );
        }
        other => panic!("expected Cancelled, got {other:?}"),
    }

    // Wait past cancel_grace (250ms) so non-cooperative worker gets aborted and releases permit.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let stats = mgr.health_stats().await;
    assert_eq!(stats.active_workers, 0);
    assert_eq!(stats.available_permits, 4);
    assert_eq!(stats.leaked_workers, 0);

    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn worker_panic_is_contained_and_subsequent_task_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("panic.db");
    let mgr = TaskManager::open_file_default(db).unwrap();

    let boom = FakeTaskSpec {
        spec_version: 1,
        scope_key: "panic".into(),
        behavior: FakeBehavior::Panic {
            delay_ms: 10,
            message: "synthetic worker panic".into(),
            dispatch_first: true,
        },
    };
    let s1 = mgr.submit_fake("panic-1".into(), boom).await.unwrap();
    let failed = wait_for_status(&mgr, &s1.task.id, |s| s == TaskStatus::Failed).await;
    assert_eq!(failed.error.as_ref().unwrap().code, "TASK_WORKER_PANIC");
    assert!(failed.has_unresolved_effect);

    // Subsequent task must succeed cleanly with full permit pool restored.
    let ok_spec = FakeTaskSpec {
        spec_version: 1,
        scope_key: "panic".into(),
        behavior: FakeBehavior::Succeed {
            delay_ms: 5,
            result_text: "alive-after-panic".into(),
            dispatch_first: false,
        },
    };
    let s2 = mgr
        .submit_fake("after-panic-2".into(), ok_spec)
        .await
        .unwrap();
    let done = wait_for_status(&mgr, &s2.task.id, |s| s == TaskStatus::Completed).await;
    assert_eq!(done.result_text.as_deref(), Some("alive-after-panic"));
    assert_eq!(mgr.health_stats().await.available_permits, 4);

    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn concurrency_cap_and_queue_full_bound_are_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("cap.db");
    let (sink, events) = RecordingSink::new();
    let mgr = TaskManager::open_file(
        db,
        sink,
        TaskManagerConfig {
            max_concurrency: 2,
            max_pending: 3,
            ..Default::default()
        },
    )
    .unwrap();

    let hang = FakeTaskSpec {
        spec_version: 1,
        scope_key: "cap".into(),
        behavior: FakeBehavior::HangUntilCancel {
            dispatch_first: false,
            cooperative: true,
        },
    };

    // 2 running + 3 pending = 5 accepted; 6th must fail with QueueFull.
    let mut ids = Vec::new();
    for i in 0..2 {
        let s = mgr
            .submit_fake(format!("run-{i}"), hang.clone())
            .await
            .unwrap();
        ids.push(s.task.id);
    }
    for id in &ids {
        wait_for_status(&mgr, id, |s| s == TaskStatus::Running).await;
    }
    for i in 0..3 {
        let s = mgr
            .submit_fake(format!("pend-{i}"), hang.clone())
            .await
            .unwrap();
        ids.push(s.task.id);
    }

    let overflow = mgr.submit_fake("overflow-6".into(), hang.clone()).await;
    assert!(matches!(
        overflow,
        Err(TaskCoreError::QueueFull { limit: 3 })
    ));
    assert_eq!(mgr.health_stats().await.available_permits, 0);

    // Shutdown cleanly interrupts all 5 and closes DB.
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
    assert!(!events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn saturated_mailbox_during_shutdown_exits_within_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sat.db");
    let mgr = TaskManager::open_file_default(db).unwrap();

    let counter = Arc::new(AtomicUsize::new(0));
    let mut flood = Vec::new();
    for i in 0..32 {
        let m = Arc::clone(&mgr);
        let c = counter.clone();
        flood.push(tokio::spawn(async move {
            let spec = FakeTaskSpec {
                spec_version: 1,
                scope_key: "flood".into(),
                behavior: FakeBehavior::Stream {
                    chunks: vec!["1".into(), "2".into(), "3".into(), "4".into()],
                    chunk_delay_ms: 10,
                    dispatch_before_chunk: None,
                },
            };
            if m.submit_fake(format!("flood-{i}"), spec).await.is_ok() {
                c.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }

    tokio::time::sleep(Duration::from_millis(25)).await;
    let outcome = mgr.shutdown(Duration::from_secs(3)).await;
    assert_eq!(outcome, ShutdownDrainOutcome::ClosedCleanly);
    for f in flood {
        let _ = f.await;
    }
}

/// Helper to spawn the real `crash_fixture` child binary for OS-level crash tests.
fn run_crash_fixture_abort(db_path: &std::path::Path, mode: &str, req_id: &str) {
    let bin = env!("CARGO_BIN_EXE_crash_fixture");
    let output = Command::new(bin)
        .arg(db_path)
        .arg(mode)
        .arg(req_id)
        .output()
        .expect("spawn crash_fixture");
    assert!(
        !output.status.success(),
        "crash_fixture({mode}) should abort, got {:?}",
        output.status
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("FAILPOINT_HIT:{mode}")),
        "expected FAILPOINT_HIT:{mode}, stdout={stdout}, stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn run_crash_fixture_external_kill(db_path: &std::path::Path, mode: &str, req_id: &str) {
    let bin = env!("CARGO_BIN_EXE_crash_fixture");
    let mut child = Command::new(bin)
        .arg(db_path)
        .arg(mode)
        .arg(req_id)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn crash_fixture");

    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let marker = format!("READY_FOR_KILL:{mode}");
    let mut saw_marker = false;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        if line.trim() == marker {
            saw_marker = true;
            break;
        }
        line.clear();
    }
    assert!(saw_marker, "never received {marker} from child fixture");
    child.kill().expect("kill child process");
    let _ = child.wait();
}

#[tokio::test]
async fn real_child_process_crash_after_dispatch_auth_preserves_uncertainty_and_requires_risk_ack()
{
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crash-dispatch.db");

    run_crash_fixture_abort(&db, "after_dispatch_auth_before_send", "req-disp-1");

    // Reopen DB: recovery marks Interrupted and preserves MayHaveDispatched without auto-replay.
    let mgr = TaskManager::open_file_default(db).unwrap();
    assert_eq!(mgr.meta().recovered_count, 1);
    let snap = mgr.snapshot().await.unwrap();
    assert_eq!(snap.tasks.len(), 1);
    let task = &snap.tasks[0];
    assert_eq!(task.status, TaskStatus::Interrupted);
    assert!(task.has_unresolved_effect);
    assert_eq!(task.attempts.len(), 1);
    assert_eq!(
        task.attempts[0].dispatch_state,
        DispatchState::MayHaveDispatched
    );

    // Resume without acknowledge_risk MUST be rejected.
    let denied = mgr.resume(&task.id, task.version, false).await;
    assert!(matches!(
        denied,
        Err(TaskCoreError::RiskAcknowledgmentRequired)
    ));

    // Explicit resume with acknowledge_risk=true runs Attempt 2; Attempt 1 keeps MayHaveDispatched.
    let resumed = mgr.resume(&task.id, task.version, true).await.unwrap();
    assert_eq!(resumed.status, TaskStatus::Pending);
    let done = wait_for_status(&mgr, &task.id, |s| s == TaskStatus::Completed).await;
    assert_eq!(done.attempts.len(), 2);
    assert_eq!(
        done.attempts[0].dispatch_state,
        DispatchState::MayHaveDispatched
    );
    assert_eq!(done.attempts[1].dispatch_state, DispatchState::Confirmed);
    assert!(
        done.has_unresolved_effect,
        "subsequent attempt must never erase earlier attempt's unresolved dispatch history"
    );

    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn real_child_process_crash_after_external_effect_dismiss_preserves_dispatch_history() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crash-effect.db");

    run_crash_fixture_abort(&db, "after_external_effect_before_commit", "req-eff-1");

    let mgr = TaskManager::open_file_default(db).unwrap();
    let snap = mgr.snapshot().await.unwrap();
    let task = &snap.tasks[0];
    assert_eq!(task.status, TaskStatus::Interrupted);
    assert!(task.has_unresolved_effect);

    // Dismissing must transition to Cancelled while preserving MayHaveDispatched history.
    let dismissed = mgr.dismiss(&task.id, task.version).await.unwrap();
    assert_eq!(dismissed.status, TaskStatus::Cancelled);
    assert!(dismissed.has_unresolved_effect);
    assert_eq!(
        dismissed.attempts[0].dispatch_state,
        DispatchState::MayHaveDispatched
    );

    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn real_child_process_crash_after_commit_before_reply_is_idempotently_recovered() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("crash-commit.db");

    run_crash_fixture_abort(&db, "after_commit_before_reply", "req-commit-1");

    let mgr = TaskManager::open_file_default(db).unwrap();
    let spec = FakeTaskSpec {
        spec_version: 1,
        scope_key: "crash".into(),
        behavior: FakeBehavior::Succeed {
            delay_ms: 50,
            result_text: "committed-ok".into(),
            dispatch_first: false,
        },
    };
    let replay = mgr.submit_fake("req-commit-1".into(), spec).await.unwrap();
    assert!(
        replay.deduplicated,
        "retrying same requestId after lost reply must deduplicate"
    );
    assert_eq!(replay.task.status, TaskStatus::Interrupted);

    mgr.verify_invariants().await.unwrap();
    assert_eq!(
        mgr.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn real_child_process_hard_kill_pending_and_running_stream_resume_reconstructs_identical_spec(
) {
    // 1. Kill while Pending (zero attempts) -> restart -> explicit resume runs exact spec.
    let dir1 = tempfile::tempdir().unwrap();
    let db1 = dir1.path().join("kill-pending.db");
    run_crash_fixture_external_kill(&db1, "kill_while_pending", "req-pend-1");

    let mgr1 = TaskManager::open_file_default(db1).unwrap();
    let snap1 = mgr1.snapshot().await.unwrap();
    let target1 = snap1
        .tasks
        .iter()
        .find(|t| t.request_id == "req-pend-1")
        .expect("pending task persisted");
    assert_eq!(target1.status, TaskStatus::Interrupted);
    assert!(target1.attempts.is_empty());
    assert!(!target1.has_unresolved_effect);

    let _ = mgr1
        .resume(&target1.id, target1.version, false)
        .await
        .unwrap();
    let done1 = wait_for_status(&mgr1, &target1.id, |s| s == TaskStatus::Completed).await;
    assert_eq!(done1.result_text.as_deref(), Some("resumed-from-pending"));
    mgr1.verify_invariants().await.unwrap();
    assert_eq!(
        mgr1.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );

    // 2. Kill while Running stream (after checkpoint + dispatch) -> restart -> resume reconstructs stream.
    let dir2 = tempfile::tempdir().unwrap();
    let db2 = dir2.path().join("kill-stream.db");
    run_crash_fixture_external_kill(&db2, "kill_while_running_stream", "req-stream-1");

    let mgr2 = TaskManager::open_file_default(db2).unwrap();
    let snap2 = mgr2.snapshot().await.unwrap();
    let target2 = snap2
        .tasks
        .iter()
        .find(|t| t.request_id == "req-stream-1")
        .expect("stream task persisted");
    assert_eq!(target2.status, TaskStatus::Interrupted);
    assert!(target2.has_unresolved_effect);
    assert!(target2.attempts[0].checkpoint_seq >= 1);
    assert!(target2.attempts[0]
        .checkpoint_text
        .as_deref()
        .unwrap_or("")
        .starts_with("one-"));

    let _ = mgr2
        .resume(&target2.id, target2.version, true)
        .await
        .unwrap();
    let done2 = wait_for_status(&mgr2, &target2.id, |s| s == TaskStatus::Completed).await;
    assert_eq!(done2.result_text.as_deref(), Some("one-two-three"));
    assert_eq!(done2.attempts.len(), 2);
    mgr2.verify_invariants().await.unwrap();
    assert_eq!(
        mgr2.shutdown(Duration::from_secs(2)).await,
        ShutdownDrainOutcome::ClosedCleanly
    );
}

#[tokio::test]
async fn whole_tasks_are_read_by_id_request_type_attempt_and_resume_operation() {
    let dir = tempfile::tempdir().unwrap();
    let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
    let spec = |behavior| FakeTaskSpec {
        spec_version: 1,
        scope_key: "lookup".into(),
        behavior,
    };
    let failed = mgr
        .submit_fake(
            "req-fail".into(),
            spec(FakeBehavior::Fail {
                delay_ms: 0,
                code: "X".into(),
                message: "x".into(),
                retryable: true,
                dispatch_first: false,
            }),
        )
        .await
        .unwrap()
        .task;
    let failed = wait_for_status(&mgr, &failed.id, |s| s == TaskStatus::Failed).await;
    let attempt = failed.attempts[0].id.clone();

    let by = |q| {
        let mgr = mgr.clone();
        async move { mgr.query(q).await.unwrap() }
    };
    assert_eq!(
        by(task_core::TaskQuery::Ids(vec![failed.id.clone()])).await[0]
            .attempts
            .len(),
        1
    );
    assert_eq!(
        by(task_core::TaskQuery::Requests(vec!["req-fail".into()])).await[0].id,
        failed.id
    );
    assert_eq!(
        by(task_core::TaskQuery::Types(vec![
            task_core::FAKE_TASK_TYPE.into()
        ]))
        .await
        .len(),
        1
    );
    assert_eq!(
        by(task_core::TaskQuery::Attempts(vec![attempt])).await[0].id,
        failed.id
    );
    assert!(by(task_core::TaskQuery::Ids(vec!["missing".into()]))
        .await
        .is_empty());
    assert!(mgr.get_task("missing").await.unwrap().is_none());

    assert_eq!(mgr.resume_op_task("op-1").await.unwrap(), None);
    mgr.resume_once(&failed.id, failed.version, false, Some("op-1"))
        .await
        .unwrap();
    assert_eq!(
        mgr.resume_op_task("op-1").await.unwrap(),
        Some(failed.id.clone())
    );
    wait_for_status(&mgr, &failed.id, |s| s == TaskStatus::Failed).await;
    mgr.shutdown(Duration::from_secs(2)).await;
}
