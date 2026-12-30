use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhoneOwnerV1 {
    pub persona_id: String,
    /// The hidden story behind the phone. None until it was opened once.
    pub story_id: Option<String>,
    pub contacts: u32,
    pub rooms: u32,
    pub messages: u32,
    pub picture_bytes: String,
}

/// What could be read of what the model wrote. None is what it left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhoneProfileWordsV1 {
    pub status: Option<String>,
    pub note: Option<String>,
    pub song_title: Option<String>,
    pub song_artist: Option<String>,
}

/// How much a feed refresh added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PhoneFeedRefreshV1 {
    pub posts: u32,
    pub comments: u32,
    pub reactions: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ThreadExportFormatV1 {
    Txt,
    Md,
    Jsonl,
}
