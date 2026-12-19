#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod diag;
pub mod ipc;
pub mod lifecycle;

use std::{path::PathBuf, time::Duration};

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
    pub lifecycle: LifecycleController,
    pub app_data_dir: PathBuf,
}

fn resolve_runtime_data_dir(app: &tauri::App) -> Result<PathBuf, String> {
    if let Ok(override_dir) = std::env::var("SANDCASTLE_V3_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    app.path()
        .app_data_dir()
        .map_err(|err| format!("failed to resolve app_data_dir: {err}"))
}

fn trigger_nonblocking_shutdown(app: &tauri::AppHandle, reason: &'static str) {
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
    let ctrl = state.lifecycle.clone();
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let _clean = ctrl.run_bounded_shutdown(prior_state, SHUTDOWN_DEADLINE).await;
        handle.exit(0);
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 1. Earliest panic hook installed BEFORE tauri::Builder::default().
    let early_dir = diag::resolve_early_data_dir();
    panic_log::install_earliest(early_dir.as_deref());
    let early_dir_for_setup = early_dir.clone();

    let builder = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            ipc::health_v1,
            ipc::diag_tail_v1,
            ipc::diag_report_frontend_error_v1,
            ipc::diag_heartbeat_v1,
        ])
        .setup(move |app| {
            // Never return Err for recoverable initialization failures: Tauri 2.13 panics on setup Err.
            let data_dir = match resolve_runtime_data_dir(app) {
                Ok(dir) => dir,
                Err(msg) => {
                    diag::write_startup_error(early_dir_for_setup.as_deref(), &msg);
                    std::env::temp_dir().join("sandcastle-v3-fallback")
                }
            };

            let _ = std::fs::create_dir_all(&data_dir);
            panic_log::rotate_on_startup(&data_dir);
            let logger = DiagLogger::with_data_dir(&data_dir);
            logger.info(
                "app",
                format!(
                    "Sandcastle v3 Phase 0 shell starting (pid={}, version={}, crate={})",
                    std::process::id(),
                    env!("CARGO_PKG_VERSION"),
                    task_core::CRATE_VERSION
                ),
            );

            let lifecycle = LifecycleController::new(logger.clone());

            #[cfg(target_os = "windows")]
            if let Some(window) = app.get_webview_window("main") {
                diag::webview_win::attach(
                    &window,
                    logger.clone(),
                    data_dir.clone(),
                    lifecycle.webview_telemetry.clone(),
                );
            }

            app.manage(AppState {
                lifecycle: lifecycle.clone(),
                app_data_dir: data_dir.clone(),
            });

            // Initialize shell ownership & sentinel asynchronously outside UI event loop.
            let init_ctrl = lifecycle.clone();
            let init_dir = data_dir.clone();
            tauri::async_runtime::spawn(async move {
                // Optional deterministic init delay for testing close-during-Starting.
                if let Ok(delay_str) = std::env::var("SANDCASTLE_V3_INIT_DELAY_MS") {
                    if let Ok(ms) = delay_str.trim().parse::<u64>() {
                        if ms > 0 {
                            tokio::time::sleep(Duration::from_millis(ms.min(10_000))).await;
                        }
                    }
                }

                // 1) Acquire exclusive OS process lock BEFORE touching session sentinel.
                let lock = match InstanceLock::acquire(&init_dir) {
                    Ok(lock) => lock,
                    Err(InstanceLockError::AlreadyRunning { path }) => {
                        init_ctrl.logger.error(
                            "instance",
                            format!("Exclusive lock held by another process: {}", path.display()),
                        );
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
                        init_ctrl.complete_startup_failed(
                            "SESSION_SENTINEL_IO",
                            err.to_string(),
                            Some(lock),
                            None,
                        );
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

                // Optional simulated init failure for Step 0C degraded shell tests.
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

                let res = init_ctrl.complete_startup_ready(lock, session, None, None, false, None);
                if res.is_ok() {
                    init_ctrl.logger.info("app", "Phase 0 shell Ready");
                }
            });

            Ok(())
        });

    let app = match builder.build(tauri::generate_context!()) {
        Ok(app) => app,
        Err(err) => {
            diag::write_startup_error(
                early_dir.as_deref(),
                &format!("tauri::Builder::build failed: {err}"),
            );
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
            trigger_nonblocking_shutdown(app_handle, "WindowEvent::CloseRequested");
        }
        #[cfg(desktop)]
        tauri::RunEvent::ExitRequested { api, .. } => {
            if let Some(state) = app_handle.try_state::<AppState>() {
                if state.lifecycle.is_exit_authorized() {
                    return;
                }
            }
            api.prevent_exit();
            trigger_nonblocking_shutdown(app_handle, "RunEvent::ExitRequested");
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
