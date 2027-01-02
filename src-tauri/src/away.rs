//! The engine without a screen. Android stops an app that nobody looks at, so it wakes this now and then
//! to let someone write first. When the app is opened meanwhile, it takes the running engine over.
#![cfg_attr(not(any(test, target_os = "android")), allow(dead_code))]

use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock, PoisonError,
    },
    time::Duration,
};

use task_core::{TaskEvent, TaskEventSink, TaskManager, TaskManagerConfig, TaskStatus};
use tauri_specta::Event as TauriSpectaEvent;

use crate::{
    app_settings::AppSettingsService,
    data_reset,
    diag::{instance_lock::InstanceLock, logger::DiagLogger, session::SessionSentinel},
    generation::proactive,
    ipc,
    lifecycle::{LifecycleController, ResourceDrainOutcome, SHUTDOWN_DEADLINE},
    notify::{self, NotifyService, Told},
    outreach,
    story_store::{self, StoryStore},
};

/// Android ends the job after ten minutes. An answer takes far less.
const LONGEST: Duration = Duration::from_secs(8 * 60);

/// Tells the screen what happens to the tasks, once there is one. Until then it remembers who wrote.
#[derive(Default)]
pub struct Sink {
    app: OnceLock<tauri::AppHandle>,
    finished: Mutex<Vec<String>>,
    store: OnceLock<StoryStore>,
}
impl Sink {
    pub fn attach(&self, app: tauri::AppHandle) {
        let _ = self.app.set(app);
    }
    /// Lets the pushed events carry the epoch, and leave out the words of tasks from an earlier one.
    pub fn watch(&self, store: &StoryStore) {
        let _ = self.store.set(store.clone());
    }
    fn take_finished(&self) -> Vec<String> {
        std::mem::take(&mut self.finished.lock().unwrap_or_else(PoisonError::into_inner))
    }
}
impl TaskEventSink for Sink {
    fn emit(&self, event: TaskEvent) {
        let changed = match &event {
            TaskEvent::LifecycleChanged { task_id, status, .. } => Some((task_id.clone(), *status)),
            _ => None,
        };
        let Some(app) = self.app.get() else {
            if let Some((id, TaskStatus::Completed)) = changed {
                self.finished.lock().unwrap_or_else(PoisonError::into_inner).push(id);
            }
            return;
        };
        if let Some((id, status)) = changed {
            notify::on_task_lifecycle_changed(app.clone(), id, status);
        }
        let seen = match self.store.get() {
            Some(store) => ipc::convert::from_event_seen(event, Some(store.current_visibility_epoch()), |task| store.task_is_stale(task)),
            None => ipc::convert::from_event(event),
        };
        use tauri::Manager;
        app.state::<crate::AppState>().device_link.task_event(&seen);
        let _ = seen.emit(app);
    }
}

pub struct Engine {
    pub lock: InstanceLock,
    pub session: SessionSentinel,
    pub mgr: Arc<TaskManager>,
    pub store: StoryStore,
    pub sink: Arc<Sink>,
}
impl Engine {
    async fn open(dir: &Path, settings: Arc<AppSettingsService>) -> Option<Self> {
        let lock = InstanceLock::acquire(dir).ok()?;
        let mut session = SessionSentinel::start(dir).ok()?;
        let sink = Arc::new(Sink::default());
        let mgr = TaskManager::open_file(dir.join("tasks.db"), sink.clone(), TaskManagerConfig::default()).ok()?;
        let ctrl = LifecycleController::new(DiagLogger::with_data_dir(dir));
        match story_store::open_after_tasks_with_settings(dir, &mgr, &ctrl, settings).await {
            Ok(store) => Some(Self {
                sink: {
                    sink.watch(&store);
                    sink
                },
                lock,
                session,
                mgr,
                store,
            }),
            Err(_) => {
                let _ = session.mark_exit(false, "AwayStartFailed");
                None
            }
        }
    }
    async fn close(mut self) {
        let drained = story_store::composite_drain(self.mgr, self.store.db.clone())(SHUTDOWN_DEADLINE).await;
        let clean = matches!(drained, ResourceDrainOutcome::ClosedCleanly);
        let _ = self.session.mark_exit(clean, "Away");
        if !clean {
            self.lock.retain_until_process_exit();
        }
    }
}

#[derive(Default)]
pub struct Away {
    parked: tokio::sync::Mutex<Option<Engine>>,
    taken: AtomicBool,
    stop: AtomicBool,
}
pub fn away() -> &'static Away {
    static AWAY: OnceLock<Away> = OnceLock::new();
    AWAY.get_or_init(Away::default)
}

/// One for the whole process, so that the app sees the settings its engine was opened with.
pub fn settings(dir: &Path) -> Arc<AppSettingsService> {
    static SETTINGS: OnceLock<Arc<AppSettingsService>> = OnceLock::new();
    SETTINGS.get_or_init(|| Arc::new(AppSettingsService::open(dir))).clone()
}

