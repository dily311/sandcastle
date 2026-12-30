//! Frozen Phase 2 v1 vertical-slice generation & Vertex AI IPC wire contract.
//!
//! All 64-bit integers (`snapshotSeq`, `currentSeq`, `epoch`, `eventSeq`,
//! `settledMicrousd`, `createdAtMs`, `resolvedAtMs`) cross IPC as decimal strings.
//! Temperature uses fixed-point milli-units (`temperatureMilli`, 0..=2000) to avoid float drift.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ipc::phase1_contract::EventRecordV1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StartGenerateInputV1 {
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub user_message_literal: bool,
    pub user_message_body: Option<String>,
    pub user_actor_id: Option<String>,
    /// Where this happens. It stays with the message, the reply, and every retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    pub group_secret_filter: bool,
    /// Optional fixed-point temperature scaled by 1000 (e.g. 700 = 0.700; 0..=2000).
    pub temperature_milli: Option<u32>,
    pub thinking_level: Option<String>,
    /// Someone outside the scene tells it, instead of the speakers. Only in the scene.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narrator: Option<NarratorV1>,
    /// Hashes of pictures shown with the message. At most four.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<String>,
    /// What the caller last saw of who may see what. Admission pins what holds then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    /// The request that first sent the person's message. A retry keeps it, so the message is written once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_message_request_id: Option<String>,
    /// The stopped try this request tries again. Its group stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of_attempt_id: Option<String>,
    /// The person knows an earlier try of the group may already have been sent and paid for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledge_unresolved_dispatch: Option<bool>,
}

impl StartGenerateInputV1 {
    pub fn effective_user_message_request_id(&self) -> &str {
        self.user_message_request_id.as_deref().unwrap_or(&self.request_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NarratorViewV1 {
    /// Knows every channel, secret, and memory.
    Omniscient,
    /// Third person, inside one mind.
    Limited,
    /// Third person, only what shows on the outside.
    Observer,
    FirstPerson,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NarratorV1 {
    pub view: NarratorViewV1,
    /// Whose experience bounds what is known. The persona when absent. Unused by `omniscient`.
    pub focus_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HeldDraftStatusV1 {
    Pending,
    Committed,
    Discarded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HeldDraftV1 {
    pub id: String,
    pub attempt_id: String,
    pub story_id: String,
    pub channel: String,
    pub actor_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub content: String,
    pub conflict_reason: String,
    pub snapshot_seq: String,
    pub current_seq: String,
    pub status: HeldDraftStatusV1,
    pub created_at_ms: String,
    pub resolved_at_ms: Option<String>,
    #[serde(default)]
    pub action_mode: HeldDraftModeV1,
    /// The reply a held regeneration or continuation was for.
    pub target_event_seq: Option<String>,
    /// The try that was showing when a held continuation began.
    pub original_swipe_index: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HeldDraftModeV1 {
    #[default]
    Reply,
    Regenerate,
    Continue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HeldDraftActionV1 {
    CommitAnyway,
    /// Shows again the try the continuation was written for, then continues it.
    SwitchToOriginalSwipeAndContinue,
    /// Keeps a held regeneration or continuation as a reply of its own.
    CommitAsNewReply,
    Discard,
}

/// A paid ghostwrite or `/gen` text that has not reached the writing box yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PendingDraftV1 {
    pub request_id: String,
    pub task_id: String,
    pub story_id: String,
    pub channel: String,
    pub text: String,
    pub settled_microusd: String,
    pub created_at_ms: String,
}

/// A stopped reply that may still be kept, however old its task is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EligiblePartialReplyV1 {
    pub attempt_id: String,
    pub task_id: String,
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    /// `reply`, `regenerate` or `continue`.
    pub mode: String,
    pub text: String,
    pub target_event_seq: Option<String>,
    pub created_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AcceptPartialReplyResultV1 {
    pub event: EventRecordV1,
    /// The task's result as if it had finished with these words.
    pub result_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ResolveHeldDraftResultV1 {
    pub draft: HeldDraftV1,
    pub committed_event: Option<EventRecordV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CacheDiagnosticV1 {
    pub id: String,
    pub story_id: String,
    pub epoch: String,
    pub prefix_hash: String,
    pub prefix_tokens: u32,
    pub dynamic_tokens: u32,
    pub actual_cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub break_reason: Option<String>,
    /// The whole prompt as the provider counted it, cached part included.
    #[serde(default)]
    pub input_tokens: Option<u32>,
    pub created_at_ms: String,
}

/// JSON payload serialized into `TaskRecordV1.resultText` upon `generate_v1` completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum GenerateOutcomePayloadV1 {
    #[serde(rename_all = "camelCase")]
    Committed {
        event_uid: String,
        event_seq: String,
        settled_microusd: String,
        prefix_hash: String,
    },
    #[serde(rename_all = "camelCase")]
    HeldDraft {
        draft_id: String,
        conflict_reason: String,
        settled_microusd: String,
        prefix_hash: String,
    },
}
