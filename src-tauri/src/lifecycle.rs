//! Universal resource-driven app lifecycle & non-blocking desktop shutdown guard.
//!
//! Enforces Phase 0 P0.3, P0.4, R2 P0.2, and R3 P0.2:
//! - Tauri `setup()` never panics on recoverable init failure; async init updates state.
//! - Late init checks a fence before entering `Ready`; if `Draining` already began,
//!   init immediately closes any opened resources and aborts.
//! - Desktop `CloseRequested` / `ExitRequested` synchronously prevents exit and spawns
//!   a single resource-driven async drain governed by one absolute deadline (4000ms)
//!   from ANY non-authorized state (`Starting | Ready | InitializationFailed | Degraded`).
//! - OS `InstanceLock` is released ONLY after all DB/actor resources confirm closure
//!   (or if no DB was opened); on timeout it is retained until process exit.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio::sync::Notify;

use crate::diag::{instance_lock::InstanceLock, logger::DiagLogger, session::SessionSentinel};

pub const SHUTDOWN_DEADLINE: Duration = Duration::from_millis(4_000);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum AppLifecycleState {
    Starting,
    Ready,
    InitializationFailed { code: String, message: String },
    Degraded { reason: String },
    Draining,
    ExitAuthorized,
}

/// Optional async drain hook for live engine resources (TaskManager + DbActor in Step 2).
pub type ResourceDrainFn =
    Box<dyn FnOnce(Duration) -> std::pin::Pin<Box<dyn std::future::Future<Output = ResourceDrainOutcome> + Send>> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceDrainOutcome {
    /// All active workers drained and SQLite connection confirmed closed.
    ClosedCleanly,
    /// Deadline expired or unclosed actor/leaked worker remained.
    TimedOutOrDegraded,
}

struct LifecycleInner {
    state: AppLifecycleState,
    init_finished: bool,
    shutdown_past_init_fence: bool,
    instance_lock: Option<InstanceLock>,
    session: Option<SessionSentinel>,
    resource_drain: Option<ResourceDrainFn>,
    database_id: Option<String>,
    previous_session_unclean: bool,
    sqlite_version: Option<String>,
    pragmas_verified: bool,
}

#[derive(Clone)]
pub struct LifecycleController {
    inner: Arc<Mutex<LifecycleInner>>,
    init_done_notify: Arc<Notify>,
    unclean_exit_forced: Arc<AtomicBool>,
    pub logger: DiagLogger,
    pub last_heartbeat_ms: Arc<AtomicI64>,
    pub frontend_mount_count: Arc<AtomicU32>,
    #[cfg(target_os = "windows")]
    pub webview_telemetry: crate::diag::webview_win::WebViewTelemetry,
}

impl LifecycleController {
    pub fn new(logger: DiagLogger) -> Self {
        Self {
            inner: Arc::new(Mutex::new(LifecycleInner {
                state: AppLifecycleState::Starting,
                init_finished: false,
                shutdown_past_init_fence: false,
                instance_lock: None,
                session: None,
                resource_drain: None,
                database_id: None,
                previous_session_unclean: false,
                sqlite_version: None,
                pragmas_verified: false,
            })),
            init_done_notify: Arc::new(Notify::new()),
            unclean_exit_forced: Arc::new(AtomicBool::new(false)),
            logger,
            last_heartbeat_ms: Arc::new(AtomicI64::new(0)),
            frontend_mount_count: Arc::new(AtomicU32::new(0)),
            #[cfg(target_os = "windows")]
            webview_telemetry: crate::diag::webview_win::WebViewTelemetry::default(),
        }
    }

    pub fn current_state(&self) -> AppLifecycleState {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .clone()
    }

    pub fn is_exit_authorized(&self) -> bool {
        matches!(self.current_state(), AppLifecycleState::ExitAuthorized)
    }

    pub fn is_draining_or_authorized(&self) -> bool {
        matches!(
            self.current_state(),
            AppLifecycleState::Draining | AppLifecycleState::ExitAuthorized
        )
    }

