//! Extended generation modes (`generate_action_v1`):
//! - `Regenerate`: generate an alternative response and append it as a new active swipe
//! - `Continue`: seamlessly extend the target assistant event's body
//! - `Ghostwrite`: draft a reply from the user persona's perspective (0 events committed)
//! - `UtilityGen`: `/gen` (story-aware) or `/genraw` (raw prompt) utility generation (0 events committed)

use super::*;
use crate::script_runtime::{self as scripts, ReplyInput, ReplyKind, ReplyScripts, TargetEventBinding};
use ipc::{
    phase1_commands::{decimal, invalid, normalize_optional_id, provider_error, required},
    stage12_contract::{GenerateActionInputV1, GenerateActionModeV1, GenerateActionOutcomePayloadV1},
};
use prompt::{Direction, Trigger};

pub(super) const GENERATE_ACTION: &str = "generate_action_v1";

pub(crate) async fn admit_action(store: &StoryStore, mgr: &Arc<TaskManager>, input: GenerateActionInputV1) -> Result<task_core::SubmitResult, IpcErrorV1> {
    let spec = validate_action(input)?;
    if matches!(spec.action, GenerateActionModeV1::Regenerate { .. } | GenerateActionModeV1::Continue { .. }) {
        memory_jobs::cancel_pending_auto_extract(store, mgr).await;
    }
    let store = store.operation().await;
    let fingerprint = frontier::fingerprint(&spec)?;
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
    let retry = spec
        .retry_of_attempt_id
        .clone()
        .map(|a| (a, spec.acknowledge_unresolved_dispatch == Some(true)));
    let (request, story) = (spec.request_id.clone(), spec.story_id.clone());
    frontier::admit_in_group(&store, mgr, &request, &story, fingerprint, retry, || async {
        let scope = format!("story:{}:{}", spec.story_id, spec.channel);
        let json = serde_json::to_string(&spec).map_err(|_| invalid())?;
        let (version, json) = task_envelope::encode(&store, json)?;
        mgr.submit_custom(request.clone(), GENERATE_ACTION.into(), scope, version, json)
            .await
            .map_err(ipc::convert::map_error)
    })
    .await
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
    spec.retry_of_attempt_id = normalize_optional_id(spec.retry_of_attempt_id);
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

fn target_seq(spec: &GenerateActionInputV1) -> s::Result<Option<i64>> {
    match &spec.action {
        GenerateActionModeV1::Regenerate { target_event_seq } | GenerateActionModeV1::Continue { target_event_seq } => {
            Ok(Some(target_event_seq.parse().map_err(|_| s::INVALID)?))
        }
        _ => Ok(None),
    }
}

fn sorted(ids: &[String]) -> Vec<String> {
    let mut ids = ids.to_vec();
    ids.sort();
    ids.dedup();
    ids
}

/// A reply may be redone only by the same room and the same people, so nobody new reads
/// what it set.
pub(super) fn check_target(tx: &Tx<'_>, story: &str, channel: &str, audience: &[String], seq: i64) -> s::Result<(TargetEventBinding, s::EventRecord)> {
    let target = s::authorize_event_access(tx, story, seq)?;
    if target.deleted || target.purged || target.kind != "assistant" || s::literal_draft(&target.meta_json) || target.channel != channel {
        return Err(s::EVENT_NOT_FOUND);
    }
    let mut effective = audience.to_vec();
    if s::is_private_channel(channel) {
        effective.extend(s::active_persona(tx, story)?);
    }
    if sorted(&effective) != sorted(&target.audience_ids) {
        return Err(s::EVENT_NOT_FOUND);
    }
    TargetEventBinding::capture(tx, story, seq)
}

fn authorize_action(tx: &Tx<'_>, spec: &GenerateActionInputV1) -> s::Result<Option<(TargetEventBinding, s::EventRecord)>> {
    authorize(tx, &to_base_spec(spec))?;
    target_seq(spec)?
        .map(|seq| check_target(tx, &spec.story_id, &spec.channel, &spec.audience_ids, seq))
        .transpose()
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
        place: None,
        group_secret_filter: spec.group_secret_filter,
        temperature_milli: spec.temperature_milli,
        thinking_level: spec.thinking_level.clone(),
        narrator: spec.narrator.clone(),
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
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
            trigger: Trigger::Again,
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
                trigger: Trigger::Continue,
                ..Default::default()
            }
        }
        GenerateActionModeV1::Ghostwrite { hint } => Direction {
            input: Some(match hint.as_deref().and_then(told) {
                Some(hint) => format!("{}\n\n{hint}", prompts.ghostwrite.trim()),
                None => prompts.ghostwrite.trim().to_owned(),
            }),
            no_search: true,
            trigger: Trigger::Ghostwrite,
            out_of_story: true,
            ..Default::default()
        },
        GenerateActionModeV1::UtilityGen { prompt, raw } => Direction {
            input: Some(prompt.clone()),
            bare: *raw,
            no_search: true,
            trigger: Trigger::Quiet,
            out_of_story: true,
            ..Default::default()
        },
    })
}

