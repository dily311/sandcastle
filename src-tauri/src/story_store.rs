use crate::lifecycle::{LifecycleController, ResourceDrainFn, ResourceDrainOutcome, SHUTDOWN_DEADLINE};
use provider_core::{PlatformSecretStore, SecretStore};
use std::{path::Path, sync::Arc, time::Instant};
use story_core::{Result, SchemaMigration, StoryDbActor};
use task_core::{ShutdownDrainOutcome, TaskManager};

#[derive(Clone)]
pub struct StoryStore {
    pub coordinator: Arc<crate::generation::AttemptFinalizeCoordinator>,
    pub auth: Arc<provider_core::VertexAuthCache>,
    pub db: StoryDbActor,
    pub hook: Arc<memory_core::MemoryMutationHook>,
    pub secrets: Arc<dyn SecretStore>,
}
impl StoryStore {
    pub(crate) fn open_file(dir: &Path) -> Result<Self> {
        let migrations = vec![
            story_core::STORY_MIGRATION,
            SchemaMigration {
                id: 2,
                name: "0002_memory_v1",
                sql: memory_core::SCHEMA_V1_SQL,
            },
            SchemaMigration {
                id: 3,
                name: "0003_provider_meta_v1",
                sql: provider_core::SCHEMA_V1_SQL,
            },
            story_core::GENERATION_MIGRATION,
        ];
        let db = StoryDbActor::open_file(dir.join("story.db"), migrations)?;
        Ok(Self {
            auth: Arc::default(),
            coordinator: Arc::default(),
            db,
            hook: Arc::new(memory_core::MemoryMutationHook),
            secrets: Arc::new(PlatformSecretStore::new(dir)),
        })
    }
}
fn record_cleanup(ctrl: &LifecycleController, outcome: ShutdownDrainOutcome) {
    if matches!(outcome, ShutdownDrainOutcome::TimedOutOrDegraded) {
        ctrl.force_unclean_exit("STARTUP_CLEANUP_DEGRADED");
    }
}
pub async fn open_after_tasks(dir: &Path, mgr: &Arc<TaskManager>, ctrl: &LifecycleController) -> Result<StoryStore> {
    let result = match StoryStore::open_file(dir) {
        Ok(store) => match crate::generation::initialize(mgr, &store).await {
            Ok(()) => Ok(store),
            Err(err) => {
                record_cleanup(ctrl, mgr.shutdown(SHUTDOWN_DEADLINE).await);
                if !store.db.drain_and_close(SHUTDOWN_DEADLINE).await {
                    ctrl.force_unclean_exit("STARTUP_CLEANUP_DEGRADED");
                }
                return Err(err);
            }
        },
        Err(err) => Err(err),
    };
    if result.is_err() {
        record_cleanup(ctrl, mgr.shutdown(SHUTDOWN_DEADLINE).await);
    }
    result
}

