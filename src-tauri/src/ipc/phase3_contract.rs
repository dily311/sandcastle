//! Frozen Phase 3 v1 Library, SillyTavern Import, Regex/Lint, Greeting Swipe & Prompt Preview IPC wire contract.
//!
//! All 64-bit integers (`createdAtMs`, `updatedAtMs`, `deletedAtMs`, `cacheEpoch`, `seq`, `estimatedMicrousd`)
//! cross IPC as decimal strings.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ipc::phase1_contract::{ContextPlanResultV1, CreateStoryInputV1, PersonRecordV1, ProviderKindV1};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LibraryKindV1 {
    Preset,
    Lorebook,
    Regex,
    QuickReply,
    StickerPack,
    Font,
    StatusPanel,
    StoryCard,
    Theme,
    /// A text the person keeps. `{ "text": "" }`
    Document,
    /// Commands the person runs by hand. `{ "code": "", "about": "" }`
    UserScript,
    /// Questions about one story, apart from it. `{ "talks": [{ "own": true, "text": "" }] }`
    AgentChat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LibraryScopeV1 {
    Global,
    Character,
    Story,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItemV1 {
    pub id: String,
    pub kind: LibraryKindV1,
    pub name: String,
    pub scope: LibraryScopeV1,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub data_json: String,
    pub raw_json: String,
    pub created_at_ms: String,
    pub updated_at_ms: String,
    pub deleted_at_ms: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertLibraryItemInputV1 {
    pub id: Option<String>,
    pub kind: LibraryKindV1,
    pub name: String,
    pub scope: LibraryScopeV1,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub data_json: String,
    pub raw_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportInputV1 {
    pub file_name: String,
    /// Base64-encoded PNG or JSON bytes (max 22 MiB Base64 / 16 MiB decoded).
    pub payload_base64: String,
    pub scope: Option<LibraryScopeV1>,
    pub scope_id: Option<String>,
    /// Explicitly selected active row from a previous preview.
    pub overwrite: Option<TavernImportConflictV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportConflictV1 {
    pub id: String,
    pub name: String,
    pub updated_at_ms: String,
    /// Only eligible chat targets contain a preview token. A missing token never authorizes replacement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_replace_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TavernDetectedKindV1 {
    Character,
    Preset,
    Lorebook,
    Regex,
    QuickReply,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportResultV1 {
    pub detected_kind: TavernDetectedKindV1,
    pub created_person: Option<PersonRecordV1>,
    pub created_items: Vec<LibraryItemV1>,
    pub alternate_greeting_count: u32,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BindStoryLibraryInputV1 {
    pub story_id: String,
    pub preset_id: Option<String>,
    pub lorebook_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryLibraryBindingV1 {
    pub story_id: String,
    pub preset_id: Option<String>,
    pub lorebook_ids: Vec<String>,
    pub fallback_preset_used: bool,
    pub cache_epoch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateStoryWithGreetingInputV1 {
    pub story: CreateStoryInputV1,
    pub character_id: String,
    pub audience_ids: Vec<String>,
    pub greeting_body: String,
    pub alternate_greetings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexPreviewInputV1 {
    pub story_id: Option<String>,
    pub character_name: String,
    pub user_name: String,
    /// One of `"user_input" | "ai_output" | "world_info" | "prompt"`.
    pub placement: String,
    /// One of `"prompt" | "stored"`.
    pub target: String,
    pub sample_text: String,
    pub apply_response_lint: bool,
    /// Tries this script alone, saved or not, instead of those in the library.
    pub script_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexPreviewResultV1 {
    pub output_text: String,
    pub applied_rule_count: u32,
    pub skipped_rule_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LoreIssueV1 {
    Invalid,
    Limit,
    Budget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SkippedLoreV1 {
    pub book: String,
    pub entry: String,
    pub reason: LoreIssueV1,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoreReportV1 {
    pub skipped: u32,
    pub examples: Vec<SkippedLoreV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptPreviewV1 {
    #[serde(default)]
    pub script_omissions: Vec<ScriptPromptOmissionV1>,
    #[serde(default)]
    pub script_notices: Vec<String>,
    pub story_id: String,
    pub provider_kind: ProviderKindV1,
    pub resolved_model: String,
    pub cache_epoch: String,
    pub prefix_hash: String,
    pub zone1_system: String,
    pub zone1_history_count: u32,
    pub zone2_dynamic_summary: String,
    pub triggered_constant_lore_count: u32,
    pub triggered_keyword_lore_count: u32,
    #[serde(default)]
    pub lore_report: LoreReportV1,
    #[serde(default)]
    pub last_lore_report: LoreReportV1,
    pub fallback_preset_used: bool,
    pub min_cache_tokens: u32,
    pub plan: ContextPlanResultV1,
    pub estimated_microusd: String,
    /// Everything that would be sent.
    pub input_tokens: u32,
    /// The part of `inputTokens` that is earlier messages.
    pub history_tokens: u32,
    pub history_messages: u32,
    pub max_output_tokens: u32,
    pub max_context_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScriptPromptOmissionV1 {
    pub script_id: String,
    pub reason: String,
    pub prompt_bytes: u32,
}