/// Keeps how it was made with the reply on screen.
pub(super) fn keep_making(tx: &Tx<'_>, hook: &dyn s::EventMutationHook, ev: s::EventRecord, making: Making, more: bool) -> s::Result<s::EventRecord> {
    let meta = making.keep(&ev.meta_json, more)?;
    s::validate_reserved_event_meta(&ev.channel, &ev.kind, &meta)?;
    if meta == ev.meta_json {
        return Ok(ev);
    }
    s::mutate_event(tx, hook, &ev.story_id, ev.seq, s::EventMutation::EditMeta(meta))
}
/// A continuation extends the current try. Regeneration starts a fresh one.
/// Structured references live in rows and raw conversation references in event metadata.
pub(super) fn save_recall(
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
    s::validate_reserved_event_meta(&event.channel, &event.kind, &meta)?;
    if meta != event.meta_json {
        event = s::mutate_event(tx, hook, &event.story_id, event.seq, s::EventMutation::EditMeta(meta))?;
    }
    memory_core::recall::replace_for_event(tx, &event, &used)?;
    Ok(event)
}

/// What a finished regeneration or continuation keeps, and where.
struct Outcome {
    group: String,
    task: String,
    attempt: String,
    text: String,
    making: Making,
    amount: i64,
    usage: Option<p::Usage>,
    trim_prev_bytes: usize,
    previous: Option<String>,
    dispatches: Vec<tavern::SurfaceDispatch>,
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

        let bound = match target_seq(&spec)? {
            Some(_) => {
                let check = spec.clone();
                Some(db.execute_read(move |tx| authorize_action(tx, &check)?.ok_or(s::INVALID)).await?)
            }
            None => None,
        };
        let continuing = matches!(spec.action, GenerateActionModeV1::Continue { .. });
        let previous = bound.as_ref().filter(|_| continuing).map(|(_, e)| e.body.clone());
        let binding = bound.map(|(b, _)| b);
        let direction = direct(store, &spec).await?;
        let mut prepared = prompt::prepare_directed(store, to_base_spec(&spec), direction).await?;

