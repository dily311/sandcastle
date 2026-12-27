//! Generation, review and provider discovery.

use tauri::State;

use crate::{
    ipc::{
        contract::{IpcErrorV1, TaskSubmitResultV1},
        phase2_contract::*,
    },
    AppState,
};

use super::phase1_commands::{provider_error, ready, required, track};
use crate::generation;
use story_core as s;

impl From<s::HeldDraft> for HeldDraftV1 {
    fn from(x: s::HeldDraft) -> Self {
        Self {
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
    let hook = store.hook.clone();
    let (draft, event) = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            let (story, channel, audience): (String, String, String) = tx
                .query_row("SELECT story_id,channel,audience_ids_json FROM held_drafts WHERE id=?", [&id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .map_err(|_| s::StoryCoreError::Domain("HELD_DRAFT_NOT_FOUND"))?;
            let audience: Vec<String> = serde_json::from_str(&audience).unwrap_or_default();
            if !s::persona_may_see(s::active_persona(tx, &story)?.as_deref(), &channel, &audience) {
                return Err(s::StoryCoreError::Domain("HELD_DRAFT_NOT_FOUND"));
            }
            let (draft, event) = s::resolve_held_draft(tx, &id, action == HeldDraftActionV1::CommitAnyway)?;
            if let Some(ev) = &event {
                hook.note_committed(tx, ev)?;
            }
            Ok((draft, event))
        })
        .await
        .map_err(|e| track(&state, e))?;
    if let Some(ev) = &event {
        generation::memory_jobs::maybe_auto_extract(&store, &ev.story_id, &ev.channel, None, None).await;
    }
    Ok(ResolveHeldDraftResultV1 {
        draft: draft.into(),
        committed_event: event.map(TryInto::try_into).transpose()?,
    })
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
