//! Story automation. All 64-bit integers cross IPC as decimal strings.
use script_core::{ScriptHook, ScriptRunStatus, StoryScriptData};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptListInputV1 {
    pub story_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptListV1 {
    pub scripts_paused: bool,
    pub scripts: Vec<UserScriptItemV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptItemV1 {
    pub id: String,
    pub story_id: String,
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub order_key: String,
    pub data: StoryScriptData,
    pub approved: bool,
    /// Approval must be granted locally for the current definition.
    pub needs_reapproval: bool,
    pub current_sha256: String,
    pub created_at_ms: String,
    pub updated_at_ms: String,
    pub last_run: Option<UserScriptRunV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptUpsertInputV1 {
    pub story_id: String,
    /// Null creates a new physical item. Updates preserve data.logicalId.
    pub script_id: Option<String>,
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub data: StoryScriptData,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptDeleteInputV1 {
    pub story_id: String,
    pub script_id: String,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptSetApprovalInputV1 {
    pub story_id: String,
    pub script_id: String,
    pub approve: bool,
    pub expected_sha256: String,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptSetStoryPauseInputV1 {
    pub story_id: String,
    pub paused: bool,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptListRunsInputV1 {
    pub story_id: String,
    pub channel: Option<String>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptRunV1 {
    pub id: String,
    pub story_id: String,
    pub script_id: String,
    pub logical_script_id: String,
    pub script_version: String,
    pub hook: ScriptHook,
    pub channel: String,
    pub trigger_key: Option<String>,
    pub cause_seq: Option<String>,
    pub status: ScriptRunStatus,
    pub duration_ms: String,
    pub summary_json: String,
    pub created_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SendUserMessageInputV1 {
    pub story_id: String,
    pub channel: String,
    pub kind: String,
    pub actor_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub body: String,
    pub literal_draft: bool,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub expected_visibility_epoch: String,
    pub expected_restore_generation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserScriptRunManualInputV1 {
    pub story_id: String,
    pub script_id: String,
    pub channel: String,
    pub expected_visibility_epoch: String,
    pub expected_restore_generation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserScriptTestRunInputV1 {
    pub story_id: String,
    pub hook: ScriptHook,
    pub channel: Option<String>,
    /// An editor buffer may replace the saved definition for this preview only.
    pub script_id: Option<String>,
    pub data: Option<StoryScriptData>,
    pub clock_at_ms: Option<String>,
    pub place: Option<String>,
    #[specta(type=Option<std::collections::BTreeMap<String,script_core::ScriptValue>>)]
    pub vars: Option<std::collections::BTreeMap<String, serde_json::Value>>,
    pub reply_text: Option<String>,
    pub seed: Option<String>,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScriptVariableDiffV1 {
    pub key: String,
    #[specta(type=Option<script_core::ScriptValue>)]
    pub before: Option<serde_json::Value>,
    #[specta(type=Option<script_core::ScriptValue>)]
    pub after: Option<serde_json::Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScriptResultV1 {
    pub script_id: String,
    pub status: ScriptRunStatus,
    pub reason: Option<String>,
    pub effects: Vec<script_core::ScriptEffect>,
    pub duration_ms: u32,
    pub prompt_bytes: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptExecutionV1 {
    pub results: Vec<ScriptResultV1>,
    pub variables: Vec<ScriptVariableDiffV1>,
    pub prompt_preview: String,
    pub prompt_bytes: u32,
    pub estimated_tokens: u32,
    pub duration_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InitialStoryScriptInputV1 {
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub data: StoryScriptData,
    #[serde(default)]
    pub approved_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserScriptBeforeSendInputV1 {
    pub story_id: String,
    pub channel: String,
    pub body: String,
    pub expected_visibility_epoch: String,
    pub expected_restore_generation: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BeforeSendDecisionV1 {
    Allow,
    Draft,
    CancelSend,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UserScriptBeforeSendResultV1 {
    pub decision: BeforeSendDecisionV1,
    pub draft_text: Option<String>,
    pub literal_draft: bool,
    pub cancel_reason: Option<String>,
    pub notices: Vec<String>,
    pub results: Vec<ScriptResultV1>,
}
