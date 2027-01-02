//! IPC wire contracts for Stage 1 & Stage 2 backend completeness:
//! - Missing entity CRUD (person/story/profile/thread/routine/annotation/era)
//! - Timeline cursor pagination & event swipe listing
//! - Explicit delayed-reply scheduling (blocks proactive until delivered/cancelled)
//! - Extended generation modes (Regenerate swipe, Continue, Ghostwrite, Utility /gen)
//! - Google Drive OAuth2 PKCE login flow
//! - SillyTavern `.jsonl` chat log import/export & typed avatar/background assets
//! - Slash command catalog & execution

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ipc::NarratorV1;

use super::{
    contract::TaskSubmitResultV1,
    phase1_contract::{EventRecordV1, StoryRecordV1},
};

// ---------------------------------------------------------------------------
// 1. Missing CRUD & Asset Metadata Contracts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePersonInputV1 {
    pub id: String,
    pub name: Option<String>,
    pub card_json: Option<String>,
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStoryInputV1 {
    pub id: String,
    pub title: Option<String>,
    pub persona_id: Option<String>,
    pub clear_persona: Option<bool>,
    pub meta_json: Option<String>,
    /// An object with the fields that change. The others stay as they are now, and null takes one out.
    pub meta_patch_json: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeleteProfileResultV1 {
    pub deleted: bool,
    pub disabled_due_to_history: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExpressionAssetV1 {
    pub label: String,
    pub blob_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EntityAssetsInputV1 {
    pub target_id: String,
    pub avatar_blob_sha256: Option<String>,
    pub background_blob_sha256: Option<String>,
    pub expressions: Option<Vec<ExpressionAssetV1>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MarkThreadReadInputV1 {
    pub story_id: String,
    pub thread_id: String,
    pub viewer_id: String,
    pub last_read_seq: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAnnotationInputV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub annotation_id: String,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeleteRoutineInputV1 {
    pub story_id: String,
    pub routine_id: String,
}

// ---------------------------------------------------------------------------
// 2. Timeline Cursor Pagination & Event Swipes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePageInputV1 {
    pub story_id: String,
    pub channel: Option<String>,
    pub viewer_ids: Option<Vec<String>>,
    pub before_seq: Option<String>,
    pub after_seq: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePageV1 {
    pub story: StoryRecordV1,
    pub database_id: String,
    pub revision: String,
    pub events: Vec<EventRecordV1>,
    pub has_more: bool,
    pub next_before_seq: Option<String>,
    pub next_after_seq: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EventSwipeV1 {
    pub swipe_index: u32,
    pub body: String,
    pub is_active: bool,
    pub created_at_ms: String,
}

// ---------------------------------------------------------------------------
// 3. Explicit Delayed Reply Scheduling (Suppresses Proactive Until Delivered)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleDelayedReplyInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub profile_id: String,
    pub model_override: Option<String>,
    /// Target wall-clock epoch milliseconds (e.g. next 00:00).
    pub real_due_at_ms: String,
}

// ---------------------------------------------------------------------------
// 4. Extended Generation Modes (Regenerate / Continue / Ghostwrite / Utility)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GenerateActionModeV1 {
    #[serde(rename_all = "camelCase")]
    Regenerate { target_event_seq: String },
    #[serde(rename_all = "camelCase")]
    Continue { target_event_seq: String },
    #[serde(rename_all = "camelCase")]
    Ghostwrite { hint: Option<String> },
    #[serde(rename_all = "camelCase")]
    UtilityGen { prompt: String, raw: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GenerateActionInputV1 {
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub group_secret_filter: bool,
    pub temperature_milli: Option<u32>,
    pub thinking_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narrator: Option<NarratorV1>,
    pub action: GenerateActionModeV1,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    /// The stopped try this request tries again. Its group stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of_attempt_id: Option<String>,
    /// The person knows an earlier try of the group may already have been sent and paid for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledge_unresolved_dispatch: Option<bool>,
}

/// JSON payload serialized into `TaskRecordV1.resultText` upon `generate_action_v1` completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum GenerateActionOutcomePayloadV1 {
    #[serde(rename_all = "camelCase")]
    SwipeAppended {
        event_uid: String,
        event_seq: String,
        swipe_index: u32,
        settled_microusd: String,
    },
    #[serde(rename_all = "camelCase")]
    Continued {
        event_uid: String,
        event_seq: String,
        appended_chars: u32,
        settled_microusd: String,
    },
    #[serde(rename_all = "camelCase")]
    Draft {
        text: String,
        settled_microusd: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        story_id: Option<String>,
    },
    /// Paid for, but the story changed meanwhile. It waits for the person.
    #[serde(rename_all = "camelCase")]
    Held {
        draft_id: String,
        conflict_reason: String,
        settled_microusd: String,
    },
}

// ---------------------------------------------------------------------------
// 5. Google Drive OAuth2 PKCE Flow
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncOAuthStartInputV1 {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
    pub login_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncOAuthStartResultV1 {
    pub session_id: String,
    pub auth_url: String,
    pub state: String,
    pub redirect_uri: String,
    pub loopback_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncOAuthCompleteInputV1 {
    pub session_id: String,
    pub code: Option<String>,
    pub state: Option<String>,
    pub timeout_secs: Option<u32>,
}

// ---------------------------------------------------------------------------
// 6. SillyTavern Chat Log (`.jsonl`) Import / Export
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportChatJsonlInputV1 {
    pub payload_base64: String,
    pub story_id: Option<String>,
    pub title: Option<String>,
    pub persona_id: Option<String>,
    pub character_id: Option<String>,
    pub channel: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernChatImportPreviewV1 {
    pub fingerprint: String,
    pub matches: Vec<super::phase3_contract::TavernImportConflictV1>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernChatReplaceInputV1 {
    pub input: TavernImportChatJsonlInputV1,
    pub fingerprint: String,
    pub target: super::phase3_contract::TavernImportConflictV1,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportChatJsonlResultV1 {
    pub story_id: String,
    pub imported_events: u32,
    pub imported_swipes: u32,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernExportChatJsonlInputV1 {
    pub story_id: String,
    pub channel: Option<String>,
    pub viewer_ids: Option<Vec<String>>,
}

// ---------------------------------------------------------------------------
// 7. Slash Command Catalog & Execution
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SlashCommandSpecV1 {
    pub name: String,
    pub aliases: Vec<String>,
    pub usage: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SlashExecuteInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_op_id: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub input: String,
    pub actor_id: Option<String>,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    /// Kept by the caller across a resend, so a generating command is submitted once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The stopped try this request tries again. Its group stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_of_attempt_id: Option<String>,
    /// The person knows an earlier try of the group may already have been sent and paid for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acknowledge_unresolved_dispatch: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SlashExecuteResultV1 {
    pub command: String,
    pub handled: bool,
    pub message: String,
    pub created_event: Option<EventRecordV1>,
    pub submitted_task: Option<TaskSubmitResultV1>,
    pub data_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DataResetResultV1 {
    /// `false` where the app can only close, so the user has to open it again.
    pub restarting: bool,
}