    /// Registers acquired startup resources atomically while fencing against shutdown.
    /// During draining, shutdown owns the hook until it crosses the init fence.
    /// After that point the caller must drain late resources itself.
    pub fn complete_startup_ready(
        &self,
        lock: InstanceLock,
        session: SessionSentinel,
        database_id: Option<String>,
        sqlite_version: Option<String>,
        pragmas_verified: bool,
        resource_drain: Option<ResourceDrainFn>,
    ) -> Result<(), Option<ResourceDrainFn>> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.shutdown_past_init_fence {
            drop(guard);
            self.retain_late_startup(Some(lock), Some(session));
            return Err(resource_drain);
        }
        guard.previous_session_unclean = session.previous().unclean;
        guard.instance_lock = Some(lock);
        guard.session = Some(session);
        guard.database_id = database_id;
        guard.sqlite_version = sqlite_version;
        guard.pragmas_verified = pragmas_verified;

        if matches!(
            guard.state,
            AppLifecycleState::Draining | AppLifecycleState::ExitAuthorized
        ) {
            // The shutdown waiter will collect the hook under this same mutex.
            guard.resource_drain = resource_drain;
            guard.init_finished = true;
            drop(guard);
            self.init_done_notify.notify_waiters();
            return Err(None);
        }

        guard.resource_drain = resource_drain;
        guard.state = AppLifecycleState::Ready;
        guard.init_finished = true;
        drop(guard);
        self.init_done_notify.notify_waiters();
        Ok(())
    }

    pub fn complete_startup_failed(
        &self,
        code: impl Into<String>,
        message: impl Into<String>,
        lock: Option<InstanceLock>,
        session: Option<SessionSentinel>,
    ) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.shutdown_past_init_fence {
            drop(guard);
            self.retain_late_startup(lock, session);
            return;
        }
        if let Some(l) = lock {
            guard.instance_lock = Some(l);
        }
        if let Some(s) = session {
            guard.previous_session_unclean = s.previous().unclean;
            guard.session = Some(s);
        }
        if !matches!(
            guard.state,
            AppLifecycleState::Draining | AppLifecycleState::ExitAuthorized
        ) {
            guard.state = AppLifecycleState::InitializationFailed {
                code: code.into(),
                message: message.into(),
            };
        }
        guard.init_finished = true;
        drop(guard);
        self.init_done_notify.notify_waiters();
    }

    fn retain_late_startup(&self, lock: Option<InstanceLock>, session: Option<SessionSentinel>) {
        if let Some(lock) = lock {
            lock.retain_until_process_exit();
        }
        if let Some(mut session) = session {
            if let Err(err) = session.mark_exit(false, "ShutdownTimedOut") {
                self.logger.error("lifecycle", format!("Failed to update late session: {err}"));
            }
        }
    }

    pub fn force_unclean_exit(&self, reason: impl Into<String>) {
        self.unclean_exit_forced.store(true, Ordering::Release);
        self.logger.error("lifecycle", reason.into());
    }

    pub fn enter_degraded(&self, reason: impl Into<String>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(
            guard.state,
            AppLifecycleState::Draining | AppLifecycleState::ExitAuthorized
        ) {
            guard.state = AppLifecycleState::Degraded {
                reason: reason.into(),
            };
        }
    }

    /// Transitions from ANY non-draining/non-authorized state into `Draining`.
    /// Returns `true` ONLY for the single caller that wins the transition.
    pub fn try_begin_draining(&self) -> Option<AppLifecycleState> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        match &guard.state {
            AppLifecycleState::Draining | AppLifecycleState::ExitAuthorized => None,
            prev => {
                let previous = prev.clone();
                guard.state = AppLifecycleState::Draining;
                Some(previous)
            }
        }
    }

    /// Executes the resource-driven bounded shutdown sequence under one absolute deadline.
    pub async fn run_bounded_shutdown(&self, prior_state: AppLifecycleState, deadline: Duration) -> bool {
        let started = Instant::now();
        self.logger.info(
            "lifecycle",
            format!("Beginning bounded shutdown from {:?} (deadline={}ms)", prior_state, deadline.as_millis()),
        );

        // 1. If startup init was still in flight, wait up to remaining budget for init fence.
        loop {
            let notified = self.init_done_notify.notified();
            let done = self
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .init_finished;
            if done {
                break;
            }
            let remaining = deadline.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                self.logger.warn("lifecycle", "Shutdown deadline expired while waiting for startup init fence");
                break;
            }
            if tokio::time::timeout(remaining, notified).await.is_err() {
                self.logger.warn("lifecycle", "Timed out waiting for startup init fence");
                break;
            }
        }

        // 2. Drain any live engine/DB resources regardless of prior state (`Starting`, `Ready`, `Degraded`).
        let (init_finished, drain_hook) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.shutdown_past_init_fence = true;
            (guard.init_finished, guard.resource_drain.take())
        };

        // A late startup can never upgrade a timed-out drain to a clean exit.
        let mut clean_drain = init_finished && !matches!(prior_state, AppLifecycleState::Degraded { .. });
        let mut db_closed_cleanly = init_finished;

        if let Some(hook) = drain_hook {
            let remaining = deadline.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                clean_drain = false;
                db_closed_cleanly = false;
            } else {
                match tokio::time::timeout(remaining, hook(remaining)).await {
                    Ok(ResourceDrainOutcome::ClosedCleanly) => {}
                    Ok(ResourceDrainOutcome::TimedOutOrDegraded) | Err(_) => {
                        clean_drain = false;
                        db_closed_cleanly = false;
                    }
                }
            }
        }

        // 3. Update session sentinel truthfully and handle OS instance lock safely.
        let (session_opt, lock_opt) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            (guard.session.take(), guard.instance_lock.take())
        };

        let forced = self.unclean_exit_forced.load(Ordering::Acquire);
        if forced {
            clean_drain = false;
            db_closed_cleanly = false;
        }
        let exit_reason = if clean_drain && db_closed_cleanly {
            match &prior_state {
                AppLifecycleState::InitializationFailed { code, .. } => format!("CleanDiagnosticExit:{code}"),
                _ => "GracefulShutdown".to_owned(),
            }
        } else if forced || matches!(prior_state, AppLifecycleState::Degraded { .. }) {
            "DegradedExit".to_owned()
        } else {
            "ShutdownTimedOut".to_owned()
        };

        if let Some(mut session) = session_opt {
            if let Err(err) = session.mark_exit(clean_drain && db_closed_cleanly, &exit_reason) {
                self.logger.error("lifecycle", format!("Failed to update session sentinel: {err}"));
            }
        }

        if let Some(lock) = lock_opt {
            if db_closed_cleanly {
                drop(lock);
            } else {
                // Retain exclusive OS lock until process termination so no second instance
                // can open the DB while an unclosed actor/worker might still exist.
                self.logger.warn("lifecycle", "Retaining OS instance lock until process exit due to incomplete drain");
                lock.retain_until_process_exit();
            }
        }

        self.logger.info(
            "lifecycle",
            format!(
                "Shutdown finalized: clean={} reason={} elapsed={}ms",
                clean_drain && db_closed_cleanly,
                exit_reason,
                started.elapsed().as_millis()
            ),
        );

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.state = AppLifecycleState::ExitAuthorized;
        clean_drain && db_closed_cleanly
    }

    pub fn snapshot_meta(&self) -> HealthMeta {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        HealthMeta {
            lifecycle_state: guard.state.clone(),
            database_id: guard.database_id.clone(),
            session_id: guard.session.as_ref().map(|s| s.session_id().to_owned()),
            previous_session_unclean: guard.previous_session_unclean,
            sqlite_version: guard.sqlite_version.clone(),
            pragmas_verified: guard.pragmas_verified,
        }
    }

    pub fn record_heartbeat(&self) {
        self.last_heartbeat_ms
            .store(chrono::Utc::now().timestamp_millis(), Ordering::Relaxed);
    }

    pub fn record_frontend_mount(&self) -> u32 {
        self.frontend_mount_count.fetch_add(1, Ordering::SeqCst) + 1
    }
}

