//! Frozen Phase 1 v1 domain IPC wire contract (Story, Memory, Provider/Budget).
//!
//! All 64-bit integers (`seq`, `atMs`, `realAtMs`, `clockAtMs`, `forkSeq`,
//! `forkRevision`, `createdRev`, `cacheEpoch`, `rev`, `microusd`, `deletedAtMs`)
//! cross IPC as decimal strings to preserve exact precision in JavaScript.
//! Raw provider API keys NEVER appear in any response DTO.

use serde::{Deserialize, Serialize};
use specta::Type;

// ============================================================================
// Story & CoW Domain DTOs
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PersonKindV1 {
    Character,
    Cast,
    Persona,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreatePersonInputV1 {
    pub id: Option<String>,
    pub kind: PersonKindV1,
    pub name: String,
    pub card_json: Option<String>,
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonRecordV1 {
    pub id: String,
    pub kind: PersonKindV1,
    pub name: String,
    pub card_json: String,
    pub meta_json: String,
    pub deleted_at_ms: Option<String>,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ClockDriverV1 {
    Realtime,
    Narrative,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryClockSnapshotV1 {
    pub story_id: String,
    pub driver: ClockDriverV1,
    pub stored_clock_at_ms: String,
    pub effective_clock_at_ms: String,
    pub anchor_real_at_ms: Option<String>,
    pub paused: bool,
    pub story_cap_hours: Option<u32>,
    pub cap_exceeded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateStoryInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_scripts: Option<Vec<super::InitialStoryScriptInputV1>>,
    pub id: Option<String>,
    pub title: String,
    pub persona_id: Option<String>,
    pub clock_driver: ClockDriverV1,
    pub initial_clock_at_ms: String,
    pub clock_cap_hours: Option<u32>,
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryRecordV1 {
    pub id: String,
    pub title: String,
    pub parent_id: Option<String>,
    pub fork_seq: Option<String>,
    pub fork_revision: Option<String>,
    pub persona_id: Option<String>,
    pub clock: StoryClockSnapshotV1,
    pub cache_epoch: String,
    pub meta_json: String,
    pub deleted_at_ms: Option<String>,
    pub purged: bool,
    pub created_at_ms: String,
    pub updated_at_ms: String,
    /// Who may see what on this device when this was read. Only lists of stories carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_epoch: Option<String>,
    /// Which restore of this device's data this was read in. Only lists of stories carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppendEventInputV1 {
    pub story_id: String,
    pub uid: Option<String>,
    pub channel: String,
    pub kind: String,
    pub actor_id: Option<String>,
    pub place: Option<String>,
    pub body: String,
    pub audience_ids: Vec<String>,
    pub at_ms: Option<String>,
    pub meta_json: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum EventMutationOpV1 {
    #[serde(rename_all = "camelCase")]
    EditBody {
        body: String,
    },
    SoftDelete,
    Purge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MutateEventInputV1 {
    pub story_id: String,
    pub seq: String,
    pub mutation: EventMutationOpV1,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EventRecordV1 {
    pub story_id: String,
    pub owner_story_id: String,
    pub seq: String,
    pub uid: String,
    pub origin_uid: Option<String>,
    pub at_ms: String,
    pub real_at_ms: String,
    pub channel: String,
    pub kind: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub place: Option<String>,
    pub body: String,
    pub audience_ids: Vec<String>,
    pub meta_json: String,
    pub deleted: bool,
    pub purged: bool,
    pub rev: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ForkStoryInputV1 {
    pub parent_story_id: String,
    /// Without it, the branch starts at the tip and keeps what the parent knows there, hidden entries too.
    pub fork_seq: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryTimelineV1 {
    pub story: StoryRecordV1,
    pub database_id: String,
    pub revision: String,
    pub events: Vec<EventRecordV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetClockInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_op_id: Option<String>,
    pub story_id: String,
    pub driver: Option<ClockDriverV1>,
    pub clock_at_ms: Option<String>,
    pub paused: Option<bool>,
    pub story_cap_hours: Option<u32>,
    pub clear_story_cap: Option<bool>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeleteTargetKindV1 {
    Person,
    Story,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SoftDeleteResultV1 {
    pub target_kind: DeleteTargetKindV1,
    pub target_ids: Vec<String>,
    pub deleted_at_ms: String,
    /// `false` means the items are in the trash.
    pub permanent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SoloStoryTrashPreviewV1 {
    pub story_ids: Vec<String>,
    pub visibility_epoch: String,
    pub restore_generation: String,
}

// ============================================================================
// 3-Layer + 3-Tier Memory Domain DTOs (Append-Only MVCC)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShortTermKindV1 {
    Intent,
    Goal,
    Rule,
    Turn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShortTermStatusV1 {
    Active,
    Done,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WorldFactKindV1 {
    Event,
    Place,
    Item,
    Promise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WorldFactStatusV1 {
    Ongoing,
    Done,
    Cancelled,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BeliefSourceKindV1 {
    Witnessed,
    Heard,
    Inferred,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BeliefStatusV1 {
    Active,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CharacterMemoryStatusV1 {
    Active,
    Resolved,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MemoryItemKindV1 {
    ShortTermNote,
    Episode,
    WorldFact,
    CharacterBelief,
    CharacterMemory,
    Arc,
    ArcBlock,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertShortTermNoteInputV1 {
    pub story_id: String,
    pub kind: ShortTermKindV1,
    pub note_key: String,
    pub body: String,
    pub origin_seq: Option<String>,
    pub witness_ids: Option<Vec<String>>,
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortTermNoteV1 {
    pub id: String,
    pub story_id: String,
    pub kind: ShortTermKindV1,
    pub note_key: String,
    pub body: String,
    pub status: ShortTermStatusV1,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub origin_seq: String,
    pub created_rev: String,
    pub witness_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertWorldFactInputV1 {
    pub story_id: String,
    pub kind: WorldFactKindV1,
    pub fact_key: String,
    pub title: String,
    pub detail: String,
    pub status: Option<WorldFactStatusV1>,
    pub origin_seq: Option<String>,
    pub story_date: Option<String>,
    pub volatile: Option<bool>,
    pub witness_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldFactV1 {
    pub id: String,
    pub story_id: String,
    pub kind: WorldFactKindV1,
    pub fact_key: String,
    pub title: String,
    pub status: WorldFactStatusV1,
    pub detail: String,
    pub origin_seq: String,
    pub created_rev: String,
    pub story_date: String,
    pub volatile: bool,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub witness_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertBeliefInputV1 {
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    pub detail: String,
    pub source_kind: BeliefSourceKindV1,
    pub origin_fact_id: Option<String>,
    pub origin_seq: Option<String>,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterBeliefV1 {
    pub id: String,
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    pub detail: String,
    pub source_kind: BeliefSourceKindV1,
    pub origin_fact_id: Option<String>,
    pub origin_seq: String,
    pub created_rev: String,
    pub is_private: bool,
    pub status: BeliefStatusV1,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMemoryV1 {
    pub id: String,
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub origin_seq: String,
    pub created_rev: String,
    pub story_date: String,
    pub is_private: bool,
    pub status: CharacterMemoryStatusV1,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

/// Zero-leak projection emitted ONLY in multi-speaker `group_secret_filter = true` mode.
/// Physically omits `detail`, `source_kind`, `origin_fact_id`, and `origin_seq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SharedBeliefProjectionV1 {
    pub topic_key: String,
    pub value: String,
    pub speaker_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryQueryV1 {
    pub story_id: String,
    pub viewer_ids: Option<Vec<String>>,
    pub group_secret_filter: bool,
    pub include_inactive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySnapshotV1 {
    pub story_id: String,
    pub revision: String,
    pub short_term_notes: Vec<ShortTermNoteV1>,
    pub world_facts: Vec<WorldFactV1>,
    pub beliefs: Vec<CharacterBeliefV1>,
    pub shared_beliefs: Vec<SharedBeliefProjectionV1>,
    pub character_memories: Vec<CharacterMemoryV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum MemoryMutationActionV1 {
    Pin,
    Unpin,
    Suppress,
    Unsuppress,
    Edit { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MutateMemoryItemInputV1 {
    pub story_id: String,
    pub kind: MemoryItemKindV1,
    pub item_id: String,
    pub action: MemoryMutationActionV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryMutationResultV1 {
    pub story_id: String,
    pub kind: MemoryItemKindV1,
    pub new_item_id: String,
    pub created_rev: String,
    pub effective_status: String,
    pub pinned: bool,
    pub suppressed: bool,
    pub user_override: bool,
}

// ============================================================================
// Provider, Secret & Budget Domain DTOs
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKindV1 {
    Openai,
    Claude,
    Gemini,
    Vertex,
    Novelai,
    Fake,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertProviderProfileInputV1 {
    pub id: Option<String>,
    pub name: String,
    pub provider_kind: ProviderKindV1,
    pub base_url: Option<String>,
    pub default_model: String,
    pub max_context_tokens: u32,
    pub max_output_tokens: u32,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderApiKeyV1 {
    pub id: String,
    pub profile_id: String,
    pub label: String,
    pub is_active: bool,
    pub sort_order: i32,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderProfileV1 {
    pub id: String,
    pub name: String,
    pub provider_kind: ProviderKindV1,
    pub base_url: String,
    pub default_model: String,
    pub has_secret: bool,
    pub max_context_tokens: u32,
    pub max_output_tokens: u32,
    pub enabled: bool,
    pub created_at_ms: String,
    pub updated_at_ms: String,
    #[serde(default)]
    pub api_keys: Vec<ProviderApiKeyV1>,
    #[serde(default)]
    pub active_key_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatusV1 {
    pub profile_id: String,
    pub has_secret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetPolicyV1 {
    pub daily_limit_microusd: Option<String>,
    pub monthly_limit_microusd: Option<String>,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetBudgetPolicyInputV1 {
    pub daily_limit_microusd: Option<String>,
    pub monthly_limit_microusd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetSnapshotV1 {
    pub policy: BudgetPolicyV1,
    pub daily_spent_microusd: String,
    pub monthly_spent_microusd: String,
    pub reserved_microusd: String,
    pub unresolved_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextPlanInputV1 {
    pub max_context_tokens: u32,
    pub max_output_tokens: u32,
    pub static_system_tokens: u32,
    pub current_user_input_tokens: u32,
    pub pinned_memory_tokens: u32,
    pub active_short_term_tokens: u32,
    pub recent_k_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ContextPlanResultV1 {
    pub available_tokens: u32,
    pub mandatory_tokens: u32,
    pub bucket1_used_tokens: u32,
    pub bucket2_dynamic_budget: u32,
    pub bucket3_zone1_summary_budget: u32,
    pub bucket4_zone1_history_budget: u32,
    pub total_allocated_tokens: u32,
}
