use super::{
    music_contract::*,
    phase1_commands::{error, invalid, ready, required, track},
    IpcErrorV1,
};
use crate::{app_settings::AppSettingsPatchV1, music, AppState};
use tauri::State;

async fn run<T: Send + 'static>(state: &AppState, task: impl FnOnce(&music::MusicService) -> music::Result<T> + Send + 'static) -> Result<T, IpcErrorV1> {
    if state.lifecycle.is_draining_or_authorized() {
        return Err(error("STORY_STORE_UNAVAILABLE"));
    }
    let service = state.music.clone();
    tokio::task::spawn_blocking(move || task(&service))
        .await
        .map_err(|_| error("MUSIC_IO_ERROR"))?
        .map_err(error)
}

/// What should play in the story now, worked out from all of its scene.
#[tauri::command]
#[specta::specta]
pub async fn story_active_bgm_v1(state: State<'_, AppState>, input: StoryActiveBgmInputV1) -> Result<StoryActiveBgmResultV1, IpcErrorV1> {
    let story = required(input.story_id)?;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let anchor = input.anchor.map(StoryBgmAnchorV1::read).transpose()?;
    let (playing, preview) = (input.game_enabled, super::phase1_commands::normalize_optional_id(input.preview_place));
    let key = story.clone();
    let active = ready(&state)?
        .db
        .execute_read(move |tx| {
            if playing {
                crate::story_bgm::resolve_game_bgm(tx, &key, fence, anchor.as_ref(), preview.as_deref())
            } else {
                crate::story_bgm::resolve_active_bgm(tx, &key, fence)
            }
        })
        .await
        .map_err(|e| track(&state, e))?;
    if active.invalid {
        state
            .lifecycle
            .logger
            .warn("story_bgm", format!("story {story} has a bgm setting that is not valid; music stays off"));
    }
    Ok(active.into())
}

#[tauri::command]
#[specta::specta]
pub async fn music_library_get_v1(state: State<'_, AppState>) -> Result<MusicLibraryV1, IpcErrorV1> {
    run(&state, move |m| m.get()).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_settings_get_v1(state: State<'_, AppState>) -> Result<MusicSettingsV1, IpcErrorV1> {
    Ok(state.settings.get().music)
}

#[tauri::command]
#[specta::specta]
pub async fn music_settings_set_v1(state: State<'_, AppState>, music: MusicSettingsV1) -> Result<MusicSettingsV1, IpcErrorV1> {
    state
        .yt_bridge
        .update(
            &state.settings,
            AppSettingsPatchV1 {
                music: Some(music),
                ..Default::default()
            },
        )
        .await
        .map(|s| s.music)
        .map_err(error)
}

#[tauri::command]
#[specta::specta]
pub async fn music_pick_folder_v1(state: State<'_, AppState>, recursive: bool) -> Result<Option<MusicFolderV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        let Some(path) = crate::music_picker_win::pick(true).await.map_err(error)?.pop() else {
            return Ok(None);
        };
        run(&state, move |m| m.add_folder(path, recursive).map(Some)).await
    }
    #[cfg(target_os = "android")]
    {
        run(&state, move |m| {
            let Some((uri, name)) = crate::android_bridge::pick(true)?.pop() else {
                return Ok(None);
            };
            m.register_folder(MusicFolderKindV1::AndroidSafTree, uri, &name, recursive).map(Some)
        })
        .await
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        let _ = (state, recursive);
        Err(error("MUSIC_PLATFORM_UNSUPPORTED"))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn music_pick_files_v1(state: State<'_, AppState>) -> Result<Vec<MusicTrackV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        let paths = crate::music_picker_win::pick(false).await.map_err(error)?;
        if paths.is_empty() {
            return Ok(vec![]);
        }
        run(&state, move |m| m.add_local(paths)).await
    }
    #[cfg(target_os = "android")]
    {
        run(&state, move |m| m.add_saf(crate::android_bridge::pick(false)?)).await
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        let _ = state;
        Err(error("MUSIC_PLATFORM_UNSUPPORTED"))
    }
}

