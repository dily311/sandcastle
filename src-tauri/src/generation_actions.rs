//! Extended generation modes (`generate_action_v1`):
//! - `Regenerate`: generate an alternative response and append it as a new active swipe
//! - `Continue`: seamlessly extend the target assistant event's body
//! - `Ghostwrite`: draft a reply from the user persona's perspective (0 events committed)
//! - `UtilityGen`: `/gen` (story-aware) or `/genraw` (raw prompt) utility generation (0 events committed)

use super::*;
use ipc::{
    phase1_commands::{decimal, invalid, normalize_optional_id, provider_error, required},
    stage12_contract::{GenerateActionInputV1, GenerateActionModeV1, GenerateActionOutcomePayloadV1},
};
use prompt::Direction;

pub(super) const GENERATE_ACTION: &str = "generate_action_v1";

pub(crate) async fn admit_action(store: &StoryStore, mgr: &Arc<TaskManager>, input: GenerateActionInputV1) -> Result<task_core::SubmitResult, IpcErrorV1> {
    let spec = validate_action(input)?;
    if matches!(spec.action, GenerateActionModeV1::Regenerate { .. } | GenerateActionModeV1::Continue { .. }) {
        memory_jobs::cancel_pending_auto_extract(store, mgr).await;
    }
    let store = store.operation().await;
    let check = spec.clone();
    let fence = super::spec_fence(&to_base_spec(&spec)).map_err(|e| error(e.code()))?;
    let pinned = store
        .db
        .execute_read(move |tx| {
            let pinned = fence.pinned(tx)?;
            authorize_action(tx, &check)?;
            Ok(pinned)
        })
        .await
        .map_err(|e| error(e.code()))?;
    let mut spec = spec;
    spec.expected_visibility_epoch = pinned.visibility_epoch.map(|n| n.to_string());
    spec.expected_restore_generation = pinned.restore_generation.map(|n| n.to_string());
    let key = spec.request_id.clone();
    let scope = format!("story:{}:{}", spec.story_id, spec.channel);
    let json = serde_json::to_string(&spec).map_err(|_| invalid())?;
    let (version, json) = task_envelope::encode(&store, json)?;
    mgr.submit_custom(key, GENERATE_ACTION.into(), scope, version, json)
        .await
        .map_err(ipc::convert::map_error)
}

fn validate_action(mut spec: GenerateActionInputV1) -> Result<GenerateActionInputV1, IpcErrorV1> {
    spec.request_id = required(spec.request_id)?;
    spec.story_id = required(spec.story_id)?;
    spec.profile_id = required(spec.profile_id)?;
    spec.channel = required(spec.channel)?;
    spec.speaker_ids = ids(spec.speaker_ids)?;
    spec.audience_ids = ids(spec.audience_ids)?;
    spec.model_override = normalize_optional_id(spec.model_override);
    spec.thinking_level = normalize_optional_id(spec.thinking_level);
    if !has_writer(&spec.speaker_ids, &spec.narrator, &spec.channel)
        || spec.temperature_milli.is_some_and(|v| v > 2000)
        || s::validate_channel(&spec.channel).is_err()
    {
        return Err(invalid());
    }
    match &spec.action {
        GenerateActionModeV1::Regenerate { target_event_seq } | GenerateActionModeV1::Continue { target_event_seq } => {
            if decimal(target_event_seq.clone())? <= 0 {
                return Err(invalid());
            }
        }
        GenerateActionModeV1::Ghostwrite { .. } => {}
        GenerateActionModeV1::UtilityGen { prompt, .. } => {
            if prompt.trim().is_empty() {
                return Err(invalid());
            }
        }
    }
    Ok(spec)
}

fn authorize_action(tx: &Tx<'_>, spec: &GenerateActionInputV1) -> s::Result<()> {
    let base = to_base_spec(spec);
    authorize(tx, &base)?;
    if let GenerateActionModeV1::Regenerate { target_event_seq } | GenerateActionModeV1::Continue { target_event_seq } = &spec.action {
        let seq: i64 = target_event_seq.parse().map_err(|_| s::INVALID)?;
        let target = s::authorize_event_access(tx, &spec.story_id, seq)?;
        if target.deleted || target.purged || target.kind != "assistant" || s::literal_draft(&target.meta_json) || target.channel != spec.channel {
            return Err(s::EVENT_NOT_FOUND);
        }
    }
    Ok(())
}

