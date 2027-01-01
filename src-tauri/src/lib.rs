#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

#[cfg(target_os = "android")]
mod android_bridge;
pub mod app_settings;
mod away;
mod cards;
mod data_reset;
mod device_link;
pub mod diag;
mod epub;
mod game;
mod game_director;
mod generation;
mod html_view;
pub(crate) mod image_pipeline;
pub mod ipc;
pub mod lifecycle;
mod media;
mod memory_search;
mod music;
#[cfg(target_os = "windows")]
mod music_picker_win;
mod music_protocol;
mod music_tags;
pub mod notify;
mod outline;
mod outreach;
mod packs_io;
mod pages;
mod phone;
mod previews;
mod script_runtime;
#[cfg(test)]
mod scripts_tests;
#[cfg(windows)]
mod shimeji;
#[cfg(feature = "phase0-fault-inject")]
mod soak_driver;
mod story_assistant;
#[cfg(test)]
mod story_assistant_tests;
mod story_bgm;
mod story_store;
mod tavern_io;
mod variables;
#[cfg(test)]
mod visibility_tests;
mod yt_bridge;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use task_core::{TaskManager, TaskManagerConfig};
use tauri::Manager;

use crate::{
    diag::{
        instance_lock::{InstanceLock, InstanceLockError},
        logger::DiagLogger,
        panic_log,
        session::SessionSentinel,
    },
    lifecycle::{LifecycleController, SHUTDOWN_DEADLINE},
};

pub struct AppState {
    music: Arc<music::MusicService>,
    yt_bridge: yt_bridge::YtBridgeServer,
    device_link: Arc<device_link::DeviceLinkManager>,
    pub lifecycle: LifecycleController,
    pub app_data_dir: PathBuf,
    pub notify: Arc<notify::NotifyService>,
    pub settings: Arc<app_settings::AppSettingsService>,
    pub oauth: Arc<sync_core::oauth::OAuthSessionManager>,
    store: Arc<std::sync::OnceLock<story_store::StoryStore>>,
    engine: Arc<Mutex<Option<Arc<TaskManager>>>>,
}

impl AppState {
    /// Start the same file-backed services as the desktop shell without a window.
    /// The caller owns the lifecycle and must drain it before reopening the directory.
    pub async fn open_headless(dir: &std::path::Path, mgr: Arc<TaskManager>) -> story_core::Result<(Self, story_core::StoryDbActor)> {
        let lifecycle = LifecycleController::new(DiagLogger::with_data_dir(dir));
        let unavailable = || story_core::StoryCoreError::Unavailable;
        let lock = InstanceLock::acquire(dir).map_err(|_| unavailable())?;
        let music = Arc::new(music::MusicService::new_unloaded(dir));
        music.activate_after_lock().map_err(|_| unavailable())?;
        let session = SessionSentinel::start(dir).map_err(|_| unavailable())?;
        let settings = Arc::new(app_settings::AppSettingsService::open(dir));
        let store = story_store::open_after_tasks_with_settings(dir, &mgr, &lifecycle, settings.clone()).await?;
        let db = store.db.clone();
        let drain = story_store::composite_drain(mgr.clone(), db.clone());
        lifecycle
            .complete_startup_ready(lock, session, None, None, true, Some(drain))
            .map_err(|_| unavailable())?;
        let device_link = Arc::new(device_link::DeviceLinkManager::with_settings(dir, store.secrets.clone(), settings.clone()));
        let _ = store.device_link.set(device_link.clone());
        Ok((
            Self {
                music,
                yt_bridge: Default::default(),
                device_link,
                lifecycle,
                app_data_dir: dir.to_owned(),
                notify: Arc::new(notify::NotifyService::open(dir)),
                settings,
                oauth: Arc::default(),
                store: Arc::new(std::sync::OnceLock::from(store)),
                engine: Arc::new(Mutex::new(Some(mgr))),
            },
            db,
        ))
    }

