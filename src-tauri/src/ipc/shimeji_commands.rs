use super::*;
#[cfg(windows)]
use crate::shimeji::{self, Edit};
use tauri::{AppHandle, State};

pub(crate) fn allowed(label: &str, command: &str) -> bool {
    match label {
        "main" => !matches!(command, "shimeji_widget_action_v1" | "music_widget_poll_v1" | "music_widget_action_v1"),
        "music-widget" => matches!(command, "music_widget_poll_v1" | "music_widget_action_v1"),
        "shimeji-widget" => matches!(command, "shimeji_widget_state_v1" | "shimeji_widget_asset_v1" | "shimeji_widget_action_v1"),
        _ => false,
    }
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_settings_get_v1(app: AppHandle, state: State<'_, AppState>) -> Result<ShimejiSettingsV1, IpcErrorV1> {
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
pub async fn shimeji_settings_set_v1(app: AppHandle, state: State<'_, AppState>, next: ShimejiSettingsV1) -> Result<ShimejiSettingsV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Save(Box::new(next))).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_recover_controls_v1(app: AppHandle, state: State<'_, AppState>) -> Result<ShimejiSettingsV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Recover).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_bring_to_primary_v1(app: AppHandle, state: State<'_, AppState>) -> Result<ShimejiSettingsV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::edit(&app, &state, Edit::Primary).await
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
pub async fn shimeji_widget_state_v1(app: AppHandle, state: State<'_, AppState>) -> Result<ShimejiWidgetViewV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::view(&app, &state).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_widget_asset_v1(app: AppHandle, state: State<'_, AppState>, asset_id: ShimejiAssetRefV1) -> Result<ShimejiAssetInfoV1, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::asset(&app, &state, asset_id).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_widget_action_v1(app: AppHandle, state: State<'_, AppState>, action: ShimejiWidgetActionV1) -> Result<bool, IpcErrorV1> {
    #[cfg(windows)]
    {
        shimeji::action(&app, &state, action).await
    }
    #[cfg(not(windows))]
    Err(phase1_commands::error("SHIMEJI_UNSUPPORTED"))
}

/// Only main may resolve the envelope to actual rooms, including after a choice.
#[tauri::command]
#[specta::specta]
#[cfg_attr(not(windows), allow(unused_variables))]
pub async fn shimeji_envelope_open_v1(state: State<'_, AppState>) -> Result<Vec<NotifyOpenPayloadV1>, IpcErrorV1> {
    #[cfg(windows)]
    {
        phase1_commands::ready(&state)?;
        Ok(shimeji::inbox::targets(&state).await)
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
            assert_eq!(allowed("shimeji-widget", name), name.starts_with("shimeji_widget_"));
        }
        assert!(!allowed("shimeji-widget", "blob_get_v1"));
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
