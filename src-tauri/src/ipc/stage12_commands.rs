//! IPC command handlers for Stage 1 & Stage 2 backend completeness:
//! missing CRUD, cursor pagination, swipes, explicit delayed replies,
//! generation modes, OAuth2 PKCE, global app settings, chat JSONL IO,
//! entity assets, and slash command execution.

use chrono::{NaiveDateTime, TimeZone, Utc};
use provider_core as p;
use serde_json::json;
use story_core::{self as s, read_view as rv, schedule as q};
use sync_core::oauth::{OAuthCompleteOptions, OAuthStartOptions};
use tavern as t;
use tauri::State;

use crate::{
    app_settings::{AppSettingsPatchV1, AppSettingsV1},
    generation::{actions, proactive},
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        extras_contract::TavernExportResultV1,
        phase1_contract::{EventRecordV1, PersonRecordV1, StoryRecordV1},
        phase5_contract::{
            CharacterRoutineV1, EraSkinV1, RoutineStatusV1, ScheduledEventV1,
            StoryEraSettingsV1, StoryThreadV1, SurfaceKindV1,
        },
        phase6_contract::SyncStatusV1,
        stage12_contract::*,
    },
    lifecycle::AppLifecycleState,
    AppState,
};

use super::{
    phase1_commands::{
        content, decimal, error, ids, invalid, normalize_optional_id, provider_error, ready,
        required, track,
    },
    require_engine,
};

fn decode<T: serde::de::DeserializeOwned>(value: String) -> Result<T, IpcErrorV1> {
    serde_json::from_value(serde_json::Value::String(value)).map_err(|_| invalid())
}