pub struct HealthMeta {
    pub lifecycle_state: AppLifecycleState,
    pub database_id: Option<String>,
    pub session_id: Option<String>,
    pub previous_session_unclean: bool,
    pub sqlite_version: Option<String>,
    pub pragmas_verified: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn init_timeout_retains_late_lock_even_after_actor_and_controller_drop() {
        let dir = tempfile::tempdir().unwrap();
        let ctrl = LifecycleController::new(DiagLogger::default());
        let lock = InstanceLock::acquire(dir.path()).unwrap();
        let session = SessionSentinel::start(dir.path()).unwrap();
        let mgr = task_core::TaskManager::open_file_default(dir.path().join("tasks.db")).unwrap();
        let hook: ResourceDrainFn = Box::new(move |budget| {
            Box::pin(async move {
                assert_eq!(mgr.shutdown(budget).await, task_core::ShutdownDrainOutcome::ClosedCleanly);
                ResourceDrainOutcome::ClosedCleanly
            })
        });
        let prior = ctrl.try_begin_draining().unwrap();
        assert!(!ctrl.run_bounded_shutdown(prior, Duration::ZERO).await);
        let late = ctrl.complete_startup_ready(lock, session, None, None, true, Some(hook));
        assert!(ctrl.is_exit_authorized());
        let late_drain = late.unwrap_err().unwrap();
        assert_eq!(late_drain(Duration::from_secs(1)).await, ResourceDrainOutcome::ClosedCleanly);
        drop(ctrl);
        assert!(matches!(
            InstanceLock::acquire(dir.path()),
            Err(crate::diag::instance_lock::InstanceLockError::AlreadyRunning { .. })
        ));
        let record: crate::diag::session::SessionRecord = serde_json::from_slice(
            &std::fs::read(SessionSentinel::path_for(dir.path())).unwrap(),
        ).unwrap();
        assert!(!record.clean_exit);
        assert_eq!(record.exit_reason.as_deref(), Some("ShutdownTimedOut"));
    }

