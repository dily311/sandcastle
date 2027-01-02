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
pub async fn device_link_start_host_v1(app: tauri::AppHandle, state: State<'_, AppState>, input: LinkStartHostV1) -> Result<(), IpcErrorV1> {
    ready(&state)?;
    state.device_link.start(input, Some(app)).await.map_err(Into::into)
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
pub async fn device_link_update_host_addresses_v1(state: State<'_, AppState>, input: LinkUpdateHostAddressesV1) -> Result<LinkRemoteHostV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.update_host_addresses(input).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_ping_host_v1(state: State<'_, AppState>, host_id: String) -> Result<LinkPingV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.ping_saved_host(&host_id).await.map_err(Into::into)
}

/// Asks the saved host's pinned identity at one address and port only, before that place is saved.
#[tauri::command]
#[specta::specta]
pub async fn device_link_probe_host_address_v1(state: State<'_, AppState>, host_id: String, address: String, port: u16) -> Result<LinkPingV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.probe_host_address(&host_id, &address, port).await.map_err(Into::into)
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

#[tauri::command]
#[specta::specta]
pub async fn device_link_bootstrap_host_v1(state: State<'_, AppState>, host_id: String) -> Result<LinkBootstrapV1, IpcErrorV1> {
    state.device_link.bootstrap_host(&host_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_rpc_call_v1(state: State<'_, AppState>, host_id: String, command: String, args_json: String) -> Result<LinkRpcValueV1, IpcErrorV1> {
    state.device_link.rpc_call(&host_id, &command, &args_json).await.map(LinkRpcValueV1)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_connect_remote_v1(app: tauri::AppHandle, state: State<'_, AppState>, host_id: String) -> Result<String, IpcErrorV1> {
    state.device_link.connect_remote(app, host_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_disconnect_remote_v1(state: State<'_, AppState>) -> Result<(), IpcErrorV1> {
    state.device_link.disconnect_remote().await;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_discover_lan_v1(state: State<'_, AppState>) -> Result<Vec<LinkDiscoveredHostV1>, IpcErrorV1> {
    ready(&state)?;
    Ok(state.device_link.discover_lan().await)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_lan_sync_info_v1(state: State<'_, AppState>, host_id: String) -> Result<LinkLanSyncInfoV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.lan_sync_info(&host_id).await.map_err(Into::into)
}

#[tauri::command]
#[specta::specta]
pub async fn device_link_host_mailbox_path_v1(state: State<'_, AppState>) -> Result<LinkHostMailboxV1, IpcErrorV1> {
    ready(&state)?;
    state.device_link.host_mailbox_info().await.map_err(Into::into)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Later {
    channel: String,
    to: Vec<String>,
    body: String,
    reply: bool,
    #[serde(default)]
    attachments: Vec<String>,
    #[serde(default)]
    literal_draft: bool,
}

// The draft stays until its reply is admitted, marked failed so that a crash or a refused
// admission leaves it for the person to send again. It is never tried again by itself.
use story_core::REPLY_PENDING;

impl ScheduledReplyInputV1 {
    /// Consume the stored draft and append its user event in the same SQLite transaction.
    /// The durable event UID also guards against a stale meta patch resurrecting the draft.
    /// A draft whose message went out but whose reply was not admitted only asks for the reply again.
    pub(crate) fn deliver(self, tx: &story_core::StoryTransaction<'_>, playing: bool) -> story_core::Result<Option<super::StartGenerateInputV1>> {
        use story_core as s;
        let story = s::story(tx, &self.story_id)?;
        let persona = story.persona_id.ok_or(s::INVALID)?;
        let mut meta: serde_json::Value = serde_json::from_str(&story.meta_json).map_err(|_| s::INVALID)?;
        let waiting = meta["later"].as_array_mut().ok_or(s::INVALID)?;
        let entry = waiting
            .iter_mut()
            .find(|e| e["id"] == self.draft_id && e["story"] == self.story_id)
            .ok_or(s::INVALID)?;
        if self.draft_id.trim().is_empty() || !s::may_deliver_later(tx, &self.story_id, entry)? {
            return Err(s::INVALID);
        }
        let draft: Later = serde_json::from_value(entry.clone()).map_err(|_| s::INVALID)?;
        let sent = s::find_user_event_for_request(tx, &self.story_id, &self.draft_id)?.is_some();
        let retry = sent && draft.reply && entry[REPLY_PENDING] == true;
        if sent && !retry {
            return Err(s::INVALID);
        }
        let mut audience = vec![persona.clone()];
        audience.extend(draft.to.clone());
        if retry {
            let seen = |v: &str| v.parse::<i64>().map_err(|_| s::INVALID);
            s::VisibilityFence {
                visibility_epoch: Some(seen(&self.expected_visibility_epoch)?),
                restore_generation: Some(seen(&self.expected_restore_generation)?),
            }
            .check_restore_first(tx)?;
        } else {
            let input = super::SendUserMessageInputV1 {
                story_id: self.story_id.clone(),
                channel: draft.channel.clone(),
                kind: "user".into(),
                actor_id: Some(persona.clone()),
                audience_ids: audience.clone(),
                body: draft.body.clone(),
                literal_draft: draft.literal_draft,
                attachments: draft.attachments.clone(),
                expected_visibility_epoch: self.expected_visibility_epoch.clone(),
                expected_restore_generation: self.expected_restore_generation.clone(),
            };
            input.execute(tx, Some(format!("user:{}", self.draft_id)), playing)?;
            if draft.reply {
                entry[REPLY_PENDING] = true.into();
                entry["failed"] = true.into();
            } else {
                waiting.retain(|e| e["id"] != self.draft_id);
            }
            if waiting.is_empty() {
                meta.as_object_mut().ok_or(s::INVALID)?.remove("later");
            }
            s::engine_update_story(
                tx,
                s::UpdateStoryInput {
                    id: self.story_id.clone(),
                    meta_json: Some(meta.to_string()),
                    title: None,
                    persona_id: None,
                    clear_persona: false,
                    meta_patch: None,
                },
            )?;
        }
        if !draft.reply {
            return Ok(None);
        }
        let profile_id = self.profile_id.ok_or(s::INVALID)?;
        provider_core::profile_metadata(tx, &profile_id).map_err(super::phase1_commands::provider_error)?;
        Ok(Some(super::StartGenerateInputV1 {
            request_id: self.draft_id,
            story_id: self.story_id,
            channel: draft.channel,
            profile_id,
            model_override: self.model_override,
            group_secret_filter: draft.to.len() > 1,
            speaker_ids: draft.to,
            audience_ids: audience,
            user_actor_id: Some(persona),
            place: None,
            user_message_body: Some(draft.body),
            user_message_literal: draft.literal_draft,
            attachments: draft.attachments,
            expected_visibility_epoch: Some(self.expected_visibility_epoch),
            expected_restore_generation: Some(self.expected_restore_generation),
            narrator: None,
            temperature_milli: None,
            thinking_level: None,
            user_message_request_id: None,
            retry_of_attempt_id: None,
            acknowledge_unresolved_dispatch: None,
        }))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn send_scheduled_reply_v1(state: State<'_, AppState>, input: ScheduledReplyInputV1) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let playing = store.settings.get().game_enabled;
    let spec = store
        .db
        .execute_write(move |tx| input.deliver(tx, playing))
        .await
        .map_err(|e| super::phase1_commands::track(&state, e))?;
    if let Some(spec) = spec {
        let (story, draft) = (spec.story_id.clone(), spec.request_id.clone());
        crate::generation::admit(&store, &super::require_engine(&state)?, spec).await?;
        store
            .db
            .execute_write(move |tx| settle_reply(tx, &story, &draft))
            .await
            .map_err(|e| super::phase1_commands::track(&state, e))?;
    }
    Ok(())
}

/// The reply was admitted, so the draft has done all it was for.
pub(crate) fn settle_reply(tx: &story_core::StoryTransaction<'_>, story_id: &str, draft_id: &str) -> story_core::Result<()> {
    use story_core as s;
    let story = s::story(tx, story_id)?;
    let mut meta: serde_json::Value = serde_json::from_str(&story.meta_json).map_err(|_| s::INVALID)?;
    let Some(waiting) = meta["later"].as_array_mut() else {
        return Ok(());
    };
    let before = waiting.len();
    waiting.retain(|e| !(e["id"] == draft_id && e[REPLY_PENDING] == true));
    if waiting.len() == before {
        return Ok(());
    }
    if waiting.is_empty() {
        meta.as_object_mut().ok_or(s::INVALID)?.remove("later");
    }
    s::engine_update_story(
        tx,
        s::UpdateStoryInput {
            id: story_id.into(),
            meta_json: Some(meta.to_string()),
            title: None,
            persona_id: None,
            clear_persona: false,
            meta_patch: None,
        },
    )?;
    Ok(())
}

/// Asks for the local network before pairing, finding or reaching a host. Elsewhere it is always there.
#[tauri::command]
#[specta::specta]
pub async fn device_link_ensure_local_network_permission_v1() -> Result<LinkLocalNetworkPermissionV1, IpcErrorV1> {
    #[cfg(target_os = "android")]
    let (granted, can_ask_again) = tauri::async_runtime::spawn_blocking(crate::android_bridge::ensure_local_network)
        .await
        .map_err(|_| super::phase1_commands::error("LINK_LOCAL_NETWORK_DENIED"))?;
    #[cfg(not(target_os = "android"))]
    let (granted, can_ask_again) = (true, false);
    Ok(LinkLocalNetworkPermissionV1 { granted, can_ask_again })
}
