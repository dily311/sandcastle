//! Phase 4 Stage A frozen IPC command stubs (wired to real backend implementations in Stage B).

use tauri::State;

use crate::{
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        phase1_contract::CharacterMemoryV1,
        phase4_contract::*,
    },
    AppState,
};

fn not_implemented(name: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: "NOT_IMPLEMENTED".to_owned(),
        message: format!("{name} is frozen for Phase 4 Stage B backend wiring"),
        retryable: false,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn memory_extract_start_v1(
    _state: State<'_, AppState>,
    _input: StartMemoryExtractInputV1,
) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    Err(not_implemented("memory_extract_start_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_compress_start_v1(
    _state: State<'_, AppState>,
    _input: StartMemoryCompressInputV1,
) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    Err(not_implemented("memory_compress_start_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_character_memory_v1(
    _state: State<'_, AppState>,
    _input: UpsertCharacterMemoryInputV1,
) -> Result<CharacterMemoryV1, IpcErrorV1> {
    Err(not_implemented("memory_upsert_character_memory_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_character_memories_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _viewer_ids: Vec<String>,
    _group_secret_filter: bool,
    _include_suppressed: bool,
) -> Result<Vec<CharacterMemoryV1>, IpcErrorV1> {
    Err(not_implemented("memory_list_character_memories_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_summaries_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _viewer_ids: Vec<String>,
    _include_suppressed: bool,
) -> Result<MemorySummariesV1, IpcErrorV1> {
    Err(not_implemented("memory_list_summaries_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_get_used_for_event_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _event_seq: String,
) -> Result<Vec<UsedMemoryRefV1>, IpcErrorV1> {
    Err(not_implemented("memory_get_used_for_event_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_get_watermark_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _channel: String,
) -> Result<MemoryWatermarkV1, IpcErrorV1> {
    Err(not_implemented("memory_get_watermark_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_recall_preview_v1(
    _state: State<'_, AppState>,
    _input: MemoryRecallPreviewInputV1,
) -> Result<MemoryRecallPreviewV1, IpcErrorV1> {
    Err(not_implemented("memory_recall_preview_v1"))
}
