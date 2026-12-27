//! Story variables and status panels.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryVariableV1 {
    pub key: String,
    /// JSON text of a string, number, or boolean. `null` when unset.
    pub value_json: String,
    /// Whether a status panel defines it.
    pub defined: bool,
    /// The message that last changed it. Absent while the default applies.
    pub changed_seq: Option<String>,
    /// The value came from the model, or from something that did.
    pub tainted: bool,
    /// `story_public`, or `audience` when only the people of one room may know it.
    pub var_scope: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RenderedPanelV1 {
    pub item_id: String,
    pub name: String,
    /// The author's HTML with escaped values. Show it in a sandboxed frame.
    pub html: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryVariablesV1 {
    pub variables: Vec<StoryVariableV1>,
    pub panels: Vec<RenderedPanelV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VariableStepV1 {
    pub seq: String,
    pub at_ms: String,
    pub key: String,
    pub from_json: Option<String>,
    pub to_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VariableValueV1 {
    pub key: String,
    pub value_json: String,
}
