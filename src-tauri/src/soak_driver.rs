//! Packaged qualification scenarios. Only linked by phase0-fault-inject builds.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use task_core::{
    CancelOutcome, FakeBehavior, FakeTaskSpec, TaskCoreError, TaskManager, TaskManagerConfig,
    TaskRecord, TaskStatus,
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::lifecycle::LifecycleController;

type SoakResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
const WAIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);
const KILL: &str = "mid_task_hard_kill";

pub(super) fn configure(
    mut config: TaskManagerConfig,
    scenario: Option<&str>,
    ctrl: &LifecycleController,
) -> TaskManagerConfig {
    if scenario == Some(KILL) {
        // Keep the committed checkpoint live even if the external harness is slow.
        // A normal close must still be able to interrupt and join this worker.
        let ctrl = ctrl.clone();
        config.failpoint = Some(Arc::new(move |point| {
            if point == "after_stream_chunk" {
                tokio::task::block_in_place(|| {
                    while !ctrl.is_draining_or_authorized() {
                        std::thread::sleep(POLL);
                    }
                });
            }
        }));
    }
    config
}

fn publish(path: &Path, value: &Value) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let data = serde_json::to_vec(value)?;
    fs::write(&tmp, &data)?;
    fs::rename(tmp, path)?;
    #[cfg(target_os = "android")]
    crate::diag::android::mirror_snapshot(path, data);
    Ok(())
}

pub(super) async fn run(scenario: String, mgr: Arc<TaskManager>, logs: PathBuf) -> io::Result<()> {
    fs::create_dir_all(&logs)?;
    // Supervise the driver too. Even an unexpected assertion panic must be visible
    // to the parent harness and return control to the normal shutdown path.
    let name = scenario.clone();
    let dir = logs.clone();
    let outcome = tokio::spawn(async move {
        match name.as_str() {
            "release_worker_panic" => release_worker_panic(&mgr).await,
            KILL => mid_task_hard_kill(&mgr, &dir).await,
            "verify_recovery_and_resume" => verify_recovery_and_resume(&mgr, &dir).await,
            "mixed_soak" => {
                let seconds = match std::env::var("SANDCASTLE_V3_SOAK_SECONDS") {
                    Ok(raw) => raw.trim().parse()?,
                    Err(std::env::VarError::NotPresent) => 30,
                    Err(err) => return Err(err.into()),
                };
                mixed_soak(&mgr, Duration::from_secs(seconds)).await
            }
            _ => Err(format!("unknown soak scenario: {name}").into()),
        }
    })
    .await;
    let mut report = match outcome {
        Ok(Ok(mut fields)) => {
            fields["passed"] = json!(true);
            fields
        }
        Ok(Err(err)) => json!({"passed": false, "error": err.to_string()}),
        Err(err) => json!({"passed": false, "error": err.to_string()}),
    };
    report["scenario"] = json!(scenario);
    publish(&logs.join("soak_result.json"), &report)
}

async fn submit(mgr: &Arc<TaskManager>, behavior: FakeBehavior) -> SoakResult<TaskRecord> {
    let spec = FakeTaskSpec {
        spec_version: 1,
        scope_key: "phase0-soak".into(),
        behavior,
    };
    Ok(mgr.submit_fake(Uuid::new_v4().to_string(), spec).await?.task)
}

