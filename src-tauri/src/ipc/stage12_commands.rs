//! IPC command handlers for Stage 1 & Stage 2 backend completeness:
//! missing CRUD, cursor pagination, swipes, explicit delayed replies,
//! generation modes, OAuth2 PKCE, global app settings, chat JSONL IO,
//! entity assets, and slash command execution.

use chrono::{NaiveDateTime, TimeZone, Utc};
use provider_core as p;
use serde_json::json;
use story_core::{self as s, read_view as rv, schedule as q};
use sync_core::oauth::{OAuthCompleteOptions, OAuthStartOptions};
use tauri::State;
use tavern as t;

use crate::{
    app_settings::{AppSettingsPatchV1, AppSettingsV1, PromptFormatsV1},
    generation::{actions, proactive},
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        extras_contract::TavernExportResultV1,
        phase1_contract::{EventRecordV1, PersonRecordV1, StoryRecordV1},
        phase5_contract::{CharacterRoutineV1, EraSkinV1, RoutineStatusV1, ScheduledEventV1, StoryEraSettingsV1, StoryThreadV1},
        phase6_contract::SyncStatusV1,
        stage12_contract::*,
    },
    lifecycle::AppLifecycleState,
    tavern_io, AppState,
};

use super::{
    phase1_commands::{content, decimal, error, ids, invalid, normalize_optional_id, provider_error, ready, required, track},
    require_engine,
};

fn decode<T: serde::de::DeserializeOwned>(value: String) -> Result<T, IpcErrorV1> {
    serde_json::from_value(serde_json::Value::String(value)).map_err(|_| invalid())
}

fn routine_v1(r: q::RoutineRecord) -> Result<CharacterRoutineV1, IpcErrorV1> {
    Ok(CharacterRoutineV1 {
        id: r.id,
        story_id: r.story_id,
        person_id: r.person_id,
        channel_scope: r.scope,
        weekday_mask: r.mask,
        start_minute: r.start,
        end_minute: r.end,
        status: decode::<RoutineStatusV1>(r.status)?,
        place: r.place,
        label: r.label,
        updated_at_ms: r.updated_at_ms.to_string(),
    })
}

pub(super) fn sanitize_stem(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim().replace(' ', "_");
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.chars().take(64).collect()
    }
}

// ---------------------------------------------------------------------------
// 1. Missing CRUD & Entity Assets
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn story_update_person_v1(state: State<'_, AppState>, input: UpdatePersonInputV1) -> Result<PersonRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let req = s::UpdatePersonInput {
        id: required(input.id)?,
        name: input.name.map(required).transpose()?,
        card_json: input.card_json,
        meta_json: input.meta_json,
    };
    let row = store
        .db
        .execute_write(move |tx| s::update_person(tx, req))
        .await
        .map_err(|e| track(&state, e))?;
    row.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_update_v1(state: State<'_, AppState>, input: UpdateStoryInputV1) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let mut req = s::UpdateStoryInput {
        id: required(input.id)?,
        title: input.title.map(required).transpose()?,
        persona_id: normalize_optional_id(input.persona_id),
        clear_persona: input.clear_persona.unwrap_or(false),
        meta_json: input.meta_json,
        meta_patch: input.meta_patch_json,
    };
    let (row, epoch) = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            if req.meta_json.is_some() || req.meta_patch.is_some() {
                let before = s::story(tx, &req.id)?;
                crate::story_bgm::check_bgm_change(Some(&before.meta_json), req.meta_json.as_deref(), req.meta_patch.as_deref())?;
                crate::game::settle_change(Some(&before.meta_json), before.persona_id.as_deref(), &mut req.meta_json, &mut req.meta_patch)?;
            }
            let row = s::update_story(tx, req)?;
            Ok((row, s::current_visibility_epoch(tx)?))
        })
        .await
        .map_err(|e| track(&state, e))?;
    store.note_visibility_epoch(epoch);
    let mut row: StoryRecordV1 = row.try_into()?;
    row.visibility_epoch = Some(epoch.to_string());
    Ok(row)
}