        let call_kind = if binding.is_some() { "main_generate" } else { "utility" };
        let adapter = adapter(store, &prepared.profile, prepared.key.as_deref()).map_err(provider_error)?;
        let key = format!("attempt:{}", ctx.attempt_id);
        let reserve_key = key.clone();
        let profile = spec.profile_id.clone();
        let estimate = prepared.estimate;
        let token = ctx.cancel_token().clone();
        let fence = super::spec_fence(&to_base_spec(&spec))?;
        let action_check = spec.clone();
        let expected = binding.clone();
        let (epoch, rollover) = (prepared.snapshot.diag.epoch, prepared.rollover);
        let group = frontier::group_of(store, &task.request_id).await?;
        let partial = match &binding {
            Some(b) => Some(frontier::PartialSink {
                previous: previous.clone(),
                db: db.clone(),
                template: s::PartialReply {
                    attempt_id: ctx.attempt_id.clone(),
                    group: group.clone(),
                    task_id: task.id.clone(),
                    request_id: spec.request_id.clone(),
                    story_id: spec.story_id.clone(),
                    channel: spec.channel.clone(),
                    mode: if continuing { "continue" } else { "regenerate" }.into(),
                    generation_snapshot_json: keep::KeptSnapshot::json(&prepared.snapshot, &prepared.request.model)?,
                    target_binding_json: Some(serde_json::to_string(b).map_err(|_| s::INVALID)?),
                    ..Default::default()
                },
            }),
            None => None,
        };
        let in_group = store.groups.lock(&group).await;
        let barrier = (group.clone(), task.clone(), ctx.attempt_id.clone());
        let reservation = db
            .execute_control_write(move |tx| {
                let start = tx.total_changes();
                if token.is_cancelled() {
                    return Err(Domain("TASK_CANCELLED"));
                }
                fence.check(tx)?;
                frontier::pass(tx, &barrier.0, &action_check.story_id, &barrier.1, &barrier.2)?;
                let now = authorize_action(tx, &action_check)?.map(|(b, _)| b);
                if now != expected {
                    return Err(Domain("TARGET_CHANGED"));
                }
                if expected.is_some() {
                    apply_rollover(tx, &action_check.story_id, epoch, rollover)?;
                }
                BudgetLedger::reserve(tx, &profile, &reserve_key, call_kind, estimate, Utc::now()).map_err(provider_error)?;
                Ok((start, tx.total_changes()))
            })
            .await?;
        drop(in_group);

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
            making,
            unanswered,
            trim_prev_bytes,
            dispatches,
        } = match generate_once(&*adapter, &prepared, ctx, previous.as_deref(), partial.as_ref(), binding.is_some()).await {
            Ok(out) => out,
            Err(err) => {
                let status = if err.billing_certainty == p::BillingCertainty::DefinitivelyUnbilled {
                    "released"
                } else {
                    "unresolved"
                };
                db.execute_control_write_with_class(s::WriteClass::BillingSettlement, move |tx| {
                    BudgetLedger::finish(tx, &key, status, None, Utc::now()).map_err(provider_error)
                })
                .await?;
                return Err(provider_error(err.error));
            }
        };

        let settled = usage.and_then(|u| prepared.pricing.settle(&u).ok().map(|amt| (u, amt)));
        let (usage, amount) = settled.map_or((None, estimate), |(u, n)| (Some(u), n));
        let reply_scripts = match (&binding, unanswered || ctx.is_cancelled()) {
            (Some(b), false) => {
                let (kind, reply_text) = match &previous {
                    Some(prev) => {
                        let end = prev.len().checked_sub(trim_prev_bytes).ok_or(s::INVALID)?;
                        let kept = prev.get(..end).ok_or(s::INVALID)?;
                        (ReplyKind::Continue(b.target_seq), tavern::concat_continuation(kept, &text))
                    }
                    None => (ReplyKind::Swipe(b.target_seq), text.clone()),
                };
                let input = ReplyInput {
                    spec: prepared.snapshot.spec.clone(),
                    viewers: prepared.snapshot.viewers.clone(),
                    kind,
                    reply_text,
                    added_text: text.clone(),
                    trim_prev_bytes,
                    bridge_effects: making.bridge_effects.clone(),
                    projection: None,
                };
                scripts::after_reply(store, input).await
            }
            _ => None,
        };
        ctx.hit_failpoint("before_generation_finalize");
        let _guard = store.coordinator.lock(&task.id).await;
        if ctx.is_cancelled() {
            let status = if usage.is_some() { "settled" } else { "unresolved" };
            db.execute_control_write_with_class(s::WriteClass::BillingSettlement, move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, status, usage.map(|_| amount), usage.as_ref(), Utc::now()).map_err(provider_error)
            })
            .await?;
            return Ok(ExecutorOutcome::Cancelled);
        }
        if unanswered {
            db.execute_control_write_with_class(s::WriteClass::BillingSettlement, move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, "settled", Some(amount), usage.as_ref(), Utc::now()).map_err(provider_error)
            })
            .await?;
            return Err(Domain(UNANSWERED));
        }

        let auto_story = spec.story_id.clone();
        let auto_channel = spec.channel.clone();
        let hook = store.hook.clone();
        let snapshot = prepared.snapshot;
        let settings = store.settings.get();
        let outcome = Outcome {
            previous,
            group,
            task: task.id.clone(),
            attempt: ctx.attempt_id.clone(),
            text,
            making,
            amount,
            usage,
            trim_prev_bytes,
            dispatches,
        };
        let (result_json, committed) = db
            .execute_control_write_with_class(s::WriteClass::BillingSettlement, move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, "settled", Some(amount), outcome.usage.as_ref(), Utc::now()).map_err(provider_error)?;
                match binding {
                    Some(binding) => keep_reply(tx, hook.as_ref(), &spec, snapshot, &settings, fence, binding, outcome, reply_scripts),
                    None => keep_draft(tx, &spec, outcome).map(Some),
                }
            })
            .await?
            .ok_or(Domain(UNANSWERED))?;

        ctx.hit_failpoint("after_generation_receipt");
        ctx.finalize_completed_now(result_json).await.map_err(|e| Domain(e.code()))?;
        if committed {
            memory_jobs::maybe_auto_extract(store, &auto_story, &auto_channel).await;
        }
        Ok(ExecutorOutcome::AlreadyFinalized)
    }
}

