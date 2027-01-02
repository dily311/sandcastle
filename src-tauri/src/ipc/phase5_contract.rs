//! Frozen Phase 5 v1 Multi-Surface Channels, Era Skins, S2 Handoff, S9 ReadView,
//! and S4/S12 Routine & Proactive Scheduling IPC wire contract.
//!
//! All 64-bit integers cross IPC as decimal strings.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ipc::{contract::TaskSubmitResultV1, phase1_contract::EventRecordV1};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EraSkinV1 {
    Modern,
    HistoricalLetter,
    FantasyScroll,
    ScifiComm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceKindV1 {
    Dm,
    Group,
    Call,
    Board,
    Letter,
    Notice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetStoryEraInputV1 {
    pub story_id: String,
    pub era_skin: EraSkinV1,
    pub custom_labels_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryEraSettingsV1 {
    pub story_id: String,
    pub era_skin: EraSkinV1,
    pub custom_labels_json: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertThreadInputV1 {
    pub id: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub surface_kind: SurfaceKindV1,
    pub title: String,
    pub participant_ids: Vec<String>,
    pub muted: bool,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ThreadMessageV1 {
    pub seq: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryThreadV1 {
    pub id: String,
    pub story_id: String,
    pub channel: String,
    pub surface_kind: SurfaceKindV1,
    pub title: String,
    pub participant_ids: Vec<String>,
    pub muted: bool,
    /// Computed strictly for the requesting viewer from surviving viewer-visible winning events.
    pub unread_count: u32,
    pub last_read_seq: String,
    /// The newest message the viewer has.
    pub last_message: Option<ThreadMessageV1>,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SceneHandoffInputV1 {
    pub story_id: String,
    pub from_channel: String,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub target_place: Option<String>,
    pub summary_note: Option<String>,
    pub max_bridge_events: Option<u32>,
    /// `false` = 0-write, 0-call preview; `true` = writes neutral bridge transition event (still 0 LLM calls!).
    pub confirm: bool,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SceneHandoffResultV1 {
    pub confirmed: bool,
    pub from_channel: String,
    pub preview_events: Vec<EventRecordV1>,
    pub handoff_summary: String,
    pub bridge_event: Option<EventRecordV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewQueryV1 {
    pub story_id: String,
    pub viewer_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewItemV1 {
    pub event: EventRecordV1,
    pub render_style: String,
    pub chapter_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewChapterV1 {
    pub chapter_index: u32,
    pub title: String,
    pub story_date: String,
    pub start_seq: String,
    pub end_seq: String,
    pub items: Vec<ReadViewItemV1>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ReadAnnotationKindV1 {
    Highlight,
    Bookmark,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertReadAnnotationInputV1 {
    pub id: Option<String>,
    pub story_id: String,
    pub viewer_id: String,
    pub event_seq: String,
    pub kind: ReadAnnotationKindV1,
    pub start_offset: Option<u32>,
    pub end_offset: Option<u32>,
    pub color: Option<String>,
    pub note: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadAnnotationV1 {
    pub id: String,
    pub story_id: String,
    pub viewer_id: String,
    pub event_seq: String,
    pub kind: ReadAnnotationKindV1,
    pub start_offset: Option<u32>,
    pub end_offset: Option<u32>,
    pub color: String,
    pub note: String,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetReadProgressInputV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub last_read_seq: String,
    pub chapter_index: u32,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadProgressV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub last_read_seq: String,
    pub chapter_index: u32,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewSnapshotV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub era_skin: EraSkinV1,
    pub chapters: Vec<ReadViewChapterV1>,
    pub annotations: Vec<ReadAnnotationV1>,
    pub progress: Option<ReadProgressV1>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RoutineStatusV1 {
    Free,
    Busy,
    Sleep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertRoutineInputV1 {
    pub id: Option<String>,
    pub story_id: String,
    pub person_id: String,
    pub channel_scope: Option<String>,
    pub weekday_mask: u32,
    pub start_minute: u32,
    pub end_minute: u32,
    pub status: RoutineStatusV1,
    pub place: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterRoutineV1 {
    pub id: String,
    pub story_id: String,
    pub person_id: String,
    pub channel_scope: String,
    pub weekday_mask: u32,
    pub start_minute: u32,
    pub end_minute: u32,
    pub status: RoutineStatusV1,
    pub place: String,
    pub label: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetProactivePolicyInputV1 {
    pub story_id: String,
    pub enabled: bool,
    pub quiet_start_minute: u32,
    pub quiet_end_minute: u32,
    pub min_cooldown_ms: String,
    pub busy_debounce_ms: String,
    pub max_daily_proactive: u32,
    pub chattiness_milli: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactivePolicyV1 {
    pub story_id: String,
    pub enabled: bool,
    pub quiet_start_minute: u32,
    pub quiet_end_minute: u32,
    pub min_cooldown_ms: String,
    pub busy_debounce_ms: String,
    pub max_daily_proactive: u32,
    pub chattiness_milli: u32,
    /// Stopped after several failed calls in a row. Saving the policy lets it go on.
    #[serde(default)]
    pub failing: bool,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledEventKindV1 {
    ProactiveDm,
    IncomingCall,
    DelayedReply,
    LetterDelivery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledEventStatusV1 {
    Pending,
    Dispatched,
    Delivered,
    Cancelled,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledEventV1 {
    pub id: String,
    pub story_id: String,
    pub channel: String,
    pub kind: ScheduledEventKindV1,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub due_at_ms: String,
    pub real_due_at_ms: String,
    pub status: ScheduledEventStatusV1,
    pub trigger_reason: String,
    pub task_id: Option<String>,
    pub delivered_event_seq: Option<String>,
    pub nudge_count: u32,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProactiveEvalModeV1 {
    EvaluateProactive,
    BusyWake,
    PollDue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateProactiveInputV1 {
    pub story_id: String,
    pub mode: ProactiveEvalModeV1,
    pub channel: Option<String>,
    pub actor_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    pub kind: Option<ScheduledEventKindV1>,
    /// Rejected in production IPC (`VALIDATION_ERROR`); accepted ONLY in `#[cfg(test)]` tests.
    pub now_real_ms: Option<String>,
    /// Rejected in production IPC (`VALIDATION_ERROR`); accepted ONLY in `#[cfg(test)]` tests.
    pub deterministic_roll_milli: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveEvalResultV1 {
    pub decision: String,
    pub routine_status: RoutineStatusV1,
    pub scheduled_event: Option<ScheduledEventV1>,
    pub submitted_tasks: Vec<TaskSubmitResultV1>,
}

/// JSON payload serialized into `TaskRecordV1.resultText` upon `proactive_deliver_v1` completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveDeliverOutcomePayloadV1 {
    pub scheduled_event_id: String,
    pub story_id: String,
    pub channel: String,
    pub status: ScheduledEventStatusV1,
    pub delivered_event_seq: Option<String>,
    pub skip_reason: Option<String>,
    pub settled_microusd: String,
}