// If the outer lifecycle timer cancels the future (even before its first
// poll), close admission and signal the actor without extending the deadline.
struct CloseOnDrop(StoryDbActor);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.begin_close();
    }
}
pub fn composite_drain(mgr: Arc<TaskManager>, db: StoryDbActor) -> ResourceDrainFn {
    let guard = CloseOnDrop(db);
    Box::new(move |budget| {
        Box::pin(async move {
            let started = Instant::now();
            let tasks = mgr.shutdown(budget).await;
            let remaining = budget.saturating_sub(started.elapsed());
            let closed = guard.0.drain_and_close(remaining).await;
            if closed && matches!(tasks, ShutdownDrainOutcome::ClosedCleanly) && mgr.health_stats_sync().leaked_workers == 0 && started.elapsed() <= budget {
                ResourceDrainOutcome::ClosedCleanly
            } else {
                ResourceDrainOutcome::TimedOutOrDegraded
            }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        diag::{
            instance_lock::{InstanceLock, InstanceLockError},
            logger::DiagLogger,
            session::{SessionRecord, SessionSentinel},
        },
        lifecycle::AppLifecycleState,
    };

    #[tokio::test]
    async fn story_open_failure_drains_tasks_and_preserves_failed_cleanup() {
        for degraded in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path();
            let lock = InstanceLock::acquire(path).unwrap();
            let session = SessionSentinel::start(path).unwrap();
            let ctrl = LifecycleController::new(DiagLogger::default());
            let mgr = TaskManager::open_file_default(path.join("tasks.db")).unwrap();
            // Simulate a lost task actor before the startup cleanup tries to drain it.
            if degraded {
                assert!(matches!(mgr.shutdown(SHUTDOWN_DEADLINE).await, ShutdownDrainOutcome::ClosedCleanly));
            }
            std::fs::create_dir(path.join("story.db")).unwrap();
            let err = open_after_tasks(path, &mgr, &ctrl).await.err().unwrap();
            assert!(mgr.revision().await.is_err());
            ctrl.complete_startup_failed(err.code(), err.to_string(), Some(lock), Some(session));
            let prior = ctrl.try_begin_draining().unwrap();
            assert!(matches!(prior, AppLifecycleState::InitializationFailed { .. }));
            assert_eq!(ctrl.run_bounded_shutdown(prior, SHUTDOWN_DEADLINE).await, !degraded);
            drop(ctrl);
            let record: SessionRecord = serde_json::from_slice(&std::fs::read(SessionSentinel::path_for(path)).unwrap()).unwrap();
            assert_eq!(record.clean_exit, !degraded);
            if degraded {
                assert_eq!(record.exit_reason.as_deref(), Some("DegradedExit"));
                assert!(matches!(InstanceLock::acquire(path), Err(InstanceLockError::AlreadyRunning { .. })));
            } else {
                assert!(InstanceLock::acquire(path).is_ok());
            }
        }
    }
    #[tokio::test]
    async fn composite_closes_tasks_before_story_and_honors_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        let mgr = TaskManager::open_file_default(path.join("tasks.db")).unwrap();
        let store = StoryStore::open_file(path).unwrap();
        let db = store.db;
        assert_eq!(
            db.execute_read(|tx| Ok(tx.query_row("SELECT schema_version FROM story_meta", [], |r| r.get::<_, i64>(0))?))
                .await
                .unwrap(),
            4
        );
        let (entered, waiting) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let actor = db.clone();
        let job = tokio::spawn(async move {
            actor
                .execute_read(move |_| {
                    let _ = entered.send(());
                    blocked.recv_timeout(SHUTDOWN_DEADLINE).unwrap();
                    Ok(())
                })
                .await
        });
        waiting.await.unwrap();
        let drain = tokio::spawn(composite_drain(mgr.clone(), db.clone())(SHUTDOWN_DEADLINE));
        tokio::time::timeout(SHUTDOWN_DEADLINE, async {
            // revision() marks the manager degraded on disconnect. Observe without changing its state.
            while mgr.verify_invariants().await.is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!drain.is_finished());
        release.send(()).unwrap();
        job.await.unwrap().unwrap();
        assert_eq!(drain.await.unwrap(), ResourceDrainOutcome::ClosedCleanly);
        assert!(db.execute_read(|_| Ok(())).await.is_err());
        let mgr = TaskManager::open_file_default(path.join("tasks.db")).unwrap();
        let db = StoryStore::open_file(path).unwrap().db;
        assert_eq!(
            composite_drain(mgr, db.clone())(std::time::Duration::ZERO).await,
            ResourceDrainOutcome::TimedOutOrDegraded
        );
        assert!(db.execute_read(|_| Ok(())).await.is_err());
    }
}

#[tokio::test]
async fn backup_v3_before_generation_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("story.db");
    let db = StoryDbActor::open_file(
        path.clone(),
        vec![
            story_core::STORY_MIGRATION,
            SchemaMigration {
                id: 2,
                name: "0002_memory_v1",
                sql: memory_core::SCHEMA_V1_SQL,
            },
            SchemaMigration {
                id: 3,
                name: "0003_provider_meta_v1",
                sql: provider_core::SCHEMA_V1_SQL,
            },
        ],
    )
    .unwrap();
    assert!(db.drain_and_close(SHUTDOWN_DEADLINE).await);
    let store = StoryStore::open_file(dir.path()).unwrap();
    store
        .db
        .execute_read(|tx| {
            assert_eq!(tx.query_row("SELECT count(*) FROM generation_receipts", [], |r| r.get::<_, i64>(0))?, 0);
            assert!(!tx.prepare("PRAGMA foreign_key_check")?.exists([])?);
            Ok(())
        })
        .await
        .unwrap();
    assert!(std::fs::read_dir(dir.path().join("backups"))
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("story-pre-v4-")));
    assert!(store.db.drain_and_close(SHUTDOWN_DEADLINE).await);
}
