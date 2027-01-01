use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantSessionV1 {
    pub session_id: String,
    pub story_id: String,
}

#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum StoryAssistantEvidenceKindV1 {
    Scene,
    Summary,
    WorldFact,
    ShortTermNote,
    CharacterBelief,
    CharacterMemory,
}

#[derive(Debug, Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum StoryAssistantCertaintyV1 {
    Fact,
    CharacterBelief,
    Inference,
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantEvidenceV1 {
    pub id: String,
    pub kind: StoryAssistantEvidenceKindV1,
    pub chapter_seq: String,
    pub chapter_title: String,
    pub seq: String,
    pub number: Option<u32>,
    pub end_seq: Option<String>,
    pub event_uid: Option<String>,
    pub event_rev: Option<String>,
    pub actor_id: Option<String>,
    pub speaker_name: Option<String>,
    pub owner_id: Option<String>,
    pub owner_name: Option<String>,
    pub story_date: Option<String>,
    pub text: String,
    pub estimated_tokens: u32,
    pub selected_by_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantSearchInputV1 {
    pub session_id: String,
    pub story_id: String,
    pub question: String,
    pub cutoff_seq: String,
    pub include_memories: bool,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantSearchResultV1 {
    pub search_id: String,
    pub session_id: String,
    pub story_id: String,
    pub story_title: String,
    pub branch_label: Option<String>,
    pub cutoff_seq: String,
    pub cutoff_number: Option<u32>,
    pub total_candidates: u32,
    pub items: Vec<StoryAssistantEvidenceV1>,
    pub default_preview: Option<StoryAssistantPreviewV1>,
    pub visibility_epoch: String,
    pub restore_generation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantPreviewInputV1 {
    pub session_id: String,
    pub search_id: String,
    pub story_id: String,
    pub selected_evidence_ids: Vec<String>,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    pub expected_visibility_epoch: String,
    pub expected_restore_generation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantPreviewV1 {
    pub preview_id: String,
    pub search_id: String,
    pub selected_evidence_ids: Vec<String>,
    pub selected_count: u32,
    pub max_excerpts: u32,
    pub estimated_input_tokens: u32,
    pub max_input_tokens: u32,
    pub effective_max_output_tokens: u32,
    pub resolved_profile_id: Option<String>,
    pub resolved_provider_kind: Option<String>,
    pub resolved_provider_target: Option<String>,
    pub resolved_credential_digest: Option<String>,
    pub resolved_model: Option<String>,
    pub model_label: Option<String>,
    pub canonical_prompt_digest: String,
    pub pricing_digest: String,
    pub estimated_microusd: Option<String>,
    pub price_unknown: bool,
    pub can_send: bool,
    pub block_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantStartInputV1 {
    pub request_id: String,
    pub session_id: String,
    pub search_id: String,
    pub preview_id: String,
    pub story_id: String,
    pub cutoff_seq: String,
    pub selected_evidence_ids: Vec<String>,
    pub expected_profile_id: String,
    pub expected_provider_kind: String,
    pub expected_provider_target: String,
    pub expected_credential_digest: String,
    pub expected_model: String,
    pub expected_canonical_prompt_digest: String,
    pub expected_pricing_digest: String,
    pub expected_estimated_microusd: String,
    pub expected_max_output_tokens: u32,
    pub expected_visibility_epoch: String,
    pub expected_restore_generation: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantSentenceV1 {
    pub text: String,
    pub certainty: StoryAssistantCertaintyV1,
    pub evidence_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all_fields = "camelCase", rename_all = "camelCase")]
pub enum StoryAssistantAnswerOutcomeV1 {
    Answered {
        sentences: Vec<StoryAssistantSentenceV1>,
        cited_evidence: Vec<StoryAssistantEvidenceV1>,
    },
    FallbackToSearch {
        reason: String,
    },
    DiscardedStale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryAssistantAnswerV1 {
    pub request_id: String,
    pub task_id: String,
    pub session_id: String,
    pub story_id: String,
    pub cutoff_seq: String,
    pub outcome: StoryAssistantAnswerOutcomeV1,
    pub settled_microusd: Option<String>,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}
