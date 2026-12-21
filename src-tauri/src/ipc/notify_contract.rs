//! Notification & Disguise Mode (일코모드) v1 IPC wire contract.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NotifySoundModeV1 {
    #[default]
    Default,
    Mute,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyKindsV1 {
    pub reply: bool,
    pub proactive: bool,
    pub task: bool,
    pub failure: bool,
    pub sync: bool,
}

impl Default for NotifyKindsV1 {
    fn default() -> Self {
        Self {
            reply: true,
            proactive: true,
            task: true,
            failure: true,
            sync: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct QuietHoursV1 {
    pub enabled: bool,
    pub start: String,
    pub end: String,
}

impl Default for QuietHoursV1 {
    fn default() -> Self {
        Self {
            enabled: false,
            start: "23:00".to_owned(),
            end: "07:00".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifySettingsV1 {
    pub enabled: bool,
    /// Disguise mode (일코모드): hides character name, avatar, and RP message preview.
    pub disguise_mode: bool,
    /// Custom notification title used when disguise_mode is enabled (blank -> neutral default).
    pub disguise_title: String,
    /// Custom notification body used when disguise_mode is enabled (blank -> neutral default).
    pub disguise_body: String,
    /// Optional local image path used as notification icon when disguise_mode is enabled.
    pub disguise_icon_path: Option<String>,
    pub sound_mode: NotifySoundModeV1,
    pub kinds: NotifyKindsV1,
    pub quiet_hours: QuietHoursV1,
    /// UI language ("ko" or "en") used for neutral fallback labels.
    pub language: String,
}

impl Default for NotifySettingsV1 {
    fn default() -> Self {
        Self {
            enabled: true,
            disguise_mode: false,
            disguise_title: String::new(),
            disguise_body: String::new(),
            disguise_icon_path: None,
            sound_mode: NotifySoundModeV1::Default,
            kinds: NotifyKindsV1::default(),
            quiet_hours: QuietHoursV1::default(),
            language: "ko".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotifyFocusInputV1 {
    pub visible: bool,
    pub story_id: Option<String>,
    pub channel: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotifyPermissionStatusV1 {
    pub granted: bool,
    pub platform: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifyTestInputV1 {
    pub character_name: Option<String>,
    pub sample_message: Option<String>,
    pub character_avatar_path: Option<String>,
    pub story_id: Option<String>,
    pub channel: Option<String>,
    /// Optional override for disguise_mode during preview/test without mutating saved settings.
    pub disguise_mode_override: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotifyPreviewResultV1 {
    pub title: String,
    pub body: String,
    pub disguised: bool,
    pub circle_icon: bool,
    pub icon_path: Option<String>,
    pub silent: bool,
    pub dispatched: bool,
    pub platform: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NotifyOpenPayloadV1 {
    pub story_id: Option<String>,
    pub channel: Option<String>,
}
