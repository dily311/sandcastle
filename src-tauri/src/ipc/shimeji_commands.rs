use super::*;
#[cfg(windows)]
use crate::shimeji::{self, Edit};
use tauri::{AppHandle, State, WebviewWindow};

pub(crate) fn allowed(label: &str, command: &str) -> bool {
    match label {
        "main" => !matches!(
            command,
            "shimeji_widget_state_v1" | "shimeji_widget_asset_v1" | "shimeji_widget_action_v1" | "music_widget_poll_v1" | "music_widget_action_v1"
        ),
        "music-widget" => matches!(command, "music_widget_poll_v1" | "music_widget_action_v1"),
        label if shimeji_slot(label).is_some() => matches!(command, "shimeji_widget_state_v1" | "shimeji_widget_asset_v1" | "shimeji_widget_action_v1"),
        _ => false,
    }
}

#[cfg(windows)]
fn widget_slot(window: &WebviewWindow) -> Result<u8, IpcErrorV1> {
    // The caller's injected WebView label, never a wire-supplied slot.
    shimeji_slot(window.label()).ok_or_else(|| phase1_commands::error("WINDOW_FORBIDDEN"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_settings_get_v1(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<ShimejiFriendV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Load).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_settings_set_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    slot: u8,
    next: ShimejiSettingsV1,
) -> Result<Vec<ShimejiFriendV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Save(slot, Box::new(next))).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_recover_controls_v1(app: AppHandle, state: State<'_, AppState>, slot: u8) -> Result<Vec<ShimejiFriendV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Recover(slot)).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_bring_to_primary_v1(app: AppHandle, state: State<'_, AppState>, slot: u8) -> Result<Vec<ShimejiFriendV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Primary(slot)).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_friend_add_v1(app: AppHandle, state: State<'_, AppState>, character_id: String) -> Result<Vec<ShimejiFriendV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(
            &app,
            &state,
            Edit::Add(if character_id.is_empty() {
                character_id
            } else {
                phase1_commands::required(character_id)?
            }),
        )
        .await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_friend_remove_v1(app: AppHandle, state: State<'_, AppState>, slot: u8) -> Result<Vec<ShimejiFriendV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Remove(slot)).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

/// The editor can preview only art already assigned to that friend.
#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_friend_asset_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    slot: u8,
    asset_id: ShimejiAssetRefV1,
) -> Result<ShimejiAssetInfoV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::asset(&app, &state, slot, asset_id).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_import_asset_v1(state: State<'_, AppState>, input: ShimejiImportAssetInputV1) -> Result<ShimejiAssetInfoV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        phase1_commands::ready(&state)?;
        shimeji::assets::import(&state.app_data_dir, input)
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_inspect_blob_v1(state: State<'_, AppState>, sha256: String) -> Result<ShimejiAssetInfoV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::assets::read(&state, ShimejiAssetRefV1::BlobRef { sha256 }).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_widget_state_v1(app: AppHandle, state: State<'_, AppState>, window: WebviewWindow) -> Result<ShimejiWidgetViewV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::view(&app, &state, widget_slot(&window)?).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_widget_asset_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    window: WebviewWindow,
    asset_id: ShimejiAssetRefV1,
) -> Result<ShimejiAssetInfoV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::asset(&app, &state, widget_slot(&window)?, asset_id).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_widget_action_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    window: WebviewWindow,
    action: ShimejiWidgetActionV1,
) -> Result<ShimejiWidgetActionResultV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::action(&app, &state, widget_slot(&window)?, action).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

/// Only main may resolve the envelope to actual rooms, including after a choice.
#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_envelope_open_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    slot: u8,
    character_id: String,
) -> Result<Vec<NotifyOpenPayloadV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        phase1_commands::ready(&state)?;
        shimeji::envelope(&app, &state, slot, &character_id).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shimeji_window_only_has_three_commands() {
        for name in link_core::policy::COMMANDS {
            if name.starts_with("shimeji_") {
                assert_eq!(
                    serde_json::to_string(&link_core::policy::classify_command(name).unwrap()).unwrap(),
                    "\"host_only\""
                );
            }
            for label in SHIMEJI_WINDOWS {
                assert_eq!(allowed(label, name), name.starts_with("shimeji_widget_"));
            }
        }
        for label in SHIMEJI_WINDOWS {
            let mut commands: Vec<_> = link_core::policy::COMMANDS.iter().copied().filter(|name| allowed(label, name)).collect();
            commands.sort_unstable();
            assert_eq!(commands, ["shimeji_widget_action_v1", "shimeji_widget_asset_v1", "shimeji_widget_state_v1"]);
            assert!(!allowed(label, "blob_get_v1"));
            assert!(!allowed(label, "shimeji_friend_asset_v1"));
        }
        assert!(!allowed("shimeji-widget-4", "shimeji_widget_state_v1"));
        assert!(!allowed("shimeji-widget", "shimeji_widget_state_v1"));
        assert!(!allowed("main", "shimeji_widget_asset_v1"));
        assert!(!allowed("main", "shimeji_widget_action_v1"));
        for name in link_core::policy::COMMANDS {
            assert_eq!(
                allowed("music-widget", name),
                matches!(*name, "music_widget_poll_v1" | "music_widget_action_v1")
            );
            if name.starts_with("music_widget_") {
                assert_eq!(
                    serde_json::to_string(&link_core::policy::classify_command(name).unwrap()).unwrap(),
                    "\"host_only\""
                );
            }
        }
    }
}
