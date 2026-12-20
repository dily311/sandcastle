//! Phase 5 Stage A frozen IPC command stubs (wired to real backend implementations in Stage B).

use tauri::State;

use crate::{
    ipc::{contract::IpcErrorV1, phase5_contract::*},
    AppState,
};

fn not_implemented(name: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: "NOT_IMPLEMENTED".to_owned(),
        message: format!("{name} is frozen for Phase 5 Stage B backend wiring"),
        retryable: false,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn surface_set_era_v1(
    _state: State<'_, AppState>,
    _input: SetStoryEraInputV1,
) -> Result<StoryEraSettingsV1, IpcErrorV1> {
    Err(not_implemented("surface_set_era_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn surface_upsert_thread_v1(
    _state: State<'_, AppState>,
    _input: UpsertThreadInputV1,
) -> Result<StoryThreadV1, IpcErrorV1> {
    Err(not_implemented("surface_upsert_thread_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn surface_list_threads_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _viewer_id: String,
) -> Result<Vec<StoryThreadV1>, IpcErrorV1> {
    Err(not_implemented("surface_list_threads_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn surface_handoff_to_scene_v1(
    _state: State<'_, AppState>,
    _input: SceneHandoffInputV1,
) -> Result<SceneHandoffResultV1, IpcErrorV1> {
    Err(not_implemented("surface_handoff_to_scene_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn read_view_get_v1(
    _state: State<'_, AppState>,
    _input: ReadViewQueryV1,
) -> Result<ReadViewSnapshotV1, IpcErrorV1> {
    Err(not_implemented("read_view_get_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn read_annotation_upsert_v1(
    _state: State<'_, AppState>,
    _input: UpsertReadAnnotationInputV1,
) -> Result<ReadAnnotationV1, IpcErrorV1> {
    Err(not_implemented("read_annotation_upsert_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn read_progress_set_v1(
    _state: State<'_, AppState>,
    _input: SetReadProgressInputV1,
) -> Result<ReadProgressV1, IpcErrorV1> {
    Err(not_implemented("read_progress_set_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_upsert_routine_v1(
    _state: State<'_, AppState>,
    _input: UpsertRoutineInputV1,
) -> Result<CharacterRoutineV1, IpcErrorV1> {
    Err(not_implemented("schedule_upsert_routine_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_set_proactive_policy_v1(
    _state: State<'_, AppState>,
    _input: SetProactivePolicyInputV1,
) -> Result<ProactivePolicyV1, IpcErrorV1> {
    Err(not_implemented("schedule_set_proactive_policy_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_evaluate_and_enqueue_v1(
    _state: State<'_, AppState>,
    _input: EvaluateProactiveInputV1,
) -> Result<ProactiveEvalResultV1, IpcErrorV1> {
    Err(not_implemented("schedule_evaluate_and_enqueue_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_list_events_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _include_terminal: bool,
) -> Result<Vec<ScheduledEventV1>, IpcErrorV1> {
    Err(not_implemented("schedule_list_events_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_cancel_event_v1(
    _state: State<'_, AppState>,
    _event_id: String,
) -> Result<ScheduledEventV1, IpcErrorV1> {
    Err(not_implemented("schedule_cancel_event_v1"))
}
