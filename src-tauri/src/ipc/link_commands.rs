use super::{contract::IpcErrorV1, link_contract::*, phase1_commands::ready};
use crate::AppState;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn device_link_status_v1(state: State<'_, AppState>) -> Result<LinkStatusV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.status().await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_start_host_v1(state: State<'_, AppState>, input: LinkStartHostV1) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.start(input).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_stop_host_v1(state: State<'_, AppState>) -> Result<(), IpcErrorV1> {
    state.device_link.stop().await;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_create_pairing_v1(state: State<'_, AppState>) -> Result<LinkPairingV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.create_pairing().await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_cancel_pairing_v1(state: State<'_, AppState>) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.cancel_pairing().await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_approve_browser_v1(state: State<'_, AppState>, request_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.decide_browser(&request_id, true).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_reject_browser_v1(state: State<'_, AppState>, request_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.decide_browser(&request_id, false).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_revoke_peer_v1(state: State<'_, AppState>, peer_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.revoke_peer(&peer_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_pair_qr_v1(state: State<'_, AppState>, qr_uri: String, client_name: String) -> Result<LinkRemoteHostV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.pair_with_qr(&qr_uri, client_name).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_pair_manual_v1(state: State<'_, AppState>, input: LinkManualPairV1) -> Result<LinkRemoteHostV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.pair_manual_spake2(input).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_forget_host_v1(state: State<'_, AppState>, host_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.forget_host(&host_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_ping_host_v1(state: State<'_, AppState>, host_id: String) -> Result<LinkPingV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.ping_saved_host(&host_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_transfer_status_v1(state: State<'_, AppState>) -> Result<Vec<LinkTransferV1>, IpcErrorV1> {
    ready(&state)?;
    Ok(state.device_link.transfer()?.status())
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_start_download_transfer_v1(state: State<'_, AppState>, input: LinkDownloadV1) -> Result<String, IpcErrorV1> {
    ready(&state)?;
    let id = input.host_id.clone();
    state.device_link.start_transfer(&id, Some(input)).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_start_upload_transfer_v1(state: State<'_, AppState>, host_id: String) -> Result<String, IpcErrorV1> {
    ready(&state)?;
    state.device_link.start_transfer(&host_id, None).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_cancel_transfer_v1(state: State<'_, AppState>, session_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.cancel_transfer(&session_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_approve_upload_restore_v1(
    state: State<'_, AppState>,
    session_id: String,
    mode: super::BackupRestoreModeV1,
    confirm_replace: bool,
) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state
        .device_link
        .transfer()?
        .decide_restore(&session_id, Some(mode), confirm_replace)
        .map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_reject_upload_restore_v1(state: State<'_, AppState>, session_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.transfer()?.decide_restore(&session_id, None, false).map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_request_secrets_download_v1(state: State<'_, AppState>, session_id: String, profile_ids: Vec<String>) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.transfer_keys(&session_id, profile_ids, false).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_upload_secrets_v1(
    state: State<'_, AppState>,
    session_id: String,
    profile_ids: Vec<String>,
    confirmed: bool,
) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    if !confirmed {
        return Err(crate::device_link::Error::Local("LINK_CONFIRM_SECRET_EXPORT").into());
    }
    state.device_link.transfer_keys(&session_id, profile_ids, true).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_approve_secrets_grant_v1(state: State<'_, AppState>, grant_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.transfer()?.decide_keys(&grant_id, false, true).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_approve_secrets_upload_v1(state: State<'_, AppState>, grant_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.transfer()?.decide_keys(&grant_id, true, true).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_reject_secrets_grant_v1(state: State<'_, AppState>, grant_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.transfer()?.decide_keys(&grant_id, false, false).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_reject_secrets_upload_v1(state: State<'_, AppState>, grant_id: String) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.transfer()?.decide_keys(&grant_id, true, false).await.map_err(Into::into)
}
