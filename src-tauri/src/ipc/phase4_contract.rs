//! Frozen Phase 4 v1 3-Layer Memory Extraction, Witness-Isolated Tier 2/3 Compression,
//! S7/S8 Recall Preview & Used-Memory Provenance IPC wire contract.
//!
//! Reuses `crate::ipc::phase1_contract::CharacterMemoryV1` unchanged (zero Specta conflict).
//! All 64-bit integers cross IPC as decimal strings.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StartMemoryExtractInputV1 {
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub start_seq: Option<String>,
    pub end_seq: Option<String>,
    pub include_episode: bool,
    /// What the caller last saw of who may see what. Admission pins what holds then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StartMemoryCompressInputV1 {
    pub request_id: String,
    pub story_id: String,
    /// Optional channel scope (`None` = all channels on the story).
    pub channel: Option<String>,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub title_hint: Option<String>,
    /// What the caller last saw of who may see what. Admission pins what holds then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertCharacterMemoryInputV1 {
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub story_date: String,
    pub origin_seq: Option<String>,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySummaryItemV1 {
    pub id: String,
    /// `"episode"` or `"arc_block"`.
    pub kind: String,
    pub lineage_id: String,
    pub start_seq: String,
    pub end_seq: String,
    pub title: String,
    pub summary: String,
    pub story_date: String,
    pub witness_ids: Vec<String>,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryArcItemV1 {
    pub id: String,
    pub lineage_id: String,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub start_date: String,
    pub end_date: String,
    /// Strictly neutral `"Arc T{tier} #{start}-{end}"` (never leaks private partition content).
    pub title: String,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySummariesV1 {
    pub story_id: String,
    pub episodes: Vec<MemorySummaryItemV1>,
    pub arcs: Vec<MemoryArcItemV1>,
    pub arc_blocks: Vec<MemorySummaryItemV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UsedMemoryRefV1 {
    pub position: u32,
    pub memory_kind: String,
    pub memory_id: String,
    pub label: String,
    pub story_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryWatermarkV1 {
    pub story_id: String,
    pub channel: String,
    pub last_extracted_seq: String,
    pub last_compressed_seq: String,
    pub stale_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecallPreviewInputV1 {
    pub story_id: String,
    pub channel: String,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub group_secret_filter: bool,
    /// Optional request_id matching `StartGenerateInputV1.request_id` to exclude a persisted `user:{request_id}` event.
    pub request_id: Option<String>,
    /// Virtual current user input appended to the identical audience-filtered recent-turn ranking corpus.
    pub user_message_body: Option<String>,
    /// Optional explicit Bucket 1 remaining budget (short-term notes).
    pub short_term_budget_tokens: Option<u32>,
    /// Optional explicit Bucket 2 dynamic memory budget.
    pub recalled_budget_tokens: Option<u32>,
    /// Optional profile_id used to derive exact `plan_four_buckets` budgets when explicit budgets are omitted.
    pub profile_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecallPreviewV1 {
    pub story_id: String,
    pub effective_clock_at_ms: String,
    pub short_term_budget_tokens: u32,
    pub recalled_budget_tokens: u32,
    pub formatted_block: String,
    pub estimated_tokens: u32,
    pub used_memories: Vec<UsedMemoryRefV1>,
}

/// JSON payload serialized into `TaskRecordV1.resultText` upon `memory_extract_v1` completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryExtractOutcomePayloadV1 {
    pub story_id: String,
    pub channel: String,
    pub start_seq: String,
    pub end_seq: String,
    pub written_short_term: u32,
    pub written_world_facts: u32,
    pub written_beliefs: u32,
    pub written_character_memories: u32,
    pub written_episode: bool,
    pub skipped_user_overrides: u32,
    pub skipped_older_writes: u32,
    pub dropped_invalid_owner: u32,
    /// Parts of the answer that could not be used.
    pub dropped_items: u32,
    pub settled_microusd: String,
}

/// JSON payload serialized into `TaskRecordV1.resultText` upon `memory_compress_v1` completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCompressOutcomePayloadV1 {
    pub story_id: String,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub created_blocks: u32,
    pub reused_blocks: u32,
    pub settled_microusd: String,
}