/// A paid ghostwrite or `/gen` text is kept until the writing box has it.
fn keep_draft(tx: &Tx<'_>, spec: &GenerateActionInputV1, outcome: Outcome) -> s::Result<(String, bool)> {
    let payload = GenerateActionOutcomePayloadV1::Draft {
        text: outcome.text,
        settled_microusd: outcome.amount.to_string(),
        story_id: Some(spec.story_id.clone()),
    };
    let json = serde_json::to_string(&payload).map_err(|_| s::INVALID)?;
    let restore_generation = tx.query_row("SELECT restore_generation FROM story_meta WHERE id=1", [], |r| r.get(0))?;
    let receipt = s::DraftReceipt {
        channel: spec.channel.clone(),
        persona_id: s::active_persona(tx, &spec.story_id)?,
        audience_ids: sorted(&spec.audience_ids),
        restore_generation,
    };
    s::claim_generation_group(tx, &outcome.group, &spec.story_id, &outcome.task, &outcome.attempt, "committed")?;
    s::insert_receipt(
        tx,
        &outcome.task,
        &spec.request_id,
        &outcome.attempt,
        s::GenerationTarget::Draft(&receipt),
        &json,
    )?;
    Ok((json, false))
}

fn save_dispatches(tx: &Tx<'_>, story: &str, dispatches: &[s::Dispatch], held: Option<&str>) -> s::Result<()> {
    for (i, d) in dispatches.iter().enumerate() {
        d.save(tx, story, held, i)?;
    }
    Ok(())
}