/// An explicit OS picker is the only entry point for copying BGM audio into this device's catalog.
#[tauri::command]
#[specta::specta]
pub async fn music_bgm_pick_files_v1(state: State<'_, AppState>) -> Result<Vec<MusicTrackV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        let paths = crate::music_picker_win::pick(false).await.map_err(error)?;
        run(&state, move |m| m.import_bgm_files(paths)).await
    }
    #[cfg(target_os = "android")]
    {
        run(&state, move |m| m.import_bgm_saf(crate::android_bridge::pick(false)?)).await
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        let _ = state;
        Err(error("MUSIC_PLATFORM_UNSUPPORTED"))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn music_bgm_adopt_v1(state: State<'_, AppState>, track_ids: Vec<String>, playlist_ids: Vec<String>) -> Result<MusicLibraryV1, IpcErrorV1> {
    run(&state, move |m| m.adopt_bgm(track_ids, playlist_ids)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_bgm_playlist_upsert_v1(
    state: State<'_, AppState>,
    playlist_id: Option<String>,
    name: String,
    track_ids: Vec<String>,
) -> Result<MusicPlaylistV1, IpcErrorV1> {
    run(&state, move |m| m.bgm_playlist(playlist_id, name, track_ids)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_folder_remove_v1(state: State<'_, AppState>, folder_id: String) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.remove_folder(&folder_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_folder_rescan_v1(state: State<'_, AppState>, folder_id: String) -> Result<MusicLibraryV1, IpcErrorV1> {
    run(&state, move |m| m.rescan(&folder_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_folder_scan_cancel_v1(state: State<'_, AppState>, folder_id: String) -> Result<(), IpcErrorV1> {
    state.music.cancel(&folder_id);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn music_track_add_local_v1(state: State<'_, AppState>, path: String) -> Result<MusicTrackV1, IpcErrorV1> {
    run(&state, move |m| m.add_local(vec![path])?.pop().ok_or("MUSIC_NOT_FOUND")).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_track_add_youtube_v1(state: State<'_, AppState>, url: String, title: Option<String>) -> Result<MusicTrackV1, IpcErrorV1> {
    run(&state, move |m| m.add_youtube(url, title)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_track_update_v1(
    state: State<'_, AppState>,
    track_id: String,
    title: String,
    artist: String,
    album: String,
    tags: Vec<String>,
) -> Result<MusicTrackV1, IpcErrorV1> {
    run(&state, move |m| m.update_track(&track_id, title, artist, album, tags)).await
}

/// Reads names and albums out of some of the files that were not asked yet. Asked again until none is left.
#[tauri::command]
#[specta::specta]
pub async fn music_tags_read_v1(state: State<'_, AppState>) -> Result<MusicLibraryV1, IpcErrorV1> {
    run(&state, move |m| m.read_tags()).await
}

/// The album picture of a file as a JPEG in base64, or nothing when it has none.
#[tauri::command]
#[specta::specta]
pub async fn music_track_art_v1(state: State<'_, AppState>, track_id: String, large: bool) -> Result<Option<String>, IpcErrorV1> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    run(&state, move |m| Ok(m.art(&track_id, large)?.map(|jpeg| STANDARD.encode(jpeg)))).await
}

/// Another picture for a track, or another part of its own. Nothing goes back to what the file has.
#[tauri::command]
#[specta::specta]
pub async fn music_track_art_set_v1(state: State<'_, AppState>, track_id: String, art: Option<MusicArtV1>) -> Result<MusicTrackV1, IpcErrorV1> {
    run(&state, move |m| m.set_art(&track_id, art)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_reveal_track_v1(state: State<'_, AppState>, track_id: String) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.reveal_track(&track_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_track_remove_v1(state: State<'_, AppState>, track_id: String) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.remove_track(&track_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_playlist_upsert_v1(
    state: State<'_, AppState>,
    playlist_id: Option<String>,
    name: String,
    track_ids: Vec<String>,
) -> Result<MusicPlaylistV1, IpcErrorV1> {
    run(&state, move |m| m.playlist(playlist_id, name, track_ids)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_playlist_remove_v1(state: State<'_, AppState>, playlist_id: String) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.remove_playlist(&playlist_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_cue_override_set_v1(
    state: State<'_, AppState>,
    db_id: String,
    story_id: String,
    label: String,
    track_id: Option<String>,
) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.set_override(&db_id, &story_id, Some(&label), track_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_default_override_set_v1(state: State<'_, AppState>, db_id: String, story_id: String, track_id: Option<String>) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.set_override(&db_id, &story_id, None, track_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_prune_missing_v1(state: State<'_, AppState>) -> Result<(), IpcErrorV1> {
    run(&state, move |m| m.prune()).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_stream_token_v1(state: State<'_, AppState>, track_id: String) -> Result<String, IpcErrorV1> {
    run(&state, move |m| m.issue(track_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn music_stream_token_check_v1(state: State<'_, AppState>, token: String) -> Result<MusicStreamTokenStatusV1, IpcErrorV1> {
    Ok(state.music.check_token(&token))
}

#[tauri::command]
#[specta::specta]
pub async fn music_stream_token_revoke_v1(state: State<'_, AppState>, token: String) -> Result<(), IpcErrorV1> {
    state.music.revoke(&token);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn music_yt_bridge_url_v1(state: State<'_, AppState>, app: tauri::AppHandle) -> Result<String, IpcErrorV1> {
    use tauri::Manager;
    let url = app.get_webview_window("main").ok_or_else(invalid)?.url().map_err(|_| invalid())?;
    let parent = url
        .as_str()
        .split_once("://")
        .map(|(scheme, rest)| format!("{scheme}://{}", rest.split(['/', '?', '#']).next().unwrap_or_default()))
        .ok_or_else(invalid)?;
    state.yt_bridge.url(&state.settings, &state.lifecycle, &parent).await.map_err(error)
}

#[tauri::command]
#[specta::specta]
pub async fn music_yt_open_v1(state: State<'_, AppState>, input: MusicYtOpenInputV1) -> Result<(), IpcErrorV1> {
    if !input.valid() {
        return Err(invalid());
    }
    state
        .yt_bridge
        .control(&state, "open", serde_json::to_value(input).map_err(|_| invalid())?)
        .await
        .map_err(error)
}

#[tauri::command]
#[specta::specta]
pub async fn music_yt_control_v1(state: State<'_, AppState>, input: MusicYtControlInputV1) -> Result<(), IpcErrorV1> {
    if !input.valid() {
        return Err(invalid());
    }
    state
        .yt_bridge
        .control(&state, "control", serde_json::to_value(input).map_err(|_| invalid())?)
        .await
        .map_err(error)
}

#[tauri::command]
#[specta::specta]
pub async fn music_yt_close_v1(state: State<'_, AppState>, play_gen: Option<u32>) -> Result<(), IpcErrorV1> {
    state.yt_bridge.control(&state, "close", serde_json::json!(play_gen)).await.map_err(error)
}

#[tauri::command]
#[specta::specta]
pub async fn music_open_youtube_external_v1(video_id: String, start_seconds: Option<u32>) -> Result<(), IpcErrorV1> {
    #[cfg(windows)]
    {
        crate::music_picker_win::open_external(&video_id, start_seconds).map_err(error)
    }
    #[cfg(target_os = "android")]
    {
        crate::android_bridge::external(&music::external_url(&video_id, start_seconds).map_err(error)?).map_err(error)
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        music::external_url(&video_id, start_seconds).map_err(error)?;
        Err(error("MUSIC_PLATFORM_UNSUPPORTED"))
    }
}