    pub fn engine(&self) -> Option<Arc<TaskManager>> {
        self.engine.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_engine(&self, mgr: Arc<TaskManager>) {
        let mut guard = self.engine.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(mgr);
    }
}

fn resolve_runtime_data_dir(app: &tauri::App) -> Result<PathBuf, String> {
    if let Ok(override_dir) = std::env::var("SANDCASTLE_V3_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    app.path().app_data_dir().map_err(|err| format!("failed to resolve app_data_dir: {err}"))
}

/// The window opens without a frame, so that nobody sees one disappear.
pub(crate) fn frame_window(app: &tauri::AppHandle, framed: bool) {
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_decorations(framed);
    }
    #[cfg(not(desktop))]
    let _ = (app, framed);
}

pub(crate) fn trigger_nonblocking_shutdown(app: &tauri::AppHandle, reason: &'static str, restart: bool) {
    let Some(state) = app.try_state::<AppState>() else {
        app.exit(0);
        return;
    };
    let Some(prior_state) = state.lifecycle.try_begin_draining() else {
        return;
    };
    state
        .lifecycle
        .logger
        .info("lifecycle", format!("Shutdown requested ({reason}) from {prior_state:?}"));
    ipc::music_widget_commands::destroy(app);
    let ctrl = state.lifecycle.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        handle.state::<AppState>().yt_bridge.shutdown().await;
        handle.state::<AppState>().device_link.shutdown().await;
        let _clean = ctrl.run_bounded_shutdown(prior_state, SHUTDOWN_DEADLINE).await;
        #[cfg(all(target_os = "android", feature = "phase0-fault-inject"))]
        diag::android::flush_mirror().await;
        if restart {
            handle.request_restart();
        } else {
            handle.exit(0);
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // WRY owns Activity reattachment. Only the first entry may build the runtime
    // and schedule startup recovery, including while initialization is in flight.
    #[cfg(target_os = "android")]
    if !diag::android::claim_process_start() {
        return;
    }

    // 1. Earliest panic hook installed BEFORE tauri::Builder::default().
    let early_dir = diag::resolve_early_data_dir();
    panic_log::install_earliest(early_dir.as_deref());
    let early_dir_for_setup = early_dir.clone();

    // The shared registry includes user_script_before_send_v1 for both IPC and binding export.
    let specta = ipc::specta_builder();
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(notify::android::plugin());
    let builder = builder.register_uri_scheme_protocol(html_view::SCHEME, |_, request| html_view::answer(&request));
    let builder = builder.register_asynchronous_uri_scheme_protocol("music", |ctx, req, responder| {
        let service = ctx.app_handle().try_state::<AppState>().map(|s| s.music.clone());
        tauri::async_runtime::spawn(async move {
            let response = match service {
                Some(service) => music_protocol::answer(service, req).await,
                None => {
                    let mut resp = tauri::http::Response::new(Vec::new());
                    *resp.status_mut() = tauri::http::StatusCode::SERVICE_UNAVAILABLE;
                    resp
                }
            };
            responder.respond(response);
        });
    });
    let invoke = specta.invoke_handler();
    let builder = builder.invoke_handler(move |request| {
        let label = request.message.webview().label().to_owned();
        if !ipc::shimeji_commands::allowed(&label, request.message.command()) {
            request.resolver.reject("WINDOW_FORBIDDEN");
            return true;
        }
        invoke(request)
    });
    let builder = builder.setup(move |app| {
        specta.mount_events(app);
        #[cfg(windows)]
        app.manage(ipc::music_widget_commands::MusicWidgetMailbox::default());
        #[cfg(windows)]
        app.manage(shimeji::Service::default());
        // Never return Err for recoverable initialization failures: Tauri 2.13 panics on setup Err.
        let data_dir = match resolve_runtime_data_dir(app) {
            Ok(dir) => dir,
            Err(msg) => {
                diag::write_startup_error(early_dir_for_setup.as_deref(), &msg);
                std::env::temp_dir().join("sandcastle-v3-fallback")
            }
        };

        let _ = std::fs::create_dir_all(&data_dir);
        let reset = data_reset::run_pending(&data_dir, &provider_core::PlatformSecretStore::new(&data_dir));
        ipc::clear_staging(app.handle());
        panic_log::rotate_on_startup(&data_dir);
        #[cfg(target_os = "android")]
        diag::android::start_mirror(&data_dir);
        let logger = DiagLogger::with_data_dir(&data_dir);
        #[cfg(target_os = "android")]
        diag::android::record_lifecycle_event(&logger, "ProcessStart");
        logger.info(
            "app",
            format!(
                "Sandcastle v3 Phase 0 shell starting (pid={}, version={}, task-core={})",
                std::process::id(),
                env!("CARGO_PKG_VERSION"),
                task_core::CRATE_VERSION
            ),
        );

        let lifecycle = LifecycleController::new(logger.clone());
        let engine_slot: Arc<Mutex<Option<Arc<TaskManager>>>> = Arc::new(Mutex::new(None));

        #[cfg(target_os = "windows")]
        if let Some(window) = app.get_webview_window("main") {
            diag::webview_win::attach(&window, logger.clone(), data_dir.clone(), lifecycle.webview_telemetry.clone());
        }

        let store = Arc::new(std::sync::OnceLock::new());
        let notify_service = Arc::new(notify::NotifyService::open(&data_dir));
        let settings_service = away::settings(&data_dir);
        if settings_service.get().window_frame {
            frame_window(app.handle(), true);
        }
        let oauth_manager = Arc::new(sync_core::oauth::OAuthSessionManager::default());
        notify::init_on_startup(app.handle(), &notify_service.settings());
        app.manage(AppState {
            music: Arc::new(music::MusicService::new_unloaded(&data_dir)),
            yt_bridge: Default::default(),
            device_link: Arc::new(device_link::DeviceLinkManager::with_settings(
                &data_dir,
                Arc::new(provider_core::PlatformSecretStore::new(&data_dir)),
                settings_service.clone(),
            )),
            store: store.clone(),
            lifecycle: lifecycle.clone(),
            app_data_dir: data_dir.clone(),
            notify: notify_service,
            settings: settings_service.clone(),
            oauth: oauth_manager,
            engine: engine_slot.clone(),
        });

        // Initialize OS lock, session sentinel, and TaskManager asynchronously outside UI event loop.
        let init_ctrl = lifecycle.clone();
        let init_dir = data_dir.clone();
        let app_handle = app.handle().clone();
        #[cfg(target_os = "android")]
        away::app_is_here(app_handle.clone());
        #[cfg(target_os = "android")]
        let _ = android_bridge::MUSIC_APP.set(app_handle.clone());
        tauri::async_runtime::spawn(async move {
            // Optional deterministic init delay for testing close-during-Starting.
            if let Ok(delay_str) = std::env::var("SANDCASTLE_V3_INIT_DELAY_MS") {
                if let Ok(ms) = delay_str.trim().parse::<u64>() {
                    if ms > 0 {
                        tokio::time::sleep(Duration::from_millis(ms.min(10_000))).await;
                    }
                }
            }

            #[cfg(feature = "phase0-fault-inject")]
            let scenario = std::env::var("SANDCASTLE_V3_SOAK_SCENARIO").ok();
            // Whoever wrote while nobody looked may still be writing. That engine goes on as this one.
            let engine = if let Some(engine) = away::away().hand_over().await {
                init_ctrl.logger.info("app", "Took over the engine that ran in the background");
                engine.sink.attach(app_handle.clone());
                engine
            } else {
                // 1) Acquire exclusive OS process lock BEFORE touching session sentinel or DB.
                let lock = match InstanceLock::acquire(&init_dir) {
                    Ok(lock) => lock,
                    Err(InstanceLockError::AlreadyRunning { path }) => {
                        init_ctrl
                            .logger
                            .error("instance", format!("Exclusive lock held by another process: {}", path.display()));
                        init_ctrl.complete_startup_failed(
                            "INSTANCE_ALREADY_RUNNING",
                            "Another Sandcastle v3 instance already owns this data directory",
                            None,
                            None,
                        );
                        return;
                    }
                    Err(err) => {
                        init_ctrl.logger.error("instance", err.to_string());
                        init_ctrl.complete_startup_failed("INSTANCE_LOCK_IO", err.to_string(), None, None);
                        return;
                    }
                };

                // 2) Inspect & write session sentinel.
                let session = match SessionSentinel::start(&init_dir) {
                    Ok(s) => s,
                    Err(err) => {
                        init_ctrl.logger.error("session", format!("Session sentinel init failed: {err}"));
                        init_ctrl.complete_startup_failed("SESSION_SENTINEL_IO", err.to_string(), Some(lock), None);
                        return;
                    }
                };

                if session.previous().unclean {
                    init_ctrl.logger.warn(
                        "session",
                        format!(
                            "Previous session lacked clean exit (corrupt={}, prev_id={:?}, reason={:?})",
                            session.previous().corrupt,
                            session.previous().previous_session_id,
                            session.previous().previous_exit_reason
                        ),
                    );
                }

                match reset {
                    Ok(data_reset::Outcome::NotRequested) => {}
                    Ok(data_reset::Outcome::Erased { all_secrets_erased }) => {
                        init_ctrl.logger.info("reset", "All app data was erased on request");
                        if !all_secrets_erased {
                            init_ctrl.logger.warn("reset", "Some stored keys could not be found or erased");
                        }
                    }
                    Err(err) => {
                        init_ctrl.logger.error("reset", format!("Data reset incomplete: {err}"));
                        init_ctrl.complete_startup_failed("DATA_RESET_INCOMPLETE", err.to_string(), Some(lock), Some(session));
                        return;
                    }
                }

                // Optional simulated init failure for Step 0C/Step 4 degraded shell tests.
                if std::env::var("SANDCASTLE_V3_SIMULATE_INIT_FAIL").as_deref() == Ok("1") {
                    init_ctrl.logger.error("app", "Simulated initialization failure triggered");
                    init_ctrl.complete_startup_failed(
                        "SIMULATED_INIT_FAILURE",
                        "Simulated initialization failure for Phase 0 testing",
                        Some(lock),
                        Some(session),
                    );
                    return;
                }

                // 3) Open pure-Rust TaskManager + single-writer SQLite DbActor.
                let db_path = init_dir.join("tasks.db");
                let sink = Arc::new(away::Sink::default());
                sink.attach(app_handle.clone());
                let config = TaskManagerConfig::default();
                #[cfg(feature = "phase0-fault-inject")]
                let config = soak_driver::configure(config, scenario.as_deref(), &init_ctrl);
                let mgr = match TaskManager::open_file(db_path, sink.clone(), config) {
                    Ok(m) => m,
                    Err(err) => {
                        init_ctrl.logger.error("db", format!("TaskManager open_file failed: {err}"));
                        init_ctrl.complete_startup_failed("DB_OPEN_FAILED", err.to_string(), Some(lock), Some(session));
                        return;
                    }
                };

                let store = match story_store::open_after_tasks_with_settings(&init_dir, &mgr, &init_ctrl, settings_service.clone()).await {
                    Ok(store) => {
                        sink.watch(&store);
                        store
                    }
                    Err(err) => {
                        init_ctrl.logger.error("db", err.to_string());
                        init_ctrl.complete_startup_failed(err.code(), err.to_string(), Some(lock), Some(session));
                        return;
                    }
                };
                away::Engine {
                    lock,
                    session,
                    mgr,
                    store,
                    sink,
                }
            };
            let away::Engine {
                lock,
                session,
                mgr,
                store: domain,
                ..
            } = engine;
            if let Err(e) = app_handle.state::<AppState>().music.activate_after_lock() {
                init_ctrl.logger.error("music", format!("Music library unavailable: {e}"));
            }
            let db_meta = mgr.meta().clone();
            init_ctrl.logger.info(
                "db",
                format!(
                    "Task DB ready (databaseId={}, sqlite={}, pragmasVerified={}, recovered={})",
                    db_meta.database_id, db_meta.sqlite_version, db_meta.pragmas_verified, db_meta.recovered_count
                ),
            );

            let drain_hook = story_store::composite_drain(mgr.clone(), domain.db.clone());
            let trash_db = domain.db.clone();
            let trash_logger = init_ctrl.logger.clone();
            let sched_store = domain.clone();
            let watched = domain.clone();
            let sched_mgr = mgr.clone();
            let sched_ctrl = init_ctrl.clone();
            let sched_settings = settings_service.clone();
            let dl = app_handle.state::<AppState>().device_link.clone();
            let _ = domain.device_link.set(dl.clone());
            if let Ok(local_data) = app_handle.path().app_local_data_dir() {
                let _ = dl.init_mailbox(&local_data, &domain.data_dir);
            }
            if let Ok(cache) = app_handle.path().app_cache_dir() {
                if dl.init_transfers(&cache, domain.clone(), mgr.clone()).is_err() {
                    init_ctrl.logger.info("device_link", "Transfer cache unavailable".to_owned());
                }
            }
            dl.watch(&domain, Some(app_handle.clone()));
            let _ = store.set(domain);
            *engine_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(mgr.clone());

            // Background proactive due-event scheduler loop (automatically exits on Draining).
            outreach::wait_from_now();
            tauri::async_runtime::spawn(async move {
                loop {
                    let interval_secs = sched_settings.get().proactive_poll_interval_secs;
                    let sleep_secs = if interval_secs == 0 { 60 } else { u64::from(interval_secs.max(5)) };
                    tokio::time::sleep(Duration::from_secs(sleep_secs)).await;
                    match sched_ctrl.current_state() {
                        lifecycle::AppLifecycleState::Ready => {
                            if interval_secs > 0 {
                                let _ = generation::proactive::poll_all_due(&sched_store, &sched_mgr).await;
                                tauri::async_runtime::spawn(outreach::look_when_due(sched_store.clone(), sched_mgr.clone()));
                            }
                        }
                        lifecycle::AppLifecycleState::Starting => continue,
                        _ => break,
                    }
                }
            });

            // Best-effort non-blocking 30-day expired trash permanent purge on startup.
            tauri::async_runtime::spawn(async move {
                let scope = story_core::PurgeScope::Expired {
                    retention_days: story_core::DEFAULT_TRASH_RETENTION_DAYS,
                    now: story_core::now_ms(),
                };
                match story_core::purge_trash(&trash_db, Arc::new(memory_core::MemoryMutationHook), scope, Default::default()).await {
                    Ok(res) if res.purged_stories + res.purged_people + res.purged_library_items + res.scrubbed_referenced_people > 0 => {
                        trash_logger.info(
                            "trash",
                            format!(
                                "Startup 30-day trash purge: stories={}, people={}, library_items={}, scrubbed_people={}",
                                res.purged_stories, res.purged_people, res.purged_library_items, res.scrubbed_referenced_people
                            ),
                        );
                    }
                    Ok(_) => {}
                    Err(err) => {
                        trash_logger.warn("trash", format!("Startup 30-day trash purge skipped: {err}"));
                    }
                }
            });

            let res = init_ctrl.complete_startup_ready(
                lock,
                session,
                Some(db_meta.database_id),
                Some(db_meta.sqlite_version),
                db_meta.pragmas_verified,
                Some(drain_hook),
            );
            match res {
                Ok(()) => {
                    init_ctrl.logger.info("app", "Phase 0 shell Ready");
                    away::keep_watch(&app_handle, &watched).await;
                    #[cfg(feature = "phase0-fault-inject")]
                    if let Some(scenario) = scenario {
                        if let Err(err) = soak_driver::run(scenario, mgr, init_dir.join("logs")).await {
                            init_ctrl.logger.error("soak", format!("Failed to write soak result: {err}"));
                        }
                        trigger_nonblocking_shutdown(&app_handle, "soak_complete", false);
                    }
                }
                Err(Some(drain)) => {
                    // The original deadline expired. Close the late actor without
                    // delaying exit or releasing the retained instance lock.
                    let outcome = drain(SHUTDOWN_DEADLINE).await;
                    init_ctrl.logger.warn("lifecycle", format!("Late startup drain: {outcome:?}"));
                }
                Err(None) => {} // Shutdown collected the hook.
            }
        });

        Ok(())
    });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(err) => {
            diag::write_startup_error(early_dir.as_deref(), &format!("tauri::Builder::build failed: {err}"));
            std::process::exit(2);
        }
    };

    app.run(|app_handle, event| match event {
        #[cfg(desktop)]
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } if label == "main" => {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if state.lifecycle.is_exit_authorized() {
                    return;
                }
            }
            api.prevent_close();
            trigger_nonblocking_shutdown(app_handle, "WindowEvent::CloseRequested", false);
        }
        #[cfg(desktop)]
        tauri::RunEvent::ExitRequested { api, .. } => {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if state.lifecycle.is_exit_authorized() {
                    return;
                }
            }
            api.prevent_exit();
            trigger_nonblocking_shutdown(app_handle, "RunEvent::ExitRequested", false);
        }
        #[cfg(target_os = "android")]
        tauri::RunEvent::WindowEvent {
            event: tauri::WindowEvent::Suspended,
            ..
        } => {
            if let Some(state) = app_handle.try_state::<AppState>() {
                diag::android::record_lifecycle_event(&state.lifecycle.logger, "Suspended");
            }
        }
        #[cfg(target_os = "android")]
        tauri::RunEvent::WindowEvent {
            event: tauri::WindowEvent::Resumed,
            ..
        } => {
            if let Some(state) = app_handle.try_state::<AppState>() {
                diag::android::record_lifecycle_event(&state.lifecycle.logger, "Resumed");
            }
        }
        _ => {}
    });
}
