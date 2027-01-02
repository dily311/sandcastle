//! Multi-surface, reading and scheduling commands.

use tauri::State;

use crate::{
    ipc::{contract::IpcErrorV1, phase5_contract::*},
    AppState,
};

use super::phase1_commands::{decimal, encode, invalid, ready, required, track};
use crate::generation::proactive;
use story_core::{self as s, read_view as rv, schedule as q};

fn decode<T: serde::de::DeserializeOwned>(s: String) -> Result<T, IpcErrorV1> {
    serde_json::from_value(serde_json::Value::String(s)).map_err(|_| invalid())
}
pub(super) fn thread(row: s::Thread) -> Result<StoryThreadV1, IpcErrorV1> {
    let x = row.input;
    Ok(StoryThreadV1 {
        id: x.id.ok_or_else(invalid)?,
        story_id: x.story_id,
        channel: x.channel,
        surface_kind: decode(x.kind)?,
        title: x.title,
        participant_ids: x.participants,
        muted: x.muted,
        unread_count: row.unread,
        last_read_seq: row.last.to_string(),
        last_message: row.said.map(|(seq, body)| ThreadMessageV1 { seq: seq.to_string(), body }),
        created_at_ms: row.created.to_string(),
        updated_at_ms: row.updated.to_string(),
    })
}
fn annotation(a: rv::Annotation) -> Result<ReadAnnotationV1, IpcErrorV1> {
    Ok(ReadAnnotationV1 {
        id: a.id,
        story_id: a.story,
        viewer_id: a.viewer,
        event_seq: a.seq.to_string(),
        kind: decode(a.kind)?,
        start_offset: a.start,
        end_offset: a.end,
        color: a.color,
        note: a.note,
        created_at_ms: a.created.to_string(),
        updated_at_ms: a.updated.to_string(),
    })
}
fn progress(x: rv::Progress, id: &str, viewer: &str) -> ReadProgressV1 {
    ReadProgressV1 {
        story_id: id.into(),
        viewer_id: viewer.into(),
        last_read_seq: x.seq.to_string(),
        chapter_index: x.chapter,
        updated_at_ms: x.updated.to_string(),
    }
}
pub(crate) fn scheduled(e: q::Event) -> Result<ScheduledEventV1, IpcErrorV1> {
    Ok(ScheduledEventV1 {
        id: e.id,
        story_id: e.story,
        channel: e.channel,
        kind: decode(e.kind)?,
        actor_id: e.actor,
        audience_ids: e.audience,
        profile_id: e.profile,
        model_override: e.model,
        due_at_ms: e.due.to_string(),
        real_due_at_ms: e.real_due.to_string(),
        status: decode(e.status)?,
        trigger_reason: e.reason,
        task_id: e.task,
        delivered_event_seq: e.seq.map(|n| n.to_string()),
        nudge_count: e.nudges,
        created_at_ms: e.created.to_string(),
        updated_at_ms: e.updated.to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn surface_set_era_v1(_state: State<'_, AppState>, _input: SetStoryEraInputV1) -> Result<StoryEraSettingsV1, IpcErrorV1> {
    let x = _input;
    let skin = encode(x.era_skin)?;
    let labels = x.custom_labels_json.unwrap_or_else(|| "{}".into());
    let data = labels.clone();
    let id = x.story_id.clone();
    let updated = ready(&_state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| s::set_era(tx, &id, &skin, &data))
        .await
        .map_err(|e| track(&_state, e))?;
    Ok(StoryEraSettingsV1 {
        story_id: x.story_id,
        era_skin: x.era_skin,
        custom_labels_json: labels,
        updated_at_ms: updated.to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn surface_upsert_thread_v1(_state: State<'_, AppState>, _input: UpsertThreadInputV1) -> Result<StoryThreadV1, IpcErrorV1> {
    let x = _input;
    let fence = super::fence(x.expected_visibility_epoch, x.expected_restore_generation)?;
    let input = s::ThreadInput {
        id: x.id,
        story_id: x.story_id,
        channel: required(x.channel)?,
        kind: encode(x.surface_kind)?,
        title: required(x.title)?,
        participants: x.participant_ids,
        muted: x.muted,
    };
    thread(
        ready(&_state)?
            .operation()
            .await
            .db
            .execute_write(move |tx| {
                fence.check(tx)?;
                if input.channel.starts_with("notice:") {
                    return Err(s::INVALID);
                }
                s::authorize_room_audience(tx, &input.story_id, &input.participants)?;
                s::upsert_thread(tx, input)
            })
            .await
            .map_err(|e| track(&_state, e))?,
    )
}

#[tauri::command]
#[specta::specta]
pub async fn surface_list_threads_v1(_state: State<'_, AppState>, _story_id: String, _viewer_id: String) -> Result<Vec<StoryThreadV1>, IpcErrorV1> {
    ready(&_state)?
        .db
        .execute_read(move |tx| {
            s::authorize_viewer(tx, &_story_id, &_viewer_id)?;
            s::list_threads(tx, &_story_id, &_viewer_id)
        })
        .await
        .map_err(|e| track(&_state, e))?
        .into_iter()
        .map(thread)
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn surface_handoff_to_scene_v1(_state: State<'_, AppState>, _input: SceneHandoffInputV1) -> Result<SceneHandoffResultV1, IpcErrorV1> {
    let x = _input;
    let fence = super::fence(x.expected_visibility_epoch.clone(), x.expected_restore_generation.clone())?;
    let from_channel = x.from_channel.clone();
    let input = s::Handoff {
        story_id: x.story_id,
        from: x.from_channel,
        speakers: x.speaker_ids,
        audience: x.audience_ids,
        place: x.target_place,
        note: x.summary_note,
        limit: x.max_bridge_events.unwrap_or(6),
        confirm: x.confirm,
    };
    let store = ready(&_state)?.operation().await;
    let checked = move |tx: &s::StoryTransaction<'_>, input: s::Handoff| {
        fence.check(tx)?;
        s::authorize_visibility_scope(tx, &input.story_id, Some(&input.from), None)?;
        s::authorize_room_audience(tx, &input.story_id, &input.audience)?;
        s::handoff(tx, input)
    };
    let (events, handoff_summary, bridge) = if x.confirm {
        crate::script_runtime::place_event(&store, input.story_id.clone(), "scene".into(), input.place.clone(), fence, move |tx| {
            checked(tx, input.clone())
        })
        .await
    } else {
        store.db.execute_read(move |tx| checked(tx, input)).await
    }
    .map_err(|e| track(&_state, e))?;
    Ok(SceneHandoffResultV1 {
        confirmed: x.confirm,
        from_channel,
        preview_events: events.into_iter().map(TryInto::try_into).collect::<Result<_, _>>()?,
        handoff_summary,
        bridge_event: bridge.map(TryInto::try_into).transpose()?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn read_view_get_v1(_state: State<'_, AppState>, _input: ReadViewQueryV1) -> Result<ReadViewSnapshotV1, IpcErrorV1> {
    let x = _input.clone();
    let snap = ready(&_state)?
        .db
        .execute_read(move |tx| {
            s::authorize_viewer(tx, &x.story_id, &x.viewer_id)?;
            rv::snapshot(tx, &x.story_id, &x.viewer_id)
        })
        .await
        .map_err(|e| track(&_state, e))?;
    let mut chapters = vec![];
    for (i, events) in snap.chapters.into_iter().enumerate() {
        let chapter_index = i as u32;
        let first = events.first().ok_or_else(invalid)?;
        let story_date = s::story_date(first.at_ms);
        let start_seq = first.seq.to_string();
        let end_seq = events.last().ok_or_else(invalid)?.seq.to_string();
        let title = if first.kind == "chapter" && !first.body.trim().is_empty() {
            first.body.trim().to_owned()
        } else {
            format!("Chapter {} \u{2014} {story_date}", i + 1)
        };
        let mut items = vec![];
        for e in events {
            items.push(ReadViewItemV1 {
                chapter_index,
                render_style: rv::style(&snap.era, &e.channel),
                event: e.try_into()?,
            });
        }
        chapters.push(ReadViewChapterV1 {
            chapter_index,
            title,
            story_date,
            start_seq,
            end_seq,
            items,
        });
    }
    Ok(ReadViewSnapshotV1 {
        progress: snap.progress.map(|p| progress(p, &_input.story_id, &_input.viewer_id)),
        story_id: _input.story_id,
        viewer_id: _input.viewer_id,
        era_skin: decode(snap.era)?,
        chapters,
        annotations: snap.annotations.into_iter().map(annotation).collect::<Result<_, _>>()?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn read_annotations_list_v1(
    state: State<'_, AppState>,
    story_id: String,
    viewer_id: String,
    kind: Option<String>,
) -> Result<Vec<ReadAnnotationV1>, IpcErrorV1> {
    ready(&state)?
        .db
        .execute_read(move |tx| {
            s::authorize_viewer(tx, &story_id, &viewer_id)?;
            rv::list_annotations(tx, &story_id, &viewer_id, kind.as_deref())
        })
        .await
        .map_err(|e| track(&state, e))?
        .into_iter()
        .map(annotation)
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn read_annotation_upsert_v1(_state: State<'_, AppState>, _input: UpsertReadAnnotationInputV1) -> Result<ReadAnnotationV1, IpcErrorV1> {
    let x = _input;
    let fence = super::fence(x.expected_visibility_epoch, x.expected_restore_generation)?;
    let a = rv::Annotation {
        id: x.id.unwrap_or_else(s::new_id),
        story: x.story_id,
        viewer: x.viewer_id,
        seq: decimal(x.event_seq)?,
        kind: encode(x.kind)?,
        start: x.start_offset,
        end: x.end_offset,
        color: x.color.unwrap_or_else(|| "amber".into()),
        note: x.note.unwrap_or_default(),
        created: 0,
        updated: 0,
    };
    annotation(
        ready(&_state)?
            .operation()
            .await
            .db
            .execute_write(move |tx| {
                fence.check(tx)?;
                s::authorize_viewer(tx, &a.story, &a.viewer)?;
                s::authorize_event_access(tx, &a.story, a.seq)?;
                rv::annotate(tx, a)
            })
            .await
            .map_err(|e| track(&_state, e))?,
    )
}

#[tauri::command]
#[specta::specta]
pub async fn read_progress_set_v1(_state: State<'_, AppState>, _input: SetReadProgressInputV1) -> Result<ReadProgressV1, IpcErrorV1> {
    let x = _input.clone();
    let seq = decimal(x.last_read_seq)?;
    let fence = super::fence(x.expected_visibility_epoch.clone(), x.expected_restore_generation.clone())?;
    let p = ready(&_state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::authorize_viewer(tx, &x.story_id, &x.viewer_id)?;
            rv::set_progress(tx, &x.story_id, &x.viewer_id, seq, x.chapter_index)
        })
        .await
        .map_err(|e| track(&_state, e))?;
    Ok(progress(p, &_input.story_id, &_input.viewer_id))
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_upsert_routine_v1(_state: State<'_, AppState>, _input: UpsertRoutineInputV1) -> Result<CharacterRoutineV1, IpcErrorV1> {
    let x = _input;
    let id = x.id.unwrap_or_else(s::new_id);
    let scope = x.channel_scope.unwrap_or_else(|| "*".into());
    let row = q::Routine {
        id: id.clone(),
        precedence: id.clone(),
        scope: scope.clone(),
        mask: x.weekday_mask,
        start: x.start_minute,
        end: x.end_minute,
        status: encode(x.status)?,
        place: x.place.clone(),
        label: x.label.clone(),
    };
    let story = x.story_id.clone();
    let person = x.person_id.clone();
    let updated = ready(&_state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| q::upsert_routine(tx, &story, &person, &row))
        .await
        .map_err(|e| track(&_state, e))?;
    Ok(CharacterRoutineV1 {
        id,
        story_id: x.story_id,
        person_id: x.person_id,
        channel_scope: scope,
        weekday_mask: x.weekday_mask,
        start_minute: x.start_minute,
        end_minute: x.end_minute,
        status: x.status,
        place: x.place,
        label: x.label,
        updated_at_ms: updated.to_string(),
    })
}

/// How a story's characters may write first. Off until the person turns it on.
#[tauri::command]
#[specta::specta]
pub async fn schedule_get_proactive_policy_v1(state: State<'_, AppState>, story_id: String) -> Result<ProactivePolicyV1, IpcErrorV1> {
    let id = required(story_id)?;
    let story = id.clone();
    let ((p, updated), failing) = ready(&state)?
        .db
        .execute_read(move |tx| {
            s::story(tx, &story)?;
            Ok((q::policy(tx, &story)?, q::failing(tx, &story)?))
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(ProactivePolicyV1 {
        story_id: id,
        enabled: p.enabled,
        quiet_start_minute: p.start,
        quiet_end_minute: p.end,
        min_cooldown_ms: p.cooldown.to_string(),
        busy_debounce_ms: p.debounce.to_string(),
        max_daily_proactive: p.max,
        chattiness_milli: p.chat,
        failing,
        updated_at_ms: updated.to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_set_proactive_policy_v1(
    app: tauri::AppHandle,
    _state: State<'_, AppState>,
    _input: SetProactivePolicyInputV1,
) -> Result<ProactivePolicyV1, IpcErrorV1> {
    let x = _input;
    let p = q::Policy {
        enabled: x.enabled,
        start: x.quiet_start_minute,
        end: x.quiet_end_minute,
        cooldown: decimal(x.min_cooldown_ms.clone())?,
        debounce: decimal(x.busy_debounce_ms.clone())?,
        max: x.max_daily_proactive,
        chat: x.chattiness_milli,
    };
    let story = x.story_id.clone();
    let updated = ready(&_state)?
        .operation()
        .await
        .db
        .execute_write(move |tx| q::set_policy(tx, &story, &p))
        .await
        .map_err(|e| track(&_state, e))?;
    crate::away::keep_watch(&app, ready(&_state)?).await;
    Ok(ProactivePolicyV1 {
        story_id: x.story_id,
        enabled: x.enabled,
        quiet_start_minute: x.quiet_start_minute,
        quiet_end_minute: x.quiet_end_minute,
        min_cooldown_ms: x.min_cooldown_ms,
        busy_debounce_ms: x.busy_debounce_ms,
        max_daily_proactive: x.max_daily_proactive,
        chattiness_milli: x.chattiness_milli,
        failing: false,
        updated_at_ms: updated.to_string(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_evaluate_and_enqueue_v1(_state: State<'_, AppState>, _input: EvaluateProactiveInputV1) -> Result<ProactiveEvalResultV1, IpcErrorV1> {
    proactive::evaluate(ready(&_state)?, &super::require_engine(&_state)?, _input).await
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_list_events_v1(_state: State<'_, AppState>, _story_id: String, _include_terminal: bool) -> Result<Vec<ScheduledEventV1>, IpcErrorV1> {
    ready(&_state)?
        .db
        .execute_read(move |tx| q::list(tx, &_story_id, _include_terminal))
        .await
        .map_err(|e| track(&_state, e))?
        .into_iter()
        .map(scheduled)
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn schedule_cancel_event_v1(_state: State<'_, AppState>, _event_id: String) -> Result<ScheduledEventV1, IpcErrorV1> {
    scheduled(proactive::cancel(ready(&_state)?, &super::require_engine(&_state)?, _event_id).await?)
}