pub(super) fn to_base_spec(spec: &GenerateActionInputV1) -> GenerateTaskSpecV1 {
    GenerateTaskSpecV1 {
        expected_visibility_epoch: spec.expected_visibility_epoch.clone(),
        expected_restore_generation: spec.expected_restore_generation.clone(),
        request_id: spec.request_id.clone(),
        story_id: spec.story_id.clone(),
        channel: spec.channel.clone(),
        profile_id: spec.profile_id.clone(),
        model_override: spec.model_override.clone(),
        speaker_ids: spec.speaker_ids.clone(),
        audience_ids: spec.audience_ids.clone(),
        user_message_literal: false,
        user_message_body: None,
        user_actor_id: None,
        group_secret_filter: spec.group_secret_filter,
        temperature_milli: spec.temperature_milli,
        thinking_level: spec.thinking_level.clone(),
        narrator: spec.narrator.clone(),
        attachments: vec![],
    }
}

pub(super) struct GenerateActionExecutor(StoryStore);

pub(super) fn register(mgr: &Arc<TaskManager>, store: &StoryStore) {
    task_envelope::register(mgr, store, GenerateActionExecutor);
}

#[async_trait::async_trait]
impl TaskExecutor for GenerateActionExecutor {
    fn task_type(&self) -> &'static str {
        GENERATE_ACTION
    }

    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        match self.run(task, ctx).await {
            Ok(outcome) => outcome,
            Err(_) if ctx.is_cancelled() => ExecutorOutcome::Cancelled,
            Err(e) => ExecutorOutcome::Failed(TaskErrorInfo::new(e.code(), e.code(), false)),
        }
    }
}

/// How each action turns the usual request.
pub(super) async fn direct(store: &StoryStore, spec: &GenerateActionInputV1) -> s::Result<Direction> {
    let prompts = prompt::utility_prompts(store, Some(spec.story_id.clone())).await?;
    let told = |text: &str| Some(text.trim().to_owned()).filter(|t| !t.is_empty());
    Ok(match &spec.action {
        GenerateActionModeV1::Regenerate { target_event_seq } => Direction {
            input: told(&prompts.regenerate_reply),
            without: Some(target_event_seq.parse().map_err(|_| s::INVALID)?),
            ..Default::default()
        },
        GenerateActionModeV1::Continue { target_event_seq } => {
            let seq: i64 = target_event_seq.parse().map_err(|_| s::INVALID)?;
            let story = spec.story_id.clone();
            let target = store.db.execute_read(move |tx| s::winner(tx, &story, seq)).await?;
            Direction {
                script_upto: Some(seq),
                input: told(&prompts.continue_reply).map(|asked| format!("{asked}\n\n{}", tavern::strip_variables(&target.body))),
                no_search: true,
                ..Default::default()
            }
        }
        GenerateActionModeV1::Ghostwrite { hint } => Direction {
            input: Some(match hint.as_deref().and_then(told) {
                Some(hint) => format!("{}\n\n{hint}", prompts.ghostwrite.trim()),
                None => prompts.ghostwrite.trim().to_owned(),
            }),
            no_search: true,
            out_of_story: true,
            ..Default::default()
        },
        GenerateActionModeV1::UtilityGen { prompt, raw } => Direction {
            input: Some(prompt.clone()),
            bare: *raw,
            no_search: true,
            out_of_story: true,
            ..Default::default()
        },
    })
}

/// Keeps what was thought with the reply on screen.
fn think(tx: &Tx<'_>, hook: &dyn s::EventMutationHook, ev: s::EventRecord, reasoning: Option<Reasoning>, more: bool) -> s::Result<s::EventRecord> {
    let Some(reasoning) = reasoning else { return Ok(ev) };
    let meta = reasoning.keep(&ev.meta_json, more)?;
    s::mutate_event(tx, hook, &ev.story_id, ev.seq, s::EventMutation::EditMeta(meta))
}
/// A continuation extends the current try. Regeneration starts a fresh one.
/// Structured references live in rows and raw conversation references in event metadata.
fn save_recall(
    tx: &Tx<'_>,
    hook: &dyn s::EventMutationHook,
    mut event: s::EventRecord,
    mut used: Vec<memory_core::recall::UsedMemoryRef>,
    continuing: bool,
) -> s::Result<s::EventRecord> {
    if continuing {
        if used.is_empty() {
            return Ok(event);
        }
        let mut previous = memory_core::recall::used_for_event(tx, &event.story_id, event.seq)?;
        previous.append(&mut used);
        let mut seen = std::collections::HashSet::new();
        previous.retain(|r| seen.insert((r.memory_kind.clone(), r.memory_id.clone())));
        // The reader lists raw events after all structured references.
        previous.sort_by_key(|r| r.memory_kind == "event");
        for (index, r) in previous.iter_mut().enumerate() {
            r.position = index.try_into().map_err(|_| s::INVALID)?;
        }
        used = previous;
    }
    let meta = memory_core::recall::keep_recalled_meta(&event.meta_json, &used)?;
    if meta != event.meta_json {
        event = s::mutate_event(tx, hook, &event.story_id, event.seq, s::EventMutation::EditMeta(meta))?;
    }
    memory_core::recall::replace_for_event(tx, &event, &used)?;
    Ok(event)
}

