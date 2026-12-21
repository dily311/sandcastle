//! Tauri IPC commands for OS notifications & Disguise Mode (일코모드).

use tauri::{AppHandle, State};

use crate::{
    ipc::{
        IpcErrorV1, NotifyFocusInputV1, NotifyPermissionStatusV1, NotifyPreviewResultV1,
        NotifySettingsV1, NotifyTestInputV1,
    },
    notify, AppState,
};

#[tauri::command]
#[specta::specta]
pub fn notify_get_settings_v1(state: State<'_, AppState>) -> Result<NotifySettingsV1, IpcErrorV1> {
    Ok(state.notify.settings())
}

#[tauri::command]
#[specta::specta]
pub fn notify_set_settings_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    input: NotifySettingsV1,
) -> Result<NotifySettingsV1, IpcErrorV1> {
    let saved = state.notify.update_settings(input).map_err(|msg| IpcErrorV1 {
        code: "VALIDATION_ERROR".to_owned(),
        message: msg,
        retryable: false,
    })?;
    notify::sync_platform_settings(&app, &saved);
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub fn notify_set_focus_v1(
    state: State<'_, AppState>,
    input: NotifyFocusInputV1,
) -> Result<(), IpcErrorV1> {
    state.notify.set_focus(input);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn notify_request_permission_v1(
    app: AppHandle,
) -> Result<NotifyPermissionStatusV1, IpcErrorV1> {
    notify::check_or_request_permission(&app).map_err(|msg| IpcErrorV1 {
        code: "NOTIFY_PERMISSION_ERROR".to_owned(),
        message: msg,
        retryable: false,
    })
}

#[tauri::command]
#[specta::specta]
pub fn notify_send_test_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    input: NotifyTestInputV1,
) -> Result<NotifyPreviewResultV1, IpcErrorV1> {
    notify::send_test(&app, &state.notify, input).map_err(|msg| IpcErrorV1 {
        code: "NOTIFY_DISPATCH_ERROR".to_owned(),
        message: msg,
        retryable: false,
    })
}