fn thread_v1(row: s::Thread) -> Result<StoryThreadV1, IpcErrorV1> {
    let x = row.input;
    Ok(StoryThreadV1 {
        id: x.id.ok_or_else(invalid)?,
        story_id: x.story_id,
        channel: x.channel,
        surface_kind: decode::<SurfaceKindV1>(x.kind)?,
        title: x.title,
        participant_ids: x.participants,
        muted: x.muted,
        unread_count: row.unread,
        last_read_seq: row.last.to_string(),
        created_at_ms: row.created.to_string(),
        updated_at_ms: row.updated.to_string(),
    })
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

fn sanitize_stem(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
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
pub async fn story_update_person_v1(
    state: State<'_, AppState>,
    input: UpdatePersonInputV1,
) -> Result<PersonRecordV1, IpcErrorV1> {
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
pub async fn story_update_v1(
    state: State<'_, AppState>,
    input: UpdateStoryInputV1,
) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let req = s::UpdateStoryInput {
        id: required(input.id)?,
        title: input.title.map(required).transpose()?,
        persona_id: normalize_optional_id(input.persona_id),
        clear_persona: input.clear_persona.unwrap_or(false),
        meta_json: input.meta_json,
    };
    let row = store
        .db
        .execute_write(move |tx| s::update_story(tx, req))
        .await
        .map_err(|e| track(&state, e))?;
    row.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn person_set_assets_v1(
    state: State<'_, AppState>,
    input: EntityAssetsInputV1,
) -> Result<PersonRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let target_id = required(input.target_id)?;
    let assets = s::EntityAssets {
        avatar_blob_sha256: normalize_optional_id(input.avatar_blob_sha256),
        background_blob_sha256: normalize_optional_id(input.background_blob_sha256),
        expressions: input
            .expressions
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e.label, e.blob_sha256))
            .collect(),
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
pub async fn story_set_assets_v1(
    state: State<'_, AppState>,
    input: EntityAssetsInputV1,
) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let target_id = required(input.target_id)?;
    let assets = s::EntityAssets {
        avatar_blob_sha256: normalize_optional_id(input.avatar_blob_sha256),
        background_blob_sha256: normalize_optional_id(input.background_blob_sha256),
        expressions: input
            .expressions
            .unwrap_or_default()
            .into_iter()
            .map(|e| (e.label, e.blob_sha256))
            .collect(),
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
pub async fn provider_delete_profile_v1(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<DeleteProfileResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let id = required(profile_id)?;
    let secrets = store.secrets.clone();
    let res = store
        .db
        .execute_write(move |tx| p::delete_profile(tx, secrets.as_ref(), &id).map_err(provider_error))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(DeleteProfileResultV1 {
        deleted: res.deleted,
        disabled_due_to_history: res.disabled_due_to_history,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn surface_get_era_v1(
    state: State<'_, AppState>,
    story_id: String,
) -> Result<StoryEraSettingsV1, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let row = store
        .db
        .execute_read(move |tx| s::get_era(tx, &sid))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(StoryEraSettingsV1 {
        story_id: row.story_id,
        era_skin: decode::<EraSkinV1>(row.era_skin)?,
        custom_labels_json: row.custom_labels_json,
        updated_at_ms: row.updated_at_ms.to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn surface_mark_thread_read_v1(
    state: State<'_, AppState>,
    input: MarkThreadReadInputV1,
) -> Result<StoryThreadV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let tid = required(input.thread_id)?;
    let viewer = required(input.viewer_id)?;
    let seq = input.last_read_seq.map(decimal).transpose()?;
    let row = store
        .db
        .execute_write(move |tx| s::mark_thread_read(tx, &sid, &tid, &viewer, seq))
        .await
        .map_err(|e| track(&state, e))?;
    thread_v1(row)
}

#[tauri::command]
#[specta::specta]
pub async fn surface_delete_thread_v1(
    state: State<'_, AppState>,
    input: DeleteThreadInputV1,
) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let tid = required(input.thread_id)?;
    store
        .db
        .execute_write(move |tx| s::delete_thread(tx, &sid, &tid))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn read_annotation_delete_v1(
    state: State<'_, AppState>,
    input: DeleteAnnotationInputV1,
) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let viewer = required(input.viewer_id)?;
    let aid = required(input.annotation_id)?;
    store
        .db
        .execute_write(move |tx| rv::delete_annotation(tx, &sid, &viewer, &aid))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_list_routines_v1(
    state: State<'_, AppState>,
    story_id: String,
    person_id: Option<String>,
) -> Result<Vec<CharacterRoutineV1>, IpcErrorV1> {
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
pub async fn schedule_delete_routine_v1(
    state: State<'_, AppState>,
    input: DeleteRoutineInputV1,
) -> Result<(), IpcErrorV1> {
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
pub async fn story_timeline_page_v1(
    state: State<'_, AppState>,
    input: TimelinePageInputV1,
) -> Result<TimelinePageV1, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(input.story_id)?;
    let channel = normalize_optional_id(input.channel);
    let viewers = ids(input.viewer_ids.unwrap_or_default())?;
    let before = input.before_seq.map(decimal).transpose()?;
    let after = input.after_seq.map(decimal).transpose()?;
    let limit = input.limit.unwrap_or(50);
    let page = store
        .db
        .execute_read(move |tx| {
            s::timeline_page(tx, &sid, channel.as_deref(), &viewers, before, after, limit)
        })
        .await
        .map_err(|e| track(&state, e))?;
    let events: Vec<EventRecordV1> = page
        .events
        .into_iter()
        .map(TryInto::try_into)
        .collect::<Result<_, _>>()?;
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
pub async fn story_list_swipes_v1(
    state: State<'_, AppState>,
    story_id: String,
    event_seq: String,
) -> Result<Vec<EventSwipeV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let seq = decimal(event_seq)?;
    let rows = store
        .db
        .execute_read(move |tx| s::list_swipes(tx, &sid, seq))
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
pub async fn schedule_delayed_reply_v1(
    state: State<'_, AppState>,
    input: ScheduleDelayedReplyInputV1,
) -> Result<ScheduledEventV1, IpcErrorV1> {
    let store = ready(&state)?;
    proactive::schedule_delayed_reply(store, input).await
}

// ---------------------------------------------------------------------------
// 4. Extended Generation Modes (Regenerate / Continue / Ghostwrite / Utility)
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn generate_action_v1(
    state: State<'_, AppState>,
    input: GenerateActionInputV1,
) -> Result<TaskSubmitResultV1, IpcErrorV1> {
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
pub async fn sync_oauth_start_v1(
    state: State<'_, AppState>,
    input: SyncOAuthStartInputV1,
) -> Result<SyncOAuthStartResultV1, IpcErrorV1> {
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
pub async fn sync_oauth_complete_v1(
    state: State<'_, AppState>,
    input: SyncOAuthCompleteInputV1,
) -> Result<SyncStatusV1, IpcErrorV1> {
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
pub fn app_settings_set_v1(
    state: State<'_, AppState>,
    patch: AppSettingsPatchV1,
) -> Result<AppSettingsV1, IpcErrorV1> {
    state
        .settings
        .update(patch)
        .map_err(|_| error("APP_SETTINGS_IO_ERROR"))
}

#[tauri::command]
#[specta::specta]
pub fn app_settings_reset_prompts_v1(
    state: State<'_, AppState>,
) -> Result<AppSettingsV1, IpcErrorV1> {
    state
        .settings
        .reset_utility_prompts()
        .map_err(|_| error("APP_SETTINGS_IO_ERROR"))
}

/// Erases every story, setting, key, and automatic backup on this device, then restarts.
/// Exported backups and the copy on the sync target stay.
#[tauri::command]
#[specta::specta]
pub fn data_reset_all_v1(app: tauri::AppHandle, state: State<'_, AppState>, confirm: bool) -> Result<DataResetResultV1, IpcErrorV1> {
    if !confirm {
        return Err(invalid());
    }
    match state.lifecycle.current_state() {
        AppLifecycleState::Ready | AppLifecycleState::Degraded { .. } => {}
        // A broken database is when a reset is needed most, but another process's data is not ours.
        AppLifecycleState::InitializationFailed { code, .. } if code != "INSTANCE_ALREADY_RUNNING" => {}
        _ => return Err(error("STORY_STORE_UNAVAILABLE")),
    }
    crate::data_reset::request(&state.app_data_dir).map_err(|_| error("DATA_RESET_IO_ERROR"))?;
    crate::trigger_nonblocking_shutdown(&app, "data_reset", cfg!(desktop));
    Ok(DataResetResultV1 { restarting: cfg!(desktop) })
}

// ---------------------------------------------------------------------------
// 7. SillyTavern `.jsonl` Chat Log Import / Export
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn tavern_import_chat_jsonl_v1(
    state: State<'_, AppState>,
    input: TavernImportChatJsonlInputV1,
) -> Result<TavernImportChatJsonlResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let raw_bytes = t::decode_import(&input.payload_base64)
        .map_err(|_| error("TAVERN_PARSE_ERROR"))?;
    let log = t::parse_chat_jsonl(&raw_bytes).map_err(|_| error("TAVERN_PARSE_ERROR"))?;
    let persona_id = required(input.persona_id)?;
    let character_id = required(input.character_id)?;
    let story_id_opt = normalize_optional_id(input.story_id);
    let title_opt = normalize_optional_id(input.title);
    let channel = normalize_optional_id(input.channel).unwrap_or_else(|| "scene".into());
    let hook = store.hook.clone();

    let (story_id, imported_events, imported_swipes) = store
        .db
        .execute_write(move |tx| {
            s::person_name(tx, &persona_id)?;
            s::person_name(tx, &character_id)?;
            let sid = match story_id_opt {
                Some(id) => {
                    s::story(tx, &id)?;
                    id
                }
                None => {
                    let title = title_opt.unwrap_or_else(|| {
                        if log.header.character_name.trim().is_empty() {
                            "Imported Chat".into()
                        } else {
                            format!("{} — Imported", log.header.character_name.trim())
                        }
                    });
                    let first_ts = log
                        .messages
                        .first()
                        .and_then(|m| m.at_ms)
                        .unwrap_or_else(s::now_ms);
                    s::create_story(
                        tx,
                        s::CreateStoryInput {
                            id: None,
                            title,
                            persona_id: Some(persona_id.clone()),
                            clock_driver: "manual".into(),
                            initial_clock_at_ms: first_ts,
                            clock_cap_hours: None,
                            meta_json: None,
                        },
                    )?
                    .id
                }
            };
            s::add_cast_member(tx, &sid, &character_id)?;
            let audience = vec![persona_id.clone(), character_id.clone()];
            let mut ev_count = 0u32;
            let mut swipe_count = 0u32;

            for msg in log.messages {
                let (kind, actor_id) = if msg.is_system {
                    ("system".to_owned(), None)
                } else if msg.is_user {
                    ("user".to_owned(), Some(persona_id.clone()))
                } else {
                    ("assistant".to_owned(), Some(character_id.clone()))
                };
                let initial_body = msg
                    .swipes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| msg.mes.clone());
                if initial_body.trim().is_empty() {
                    continue;
                }
                let ev = s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: sid.clone(),
                        uid: None,
                        channel: channel.clone(),
                        kind,
                        actor_id,
                        place: None,
                        body: initial_body,
                        audience_ids: audience.clone(),
                        at_ms: msg.at_ms,
                        meta_json: None,
                    },
                )?;
                ev_count += 1;
                if msg.swipes.len() > 1 {
                    for alt in msg.swipes.iter().skip(1) {
                        if !alt.trim().is_empty() {
                            s::append_swipe(tx, hook.as_ref(), &sid, ev.seq, alt.clone())?;
                            swipe_count += 1;
                        }
                    }
                    let target_idx = (msg.swipe_id as u32).min((msg.swipes.len() - 1) as u32);
                    let _ = s::mutate_event(
                        tx,
                        hook.as_ref(),
                        &sid,
                        ev.seq,
                        s::EventMutation::SelectSwipe(target_idx),
                    );
                }
            }
            Ok((sid, ev_count, swipe_count))
        })
        .await
        .map_err(|e| track(&state, e))?;

    Ok(TavernImportChatJsonlResultV1 {
        story_id,
        imported_events,
        imported_swipes,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_export_chat_jsonl_v1(
    state: State<'_, AppState>,
    input: TavernExportChatJsonlInputV1,
) -> Result<TavernExportResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(input.story_id)?;
    let channel = normalize_optional_id(input.channel);
    let viewers = ids(input.viewer_ids.unwrap_or_default())?;

    let (title, log) = store
        .db
        .execute_read(move |tx| {
            let tl = s::timeline(tx, &sid, channel.as_deref(), &viewers, u32::MAX)?;
            let user_name = tl
                .story
                .persona_id
                .as_deref()
                .and_then(|pid| s::person_name(tx, pid).ok())
                .unwrap_or_else(|| "User".into());
            let mut char_name = tl.story.title.clone();
            let mut messages = Vec::with_capacity(tl.events.len());
            for ev in tl.events {
                if ev.kind == "chapter" {
                    continue;
                }
                let is_user = ev.kind == "user"
                    || (ev.actor_id.is_some() && ev.actor_id == tl.story.persona_id);
                let is_system = ev.kind == "system" || ev.kind == "narrator";
                let name = ev.actor_name.clone().unwrap_or_else(|| {
                    if is_user {
                        user_name.clone()
                    } else if is_system {
                        "System".into()
                    } else {
                        char_name.clone()
                    }
                });
                if !is_user && !is_system && char_name == tl.story.title {
                    char_name = name.clone();
                }
                let swipe_rows = s::list_swipes(tx, &sid, ev.seq).unwrap_or_default();
                let swipe_id = swipe_rows
                    .iter()
                    .position(|sw| sw.is_active)
                    .unwrap_or(0);
                let swipes: Vec<String> = swipe_rows.into_iter().map(|sw| sw.body).collect();
                messages.push(t::TavernChatMessage {
                    name,
                    is_user,
                    is_system,
                    send_date: Some(ev.at_ms.to_string()),
                    mes: ev.body,
                    swipes,
                    swipe_id,
                    at_ms: Some(ev.at_ms),
                });
            }
            let log = t::TavernChatLog {
                header: t::TavernChatHeader {
                    user_name,
                    character_name: char_name,
                    create_date: Some(tl.story.created_at_ms.to_string()),
                    chat_metadata: json!({ "sandcastleStoryId": tl.story.id }),
                },
                messages,
            };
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
    let (num_str, unit) = rest.split_at(rest.len() - 1);
    let value: i64 = num_str.parse().ok()?;
    let unit_ms = match unit {
        "m" | "M" => 60_000i64,
        "h" | "H" => 3_600_000i64,
        "d" | "D" => 86_400_000i64,
        _ => return None,
    };
    value.checked_mul(unit_ms)?.checked_mul(sign)
}

#[tauri::command]
#[specta::specta]
pub async fn slash_execute_v1(
    state: State<'_, AppState>,
    input: SlashExecuteInputV1,
) -> Result<SlashExecuteResultV1, IpcErrorV1> {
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
            message: if summary.is_empty() {
                "Unknown command".into()
            } else {
                summary
            },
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
    let profile_id = normalize_optional_id(input.profile_id)
        .or_else(|| state.settings.get().default_profile_id);
    let model_override = normalize_optional_id(input.model_override)
        .or_else(|| state.settings.get().default_model);

    match cmd.as_str() {
        "send" | "sys" => {
            let body = content(parsed.raw_rest)?;
            let is_sys = cmd == "sys";
            let ev_actor = if is_sys { None } else { actor_id };
            let ev = store
                .db
                .execute_write(move |tx| {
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
            let kind = parsed
                .flags
                .get("kind")
                .cloned()
                .unwrap_or_else(|| "intent".into());
            let note_key = parsed
                .flags
                .get("key")
                .cloned()
                .unwrap_or_else(|| format!("slash.{}", s::new_id()));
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
            let lower = raw.to_ascii_lowercase();
            let snap = store
                .db
                .execute_write(move |tx| {
                    let current = s::story(tx, &sid)?.clock;
                    let req = if lower == "pause" {
                        s::SetClockInput {
                            story_id: sid,
                            driver: None,
                            clock_at_ms: None,
                            paused: Some(true),
                            story_cap_hours: None,
                            clear_story_cap: Some(false),
                        }
                    } else if lower == "resume" {
                        s::SetClockInput {
                            story_id: sid,
                            driver: None,
                            clock_at_ms: None,
                            paused: Some(false),
                            story_cap_hours: None,
                            clear_story_cap: Some(false),
                        }
                    } else if let Some(delta) = parse_clock_delta_ms(&raw) {
                        s::SetClockInput {
                            story_id: sid,
                            driver: None,
                            clock_at_ms: Some(current.effective_clock_at_ms.saturating_add(delta)),
                            paused: None,
                            story_cap_hours: None,
                            clear_story_cap: Some(false),
                        }
                    } else if let Ok(ndt) = NaiveDateTime::parse_from_str(&raw, "%Y-%m-%d %H:%M") {
                        let ts = Utc.from_utc_datetime(&ndt).timestamp_millis();
                        s::SetClockInput {
                            story_id: sid,
                            driver: None,
                            clock_at_ms: Some(ts),
                            paused: None,
                            story_cap_hours: None,
                            clear_story_cap: Some(false),
                        }
                    } else {
                        return Err(s::INVALID);
                    };
                    s::set_clock(tx, req)
                })
                .await
                .map_err(|e| track(&state, e))?;
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!(
                    "Story clock updated (effectiveAtMs={}, paused={})",
                    snap.effective_clock_at_ms, snap.paused
                ),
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
                .execute_write(move |tx| {
                    let seq = match seq_opt {
                        Some(s) => s,
                        None => s::tip_seq(tx, &sid)?,
                    };
                    s::fork_story(tx, &sid, seq, &title)
                })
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
                _ => store
                    .db
                    .execute_read(move |tx| s::list_cast(tx, &sid))
                    .await
                    .map_err(|e| track(&state, e))?,
            };
            let names: Vec<_> = members.iter().map(|m| m.name.clone()).collect();
            Ok(SlashExecuteResultV1 {
                command: cmd,
                handled: true,
                message: format!("Cast ({}): {}", names.len(), names.join(", ")),
                created_event: None,
                submitted_task: None,
                data_json: Some(
                    json!(members.into_iter().map(|m| json!({"personId": m.person_id, "name": m.name, "kind": m.kind})).collect::<Vec<_>>()).to_string(),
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
                store
                    .db
                    .execute_write(move |tx| s::handoff(tx, handoff_input))
                    .await
            } else {
                store
                    .db
                    .execute_read(move |tx| s::handoff(tx, handoff_input))
                    .await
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
            let index: u32 = parsed
                .args
                .first()
                .ok_or_else(invalid)?
                .parse()
                .map_err(|_| invalid())?;
            let seq_opt = parsed.flags.get("seq").cloned().map(decimal).transpose()?;
            let hook = store.hook.clone();
            let ev = store
                .db
                .execute_write(move |tx| {
                    let seq = match seq_opt {
                        Some(s) => s,
                        None => s::latest_channel_seq(tx, &sid, &channel)?,
                    };
                    s::mutate_event(
                        tx,
                        hook.as_ref(),
                        &sid,
                        seq,
                        s::EventMutation::SelectSwipe(index),
                    )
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
                    .execute_read(move |tx| s::search_global(tx, &query, &audience_ids, 20))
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
                    .execute_read(move |tx| s::search(tx, &sid, &query, &audience_ids, 20))
                    .await
                    .map_err(|e| track(&state, e))?;
                Ok(SlashExecuteResultV1 {
                    command: cmd,
                    handled: true,
                    message: format!("Found {} match(es)", hits.len()),
                    created_event: None,
                    submitted_task: None,
                    data_json: Some(
                        json!(hits
                            .into_iter()
                            .map(|e| json!({"seq": e.seq.to_string(), "body": e.body}))
                            .collect::<Vec<_>>())
                        .to_string(),
                    ),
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
                    request_id: format!("slash:{}:{}", cmd, s::new_id()),
                    story_id: sid,
                    channel,
                    profile_id: pid,
                    model_override,
                    speaker_ids,
                    audience_ids,
                    group_secret_filter: false,
                    temperature_milli: None,
                    thinking_level: None,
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
