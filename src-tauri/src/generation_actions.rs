//! Extended generation modes (`generate_action_v1`):
//! - `Regenerate`: generate an alternative response and append it as a new active swipe
//! - `Continue`: seamlessly extend the target assistant event's body
//! - `Ghostwrite`: draft a reply from the user persona's perspective (0 events committed)
//! - `UtilityGen`: `/gen` (story-aware) or `/genraw` (raw prompt) utility generation (0 events committed)

use super::*;
use ipc::{
    phase1_commands::{decimal, invalid, normalize_optional_id, provider_error, required},
    stage12_contract::{
        GenerateActionInputV1, GenerateActionModeV1, GenerateActionOutcomePayloadV1,
    },
};

pub(super) const GENERATE_ACTION: &str = "generate_action_v1";

pub(crate) async fn admit_action(
    store: &StoryStore,
    mgr: &Arc<TaskManager>,
    input: GenerateActionInputV1,
) -> Result<task_core::SubmitResult, IpcErrorV1> {
    let spec = validate_action(input)?;
    let store = store.operation().await;
    let check = spec.clone();
    store
        .db
        .execute_read(move |tx| authorize_action(tx, &check))
        .await
        .map_err(|e| error(e.code()))?;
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
    if spec.speaker_ids.is_empty()
        || spec.temperature_milli.is_some_and(|v| v > 2000)
        || s::validate_channel(&spec.channel).is_err()
    {
        return Err(invalid());
    }
    match &spec.action {
        GenerateActionModeV1::Regenerate { target_event_seq }
        | GenerateActionModeV1::Continue { target_event_seq } => {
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
    if let GenerateActionModeV1::Regenerate { target_event_seq }
    | GenerateActionModeV1::Continue { target_event_seq } = &spec.action
    {
        let seq: i64 = target_event_seq.parse().map_err(|_| s::INVALID)?;
        let target = s::winner(tx, &spec.story_id, seq)?;
        if target.deleted || target.purged || target.channel != spec.channel {
            return Err(s::EVENT_NOT_FOUND);
        }
    }
    Ok(())
}

fn to_base_spec(spec: &GenerateActionInputV1) -> GenerateTaskSpecV1 {
    GenerateTaskSpecV1 {
        request_id: spec.request_id.clone(),
        story_id: spec.story_id.clone(),
        channel: spec.channel.clone(),
        profile_id: spec.profile_id.clone(),
        model_override: spec.model_override.clone(),
        speaker_ids: spec.speaker_ids.clone(),
        audience_ids: spec.audience_ids.clone(),
        user_message_body: None,
        user_actor_id: None,
        group_secret_filter: spec.group_secret_filter,
        temperature_milli: spec.temperature_milli,
        thinking_level: spec.thinking_level.clone(),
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

impl GenerateActionExecutor {
    async fn run(&self, task: &TaskRecord, ctx: &TaskContext) -> s::Result<ExecutorOutcome> {
        let store = &self.0;
        let db = &store.db;
        let id = task.id.clone();
        let request_id = task.request_id.clone();
        if let Some(receipt) = db
            .execute_control_read(move |tx| s::lookup_receipt(tx, &id, Some(&request_id)))
            .await?
        {
            return Ok(ExecutorOutcome::Completed {
                result_text: receipt.result_json,
            });
        }

        let spec: GenerateActionInputV1 =
            serde_json::from_str(&task.spec_json).map_err(|_| s::INVALID)?;
        let spec = validate_action(spec).map_err(|_| s::INVALID)?;
        if spec.request_id != task.request_id {
            return Err(s::INVALID);
        }

        let prompts = store.settings.get().utility_prompts;
        let mut prepared = prepare(store, to_base_spec(&spec)).await?;
        let mut target_seq_val: Option<i64> = None;

        match &spec.action {
            GenerateActionModeV1::Regenerate { target_event_seq } => {
                let seq: i64 = target_event_seq.parse().map_err(|_| s::INVALID)?;
                target_seq_val = Some(seq);
                let sid = spec.story_id.clone();
                let target = db.execute_read(move |tx| s::winner(tx, &sid, seq)).await?;
                // Trim the trailing default user nudge and target assistant turn off the end
                // of Zone 2 messages if present, then add the regenerate directive in dynamic
                // Zone 2 so Zone 1 prefix stays intact.
                let popped_default_nudge = prepared
                    .request
                    .zones
                    .zone2_messages
                    .last()
                    .is_some_and(|m| !m.model && m.text == "Continue the story.");
                if popped_default_nudge {
                    prepared.request.zones.zone2_messages.pop();
                }
                if let Some(last) = prepared.request.zones.zone2_messages.last() {
                    if last.model && last.text == target.body {
                        prepared.request.zones.zone2_messages.pop();
                    }
                }
                if !prompts.regenerate_reply.trim().is_empty() {
                    prepared.request.zones.dynamic_context.push_str("\n\n[Regenerate]\n");
                    prepared
                        .request
                        .zones
                        .dynamic_context
                        .push_str(prompts.regenerate_reply.trim());
                }
                prepared.request.zones.zone2_messages.push(p::Message {
                    model: false,
                    text: "Write an alternative in-character response.".into(),
                });
            }
            GenerateActionModeV1::Continue { target_event_seq } => {
                let seq: i64 = target_event_seq.parse().map_err(|_| s::INVALID)?;
                target_seq_val = Some(seq);
                let sid = spec.story_id.clone();
                let target = db.execute_read(move |tx| s::winner(tx, &sid, seq)).await?;
                if prepared
                    .request
                    .zones
                    .zone2_messages
                    .last()
                    .is_some_and(|m| !m.model && m.text == "Continue the story.")
                {
                    prepared.request.zones.zone2_messages.pop();
                }
                prepared.request.zones.dynamic_context.push_str("\n\n[Continue]\n");
                prepared
                    .request
                    .zones
                    .dynamic_context
                    .push_str(prompts.continue_reply.trim());
                prepared.request.zones.zone2_messages.push(p::Message {
                    model: false,
                    text: format!(
                        "Continue seamlessly from the end of this passage:\n{}",
                        target.body
                    ),
                });
            }
            GenerateActionModeV1::Ghostwrite { hint } => {
                if prepared
                    .request
                    .zones
                    .zone2_messages
                    .last()
                    .is_some_and(|m| !m.model && m.text == "Continue the story.")
                {
                    prepared.request.zones.zone2_messages.pop();
                }
                prepared.request.zones.dynamic_context.push_str("\n\n[Ghostwrite]\n");
                prepared
                    .request
                    .zones
                    .dynamic_context
                    .push_str(prompts.ghostwrite.trim());
                let user_prompt = match hint.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(h) => format!("Draft the next reply for the user persona. Guidance: {h}"),
                    None => "Draft the next reply for the user persona.".into(),
                };
                prepared.request.zones.zone2_messages.push(p::Message {
                    model: false,
                    text: user_prompt,
                });
            }
            GenerateActionModeV1::UtilityGen { prompt, raw } => {
                if *raw {
                    prepared.request.zones.fixed_system = "You are a helpful assistant.".into();
                    prepared.request.zones.zone1_history.clear();
                    prepared.request.zones.dynamic_context.clear();
                    prepared.request.zones.zone2_messages = vec![p::Message {
                        model: false,
                        text: prompt.clone(),
                    }];
                } else {
                    if prepared
                        .request
                        .zones
                        .zone2_messages
                        .last()
                        .is_some_and(|m| !m.model && m.text == "Continue the story.")
                    {
                        prepared.request.zones.zone2_messages.pop();
                    }
                    prepared.request.zones.zone2_messages.push(p::Message {
                        model: false,
                        text: prompt.clone(),
                    });
                }
            }
        }

        let call_kind = match &spec.action {
            GenerateActionModeV1::Regenerate { .. } | GenerateActionModeV1::Continue { .. } => {
                "main_generate"
            }
            GenerateActionModeV1::Ghostwrite { .. } | GenerateActionModeV1::UtilityGen { .. } => {
                "utility"
            }
        };

        let adapter =
            adapter(store, &prepared.profile, prepared.key.as_deref()).map_err(provider_error)?;
        let key = format!("attempt:{}", ctx.attempt_id);
        let reserve_key = key.clone();
        let profile = spec.profile_id.clone();
        let estimate = prepared.estimate;
        let token = ctx.cancel_token().clone();
        db.execute_control_write(move |tx| {
            if token.is_cancelled() {
                return Err(Domain("TASK_CANCELLED"));
            }
            BudgetLedger::reserve(tx, &profile, &reserve_key, call_kind, estimate, Utc::now())
                .map_err(provider_error)
        })
        .await?;

        if let Err(err) = ctx.authorize_dispatch().await {
            reconcile(db, &ctx.attempt_id, Some(DispatchState::NotDispatched)).await?;
            if ctx.is_cancelled()
                || matches!(err, task_core::TaskCoreError::StaleAttemptWrite { .. })
            {
                return Ok(ExecutorOutcome::Cancelled);
            }
            return Err(Domain(err.code()));
        }

        let (text, _dispatches, usage) = match generate_once(&*adapter, &prepared, ctx).await {
            Ok(out) => out,
            Err(err) => {
                let status = if err.billing_certainty == p::BillingCertainty::DefinitivelyUnbilled {
                    "released"
                } else {
                    "unresolved"
                };
                db.execute_control_write(move |tx| {
                    BudgetLedger::finish(tx, &key, status, None, Utc::now()).map_err(provider_error)
                })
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
                BudgetLedger::finish_with_usage(
                    tx,
                    &key,
                    status,
                    usage.map(|_| amount),
                    usage.as_ref(),
                    Utc::now(),
                )
                .map_err(provider_error)
            })
            .await?;
            return Ok(ExecutorOutcome::Cancelled);
        }

        let hook = store.hook.clone();
        let story_id = spec.story_id.clone();
        let req_id = spec.request_id.clone();
        let task_id = task.id.clone();
        let attempt_id = ctx.attempt_id.clone();
        let action_mode = spec.action.clone();
        let result_json = db
            .execute_control_write(move |tx| {
                BudgetLedger::finish_with_usage(
                    tx,
                    &key,
                    "settled",
                    Some(amount),
                    usage.as_ref(),
                    Utc::now(),
                )
                .map_err(provider_error)?;
                let settled_microusd = amount.to_string();
                let (payload, receipt_event) = match action_mode {
                    GenerateActionModeV1::Regenerate { .. } => {
                        let seq = target_seq_val.ok_or(s::INVALID)?;
                        let (ev, swipe_index) =
                            s::append_swipe(tx, hook.as_ref(), &story_id, seq, text)?;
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
                        let glue = if cur.body.ends_with(char::is_whitespace)
                            || text.starts_with(char::is_whitespace)
                        {
                            ""
                        } else {
                            " "
                        };
                        let combined = format!("{}{glue}{text}", cur.body);
                        let appended_chars = text.chars().count() as u32;
                        let ev = s::mutate_event(
                            tx,
                            hook.as_ref(),
                            &story_id,
                            seq,
                            s::EventMutation::EditBody(combined),
                        )?;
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
                    GenerateActionModeV1::Ghostwrite { .. }
                    | GenerateActionModeV1::UtilityGen { .. } => (
                        GenerateActionOutcomePayloadV1::Draft {
                            text,
                            settled_microusd,
                        },
                        None,
                    ),
                };
                let json = serde_json::to_string(&payload).map_err(|_| s::INVALID)?;
                if let Some(ref ev) = receipt_event {
                    s::insert_receipt(
                        tx,
                        &task_id,
                        &req_id,
                        &attempt_id,
                        s::GenerationTarget::Event(ev),
                        &json,
                    )?;
                }
                Ok(json)
            })
            .await?;

        ctx.finalize_completed_now(result_json)
            .await
            .map_err(|e| Domain(e.code()))?;
        Ok(ExecutorOutcome::AlreadyFinalized)
    }
}
