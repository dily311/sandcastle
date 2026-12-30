//! Only local Tauri commands expose these device-owned types, except what plays in a story.
pub use crate::app_settings::MusicSettingsV1;
pub use crate::music::{
    MusicArtV1, MusicFolderKindV1, MusicFolderV1, MusicLibraryV1, MusicPlaylistV1, MusicSourceV1, MusicStreamFailureV1, MusicStreamTokenStatusV1, MusicTrackV1,
    MusicYtActionV1, MusicYtBoundsV1, MusicYtControlInputV1, MusicYtOpenInputV1, MusicYtStateEventV1,
};
use crate::story_bgm::{ActiveBgm, Anchor, ResolvedBgm, StoryBgmFallback};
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

/// Where someone reads in the scene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryBgmAnchorV1 {
    pub event_uid: String,
    pub seq: String,
    pub active_swipe: u32,
    /// SHA-256 of the body the place was in.
    pub text_hash: String,
    pub text_offset: u32,
}
impl StoryBgmAnchorV1 {
    pub(super) fn read(self) -> Result<Anchor, super::IpcErrorV1> {
        Ok(Anchor {
            seq: super::phase1_commands::decimal(self.seq)?,
            event_uid: self.event_uid,
            active_swipe: self.active_swipe,
            text_hash: self.text_hash,
            text_offset: self.text_offset,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryActiveBgmInputV1 {
    pub story_id: String,
    /// The end of the story when nothing is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<StoryBgmAnchorV1>,
    /// Off, only the words of the story decide, as before there were games.
    #[serde(default)]
    pub game_enabled: bool,
    /// A place that is looked at before anything happens there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_place: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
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
    /// A pick of the person holds for as long as this stays the same.
    pub bgm_context_fingerprint: String,
    /// False when the place that was asked about has changed, so that the app corrects its own.
    pub anchor_matched: bool,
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
            bgm_context_fingerprint: active.context,
            anchor_matched: active.anchor_matched,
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
