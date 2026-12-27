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