impl GenerateActionExecutor {
    async fn run(&self, task: &TaskRecord, ctx: &TaskContext) -> s::Result<ExecutorOutcome> {
        let store = &self.0;
        let db = &store.db;
        let id = task.id.clone();
        let request_id = task.request_id.clone();
        if let Some(receipt) = db.execute_control_read(move |tx| s::lookup_receipt(tx, &id, Some(&request_id))).await? {
            return Ok(ExecutorOutcome::Completed {
                result_text: receipt.result_json,
            });
        }

        let spec: GenerateActionInputV1 = serde_json::from_str(&task.spec_json).map_err(|_| s::INVALID)?;
        let spec = validate_action(spec).map_err(|_| s::INVALID)?;
        if spec.request_id != task.request_id {
            return Err(s::INVALID);
        }
        store.note_task_epoch(&task.id, super::spec_fence(&to_base_spec(&spec))?.visibility_epoch);

        let previous = if let GenerateActionModeV1::Continue { target_event_seq } = &spec.action {
            let seq = target_event_seq.parse().map_err(|_| s::INVALID)?;
            let check = spec.clone();
            Some(
                db.execute_read(move |tx| {
                    authorize_action(tx, &check)?;
                    Ok(s::winner(tx, &check.story_id, seq)?.body)
                })
                .await?,
            )
        } else {
            None
        };
        let direction = direct(store, &spec).await?;
        let target_seq_val = match &spec.action {
            GenerateActionModeV1::Regenerate { target_event_seq } | GenerateActionModeV1::Continue { target_event_seq } => {
                Some(target_event_seq.parse::<i64>().map_err(|_| s::INVALID)?)
            }
            _ => None,
        };
        let mut prepared = prompt::prepare_directed(store, to_base_spec(&spec), direction).await?;

        let call_kind = match &spec.action {
            GenerateActionModeV1::Regenerate { .. } | GenerateActionModeV1::Continue { .. } => "main_generate",
            GenerateActionModeV1::Ghostwrite { .. } | GenerateActionModeV1::UtilityGen { .. } => "utility",
        };

        let adapter = adapter(store, &prepared.profile, prepared.key.as_deref()).map_err(provider_error)?;
        let key = format!("attempt:{}", ctx.attempt_id);
        let reserve_key = key.clone();
        let profile = spec.profile_id.clone();
        let estimate = prepared.estimate;
        let token = ctx.cancel_token().clone();
        let fence = super::spec_fence(&to_base_spec(&spec))?;
        let action_check = spec.clone();
        let reservation = db
            .execute_control_write(move |tx| {
                let start = tx.total_changes();
                if token.is_cancelled() {
                    return Err(Domain("TASK_CANCELLED"));
                }
                fence.check(tx)?;
                authorize_action(tx, &action_check)?;
                BudgetLedger::reserve(tx, &profile, &reserve_key, call_kind, estimate, Utc::now()).map_err(provider_error)?;
                Ok((start, tx.total_changes()))
            })
            .await?;

        if let Err(err) = ctx.authorize_dispatch().await {
            reconcile(db, &ctx.attempt_id, Some(DispatchState::NotDispatched)).await?;
            if ctx.is_cancelled() || matches!(err, task_core::TaskCoreError::StaleAttemptWrite { .. }) {
                return Ok(ExecutorOutcome::Cancelled);
            }
            return Err(Domain(err.code()));
        }
        dispatch_scripts(store, &mut prepared, &ctx.attempt_id, reservation, fence).await?;

        let Reply {
            text,
            usage,
            reasoning,
            unanswered,
            trim_prev_bytes,
            dispatches,
        } = match generate_once(&*adapter, &prepared, ctx, previous.as_deref()).await {
            Ok(out) => out,
            Err(err) => {
                let status = if err.billing_certainty == p::BillingCertainty::DefinitivelyUnbilled {
                    "released"
                } else {
                    "unresolved"
                };
                db.execute_control_write(move |tx| BudgetLedger::finish(tx, &key, status, None, Utc::now()).map_err(provider_error))
                    .await?;
                return Err(provider_error(err.error));
            }
        };

        let settled = usage.and_then(|u| prepared.pricing.settle(&u).ok().map(|amt| (u, amt)));
        let (usage, amount) = settled.map_or((None, estimate), |(u, n)| (Some(u), n));
        let _guard = store.coordinator.lock(&task.id).await;
        if ctx.is_cancelled() {
            let status = if usage.is_some() { "settled" } else { "unresolved" };
            db.execute_control_write(move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, status, usage.map(|_| amount), usage.as_ref(), Utc::now()).map_err(provider_error)
            })
            .await?;
            return Ok(ExecutorOutcome::Cancelled);
        }
        if unanswered {
            db.execute_control_write(move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, "settled", Some(amount), usage.as_ref(), Utc::now()).map_err(provider_error)
            })
            .await?;
            return Err(Domain(UNANSWERED));
        }

        let auto_story = spec.story_id.clone();
        let auto_channel = spec.channel.clone();
        let auto_profile = spec.profile_id.clone();
        let auto_model = spec.model_override.clone();
        let hook = store.hook.clone();
        let story_id = spec.story_id.clone();
        let req_id = spec.request_id.clone();
        let task_id = task.id.clone();
        let attempt_id = ctx.attempt_id.clone();
        let action_mode = spec.action.clone();
        let used_memories = prepared.snapshot.recall.used_memories;
        let (result_json, committed) = db
            .execute_control_write(move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, "settled", Some(amount), usage.as_ref(), Utc::now()).map_err(provider_error)?;
                fence.check(tx)?;
                authorize_action(tx, &spec)?;
                let settled_microusd = amount.to_string();
                let (payload, receipt_event) = match action_mode {
                    GenerateActionModeV1::Regenerate { .. } => {
                        let seq = target_seq_val.ok_or(s::INVALID)?;
                        let (ev, swipe_index) = s::append_swipe(tx, hook.as_ref(), &story_id, seq, text)?;
                        let ev = think(tx, hook.as_ref(), ev, reasoning, false)?;
                        let ev = save_recall(tx, hook.as_ref(), ev, used_memories, false)?;
                        (
                            GenerateActionOutcomePayloadV1::SwipeAppended {
                                event_uid: ev.uid.clone(),
                                event_seq: ev.seq.to_string(),
                                swipe_index,
                                settled_microusd,
                            },
                            Some(ev),
                        )
                    }
                    GenerateActionModeV1::Continue { .. } => {
                        let seq = target_seq_val.ok_or(s::INVALID)?;
                        let cur = s::winner(tx, &story_id, seq)?;
                        if previous.as_deref() != Some(cur.body.as_str()) {
                            return Err(s::INVALID);
                        }
                        let end = cur.body.len().checked_sub(trim_prev_bytes).ok_or(s::INVALID)?;
                        let combined = tavern::concat_continuation(cur.body.get(..end).ok_or(s::INVALID)?, &text);
                        let appended_chars = text.chars().count() as u32;
                        let ev = s::mutate_event(
                            tx,
                            hook.as_ref(),
                            &story_id,
                            seq,
                            s::EventMutation::AppendContinuation {
                                combined_body: combined,
                                trim_prev_bytes,
                            },
                        )?;
                        let ev = think(tx, hook.as_ref(), ev, reasoning, true)?;
                        let ev = save_recall(tx, hook.as_ref(), ev, used_memories, true)?;
                        (
                            GenerateActionOutcomePayloadV1::Continued {
                                event_uid: ev.uid.clone(),
                                event_seq: ev.seq.to_string(),
                                appended_chars,
                                settled_microusd,
                            },
                            Some(ev),
                        )
                    }
                    GenerateActionModeV1::Ghostwrite { .. } | GenerateActionModeV1::UtilityGen { .. } => {
                        (GenerateActionOutcomePayloadV1::Draft { text, settled_microusd }, None)
                    }
                };
                let json = serde_json::to_string(&payload).map_err(|_| s::INVALID)?;
                let committed = receipt_event.is_some();
                if let Some(ref ev) = receipt_event {
                    if let Some(sender) = spec.speaker_ids.first().filter(|_| spec.narrator.is_none()) {
                        for (i, d) in dispatches.into_iter().enumerate() {
                            s::Dispatch {
                                kind: d.kind.into(),
                                sender: sender.clone(),
                                recipient: d.recipient,
                                body: d.body,
                            }
                            .save(tx, &story_id, None, i)?;
                        }
                    }
                    s::insert_receipt(tx, &task_id, &req_id, &attempt_id, s::GenerationTarget::Event(ev), &json)?;
                }
                Ok((json, committed))
            })
            .await?;

        ctx.finalize_completed_now(result_json).await.map_err(|e| Domain(e.code()))?;
        if committed {
            memory_jobs::maybe_auto_extract(store, &auto_story, &auto_channel, Some(&auto_profile), auto_model.as_deref()).await;
        }
        Ok(ExecutorOutcome::AlreadyFinalized)
    }
}
