pub mod contract;
pub mod convert;

use std::sync::{atomic::Ordering, Arc};

use task_core::{TaskCoreError, TaskManager};
use tauri::State;
use tauri_specta::{collect_commands, collect_events, Builder};

use crate::{diag::panic_log, AppState};
pub use contract::*;

pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            health_v1,
            task_submit_v1,
            task_cancel_v1,
            task_resume_v1,
            task_dismiss_v1,
            task_snapshot_v1,
            task_revision_v1,
            diag_tail_v1,
            diag_report_frontend_error_v1,
            diag_heartbeat_v1,
        ])
        .events(collect_events![TaskEventV1])
}

pub fn export_bindings(path: &str) -> Result<(), String> {
    let builder = specta_builder();
    builder
        .export(specta_typescript::Typescript::default(), path)
        .map_err(|err| format!("failed to export TypeScript bindings to {path}: {err}"))
}

fn require_engine(state: &AppState) -> Result<Arc<TaskManager>, IpcErrorV1> {
    state.engine().ok_or_else(|| {
        let phase = state.lifecycle.current_state();
        IpcErrorV1::engine_unavailable(format!("Task engine unavailable (state={phase:?})"))
    })
}

fn map_and_track_degraded(state: &AppState, err: TaskCoreError) -> IpcErrorV1 {
    if let TaskCoreError::Degraded(ref reason) = err {
        state.lifecycle.enter_degraded(reason.clone());
        state
            .lifecycle
            .logger
            .error("task", format!("Task engine entered Degraded: {reason}"));
    }
    convert::map_error(err)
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
    #[cfg(target_os = "android")]
    let (webview_version, webview_process_failures) = (std::env::var("SANDCASTLE_V3_ANDROID_WEBVIEW_VERSION").ok(), 0);
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let (webview_version, webview_process_failures) = (None, 0);

    let (active_workers, pending_count, available_permits, leaked_workers) =
        if let Some(engine) = state.engine() {
            let stats = engine.health_stats_sync();
            if let Some(reason) = stats.degraded_reason {
                state.lifecycle.enter_degraded(reason);
            }
            (
                stats.active_workers,
                stats.pending_count,
                stats.available_permits,
                stats.leaked_workers,
            )
        } else {
            (0, 0, 0, 0)
        };

    HealthSnapshotV1 {
        lifecycle_state: state.lifecycle.current_state(),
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
        active_workers,
        pending_count,
        available_permits,
        leaked_workers,
        frontend_mount_count: state.lifecycle.frontend_mount_count.load(Ordering::SeqCst),
        last_heartbeat_ms: state.lifecycle.last_heartbeat_ms.load(Ordering::Relaxed).to_string(),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn task_submit_v1(
    state: State<'_, AppState>,
    request_id: String,
    spec: FakeTaskSpecV1,
) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let core_spec = convert::to_core_spec(spec);
    let res = engine
        .submit_fake(request_id, core_spec)
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(TaskSubmitResultV1 {
        task: convert::from_task(res.task),
        deduplicated: res.deduplicated,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn task_cancel_v1(
    state: State<'_, AppState>,
    task_id: String,
    expected_version: String,
) -> Result<CancelOutcomeV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let ver = convert::parse_u64_decimal("expectedVersion", &expected_version)?;
    let outcome = engine
        .cancel(&task_id, ver)
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(convert::from_cancel_outcome(outcome))
}

#[tauri::command]
#[specta::specta]
pub async fn task_resume_v1(
    state: State<'_, AppState>,
    task_id: String,
    expected_version: String,
    acknowledge_risk: bool,
) -> Result<TaskRecordV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let ver = convert::parse_u64_decimal("expectedVersion", &expected_version)?;
    let task = engine
        .resume(&task_id, ver, acknowledge_risk)
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(convert::from_task(task))
}

#[tauri::command]
#[specta::specta]
pub async fn task_dismiss_v1(
    state: State<'_, AppState>,
    task_id: String,
    expected_version: String,
) -> Result<TaskRecordV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let ver = convert::parse_u64_decimal("expectedVersion", &expected_version)?;
    let task = engine
        .dismiss(&task_id, ver)
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(convert::from_task(task))
}

#[tauri::command]
#[specta::specta]
pub async fn task_snapshot_v1(state: State<'_, AppState>) -> Result<TaskSnapshotV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let snap = engine
        .snapshot()
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    let session_id = state.lifecycle.snapshot_meta().session_id.unwrap_or_default();
    Ok(convert::from_snapshot(snap, session_id))
}

#[tauri::command]
#[specta::specta]
pub async fn task_revision_v1(state: State<'_, AppState>) -> Result<RevisionSnapshotV1, IpcErrorV1> {
    let engine = require_engine(&state)?;
    let rev = engine
        .revision()
        .await
        .map_err(|err| map_and_track_degraded(&state, err))?;
    Ok(convert::from_revision(rev))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_bindings_match_exported_contract() {
        let dir = tempfile::tempdir().unwrap();
        let generated_path = dir.path().join("bindings.ts");
        export_bindings(generated_path.to_str().unwrap()).unwrap();
        let generated = std::fs::read_to_string(&generated_path)
            .unwrap()
            .replace("\r\n", "\n");
        let committed_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../src/lib/bindings.ts");
        let committed = std::fs::read_to_string(&committed_path)
            .expect("src/lib/bindings.ts must exist; run `cargo run --bin export-bindings`")
            .replace("\r\n", "\n");
        assert_eq!(
            generated, committed,
            "src/lib/bindings.ts drifted from Rust contract; re-run `cargo run --bin export-bindings`"
        );
    }

    #[test]
    fn golden_contract_fixtures_deserialize_strictly() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../plans/contracts/phase0-v1.fixtures.json");
        let raw = std::fs::read_to_string(&path).expect("golden fixture file missing");
        let root: serde_json::Value = serde_json::from_str(&raw).unwrap();

        let _ready: HealthSnapshotV1 =
            serde_json::from_value(root["healthStates"]["ready"].clone()).unwrap();
        let _init_fail: HealthSnapshotV1 =
            serde_json::from_value(root["healthStates"]["initializationFailed"].clone()).unwrap();
        let _degraded: HealthSnapshotV1 =
            serde_json::from_value(root["healthStates"]["degraded"].clone()).unwrap();
        let _snapshot: TaskSnapshotV1 =
            serde_json::from_value(root["snapshot"].clone()).unwrap();
        let _vc: CancelOutcomeV1 =
            serde_json::from_value(root["cancelOutcomes"]["versionConflict"].clone()).unwrap();
        let _nf: CancelOutcomeV1 =
            serde_json::from_value(root["cancelOutcomes"]["notFound"].clone()).unwrap();
        let _e1: IpcErrorV1 =
            serde_json::from_value(root["errors"]["idempotencyConflict"].clone()).unwrap();
        let _e2: IpcErrorV1 =
            serde_json::from_value(root["errors"]["riskAckRequired"].clone()).unwrap();
        let _e3: IpcErrorV1 =
            serde_json::from_value(root["errors"]["engineUnavailable"].clone()).unwrap();
        let _events: Vec<TaskEventV1> =
            serde_json::from_value(root["events"].clone()).unwrap();
    }
}