    #[tokio::test]
    async fn shutdown_during_starting_fences_late_init() {
        let dir = tempfile::tempdir().unwrap();
        let ctrl = LifecycleController::new(DiagLogger::default());

        let prior = ctrl.try_begin_draining();
        assert_eq!(prior, Some(AppLifecycleState::Starting));
        // Duplicate close request while draining returns None.
        assert!(ctrl.try_begin_draining().is_none());

        let ctrl_init = ctrl.clone();
        let path = dir.path().to_path_buf();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            let lock = InstanceLock::acquire(&path).unwrap();
            let session = SessionSentinel::start(&path).unwrap();
            let res = ctrl_init.complete_startup_ready(lock, session, None, None, false, None);
            assert!(res.is_err(), "late init must be fenced out once draining started");
        });

        let clean = ctrl
            .run_bounded_shutdown(AppLifecycleState::Starting, Duration::from_secs(1))
            .await;
        assert!(clean);
        assert!(ctrl.is_exit_authorized());
        // Lock was cleanly released after drain.
        assert!(InstanceLock::acquire(dir.path()).is_ok());
    }

    #[tokio::test]
    async fn shutdown_from_degraded_still_drains_live_actor_before_releasing_lock() {
        let dir = tempfile::tempdir().unwrap();
        let ctrl = LifecycleController::new(DiagLogger::default());
        let lock = InstanceLock::acquire(dir.path()).unwrap();
        let session = SessionSentinel::start(dir.path()).unwrap();

        let drained = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let drained_clone = drained.clone();
        let hook: ResourceDrainFn = Box::new(move |_budget| {
            Box::pin(async move {
                drained_clone.store(true, Ordering::SeqCst);
                ResourceDrainOutcome::ClosedCleanly
            })
        });

        assert!(ctrl
            .complete_startup_ready(lock, session, None, None, false, Some(hook))
            .is_ok());
        ctrl.enter_degraded("LEAKED_WORKER");

        let prior = ctrl.try_begin_draining().unwrap();
        assert!(matches!(prior, AppLifecycleState::Degraded { .. }));
        let clean = ctrl.run_bounded_shutdown(prior, Duration::from_secs(1)).await;
        assert!(!clean, "degraded exit must not report clean_exit=true");
        assert!(drained.load(Ordering::SeqCst), "live actor drain must still execute in Degraded");
        assert!(ctrl.is_exit_authorized());
        // DB closed cleanly, so OS lock was released.
        assert!(InstanceLock::acquire(dir.path()).is_ok());
    }

    #[tokio::test]
    async fn shutdown_from_initialization_failed_exits_cleanly() {
        let ctrl = LifecycleController::new(DiagLogger::default());
        ctrl.complete_startup_failed("DB_OPEN_FAILED", "simulated failure", None, None);

        let prior = ctrl.try_begin_draining().unwrap();
        assert!(matches!(prior, AppLifecycleState::InitializationFailed { .. }));
        let clean = ctrl.run_bounded_shutdown(prior, Duration::from_secs(1)).await;
        assert!(clean);
        assert!(ctrl.is_exit_authorized());
    }
}
