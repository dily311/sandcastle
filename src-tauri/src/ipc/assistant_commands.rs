//! Tauri IPC commands for Story Assistant (이야기 도우미).
//! All 7 commands are strictly `HostOnly blocked` in `link_commands!`.

use tauri::State;

use super::{
    assistant_contract::*,
    phase1_commands::ready,
    require_engine, CancelOutcomeV1, IpcErrorV1, TaskSubmitResultV1,
};
use crate::AppState;

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_open_v1(
    state: State<'_, AppState>,
    story_id: String,
) -> Result<StoryAssistantSessionV1, IpcErrorV1> {
    let store = ready(&state)?;
    crate::story_assistant::open(&store, story_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_search_v1(
    state: State<'_, AppState>,
    input: StoryAssistantSearchInputV1,
) -> Result<StoryAssistantSearchResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    crate::story_assistant::search(&store, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_preview_v1(
    state: State<'_, AppState>,
    input: StoryAssistantPreviewInputV1,
) -> Result<StoryAssistantPreviewV1, IpcErrorV1> {
    let store = ready(&state)?;
    crate::story_assistant::preview(&store, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_start_v1(
    state: State<'_, AppState>,
    input: StoryAssistantStartInputV1,
) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let engine = require_engine(&state)?;
    crate::story_assistant::start(&store, &engine, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_result_v1(
    state: State<'_, AppState>,
    session_id: String,
    request_id: String,
) -> Result<Option<StoryAssistantAnswerV1>, IpcErrorV1> {
    let store = ready(&state)?;
    crate::story_assistant::result(&store, session_id, request_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_cancel_v1(
    state: State<'_, AppState>,
    session_id: String,
    task_id: String,
    expected_version: String,
) -> Result<CancelOutcomeV1, IpcErrorV1> {
    let store = ready(&state)?;
    let engine = require_engine(&state)?;
    crate::story_assistant::cancel(&store, &engine, session_id, task_id, expected_version).await
}

#[tauri::command]
#[specta::specta]
pub async fn story_assistant_clear_v1(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?;
    let engine = state.engine();
    crate::story_assistant::clear(&store, engine, session_id).await
}
