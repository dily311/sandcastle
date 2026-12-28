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
