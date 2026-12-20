//! Phase 2 v1 IPC command entrypoints (Stage A frozen stubs; Stage B replaces with live generation pipeline).

use tauri::State;

use crate::{
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        phase2_contract::*,
    },
    AppState,
};

fn phase2_stub_err(cmd: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: "STORY_STORE_UNAVAILABLE".to_owned(),
        message: format!("Phase 2 backend generation pipeline not yet wired for `{cmd}`"),
        retryable: true,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn generate_start_v1(
    _state: State<'_, AppState>,
    _input: StartGenerateInputV1,
) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    Err(phase2_stub_err("generate_start_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn generate_list_held_drafts_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _include_resolved: bool,
) -> Result<Vec<HeldDraftV1>, IpcErrorV1> {
    Err(phase2_stub_err("generate_list_held_drafts_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn generate_resolve_held_draft_v1(
    _state: State<'_, AppState>,
    _draft_id: String,
    _action: HeldDraftActionV1,
) -> Result<ResolveHeldDraftResultV1, IpcErrorV1> {
    Err(phase2_stub_err("generate_resolve_held_draft_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn generate_list_cache_diagnostics_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _limit: u32,
) -> Result<Vec<CacheDiagnosticV1>, IpcErrorV1> {
    Err(phase2_stub_err("generate_list_cache_diagnostics_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn provider_list_models_v1(
    _state: State<'_, AppState>,
    _profile_id: String,
) -> Result<Vec<String>, IpcErrorV1> {
    Err(phase2_stub_err("provider_list_models_v1"))
}