async fn wait_for(
    mgr: &Arc<TaskManager>,
    task: TaskRecord,
    status: TaskStatus,
    ready: impl Fn(&TaskRecord) -> bool,
) -> SoakResult<TaskRecord> {
    // Replaying the same request ID and spec is an indexed, idempotent read.
    // Avoid materializing the entire task history on every poll of a long soak.
    let spec: FakeTaskSpec = serde_json::from_str(&task.spec_json)?;
    timeout(WAIT, async {
        loop {
            let result = mgr.submit_fake(task.request_id.clone(), spec.clone()).await?;
            let current = result.task;
            if !result.deduplicated || current.id != task.id {
                return Err("idempotent lookup created a second task".into());
            }
            if current.status == status && ready(&current) {
                return Ok(current);
            }
            if !matches!(current.status, TaskStatus::Running | TaskStatus::Pending) {
                return Err(format!(
                    "{} expected {status:?}, got {:?} ({:?})",
                    task.id, current.status, current.error
                )
                .into());
            }
            sleep(POLL).await;
        }
    })
    .await
    .map_err(|_| format!("{} timed out waiting for {status:?}", task.id))?
}

fn panic_behavior() -> FakeBehavior {
    FakeBehavior::Panic {
        delay_ms: 20,
        message: "release-panic-test".into(),
        dispatch_first: true,
    }
}

fn success_behavior() -> FakeBehavior {
    FakeBehavior::Succeed {
        delay_ms: 20,
        result_text: "post-panic-ok".into(),
        dispatch_first: false,
    }
}

async fn failed(mgr: &Arc<TaskManager>, behavior: FakeBehavior, code: &str) -> SoakResult<TaskRecord> {
    let task = submit(mgr, behavior).await?;
    let failed = wait_for(mgr, task, TaskStatus::Failed, |_| true).await?;
    if failed.error.as_ref().map(|e| e.code.as_str()) != Some(code) {
        return Err(format!("expected {code}, got {:?}", failed.error).into());
    }
    Ok(failed)
}

async fn completed(mgr: &Arc<TaskManager>, behavior: FakeBehavior) -> SoakResult<TaskRecord> {
    let task = submit(mgr, behavior).await?;
    wait_for(mgr, task, TaskStatus::Completed, |_| true).await
}

async fn release_worker_panic(mgr: &Arc<TaskManager>) -> SoakResult<Value> {
    let panic = failed(mgr, panic_behavior(), "TASK_WORKER_PANIC").await?;
    if !panic.has_unresolved_effect {
        return Err("panic lost unresolved dispatch".into());
    }
    let done = completed(mgr, success_behavior()).await?;
    if done.result_text.as_deref() != Some("post-panic-ok") {
        return Err("unexpected post-panic result".into());
    }
    mgr.verify_invariants().await?;
    Ok(
        json!({"details": {"failedTaskId": panic.id, "completedTaskId": done.id,
        "error": panic.error, "hasUnresolvedEffect": panic.has_unresolved_effect}}),
    )
}

async fn mid_task_hard_kill(mgr: &Arc<TaskManager>, logs: &Path) -> SoakResult<Value> {
    let task = submit(
        mgr,
        FakeBehavior::Stream {
            chunks: (0..20).map(|i| format!("chunk-{i} ")).collect(),
            chunk_delay_ms: 150,
            dispatch_before_chunk: Some(0),
        },
    )
    .await?;
    let running = wait_for(mgr, task, TaskStatus::Running, |t| {
        t.has_unresolved_effect && t.attempts.last().is_some_and(|a| a.checkpoint_seq >= 1)
    })
    .await?;
    publish(
        &logs.join("soak_ready.flag"),
        &json!({
            "taskId": running.id, "version": running.version, "pid": std::process::id()
        }),
    )?;
    std::future::pending().await
}