impl Away {
    /// For the app when it starts: the engine that already runs, if any. No other is opened from here on.
    pub async fn hand_over(&self) -> Option<Engine> {
        let mut parked = self.parked.lock().await;
        self.taken.store(true, Ordering::Release);
        parked.take()
    }
    #[cfg(target_os = "android")]
    fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }
    /// Lets someone write first, waits for it, and tells what there is to show.
    pub async fn look(&self, dir: &Path, settings: Arc<AppSettingsService>) -> Vec<Told> {
        let (store, mgr, sink) = {
            let mut parked = self.parked.lock().await;
            let busy = parked.is_some() || self.taken.load(Ordering::Acquire);
            if busy || data_reset::is_requested(dir) || !dir.join("story.db").is_file() {
                return vec![];
            }
            self.stop.store(false, Ordering::Release);
            let Some(engine) = Engine::open(dir, settings).await else {
                return vec![];
            };
            let parts = (engine.store.clone(), engine.mgr.clone(), engine.sink.clone());
            *parked = Some(engine);
            parts
        };
        proactive::poll_all_due(&store, &mgr).await;
        outreach::look(store.clone(), mgr.clone()).await;
        self.wait(&mgr).await;

        let service = NotifyService::open(dir);
        let mut told = vec![];
        for task in sink.take_finished() {
            if let Some(one) = notify::tell(&service, &mgr, Some(&store), &task, TaskStatus::Completed).await {
                // Checked again right before it leaves, for a persona switched meanwhile.
                if notify::still_bound(Some(&store), &one).await {
                    told.push(one);
                }
            }
        }
        drop((store, mgr));
        let mut parked = self.parked.lock().await;
        if let Some(engine) = parked.take() {
            engine.close().await;
        }
        told
    }
    /// Until nobody is writing any more.
    pub async fn wait(&self, mgr: &TaskManager) {
        let until = tokio::time::Instant::now() + LONGEST;
        while tokio::time::Instant::now() < until && !self.stop.load(Ordering::Acquire) {
            // Delivery is marked complete before its worker queues extraction. While
            // we own the engine, let that worker finish before checking for queued work.
            let finishing = !self.taken.load(Ordering::Acquire) && mgr.health_stats_sync().active_workers != 0;
            let Ok(now) = mgr.snapshot().await else { return };
            let writing = |t: &task_core::TaskRecord| {
                (t.task_type == proactive::PROACTIVE_DELIVER || crate::generation::memory_jobs::is_auto_extract(&t.request_id))
                    && matches!(t.status, TaskStatus::Pending | TaskStatus::Running)
            };
            if !finishing && !now.tasks.iter().any(writing) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

#[cfg(target_os = "android")]
mod android {
    use std::path::PathBuf;

    use jni::{
        objects::{JClass, JString},
        sys::jstring,
        JNIEnv,
    };
    use tauri::Manager;

    use super::*;
    use crate::{lifecycle::AppLifecycleState, AppState};

    pub(super) static APP: OnceLock<tauri::AppHandle> = OnceLock::new();

    /// The app is still there, only frozen. It shows its own notifications.
    async fn look_in_app(app: &tauri::AppHandle) {
        let Some(state) = app.try_state::<AppState>() else { return };
        let (Some(store), Some(mgr), AppLifecycleState::Ready) = (state.store.get(), state.engine(), state.lifecycle.current_state()) else {
            return;
        };
        away().stop.store(false, Ordering::Release);
        proactive::poll_all_due(store, &mgr).await;
        outreach::look_when_due(store.clone(), mgr.clone()).await;
        away().wait(&mgr).await;
        // The notification is made after the task is done.
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    #[no_mangle]
    pub extern "system" fn Java_com_dilly311_sandcastle_v3_notify_Away_look(mut env: JNIEnv, _: JClass, dir: JString) -> jstring {
        let Ok(dir) = env.get_string(&dir).map(|s| PathBuf::from(String::from(s))) else {
            return std::ptr::null_mut();
        };
        let look = std::panic::catch_unwind(|| {
            tauri::async_runtime::block_on(async {
                match APP.get() {
                    Some(app) => {
                        look_in_app(app).await;
                        vec![]
                    }
                    None => away().look(&dir, settings(&dir)).await,
                }
            })
        });
        let shown: Vec<_> = look
            .unwrap_or_default()
            .iter()
            .map(|t| notify::android::payload(t.id, &t.shown, &t.open, None))
            .collect();
        let text = serde_json::to_string(&shown).unwrap_or_else(|_| "[]".into());
        env.new_string(text).map_or(std::ptr::null_mut(), |s| s.into_raw())
    }

    #[no_mangle]
    pub extern "system" fn Java_com_dilly311_sandcastle_v3_notify_Away_stop(_: JNIEnv, _: JClass) {
        away().stop();
    }
}

#[cfg(target_os = "android")]
pub fn app_is_here(app: tauri::AppHandle) {
    let _ = android::APP.set(app);
}

/// Asks Android to wake the app from time to time, for as long as somebody may write first.
pub async fn keep_watch(app: &tauri::AppHandle, store: &StoryStore) {
    let Ok(wanted) = store.db.execute_read(outreach::is_wanted).await else {
        return;
    };
    #[cfg(target_os = "android")]
    let _ = notify::android::run(app, "watch", serde_json::json!({ "on": wanted }));
    #[cfg(not(target_os = "android"))]
    let _ = (app, wanted);
}

#[cfg(test)]
#[path = "away_tests.rs"]
mod tests;
