//! Phase 1 v1 IPC command entrypoints (Stage A frozen stubs; Stage B replaces with live domain stores).

use tauri::State;

use crate::{
    ipc::{contract::IpcErrorV1, phase1_contract::*},
    AppState,
};

fn story_store_stub_err(cmd: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: "STORY_STORE_UNAVAILABLE".to_owned(),
        message: format!("Phase 1 backend store not yet wired for `{cmd}`"),
        retryable: true,
    }
}

// ============================================================================
// Story Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub async fn story_create_person_v1(
    _state: State<'_, AppState>,
    _input: CreatePersonInputV1,
) -> Result<PersonRecordV1, IpcErrorV1> {
    Err(story_store_stub_err("story_create_person_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_list_people_v1(
    _state: State<'_, AppState>,
    _include_deleted: bool,
) -> Result<Vec<PersonRecordV1>, IpcErrorV1> {
    Err(story_store_stub_err("story_list_people_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_create_v1(
    _state: State<'_, AppState>,
    _input: CreateStoryInputV1,
) -> Result<StoryRecordV1, IpcErrorV1> {
    Err(story_store_stub_err("story_create_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_list_v1(
    _state: State<'_, AppState>,
    _include_deleted: bool,
) -> Result<Vec<StoryRecordV1>, IpcErrorV1> {
    Err(story_store_stub_err("story_list_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_append_event_v1(
    _state: State<'_, AppState>,
    _input: AppendEventInputV1,
) -> Result<EventRecordV1, IpcErrorV1> {
    Err(story_store_stub_err("story_append_event_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_mutate_event_v1(
    _state: State<'_, AppState>,
    _input: MutateEventInputV1,
) -> Result<EventRecordV1, IpcErrorV1> {
    Err(story_store_stub_err("story_mutate_event_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_fork_v1(
    _state: State<'_, AppState>,
    _input: ForkStoryInputV1,
) -> Result<StoryRecordV1, IpcErrorV1> {
    Err(story_store_stub_err("story_fork_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_timeline_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _channel: Option<String>,
    _viewer_ids: Option<Vec<String>>,
    _limit: u32,
) -> Result<StoryTimelineV1, IpcErrorV1> {
    Err(story_store_stub_err("story_timeline_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_search_v1(
    _state: State<'_, AppState>,
    _story_id: String,
    _query: String,
    _viewer_ids: Option<Vec<String>>,
    _limit: u32,
) -> Result<Vec<EventRecordV1>, IpcErrorV1> {
    Err(story_store_stub_err("story_search_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_set_clock_v1(
    _state: State<'_, AppState>,
    _input: SetClockInputV1,
) -> Result<StoryClockSnapshotV1, IpcErrorV1> {
    Err(story_store_stub_err("story_set_clock_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn story_soft_delete_v1(
    _state: State<'_, AppState>,
    _target_kind: DeleteTargetKindV1,
    _target_id: String,
) -> Result<SoftDeleteResultV1, IpcErrorV1> {
    Err(story_store_stub_err("story_soft_delete_v1"))
}

// ============================================================================
// Memory Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_short_term_v1(
    _state: State<'_, AppState>,
    _input: UpsertShortTermNoteInputV1,
) -> Result<ShortTermNoteV1, IpcErrorV1> {
    Err(story_store_stub_err("memory_upsert_short_term_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_world_fact_v1(
    _state: State<'_, AppState>,
    _input: UpsertWorldFactInputV1,
) -> Result<WorldFactV1, IpcErrorV1> {
    Err(story_store_stub_err("memory_upsert_world_fact_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_belief_v1(
    _state: State<'_, AppState>,
    _input: UpsertBeliefInputV1,
) -> Result<CharacterBeliefV1, IpcErrorV1> {
    Err(story_store_stub_err("memory_upsert_belief_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_v1(
    _state: State<'_, AppState>,
    _query: MemoryQueryV1,
) -> Result<MemorySnapshotV1, IpcErrorV1> {
    Err(story_store_stub_err("memory_list_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn memory_mutate_item_v1(
    _state: State<'_, AppState>,
    _input: MutateMemoryItemInputV1,
) -> Result<MemoryMutationResultV1, IpcErrorV1> {
    Err(story_store_stub_err("memory_mutate_item_v1"))
}

// ============================================================================
// Provider, Secret & Budget Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub async fn provider_upsert_profile_v1(
    _state: State<'_, AppState>,
    _input: UpsertProviderProfileInputV1,
) -> Result<ProviderProfileV1, IpcErrorV1> {
    Err(story_store_stub_err("provider_upsert_profile_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn provider_list_profiles_v1(
    _state: State<'_, AppState>,
) -> Result<Vec<ProviderProfileV1>, IpcErrorV1> {
    Err(story_store_stub_err("provider_list_profiles_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn provider_set_secret_v1(
    _state: State<'_, AppState>,
    _profile_id: String,
    _secret: Option<String>,
) -> Result<SecretStatusV1, IpcErrorV1> {
    Err(story_store_stub_err("provider_set_secret_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn provider_get_budget_v1(
    _state: State<'_, AppState>,
) -> Result<BudgetSnapshotV1, IpcErrorV1> {
    Err(story_store_stub_err("provider_get_budget_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn provider_set_budget_policy_v1(
    _state: State<'_, AppState>,
    _input: SetBudgetPolicyInputV1,
) -> Result<BudgetPolicyV1, IpcErrorV1> {
    Err(story_store_stub_err("provider_set_budget_policy_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn provider_plan_context_v1(
    _state: State<'_, AppState>,
    _input: ContextPlanInputV1,
) -> Result<ContextPlanResultV1, IpcErrorV1> {
    Err(story_store_stub_err("provider_plan_context_v1"))
}
