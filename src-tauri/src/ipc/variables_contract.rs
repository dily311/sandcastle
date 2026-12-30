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
    /// Whether the person as played now would know it. False for values a game keeps to itself.
    pub known_to_player: bool,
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
    pub ordinal: u32,
    pub source: VariableStepSourceV1,
    pub actor_name: Option<String>,
    pub excerpt: Option<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VariableStepSourceV1 {
    Message,
    Manual,
    Script,
    RegexBridge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PanelDiagnosticSeverityV1 {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PanelDiagnosticV1 {
    pub code: String,
    pub severity: PanelDiagnosticSeverityV1,
    pub start_byte: u32,
    pub end_byte: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatusPanelPreviewV1 {
    pub html: String,
    pub diagnostics: Vec<PanelDiagnosticV1>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RegexBridgeEligibilityV1 {
    Automatic,
    ReviewRequired,
    TemplateOnly,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RegexBridgeWarningV1 {
    StrippedScript,
    InlineEventHandler,
    UnsupportedCbs,
    MacroModeRaw,
    WholeMatchRef,
    OutOfRangeCapture,
    NoCapturesFound,
    PromptOverlapHint,
    ExistingKeyCollision,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DetectedRegexStatusPanelV1 {
    pub item_id: String,
    pub script_index: u32,
    pub source_hash: String,
    pub name: String,
    pub eligibility: RegexBridgeEligibilityV1,
    pub variable_count: u32,
    pub already_converted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexBridgeSpanV1 {
    pub start_byte: u32,
    pub end_byte: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexBridgeSampleV1 {
    pub clean_body: String,
    pub effects: Vec<VariableValueV1>,
    pub removed_spans: Vec<RegexBridgeSpanV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexBridgePlanV1 {
    pub item_id: String,
    pub script_index: u32,
    pub source_hash: String,
    pub name: String,
    pub markdown_only: bool,
    pub prompt_only: bool,
    pub eligibility: RegexBridgeEligibilityV1,
    pub warnings: Vec<RegexBridgeWarningV1>,
    pub panel_json: String,
    pub sample: Option<RegexBridgeSampleV1>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RegexConvertModeV1 {
    Bridge,
    Pure,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexConvertInputV1 {
    pub source_item_id: String,
    pub script_index: u32,
    pub conversion_id: String,
    pub expected_source_hash: String,
    pub mode: RegexConvertModeV1,
    pub panel_json: String,
    pub disable_original: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexConvertResultV1 {
    pub panel_item_id: String,
    pub source_item_id: String,
    pub script_index: u32,
    pub conversion_id: String,
}
