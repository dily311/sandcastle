use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::{
    diag::{logger::DiagLogEntry, panic_log},
    lifecycle::AppLifecycleState,
    AppState,
};

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HealthSnapshotV1 {
    pub lifecycle_state: AppLifecycleState,
    pub pid: u32,
    pub app_version: String,
    pub build_profile: String,
    pub database_id: Option<String>,
    pub session_id: Option<String>,
    pub previous_session_unclean: bool,
    pub sqlite_version: Option<String>,
    pub pragmas_verified: bool,
    pub webview_version: Option<String>,
    pub webview_process_failures: u32,
    pub active_workers: u32,
    pub pending_count: u32,
    pub available_permits: u32,
    pub leaked_workers: u32,
    pub frontend_mount_count: u32,
    pub last_heartbeat_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagTailV1 {
    pub entries: Vec<DiagLogEntry>,
    pub log_path: Option<String>,
    pub panic_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontendErrorV1 {
    pub kind: String,
    pub message: String,
    pub stack: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub fn health_v1(state: State<'_, AppState>) -> HealthSnapshotV1 {
    let meta = state.lifecycle.snapshot_meta();
    let build_profile = if cfg!(debug_assertions) { "debug" } else { "release" };

    #[cfg(target_os = "windows")]
    let (webview_version, webview_process_failures) = (
        state
            .lifecycle
            .webview_telemetry
            .runtime_version
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        state
            .lifecycle
            .webview_telemetry
            .process_failed_count
            .load(Ordering::SeqCst),
    );
    #[cfg(not(target_os = "windows"))]
    let (webview_version, webview_process_failures) = (None, 0);

    HealthSnapshotV1 {
        lifecycle_state: meta.lifecycle_state,
        pid: std::process::id(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        build_profile: build_profile.to_owned(),
        database_id: meta.database_id,
        session_id: meta.session_id,
        previous_session_unclean: meta.previous_session_unclean,
        sqlite_version: meta.sqlite_version,
        pragmas_verified: meta.pragmas_verified,
        webview_version,
        webview_process_failures,
        active_workers: 0,
        pending_count: 0,
        available_permits: 4,
        leaked_workers: 0,
        frontend_mount_count: state.lifecycle.frontend_mount_count.load(Ordering::SeqCst),
        last_heartbeat_ms: state.lifecycle.last_heartbeat_ms.load(Ordering::Relaxed).to_string(),
    }
}

#[tauri::command]
#[specta::specta]
pub fn diag_tail_v1(state: State<'_, AppState>, limit: u32) -> DiagTailV1 {
    let entries = state.lifecycle.logger.tail(limit as usize);
    let panic_count = panic_log::read_recent(&state.app_data_dir, 100).len() as u32;
    DiagTailV1 {
        entries,
        log_path: state.lifecycle.logger.log_path(),
        panic_count,
    }
}

#[tauri::command]
#[specta::specta]
pub fn diag_report_frontend_error_v1(state: State<'_, AppState>, entry: FrontendErrorV1) {
    let detail = match entry.stack {
        Some(ref s) if !s.is_empty() => format!("{}: {} | {}", entry.kind, entry.message, s),
        _ => format!("{}: {}", entry.kind, entry.message),
    };
    state.lifecycle.logger.error("frontend", detail);
}

#[tauri::command]
#[specta::specta]
pub fn diag_heartbeat_v1(state: State<'_, AppState>, mounted: Option<bool>) {
    state.lifecycle.record_heartbeat();
    if mounted == Some(true) {
        let count = state.lifecycle.record_frontend_mount();
        state
            .lifecycle
            .logger
            .info("frontend", format!("Frontend mounted (count={count})"));
    }
}
