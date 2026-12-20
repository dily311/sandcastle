//! Phase 3 Stage A frozen IPC command stubs (wired to real backend implementations in Stage B).

use tauri::State;

use crate::{
    ipc::{
        contract::IpcErrorV1,
        phase1_contract::{EventRecordV1, StoryTimelineV1},
        phase2_contract::StartGenerateInputV1,
        phase3_contract::*,
    },
    AppState,
};

fn not_implemented(name: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: "NOT_IMPLEMENTED".to_owned(),
        message: format!("{name} is frozen for Phase 3 Stage B backend wiring"),
        retryable: false,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_import_v1(
    _state: State<'_, AppState>,
    _input: TavernImportInputV1,
) -> Result<TavernImportResultV1, IpcErrorV1> {
    Err(not_implemented("tavern_import_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn library_list_v1(
    _state: State<'_, AppState>,
    _kind: Option<LibraryKindV1>,
    _include_deleted: bool,
) -> Result<Vec<LibraryItemV1>, IpcErrorV1> {
    Err(not_implemented("library_list_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn library_upsert_v1(
    _state: State<'_, AppState>,
    _input: UpsertLibraryItemInputV1,
) -> Result<LibraryItemV1, IpcErrorV1> {
    Err(not_implemented("library_upsert_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn library_soft_delete_v1(
    _state: State<'_, AppState>,
    _id: String,
) -> Result<LibraryDeleteResultV1, IpcErrorV1> {
    Err(not_implemented("library_soft_delete_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_bind_library_v1(
    _state: State<'_, AppState>,
    _input: BindStoryLibraryInputV1,
) -> Result<StoryLibraryBindingV1, IpcErrorV1> {
    Err(not_implemented("story_bind_library_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_get_library_binding_v1(
    _state: State<'_, AppState>,
    _story_id: String,
) -> Result<StoryLibraryBindingV1, IpcErrorV1> {
    Err(not_implemented("story_get_library_binding_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_create_with_greeting_v1(
    _state: State<'_, AppState>,
    _input: CreateStoryWithGreetingInputV1,
) -> Result<StoryTimelineV1, IpcErrorV1> {
    Err(not_implemented("story_create_with_greeting_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_select_swipe_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _seq: String,
    _swipe_index: u32,
) -> Result<EventRecordV1, IpcErrorV1> {
    Err(not_implemented("story_select_swipe_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn library_preview_regex_v1(
    _state: State<'_, AppState>,
    _input: RegexPreviewInputV1,
) -> Result<RegexPreviewResultV1, IpcErrorV1> {
    Err(not_implemented("library_preview_regex_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn generate_preview_prompt_v1(
    _state: State<'_, AppState>,
    _input: StartGenerateInputV1,
) -> Result<PromptPreviewV1, IpcErrorV1> {
    Err(not_implemented("generate_preview_prompt_v1"))
}