#[tauri::command]
#[specta::specta]
pub async fn person_set_assets_v1(state: State<'_, AppState>, input: EntityAssetsInputV1) -> Result<PersonRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let target_id = required(input.target_id)?;
    let assets = s::EntityAssets {
        avatar_blob_sha256: normalize_optional_id(input.avatar_blob_sha256),
        background_blob_sha256: normalize_optional_id(input.background_blob_sha256),
        expressions: input.expressions.unwrap_or_default().into_iter().map(|e| (e.label, e.blob_sha256)).collect(),
    };
    let row = store
        .db
        .execute_write(move |tx| s::set_person_assets(tx, &target_id, &assets))
        .await
        .map_err(|e| track(&state, e))?;
    row.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_set_assets_v1(state: State<'_, AppState>, input: EntityAssetsInputV1) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let target_id = required(input.target_id)?;
    let assets = s::EntityAssets {
        avatar_blob_sha256: normalize_optional_id(input.avatar_blob_sha256),
        background_blob_sha256: normalize_optional_id(input.background_blob_sha256),
        expressions: input.expressions.unwrap_or_default().into_iter().map(|e| (e.label, e.blob_sha256)).collect(),
    };
    let row = store
        .db
        .execute_write(move |tx| s::set_story_assets(tx, &target_id, &assets))
        .await
        .map_err(|e| track(&state, e))?;
    row.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_delete_profile_v1(state: State<'_, AppState>, profile_id: String) -> Result<DeleteProfileResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let id = required(profile_id)?;
    let auth = store.auth.clone();
    let secrets = store.secrets.clone();
    let gone = id.clone();
    let res = store
        .db
        .execute_write(move |tx| {
            let old_refs = p::profile_secret_refs(tx, &id).map_err(provider_error)?;
            let out = p::delete_profile(tx, secrets.as_ref(), &id).map_err(provider_error)?;
            for key in old_refs {
                auth.clear(&key);
            }
            Ok(out)
        })
        .await
        .map_err(|e| track(&state, e))?;
    store.settings.forget_helper(&gone).map_err(|_| error("APP_SETTINGS_IO_ERROR"))?;
    Ok(DeleteProfileResultV1 {
        deleted: res.deleted,
        disabled_due_to_history: res.disabled_due_to_history,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn surface_get_era_v1(state: State<'_, AppState>, story_id: String) -> Result<StoryEraSettingsV1, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let row = store.db.execute_read(move |tx| s::get_era(tx, &sid)).await.map_err(|e| track(&state, e))?;
    Ok(StoryEraSettingsV1 {
        story_id: row.story_id,
        era_skin: decode::<EraSkinV1>(row.era_skin)?,
        custom_labels_json: row.custom_labels_json,
        updated_at_ms: row.updated_at_ms.to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn surface_mark_thread_read_v1(state: State<'_, AppState>, input: MarkThreadReadInputV1) -> Result<StoryThreadV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let tid = required(input.thread_id)?;
    let viewer = required(input.viewer_id)?;
    let seq = input.last_read_seq.map(decimal).transpose()?;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let row = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::authorize_viewer(tx, &sid, &viewer)?;
            s::mark_thread_read(tx, &sid, &tid, &viewer, seq)
        })
        .await
        .map_err(|e| track(&state, e))?;
    super::phase5_commands::thread(row)
}

#[tauri::command]
#[specta::specta]
pub async fn read_annotation_delete_v1(state: State<'_, AppState>, input: DeleteAnnotationInputV1) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let viewer = required(input.viewer_id)?;
    let aid = required(input.annotation_id)?;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::authorize_viewer(tx, &sid, &viewer)?;
            rv::delete_annotation(tx, &sid, &viewer, &aid)
        })
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_list_routines_v1(state: State<'_, AppState>, story_id: String, person_id: Option<String>) -> Result<Vec<CharacterRoutineV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let pid = normalize_optional_id(person_id);
    let rows = store
        .db
        .execute_read(move |tx| q::list_routines(tx, &sid, pid.as_deref()))
        .await
        .map_err(|e| track(&state, e))?;
    rows.into_iter().map(routine_v1).collect()
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_delete_routine_v1(state: State<'_, AppState>, input: DeleteRoutineInputV1) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let rid = required(input.routine_id)?;
    store
        .db
        .execute_write(move |tx| q::delete_routine(tx, &sid, &rid))
        .await
        .map_err(|e| track(&state, e))
}

// ---------------------------------------------------------------------------
// 2. Timeline Cursor Pagination & Event Swipes
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn story_timeline_page_v1(state: State<'_, AppState>, input: TimelinePageInputV1) -> Result<TimelinePageV1, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(input.story_id)?;
    let channel = normalize_optional_id(input.channel);
    let viewers = input.viewer_ids.map(ids).transpose()?;
    let before = input.before_seq.map(decimal).transpose()?;
    let after = input.after_seq.map(decimal).transpose()?;
    let limit = input.limit.unwrap_or(50);
    let page = store
        .db
        .execute_read(move |tx| {
            let sight = s::authorize_visibility_scope(tx, &sid, channel.as_deref(), viewers.as_deref())?;
            s::timeline_page_for(tx, &sid, &sight, before, after, limit)
        })
        .await
        .map_err(|e| track(&state, e))?;
    let events: Vec<EventRecordV1> = page.events.into_iter().map(TryInto::try_into).collect::<Result<_, _>>()?;
    Ok(TimelinePageV1 {
        story: page.story.try_into()?,
        database_id: page.database_id,
        revision: page.revision.to_string(),
        events,
        has_more: page.has_more,
        next_before_seq: page.next_before_seq.map(|n| n.to_string()),
        next_after_seq: page.next_after_seq.map(|n| n.to_string()),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn story_list_swipes_v1(state: State<'_, AppState>, story_id: String, event_seq: String) -> Result<Vec<EventSwipeV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let seq = decimal(event_seq)?;
    let rows = store
        .db
        .execute_read(move |tx| {
            s::authorize_event_access(tx, &sid, seq)?;
            s::list_swipes(tx, &sid, seq)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(rows
        .into_iter()
        .map(|sw| EventSwipeV1 {
            swipe_index: sw.swipe_index,
            body: sw.body,
            is_active: sw.is_active,
            created_at_ms: sw.created_at_ms.to_string(),
        })
        .collect())
}

// ---------------------------------------------------------------------------
// 3. Explicit Delayed Reply Scheduling (00:00 Proactive Lock)
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn schedule_delayed_reply_v1(state: State<'_, AppState>, input: ScheduleDelayedReplyInputV1) -> Result<ScheduledEventV1, IpcErrorV1> {
    let store = ready(&state)?;
    proactive::schedule_delayed_reply(store, input).await
}

// ---------------------------------------------------------------------------
// 4. Extended Generation Modes (Regenerate / Continue / Ghostwrite / Utility)
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn generate_action_v1(state: State<'_, AppState>, input: GenerateActionInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let mgr = require_engine(&state)?;
    let res = actions::admit_action(store, &mgr, input).await?;
    Ok(TaskSubmitResultV1 {
        task: super::convert::from_task(res.task),
        deduplicated: res.deduplicated,
    })
}

// ---------------------------------------------------------------------------
// 5. Google Drive OAuth2 PKCE Login Flow
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn sync_oauth_start_v1(state: State<'_, AppState>, input: SyncOAuthStartInputV1) -> Result<SyncOAuthStartResultV1, IpcErrorV1> {
    let _store = ready(&state)?;
    let res = state
        .oauth
        .start(OAuthStartOptions {
            client_id: required(input.client_id)?,
            client_secret: normalize_optional_id(input.client_secret),
            redirect_uri: normalize_optional_id(input.redirect_uri),
            login_hint: normalize_optional_id(input.login_hint),
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(SyncOAuthStartResultV1 {
        session_id: res.session_id,
        auth_url: res.auth_url,
        state: res.state,
        redirect_uri: res.redirect_uri,
        loopback_active: res.loopback_active,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn sync_oauth_complete_v1(state: State<'_, AppState>, input: SyncOAuthCompleteInputV1) -> Result<SyncStatusV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let ctx = store.sync_context();
    let status = state
        .oauth
        .complete(
            &ctx,
            OAuthCompleteOptions {
                session_id: required(input.session_id)?,
                code: normalize_optional_id(input.code),
                state: normalize_optional_id(input.state),
                timeout_secs: input.timeout_secs,
                token_endpoint_override: None,
            },
        )
        .await
        .map_err(|e| track(&state, e))?;
    serde_json::from_value(status).map_err(|_| invalid())
}

// ---------------------------------------------------------------------------
// 6. Global App Settings & Utility Prompt Overrides
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn app_settings_get_v1(state: State<'_, AppState>) -> AppSettingsV1 {
    state.settings.get()
}

#[tauri::command]
#[specta::specta]
pub async fn app_settings_set_v1(app: tauri::AppHandle, state: State<'_, AppState>, patch: AppSettingsPatchV1) -> Result<AppSettingsV1, IpcErrorV1> {
    let framed = patch.window_frame;
    let saved = state.yt_bridge.update(&state.settings, patch).await.map_err(error)?;
    if framed.is_some() {
        crate::frame_window(&app, saved.window_frame);
    }
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub fn prompt_formats_v1() -> PromptFormatsV1 {
    PromptFormatsV1::default()
}

/// Erases every story, setting, key, and automatic backup on this device, then restarts.
/// Exported backups and the copy on the sync target stay.
#[tauri::command]
#[specta::specta]
pub async fn data_reset_all_v1(app: tauri::AppHandle, state: State<'_, AppState>, confirm: bool) -> Result<DataResetResultV1, IpcErrorV1> {
    if !confirm {
        return Err(invalid());
    }
    match state.lifecycle.current_state() {
        AppLifecycleState::Ready | AppLifecycleState::Degraded { .. } => {}
        // A broken database is when a reset is needed most, but another process's data is not ours.
        AppLifecycleState::InitializationFailed { code, .. } if code != "INSTANCE_ALREADY_RUNNING" => {}
        _ => return Err(error("STORY_STORE_UNAVAILABLE")),
    }
    state.device_link.request_reset().await.map_err(|e| {
        error(match e {
            crate::device_link::DeviceLinkResetError::EpubWriteInProgress => "EPUB_WRITE_IN_PROGRESS",
            crate::device_link::DeviceLinkResetError::Io(_) => "DATA_RESET_IO_ERROR",
        })
    })?;
    state.music.reset();
    crate::trigger_nonblocking_shutdown(&app, "data_reset", cfg!(desktop));
    Ok(DataResetResultV1 { restarting: cfg!(desktop) })
}

// ---------------------------------------------------------------------------
// 7. SillyTavern `.jsonl` Chat Log Import / Export
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn tavern_import_chat_jsonl_v1(state: State<'_, AppState>, input: TavernImportChatJsonlInputV1) -> Result<TavernImportChatJsonlResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    if normalize_optional_id(input.story_id.clone()).is_some() {
        return Err(invalid());
    }
    let raw_bytes = t::decode_import(&input.payload_base64).map_err(|_| error("TAVERN_PARSE_ERROR"))?;
    let log = t::parse_chat_jsonl(&raw_bytes).map_err(|_| error("TAVERN_PARSE_ERROR"))?;
    let target = tavern_io::NewChatTarget {
        title: normalize_optional_id(input.title),
        persona_id: input.persona_id.map(required).transpose()?,
        character_id: input.character_id.map(required).transpose()?,
        channel: normalize_optional_id(input.channel).unwrap_or_else(|| "scene".into()),
        source_owner: None,
    };
    let hook = store.hook.clone();
    let data_dir = store.data_dir.clone();
    let chat = store
        .db
        .execute_write(move |tx| tavern_io::import_new_chat(tx, hook.as_ref(), log, target, &data_dir))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(TavernImportChatJsonlResultV1 {
        story_id: chat.story_id,
        imported_events: chat.events,
        imported_swipes: chat.swipes,
        warnings: chat.warnings,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_preview_chat_jsonl_v1(state: State<'_, AppState>, input: TavernImportChatJsonlInputV1) -> Result<TavernChatImportPreviewV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    if normalize_optional_id(input.story_id).is_some() {
        return Err(invalid());
    }
    let title = required(input.title.ok_or_else(invalid)?)?;
    let raw = t::decode_import(&input.payload_base64).map_err(|_| error("TAVERN_PARSE_ERROR"))?;
    let (fingerprint, _) = tavern_io::checked_chat_source(&raw, None).map_err(|e| track(&state, e))?;
    let matches = store
        .db
        .execute_read(move |tx| tavern_io::preview_chat_replacement(tx, &title))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(TavernChatImportPreviewV1 { fingerprint, matches })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_replace_chat_jsonl_v1(state: State<'_, AppState>, input: TavernChatReplaceInputV1) -> Result<TavernImportChatJsonlResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let TavernChatReplaceInputV1 {
        input,
        fingerprint,
        target: confirmed,
    } = input;
    if normalize_optional_id(input.story_id).is_some() {
        return Err(invalid());
    }
    let raw = t::decode_import(&input.payload_base64).map_err(|_| error("TAVERN_PARSE_ERROR"))?;
    let (_, log) = tavern_io::checked_chat_source(&raw, Some(&fingerprint)).map_err(|e| track(&state, e))?;
    let target = tavern_io::NewChatTarget {
        title: normalize_optional_id(input.title),
        persona_id: input.persona_id.map(required).transpose()?,
        character_id: input.character_id.map(required).transpose()?,
        channel: normalize_optional_id(input.channel).unwrap_or_else(|| "scene".into()),
        source_owner: None,
    };
    let hook = store.hook.clone();
    let data_dir = store.data_dir.clone();
    let chat = store
        .db
        .execute_write(move |tx| tavern_io::replace_chat(tx, hook.as_ref(), log, target, &data_dir, confirmed))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(TavernImportChatJsonlResultV1 {
        story_id: chat.story_id,
        imported_events: chat.events,
        imported_swipes: chat.swipes,
        warnings: chat.warnings,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_export_chat_jsonl_v1(state: State<'_, AppState>, input: TavernExportChatJsonlInputV1) -> Result<TavernExportResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(input.story_id)?;
    let channel = normalize_optional_id(input.channel);
    let viewers = input.viewer_ids.map(ids).transpose()?;

    let (title, log) = store
        .db
        .execute_read(move |tx| {
            let sight = s::authorize_visibility_scope(tx, &sid, channel.as_deref(), viewers.as_deref())?;
            let tl = s::timeline_for(tx, &sid, &sight, u32::MAX)?;
            let whole = channel.as_deref().is_none_or(|c| !s::is_private_channel(c));
            let log = tavern_io::chat_log(tx, &tl.story, tl.events, whole)?;
            Ok((tl.story.title, log))
        })
        .await
        .map_err(|e| track(&state, e))?;

    let text = t::export_chat_jsonl(&log).map_err(|_| error("TAVERN_EXPORT_ERROR"))?;
    let bytes = text.into_bytes();
    let size_bytes = u32::try_from(bytes.len()).map_err(|_| error("TAVERN_EXPORT_TOO_LARGE"))?;
    let stem = sanitize_stem(&title, "chat");
    Ok(TavernExportResultV1 {
        file_name: format!("{stem}.jsonl"),
        mime_type: "application/x-ndjson".into(),
        payload_base64: t::encode_base64(&bytes),
        size_bytes,
    })
}

// ---------------------------------------------------------------------------
// 8. Slash Command Catalog & Execution
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn slash_list_commands_v1() -> Vec<SlashCommandSpecV1> {
    t::slash_command_catalog()
        .into_iter()
        .map(|c| SlashCommandSpecV1 {
            name: c.name,
            aliases: c.aliases,
            usage: c.usage,
            description: c.description,
        })
        .collect()
}

fn parse_clock_delta_ms(arg: &str) -> Option<i64> {
    let trimmed = arg.trim();
    let (sign, rest) = if let Some(r) = trimmed.strip_prefix('+') {
        (1i64, r)
    } else {
        let r = trimmed.strip_prefix('-')?;
        (-1i64, r)
    };
    if rest.len() < 2 {
        return None;
    }
    let (num_str, unit) = rest.split_at_checked(rest.len() - 1)?;
    let value: i64 = num_str.parse().ok()?;
    let unit_ms = match unit {
        "m" | "M" => 60_000i64,
        "h" | "H" => 3_600_000i64,
        "d" | "D" => 86_400_000i64,
        _ => return None,
    };
    value.checked_mul(unit_ms)?.checked_mul(sign)
}

pub(crate) async fn slash_clock(
    store: &crate::story_store::StoryStore,
    sid: String,
    raw: &str,
    op: Option<String>,
    fence: s::VisibilityFence,
) -> s::Result<s::StoryClockSnapshot> {
    let mut input = s::SetClockInput {
        story_id: sid,
        driver: None,
        clock_at_ms: None,
        paused: None,
        story_cap_hours: None,
        clear_story_cap: Some(false),
    };
    let delta = parse_clock_delta_ms(raw);
    match raw.to_ascii_lowercase().as_str() {
        "pause" => input.paused = Some(true),
        "resume" => input.paused = Some(false),
        _ if delta.is_some() => {}
        _ => {
            let ndt = NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M").map_err(|_| s::INVALID)?;
            input.clock_at_ms = Some(Utc.from_utc_datetime(&ndt).timestamp_millis());
        }
    }
    crate::script_runtime::change_clock(store, input, delta, op, fence).await
}

#[tauri::command]
#[specta::specta]
pub async fn slash_execute_v1(state: State<'_, AppState>, input: SlashExecuteInputV1) -> Result<SlashExecuteResultV1, IpcErrorV1> {
    let Some(parsed) = t::parse_slash_command(&input.input) else {
        return Ok(SlashExecuteResultV1 {
            command: String::new(),
            handled: false,
            message: "Input does not start with '/'".into(),
            created_event: None,
            submitted_task: None,
            data_json: None,
        });
    };

    let cmd = parsed.name.clone();
    if cmd == "help" {
        let catalog = t::slash_command_catalog();
        let filtered: Vec<_> = match parsed.args.first() {
            Some(q) => catalog
                .into_iter()
                .filter(|c| c.name == q.to_ascii_lowercase() || c.aliases.iter().any(|a| a.eq_ignore_ascii_case(q)))
                .collect(),
            None => catalog,
        };
        let summary = filtered
            .iter()
            .map(|c| format!("{} — {}", c.usage, c.description))
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(SlashExecuteResultV1 {
            command: cmd,
            handled: true,
            message: if summary.is_empty() { "Unknown command".into() } else { summary },
            created_event: None,
            submitted_task: None,
            data_json: serde_json::to_string(&filtered).ok(),
        });
    }

    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let channel = required(input.channel)?;
    let actor_id = normalize_optional_id(input.actor_id);
    let speaker_ids = ids(input.speaker_ids)?;
    let audience_ids = ids(input.audience_ids)?;
    let profile_id = normalize_optional_id(input.profile_id).or_else(|| state.settings.get().default_profile_id);
    let model_override = normalize_optional_id(input.model_override).or_else(|| state.settings.get().default_model);
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let request_id = normalize_optional_id(input.request_id);
    let retry_of_attempt_id = normalize_optional_id(input.retry_of_attempt_id);
    let acknowledge_unresolved_dispatch = input.acknowledge_unresolved_dispatch;
    {
        let (sid, channel, audience) = (sid.clone(), channel.clone(), audience_ids.clone());
        store
            .db
            .execute_read(move |tx| {
                fence.check(tx)?;
                s::authorize_visibility_scope(tx, &sid, Some(&channel), None)?;
                if s::is_private_channel(&channel) && !audience.is_empty() {
                    s::authorize_room_audience(tx, &sid, &audience)?;
                }
                Ok(())
            })
            .await
            .map_err(|e| track(&state, e))?;
    }

    match cmd.as_str() {
        "send" | "sys" => {
            let body = content(parsed.raw_rest)?;
            let is_sys = cmd == "sys";
            let ev_actor = if is_sys { None } else { actor_id };
            let ev = store
                .db
                .execute_write(move |tx| {
                    fence.check(tx)?;
                    s::authorize_write_audience(tx, &sid, &channel, ev_actor.as_deref(), &audience_ids)?;
                    s::append_event(
                        tx,
                        s::AppendEventInput {
                            story_id: sid,
                            uid: None,
                            channel,
                            kind: if is_sys { "system".into() } else { "user".into() },
                            actor_id: ev_actor,
                            place: None,
                            body,
                            audience_ids,
                            at_ms: None,
                            meta_json: None,
                        },
                    )
                })
                .await
                .map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Appended event #{}", ev.seq),
                created_event: Some(ev.try_into()?),
                submitted_task: None,
                data_json: None,
            })
        }
        "note" => {
            let body = content(parsed.args.join(" "))?;
            let kind = parsed.flags.get("kind").cloned().unwrap_or_else(|| "intent".into());
            let note_key = parsed.flags.get("key").cloned().unwrap_or_else(|| format!("slash.{}", s::new_id()));
            let pinned = parsed.flags.contains_key("pin");
            let note = store
                .db
                .execute_write(move |tx| {
                    memory_core::upsert_short_term(
                        tx,
                        memory_core::UpsertShortTermNoteInput {
                            story_id: sid,
                            kind,
                            note_key,
                            body,
                            origin_seq: None,
                            witness_ids: (!audience_ids.is_empty()).then_some(audience_ids),
                            pinned: Some(pinned),
                        },
                    )
                })
                .await
                .map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Saved note '{}'", note.note_key),
                created_event: None,
                submitted_task: None,
                data_json: Some(json!({ "noteKey": note.note_key, "id": note.id }).to_string()),
            })
        }
        "clock" => {
            let raw = required(parsed.raw_rest)?;
            let snap = slash_clock(&store, sid, &raw, input.clock_op_id, fence).await.map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Story clock updated (effectiveAtMs={}, paused={})", snap.effective_clock_at_ms, snap.paused),
                created_event: None,
                submitted_task: None,
                data_json: Some(
                    json!({
                        "effectiveClockAtMs": snap.effective_clock_at_ms.to_string(),
                        "paused": snap.paused,
                    })
                    .to_string(),
                ),
            })
        }
        "chapter" => {
            let hook = store.hook.clone();
            if parsed.args.first().is_some_and(|a| a.eq_ignore_ascii_case("auto")) {
                let (markers, expired) = store
                    .db
                    .execute_write(move |tx| s::auto_split_chapters(tx, hook.as_ref(), &sid, &audience_ids, 6, 40))
                    .await
                    .map_err(|e| track(&state, e))?;
                Ok(SlashExecuteResultV1 {
                    command: cmd,
                    handled: true,
                    message: format!("Auto-split created {} chapter(s) (expired {expired} short-term notes)", markers.len()),
                    created_event: None,
                    submitted_task: None,
                    data_json: Some(json!({ "createdCount": markers.len(), "expiredShortTermCount": expired }).to_string()),
                })
            } else {
                let title = required(parsed.raw_rest)?;
                let (marker, expired) = store
                    .db
                    .execute_write(move |tx| {
                        let tip = s::tip_seq(tx, &sid)?;
                        s::split_chapter(tx, hook.as_ref(), &sid, tip, &title, audience_ids, false)
                    })
                    .await
                    .map_err(|e| track(&state, e))?;
                Ok(SlashExecuteResultV1 {
                    command: cmd,
                    handled: true,
                    message: format!("Created chapter '{}' at seq #{}", marker.title, marker.seq),
                    created_event: None,
                    submitted_task: None,
                    data_json: Some(
                        json!({
                            "chapterSeq": marker.seq.to_string(),
                            "title": marker.title,
                            "expiredShortTermCount": expired,
                        })
                        .to_string(),
                    ),
                })
            }
        }
        "fork" => {
            let title = required(parsed.args.join(" "))?;
            let seq_opt = parsed.flags.get("seq").cloned().map(decimal).transpose()?;
            let forked = store
                .db
                .execute_write(move |tx| s::fork_story(tx, &sid, seq_opt, &title))
                .await
                .map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Forked story '{}' (id={})", forked.title, forked.id),
                created_event: None,
                submitted_task: None,
                data_json: Some(json!({ "storyId": forked.id, "title": forked.title }).to_string()),
            })
        }
        "cast" => {
            let sub = parsed.args.first().map(String::as_str).unwrap_or("list");
            let members = match sub {
                "add" => {
                    let pid = required(parsed.args.get(1).cloned().ok_or_else(invalid)?)?;
                    store
                        .db
                        .execute_write(move |tx| s::add_cast_member(tx, &sid, &pid))
                        .await
                        .map_err(|e| track(&state, e))?
                }
                "remove" => {
                    let pid = required(parsed.args.get(1).cloned().ok_or_else(invalid)?)?;
                    store
                        .db
                        .execute_write(move |tx| s::remove_cast_member(tx, &sid, &pid))
                        .await
                        .map_err(|e| track(&state, e))?
                }
                _ => store.db.execute_read(move |tx| s::list_cast(tx, &sid)).await.map_err(|e| track(&state, e))?,
            };
            let names: Vec<_> = members.iter().map(|m| m.name.clone()).collect();
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Cast ({}): {}", names.len(), names.join(", ")),
                created_event: None,
                submitted_task: None,
                data_json: Some(
                    json!(members
                        .into_iter()
                        .map(|m| json!({"personId": m.person_id, "name": m.name, "kind": m.kind}))
                        .collect::<Vec<_>>())
                    .to_string(),
                ),
            })
        }
        "handoff" => {
            let from_channel = required(parsed.args.first().cloned().ok_or_else(invalid)?)?;
            let place = parsed.flags.get("place").cloned();
            let confirm = parsed.flags.contains_key("confirm");
            let handoff_input = s::Handoff {
                story_id: sid,
                from: from_channel,
                speakers: speaker_ids,
                audience: audience_ids,
                place,
                note: None,
                limit: 12,
                confirm,
            };
            let (preview, summary, bridge) = if confirm {
                store.db.execute_write(move |tx| s::handoff(tx, handoff_input)).await
            } else {
                store.db.execute_read(move |tx| s::handoff(tx, handoff_input)).await
            }
            .map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: if confirm {
                    format!("Handoff confirmed ({} preview events): {summary}", preview.len())
                } else {
                    format!("Handoff preview ({} events): {summary}", preview.len())
                },
                created_event: bridge.map(TryInto::try_into).transpose()?,
                submitted_task: None,
                data_json: Some(json!({ "confirmed": confirm, "summary": summary, "previewCount": preview.len() }).to_string()),
            })
        }
        "swipe" => {
            let index: u32 = parsed.args.first().ok_or_else(invalid)?.parse().map_err(|_| invalid())?;
            let seq_opt = parsed.flags.get("seq").cloned().map(decimal).transpose()?;
            let hook = store.hook.clone();
            let ev = store
                .db
                .execute_write(move |tx| {
                    let seq = match seq_opt {
                        Some(s) => s,
                        None => s::latest_channel_seq(tx, &sid, &channel)?,
                    };
                    s::mutate_event(tx, hook.as_ref(), &sid, seq, s::EventMutation::SelectSwipe(index))
                })
                .await
                .map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Selected swipe #{index} on seq #{}", ev.seq),
                created_event: Some(ev.try_into()?),
                submitted_task: None,
                data_json: None,
            })
        }
        "search" => {
            let query = required(parsed.args.join(" "))?;
            let global = parsed.flags.contains_key("global");
            if global {
                let hits = store
                    .db
                    .execute_read(move |tx| s::search_global(tx, &query, &[], 20))
                    .await
                    .map_err(|e| track(&state, e))?;
                Ok(SlashExecuteResultV1 {
                    command: cmd,
                    handled: true,
                    message: format!("Found {} global match(es)", hits.len()),
                    created_event: None,
                    submitted_task: None,
                    data_json: Some(
                        json!(hits
                            .into_iter()
                            .map(|h| json!({"storyId": h.story_id, "storyTitle": h.story_title, "seq": h.event.seq.to_string(), "body": h.event.body}))
                            .collect::<Vec<_>>())
                        .to_string(),
                    ),
                })
            } else {
                let hits = store
                    .db
                    .execute_read(move |tx| {
                        let sight = s::authorize_visibility_scope(tx, &sid, None, None)?;
                        s::search_for(tx, &sid, &query, &sight, 20)
                    })
                    .await
                    .map_err(|e| track(&state, e))?;
                Ok(SlashExecuteResultV1 {
                    command: cmd,
                    handled: true,
                    message: format!("Found {} match(es)", hits.len()),
                    created_event: None,
                    submitted_task: None,
                    data_json: Some(json!(hits.into_iter().map(|e| json!({"seq": e.seq.to_string(), "body": e.body})).collect::<Vec<_>>()).to_string()),
                })
            }
        }
        "regen" | "continue" | "ghost" | "gen" | "genraw" => {
            let pid = profile_id.ok_or_else(|| error("PROVIDER_PROFILE_NOT_FOUND"))?;
            let mgr = require_engine(&state)?;
            let action = match cmd.as_str() {
                "regen" | "continue" => {
                    let seq = match parsed.flags.get("seq").cloned().map(decimal).transpose()? {
                        Some(n) => n,
                        None => {
                            let s2 = sid.clone();
                            let c2 = channel.clone();
                            store
                                .db
                                .execute_read(move |tx| s::latest_channel_seq(tx, &s2, &c2))
                                .await
                                .map_err(|e| track(&state, e))?
                        }
                    };
                    if cmd == "regen" {
                        GenerateActionModeV1::Regenerate {
                            target_event_seq: seq.to_string(),
                        }
                    } else {
                        GenerateActionModeV1::Continue {
                            target_event_seq: seq.to_string(),
                        }
                    }
                }
                "ghost" => GenerateActionModeV1::Ghostwrite {
                    hint: (!parsed.raw_rest.is_empty()).then_some(parsed.raw_rest),
                },
                "gen" => GenerateActionModeV1::UtilityGen {
                    prompt: required(parsed.raw_rest)?,
                    raw: false,
                },
                _ => GenerateActionModeV1::UtilityGen {
                    prompt: required(parsed.raw_rest)?,
                    raw: true,
                },
            };
            let res = actions::admit_action(
                &store,
                &mgr,
                GenerateActionInputV1 {
                    expected_visibility_epoch: fence.visibility_epoch.map(|n| n.to_string()),
                    expected_restore_generation: fence.restore_generation.map(|n| n.to_string()),
                    request_id: request_id.unwrap_or_else(|| format!("slash:{}:{}", cmd, s::new_id())),
                    story_id: sid,
                    channel,
                    profile_id: pid,
                    model_override,
                    speaker_ids,
                    audience_ids,
                    group_secret_filter: false,
                    temperature_milli: None,
                    thinking_level: None,
                    narrator: None,
                    retry_of_attempt_id,
                    acknowledge_unresolved_dispatch,
                    action,
                },
            )
            .await?;
            Ok(SlashExecuteResultV1 {
                command: cmd.clone(),
                handled: true,
                message: format!("Submitted /{cmd} task {}", res.task.id),
                created_event: None,
                submitted_task: Some(TaskSubmitResultV1 {
                    task: super::convert::from_task(res.task),
                    deduplicated: res.deduplicated,
                }),
                data_json: None,
            })
        }
        _ => Ok(SlashExecuteResultV1 {
            command: cmd,
            handled: false,
            message: "Unknown slash command. Use /help to list available commands.".into(),
            created_event: None,
            submitted_task: None,
            data_json: None,
        }),
    }
}