/// Content and permission changes hold the paid reply. Script changes never do.
#[allow(clippy::too_many_arguments)]
fn keep_reply(
    tx: &Tx<'_>,
    hook: &dyn s::EventMutationHook,
    spec: &GenerateActionInputV1,
    snapshot: GenerationSnapshot,
    settings: &crate::app_settings::AppSettingsV1,
    fence: s::VisibilityFence,
    binding: TargetEventBinding,
    outcome: Outcome,
    reply_scripts: Option<ReplyScripts>,
) -> s::Result<Option<(String, bool)>> {
    let Outcome {
        previous,
        group,
        task,
        attempt,
        text,
        mut making,
        amount,
        trim_prev_bytes,
        dispatches,
        ..
    } = outcome;
    let story_id = &spec.story_id;
    making.game_var_skipped = crate::variables::skips(tx, story_id, settings.game_enabled)?;
    let dispatches = authorized_dispatches(tx, &snapshot.spec, dispatches)?;
    let combined = previous.as_deref().map(|prev| joined_reply(prev, &text, trim_prev_bytes)).transpose()?;
    let (text, reply_scripts, readable) = match scene_content(tx, story_id, previous.as_deref(), combined.as_deref().unwrap_or(&text), &text, &dispatches)? {
        SceneContent::Readable => (text, reply_scripts, true),
        SceneContent::DispatchOnly(_) => (String::new(), None, false),
        SceneContent::Empty => return Ok(None),
    };
    let settled_microusd = amount.to_string();
    let used = snapshot.recall.used_memories.clone();
    let reason = if snapshot.android_write_gate.is_active() {
        Some("epub_write_in_progress")
    } else if fence.check(tx).is_err() {
        Some("authorization_changed")
    } else {
        match authorize_action(tx, spec) {
            Ok(Some((now, _))) if now == binding => snapshot.conflict(tx, &settings.utility_prompts)?.0,
            Ok(Some(_)) => Some("target_changed"),
            Ok(None) | Err(Domain(_)) => Some("target_unavailable"),
            Err(e) => return Err(e),
        }
    };
    let continuing = matches!(spec.action, GenerateActionModeV1::Continue { .. });
    if let Some(reason) = reason {
        let mut event = event(&snapshot.spec, text, Some(&attempt));
        let base_meta = making.keep("{}", false)?;
        let with_recalled = memory_core::recall::keep_recalled_meta(&base_meta, &used)?;
        s::validate_reserved_event_meta(&event.channel, &event.kind, &with_recalled)?;
        event.meta_json = (with_recalled != "{}").then_some(with_recalled);
        let binding_json = serde_json::to_string(&binding).map_err(|_| s::INVALID)?;
        let mode = s::HeldMode {
            action_mode: if continuing { "continue" } else { "regenerate" },
            target_binding_json: Some(&binding_json),
            consumed_prev_prefix_bytes: trim_prev_bytes,
        };
        let current = s::latest_channel_seq(tx, story_id, &spec.channel)?;
        let held = s::insert_held_draft(tx, &attempt, &event, reason, snapshot.latest_channel_seq, current, mode)?;
        save_dispatches(tx, story_id, &dispatches, Some(&held))?;
        memory_core::recall::record(tx, &s::GenerationTarget::Held(&held), &used)?;
        s::claim_generation_group(tx, &group, story_id, &task, &attempt, "held")?;
        let payload = GenerateActionOutcomePayloadV1::Held {
            draft_id: held.clone(),
            conflict_reason: reason.into(),
            settled_microusd,
        };
        let json = serde_json::to_string(&payload).map_err(|_| s::INVALID)?;
        s::insert_receipt(tx, &task, &spec.request_id, &attempt, s::GenerationTarget::Held(&held), &json)?;
        return Ok(Some((json, false)));
    }
    let current = reply_scripts.as_ref().is_some_and(|r| r.current(tx));
    let seq = binding.target_seq;
    let (payload, ev) = if continuing {
        let cur = s::winner(tx, story_id, seq)?;
        let (ev, appended_chars) = if readable {
            let (ev, chars) = continue_reply(tx, hook, story_id, &cur, &text, trim_prev_bytes)?;
            let ev = keep_making(tx, hook, ev, making, true)?;
            (save_recall(tx, hook, ev, used, true)?, chars)
        } else {
            (cur, 0)
        };
        (
            GenerateActionOutcomePayloadV1::Continued {
                event_uid: ev.uid.clone(),
                event_seq: ev.seq.to_string(),
                appended_chars,
                settled_microusd,
            },
            ev,
        )
    } else {
        let (ev, swipe_index) = if readable {
            let (ev, index) = s::append_swipe(tx, hook, story_id, seq, text)?;
            let ev = keep_making(tx, hook, ev, making, false)?;
            (save_recall(tx, hook, ev, used, false)?, index)
        } else {
            (s::winner(tx, story_id, seq)?, binding.active_swipe_index)
        };
        (
            GenerateActionOutcomePayloadV1::SwipeAppended {
                event_uid: ev.uid.clone(),
                event_seq: ev.seq.to_string(),
                swipe_index,
                settled_microusd,
            },
            ev,
        )
    };
    let json = serde_json::to_string(&payload).map_err(|_| s::INVALID)?;
    save_dispatches(tx, story_id, &dispatches, None)?;
    s::claim_generation_group(tx, &group, story_id, &task, &attempt, "committed")?;
    s::insert_receipt(tx, &task, &spec.request_id, &attempt, s::GenerationTarget::Event(&ev), &json)?;
    if let Some(reply_scripts) = reply_scripts {
        reply_scripts.apply(tx, current, hook, story_id, ev.seq)?;
    }
    Ok(Some((json, true)))
}

/// Joins the new part on at the boundary the stream left, with an empty journal segment.
pub(super) fn continue_reply(
    tx: &Tx<'_>,
    hook: &dyn s::EventMutationHook,
    story_id: &str,
    cur: &s::EventRecord,
    text: &str,
    trim_prev_bytes: usize,
) -> s::Result<(s::EventRecord, u32)> {
    let combined = joined_reply(&cur.body, text, trim_prev_bytes)?;
    let ev = s::mutate_event(
        tx,
        hook,
        story_id,
        cur.seq,
        s::EventMutation::AppendContinuation {
            combined_body: combined,
            trim_prev_bytes,
        },
    )?;
    Ok((ev, text.chars().count() as u32))
}
