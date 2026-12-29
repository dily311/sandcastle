//! Only local Tauri commands expose these device-owned types.
pub use crate::app_settings::MusicSettingsV1;
pub use crate::music::{
    MusicFolderKindV1, MusicFolderV1, MusicLibraryV1, MusicPlaylistV1, MusicSourceV1, MusicStreamFailureV1, MusicStreamTokenStatusV1, MusicTrackV1,
    MusicYtActionV1, MusicYtBoundsV1, MusicYtControlInputV1, MusicYtOpenInputV1, MusicYtStateEventV1,
};
