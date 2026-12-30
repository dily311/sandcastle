//! Translation, speech, and pictures.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TranslateInputV1 {
    pub texts: Vec<String>,
    /// Defaults to the language in the settings.
    pub language: Option<String>,
    /// Pays again even when a translation is cached.
    pub refresh: bool,
    /// The story they are from, whose preset may have its own instructions.
    pub story_id: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeechInputV1 {
    pub text: String,
    /// Uses `voice` in this person's `metaJson`.
    pub person_id: Option<String>,
    pub voice: Option<String>,
    /// The story and room the words were said in. Speech of a room is only made for those who were there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpeechResultV1 {
    pub mime_type: String,
    pub data_base64: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImageGenerateInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    pub prompt: String,
    pub negative: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub seed: Option<u32>,
    /// With `after_seq`, also places the picture under that message.
    pub story_id: Option<String>,
    pub after_seq: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImageGenerateResultV1 {
    pub blob_sha256: String,
    pub mime_type: String,
    pub byte_len: u32,
    pub seed: u32,
    /// The `illustration` event, in channel `notice:illustrations`.
    pub event_seq: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AsideInputV1 {
    pub story_id: String,
    pub channel: String,
    pub request: String,
    /// In place of the utility prompt.
    pub system: Option<String>,
    /// Sends the latest entries along.
    pub with_story: bool,
    pub profile_id: String,
    pub model_override: Option<String>,
    /// What the caller last saw of who may see what. A change since stops the call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    /// The same request sent again gets the same words back, and is paid for once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}