async fn verify_recovery_and_resume(mgr: &Arc<TaskManager>, logs: &Path) -> SoakResult<Value> {
    let snapshot = mgr.snapshot().await?;
    let recovered = mgr.meta().recovered_count;
    if recovered == 0 {
        return Err("no tasks recovered on startup".into());
    }
    let flag: Value = serde_json::from_slice(&fs::read(logs.join("soak_ready.flag"))?)?;
    let interrupted = snapshot
        .tasks
        .into_iter()
        .find(|t| {
            t.status == TaskStatus::Interrupted && t.has_unresolved_effect && flag["taskId"] == t.id
        })
        .ok_or("missing interrupted task with unresolved dispatch from ready flag")?;
    let id = &interrupted.id;
    let version = interrupted.version;
    match mgr.resume(id, version, false).await {
        Err(TaskCoreError::RiskAcknowledgmentRequired) => {}
        Err(err) => return Err(err.into()),
        Ok(_) => return Err("resume succeeded without risk acknowledgment".into()),
    }
    let pending = mgr.resume(id, version, true).await?;
    let done = wait_for(mgr, pending, TaskStatus::Completed, |_| true).await?;
    mgr.verify_invariants().await?;
    Ok(json!({"details": {"taskId": done.id, "recoveredCount": recovered, "riskAckRequired": true}}))
}

async fn cancel_hang(mgr: &Arc<TaskManager>, cooperative: bool) -> SoakResult<()> {
    let task = submit(
        mgr,
        FakeBehavior::HangUntilCancel {
            cooperative,
            dispatch_first: true,
        },
    )
    .await?;
    // Wait for actual executor entry, not just a scheduled supervisor.
    let running = wait_for(mgr, task, TaskStatus::Running, |t| t.has_unresolved_effect).await?;
    match mgr.cancel(&running.id, running.version).await? {
        CancelOutcome::Cancelled {
            cancelled_attempt_id: Some(_),
            ..
        } => Ok(()),
        other => Err(format!("unexpected cancellation: {other:?}").into()),
    }
}

