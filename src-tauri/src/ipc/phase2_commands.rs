//! Generation, review and provider discovery.

use tauri::State;

use crate::{
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        phase2_contract::*,
    },
    AppState,
};

use super::{
    phase1_commands::{provider_error, ready, required, track},
    stage12_contract::GenerateActionOutcomePayloadV1,
};
use crate::generation;
use story_core as s;

impl From<s::HeldDraft> for HeldDraftV1 {
    fn from(x: s::HeldDraft) -> Self {
        let binding = generation::held::binding_of(&x).ok().flatten();
        Self {
            action_mode: match x.action_mode.as_str() {
                "regenerate" => HeldDraftModeV1::Regenerate,
                "continue" => HeldDraftModeV1::Continue,
                _ => HeldDraftModeV1::Reply,
            },
            target_event_seq: binding.as_ref().map(|b| b.target_seq.to_string()),
            original_swipe_index: binding.map(|b| b.active_swipe_index),
            id: x.id,
            attempt_id: x.attempt_id,
            story_id: x.story_id,
            channel: x.channel,
            actor_id: x.actor_id,
            audience_ids: x.audience_ids,
            content: x.content,
            conflict_reason: x.conflict_reason,
            snapshot_seq: x.snapshot_seq.to_string(),
            current_seq: x.current_seq.to_string(),
            status: match x.status.as_str() {
                "committed" => HeldDraftStatusV1::Committed,
                "discarded" => HeldDraftStatusV1::Discarded,
                _ => HeldDraftStatusV1::Pending,
            },
            created_at_ms: x.created_at_ms.to_string(),
            resolved_at_ms: x.resolved_at_ms.map(|n| n.to_string()),
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn generate_start_v1(state: State<'_, AppState>, input: StartGenerateInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let mgr = super::require_engine(&state)?;
    let res = generation::admit(store, &mgr, input).await?;
    Ok(TaskSubmitResultV1 {
        task: super::convert::from_task(res.task),
        deduplicated: res.deduplicated,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn generate_list_held_drafts_v1(state: State<'_, AppState>, story_id: String, include_resolved: bool) -> Result<Vec<HeldDraftV1>, IpcErrorV1> {
    let id = required(story_id)?;
    let drafts = ready(&state)?
        .db
        .execute_read(move |tx| {
            let persona = s::active_persona(tx, &id)?;
            let mut drafts = s::list_held_drafts(tx, &id, include_resolved)?;
            drafts.retain(|d| s::persona_may_see(persona.as_deref(), &d.channel, &d.audience_ids));
            Ok(drafts)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(drafts.into_iter().map(Into::into).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn generate_resolve_held_draft_v1(
    state: State<'_, AppState>,
    draft_id: String,
    action: HeldDraftActionV1,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<ResolveHeldDraftResultV1, IpcErrorV1> {
    let id = required(draft_id)?;
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let (draft, event) = generation::held::resolve(&store, id, action, fence).await.map_err(|e| track(&state, e))?;
    if let Some(ev) = &event {
        generation::memory_jobs::maybe_auto_extract(&store, &ev.story_id, &ev.channel, None, None).await;
    }
    Ok(ResolveHeldDraftResultV1 {
        draft: draft.into(),
        committed_event: event.map(TryInto::try_into).transpose()?,
    })
}

/// Paid drafts of this room the writing box has not taken yet, whatever happened to the task list.
#[tauri::command]
#[specta::specta]
pub async fn story_pending_drafts_v1(state: State<'_, AppState>, story_id: String, channel: String) -> Result<Vec<PendingDraftV1>, IpcErrorV1> {
    let (story, channel) = (required(story_id)?, required(channel)?);
    ready(&state)?
        .db
        .execute_read(move |tx| pending_drafts(tx, &story, &channel))
        .await
        .map_err(|e| track(&state, e))
}

pub(crate) fn pending_drafts(tx: &s::StoryTransaction<'_>, story: &str, channel: &str) -> s::Result<Vec<PendingDraftV1>> {
    s::authorize_visibility_scope(tx, story, Some(channel), None)?;
    let persona = s::active_persona(tx, story)?;
    let mut out = vec![];
    for d in s::pending_drafts(tx, story, channel)? {
        if d.persona_id != persona || !s::persona_may_see(persona.as_deref(), &d.channel, &d.audience_ids) {
            continue;
        }
        let Ok(GenerateActionOutcomePayloadV1::Draft { text, settled_microusd, .. }) = serde_json::from_str(&d.result_json) else {
            continue;
        };
        out.push(PendingDraftV1 {
            request_id: d.request_id,
            task_id: d.task_id,
            story_id: story.to_owned(),
            channel: d.channel,
            text,
            settled_microusd,
            created_at_ms: d.created_at.to_string(),
        });
    }
    Ok(out)
}

/// Stopped replies of this room that may still be kept, however far back their tasks are.
#[tauri::command]
#[specta::specta]
pub async fn story_eligible_partial_replies_v1(
    state: State<'_, AppState>,
    story_id: String,
    channel: String,
) -> Result<Vec<EligiblePartialReplyV1>, IpcErrorV1> {
    let (story, channel) = (required(story_id)?, required(channel)?);
    let store = ready(&state)?;
    let mgr = super::require_engine(&state)?;
    eligible_partial_replies(store, &mgr, story, channel).await.map_err(|e| track(&state, e))
}

pub(crate) async fn eligible_partial_replies(
    store: &crate::story_store::StoryStore,
    mgr: &task_core::TaskManager,
    story: String,
    channel: String,
) -> s::Result<Vec<EligiblePartialReplyV1>> {
    let (read_story, read_channel) = (story.clone(), channel.clone());
    let found = store
        .db
        .execute_read(move |tx| {
            s::authorize_visibility_scope(tx, &read_story, Some(&read_channel), None)?;
            let mut found = vec![];
            for p in s::frontier_partial_replies(tx, &read_story, &read_channel)? {
                let audience = generation::keep::KeptSnapshot::parse(&p.generation_snapshot_json)?.audience().to_vec();
                if generation::keep::authorized(tx, &p.story_id, &p.channel, &audience).is_ok() {
                    found.push(p);
                }
            }
            Ok(found)
        })
        .await?;
    let ids = found.iter().map(|p| p.task_id.clone()).collect();
    let tasks: std::collections::HashMap<String, task_core::TaskRecord> = mgr
        .query(task_core::TaskQuery::Ids(ids))
        .await
        .map_err(|e| s::StoryCoreError::Domain(e.code()))?
        .into_iter()
        .map(|t| (t.id.clone(), t))
        .collect();
    let current = store.gate.current();
    let mut out = vec![];
    for p in found {
        let Some(task) = tasks.get(&p.task_id) else { continue };
        let fresh = generation::task_envelope::decode(task.spec_version, &task.spec_json).is_ok_and(|(g, _)| g == current);
        let keepable = matches!(
            task.status,
            task_core::TaskStatus::Failed | task_core::TaskStatus::Cancelled | task_core::TaskStatus::Interrupted
        );
        if !fresh || !keepable || task.attempts.last().is_none_or(|a| a.id != p.attempt_id) {
            continue;
        }
        let target = generation::keep::target_seq(&p);
        out.push(EligiblePartialReplyV1 {
            attempt_id: p.attempt_id,
            task_id: p.task_id,
            request_id: task.request_id.clone(),
            story_id: p.story_id,
            channel: p.channel,
            mode: p.mode,
            text: p.reply_text,
            target_event_seq: target.map(|n| n.to_string()),
            created_at_ms: p.created_at.to_string(),
        });
    }
    Ok(out)
}

/// Keeps a stopped reply as it stood. Only the current try of its group, once.
#[tauri::command]
#[specta::specta]
pub async fn accept_partial_reply_v1(
    state: State<'_, AppState>,
    attempt_id: String,
    expected_visibility_epoch: String,
    expected_restore_generation: String,
) -> Result<AcceptPartialReplyResultV1, IpcErrorV1> {
    let attempt = required(attempt_id)?;
    let fence = super::fence(Some(expected_visibility_epoch), Some(expected_restore_generation))?;
    let store = ready(&state)?.operation().await;
    let mgr = super::require_engine(&state)?;
    let (event, result_json) = generation::keep::accept(&store, &mgr, attempt, fence).await?;
    generation::memory_jobs::maybe_auto_extract(&store, &event.story_id, &event.channel, None, None).await;
    Ok(AcceptPartialReplyResultV1 {
        event: event.try_into()?,
        result_json,
    })
}

/// The writing box has the draft, or the person let it go.
#[tauri::command]
#[specta::specta]
pub async fn story_ack_draft_v1(
    state: State<'_, AppState>,
    request_id: String,
    expected_visibility_epoch: String,
    expected_restore_generation: String,
) -> Result<(), IpcErrorV1> {
    let request = required(request_id)?;
    let fence = super::fence(Some(expected_visibility_epoch), Some(expected_restore_generation))?;
    ready(&state)?
        .db
        .execute_write(move |tx| ack_draft(tx, &request, fence))
        .await
        .map_err(|e| track(&state, e))
}

pub(crate) fn ack_draft(tx: &s::StoryTransaction<'_>, request: &str, fence: s::VisibilityFence) -> s::Result<()> {
    const NOT_FOUND: s::StoryCoreError = s::StoryCoreError::Domain("DRAFT_NOT_FOUND");
    fence.check(tx)?;
    let (story, d) = s::draft_receipt(tx, request)?;
    let persona = s::active_persona(tx, &story).map_err(|_| NOT_FOUND)?;
    if d.persona_id != persona || !s::persona_may_see(persona.as_deref(), &d.channel, &d.audience_ids) {
        return Err(NOT_FOUND);
    }
    s::authorize_visibility_scope(tx, &story, Some(&d.channel), None).map_err(|_| NOT_FOUND)?;
    s::ack_draft(tx, request)
}

#[tauri::command]
#[specta::specta]
pub async fn generate_list_cache_diagnostics_v1(state: State<'_, AppState>, story_id: String, limit: u32) -> Result<Vec<CacheDiagnosticV1>, IpcErrorV1> {
    let id = required(story_id)?;
    let story_id_copy = id.clone();
    let rows = ready(&state)?
        .db
        .execute_read(move |tx| provider_core::list_cache_diagnostics(tx, &id, limit).map_err(provider_error))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let x = row.data;
            CacheDiagnosticV1 {
                id: row.id,
                story_id: story_id_copy.clone(),
                epoch: x.epoch.to_string(),
                prefix_hash: x.prefix_hash,
                prefix_tokens: x.prefix_tokens,
                dynamic_tokens: x.dynamic_tokens,
                actual_cached_tokens: x.actual_cached_tokens,
                cache_write_tokens: x.cache_write_tokens,
                break_reason: x.break_reason,
                input_tokens: row.input_tokens,
                created_at_ms: row.created_at_ms.to_string(),
            }
        })
        .collect())
}

#[tauri::command]
#[specta::specta]
pub async fn provider_list_models_v1(state: State<'_, AppState>, profile_id: String) -> Result<Vec<String>, IpcErrorV1> {
    generation::models(ready(&state)?, required(profile_id)?).await.map_err(|e| track(&state, e))
}
