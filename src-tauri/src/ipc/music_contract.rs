//! Only local Tauri commands expose these device-owned types, except what plays in a story.
pub use crate::app_settings::MusicSettingsV1;
pub use crate::music::{
    MusicFolderKindV1, MusicFolderV1, MusicLibraryV1, MusicPlaylistV1, MusicSourceV1, MusicStreamFailureV1, MusicStreamTokenStatusV1, MusicTrackV1,
    MusicYtActionV1, MusicYtBoundsV1, MusicYtControlInputV1, MusicYtOpenInputV1, MusicYtStateEventV1,
};
use crate::story_bgm::{ActiveBgm, ResolvedBgm, StoryBgmFallback};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StoryActiveBgmKindV1 {
    /// The story has no music, it is off, or its setting is not valid.
    Disabled,
    /// Nothing was asked for and there is no default.
    None,
    /// The scene asked for silence.
    Stop,
    Default,
    Cue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum StoryBgmFallbackV1 {
    Youtube {
        video_id: String,
        start_seconds: Option<u32>,
        title: String,
    },
    Local {
        file_name: String,
        title: String,
    },
}

impl From<StoryBgmFallback> for StoryBgmFallbackV1 {
    fn from(f: StoryBgmFallback) -> Self {
        match f {
            StoryBgmFallback::Youtube {
                video_id,
                start_seconds,
                title,
            } => Self::Youtube {
                video_id,
                start_seconds,
                title,
            },
            StoryBgmFallback::Local { file_name, title } => Self::Local { file_name, title },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryActiveBgmResultV1 {
    pub kind: StoryActiveBgmKindV1,
    /// The cue as the story names it.
    pub label: Option<String>,
    pub normalized_label: Option<String>,
    pub track_id: Option<String>,
    pub playlist_id: Option<String>,
    pub fallback: Option<StoryBgmFallbackV1>,
    pub last_scene_uid: Option<String>,
    pub last_scene_rev: Option<String>,
    pub visibility_epoch: String,
    pub restore_generation: String,
}

impl From<ActiveBgm> for StoryActiveBgmResultV1 {
    fn from(active: ActiveBgm) -> Self {
        let mut out = Self {
            kind: StoryActiveBgmKindV1::Disabled,
            label: None,
            normalized_label: None,
            track_id: None,
            playlist_id: None,
            fallback: None,
            last_scene_uid: None,
            last_scene_rev: None,
            visibility_epoch: active.visibility_epoch.to_string(),
            restore_generation: active.restore_generation.to_string(),
        };
        if let Some((uid, rev)) = active.last_scene {
            out.last_scene_uid = Some(uid);
            out.last_scene_rev = Some(rev.to_string());
        }
        match active.resolved {
            ResolvedBgm::Disabled => {}
            ResolvedBgm::None => out.kind = StoryActiveBgmKindV1::None,
            ResolvedBgm::Stop => out.kind = StoryActiveBgmKindV1::Stop,
            ResolvedBgm::Default {
                track_id,
                playlist_id,
                fallback,
            } => {
                out.kind = StoryActiveBgmKindV1::Default;
                out.track_id = track_id;
                out.playlist_id = playlist_id;
                out.fallback = fallback.map(Into::into);
            }
            ResolvedBgm::Cue(cue) => {
                out.kind = StoryActiveBgmKindV1::Cue;
                out.normalized_label = tavern::normalize_bgm_label(&cue.label);
                out.label = Some(cue.label);
                out.track_id = cue.track_id;
                out.fallback = cue.fallback.map(Into::into);
            }
        }
        out
    }
}