async fn mixed_soak(mgr: &Arc<TaskManager>, duration: Duration) -> SoakResult<Value> {
    if mgr.max_concurrency() != 4 || duration.is_zero() {
        return Err("mixed soak requires four permits and a positive duration".into());
    }
    let started = Instant::now();
    let mut rounds = 0u64;
    let mut last_check = started;
    while started.elapsed() < duration {
        let stream = FakeBehavior::Stream {
            chunks: vec!["a".into(), "b".into(), "c".into()],
            chunk_delay_ms: 20,
            dispatch_before_chunk: Some(0),
        };
        let fail = FakeBehavior::Fail {
            delay_ms: 15,
            code: "SOAK_FAIL".into(),
            message: "expected failure".into(),
            retryable: false,
            dispatch_first: false,
        };
        let (_, streamed, _, _, _, _) = tokio::try_join!(
            completed(mgr, success_behavior()),
            completed(mgr, stream),
            failed(mgr, fail, "SOAK_FAIL"),
            cancel_hang(mgr, true),
            cancel_hang(mgr, false),
            failed(mgr, panic_behavior(), "TASK_WORKER_PANIC"),
        )?;
        if !streamed.attempts.last().is_some_and(|a| a.checkpoint_seq >= 3) {
            return Err("stream completed without all checkpoints".into());
        }
        rounds += 1;
        if rounds == 1 || last_check.elapsed() >= Duration::from_secs(1) {
            mgr.verify_invariants().await?;
            last_check = Instant::now();
        }
    }
    timeout(WAIT, async {
        loop {
            let stats = mgr.health_stats().await;
            if stats.leaked_workers != 0 || stats.degraded_reason.is_some() {
                return Err(format!("engine degraded: {stats:?}"));
            }
            if stats.active_workers == 0 && stats.pending_count == 0 && stats.available_permits == 4 {
                return Ok(());
            }
            sleep(POLL).await;
        }
    })
    .await
    .map_err(|_| format!("workers did not settle: {:?}", mgr.health_stats_sync()))??;
    mgr.verify_invariants().await?;
    // Each successful round observed two committed outcomes in each category.
    Ok(json!({"completed": rounds * 2, "failed": rounds * 2, "cancelled": rounds * 2}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use task_core::{NoopEventSink, ShutdownDrainOutcome};

    fn read_json(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn panic_and_failed_recovery_publish_truthful_results() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
        let logs = dir.path().join("logs");
        let result = logs.join("soak_result.json");
        run("release_worker_panic".into(), mgr.clone(), logs.clone())
            .await
            .unwrap();
        let report = read_json(&result);
        assert_eq!(report["scenario"], "release_worker_panic");
        assert_eq!(report["passed"], true, "{report}");
        assert_eq!(report["details"]["error"]["code"], "TASK_WORKER_PANIC");
        assert_eq!(report["details"]["hasUnresolvedEffect"], true);
        run("verify_recovery_and_resume".into(), mgr.clone(), logs)
            .await
            .unwrap();
        let report = read_json(&result);
        assert_eq!(report["scenario"], "verify_recovery_and_resume");
        assert_eq!(report["passed"], false);
        assert_eq!(report["error"], "no tasks recovered on startup");
        assert_eq!(mgr.shutdown(WAIT).await, ShutdownDrainOutcome::ClosedCleanly);
    }

    #[tokio::test]
    async fn mixed_counts_match_persisted_tasks_and_aborted_workers_settle() {
        let dir = tempfile::tempdir().unwrap();
        let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
        let report = mixed_soak(&mgr, Duration::from_millis(400)).await.unwrap();
        let tasks = mgr.snapshot().await.unwrap().tasks;
        for status in [TaskStatus::Completed, TaskStatus::Failed, TaskStatus::Cancelled] {
            let count = tasks.iter().filter(|t| t.status == status).count();
            assert!(count >= 2);
            assert_eq!(report[status.as_str()], count);
        }
        let stats = mgr.health_stats().await;
        assert_eq!(
            (
                stats.active_workers,
                stats.available_permits,
                stats.leaked_workers
            ),
            (0, 4, 0)
        );
        assert_eq!(mgr.shutdown(WAIT).await, ShutdownDrainOutcome::ClosedCleanly);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn hard_kill_then_resume_flagged_task() {
        const CHILD_DIR: &str = "SANDCASTLE_TEST_KILL_CHILD_DIR";
        if let Some(path) = std::env::var_os(CHILD_DIR) {
            let dir = PathBuf::from(path);
            let ctrl = LifecycleController::new(Default::default());
            let config = configure(TaskManagerConfig::default(), Some(KILL), &ctrl);
            let mgr =
                TaskManager::open_file(dir.join("tasks.db"), Arc::new(NoopEventSink), config).unwrap();
            run(KILL.into(), mgr, dir.join("logs")).await.unwrap();
            panic!("hard-kill driver returned before external kill");
        }

        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        let flag = logs.join("soak_ready.flag");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "soak_driver::tests::hard_kill_then_resume_flagged_task",
            ])
            .env(CHILD_DIR, dir.path())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !flag.exists() && started.elapsed() < WAIT && child.try_wait().unwrap().is_none() {
            sleep(POLL).await;
        }
        let _ = child.kill();
        child.wait().unwrap();
        let ready = read_json(&flag);
        assert_eq!(ready["pid"], child.id());
        let mgr = TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
        let task = &mgr.snapshot().await.unwrap().tasks[0];
        assert_eq!(ready["taskId"], task.id);
        assert_eq!(ready["version"], task.version - 1);
        assert_eq!(task.attempts[0].checkpoint_seq, 1);
        run("verify_recovery_and_resume".into(), mgr.clone(), logs.clone())
            .await
            .unwrap();
        let report = read_json(&logs.join("soak_result.json"));
        assert_eq!(report["passed"], true, "{report}");
        assert_eq!(report["details"]["taskId"], ready["taskId"]);
        let task = &mgr.snapshot().await.unwrap().tasks[0];
        assert_eq!(task.status, TaskStatus::Completed);
        assert_eq!(task.attempts[1].checkpoint_seq, 20);
        assert!(task.has_unresolved_effect);
        assert_eq!(mgr.shutdown(WAIT).await, ShutdownDrainOutcome::ClosedCleanly);
    }
}
