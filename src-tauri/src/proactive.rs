//! Durable claim first. Every task/event transition shares the same key,
//! including the interval between a story receipt and task completion.
use super::*;
use ipc::{
    phase1_commands::{decimal, encode},
    phase5_commands::scheduled,
    ProactiveEvalModeV1 as Mode,
};
use s::schedule as q;
use task_core::CancelOutcome;

pub(crate) const PROACTIVE_DELIVER: &str = "proactive_deliver_v1";
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    scheduled_event_id: String,
}

fn identity(task: &TaskRecord) -> Option<String> {
    parse_identity(&task.task_type, task.spec_version, &task.spec_json, &task.request_id)
}
fn parse_identity(kind: &str, version: u32, json: &str, key: &str) -> Option<String> {
    if kind != PROACTIVE_DELIVER {
        return None;
    }
    let (_, json) = task_envelope::decode(version, json).ok()?;
    let spec: Spec = serde_json::from_str(&json).ok()?;
    (key == format!("proactive:{}", spec.scheduled_event_id)).then_some(spec.scheduled_event_id)
}

struct Link {
    task: String,
    event: String,
    request: String,
    status: TaskStatus,
}

// TaskManager exposes all active/interrupted tasks but truncates terminal
// history. An old failed task can still need receipt promotion or dismissal.
// Read only immutable identities and status, never write outside TaskManager.
async fn links(store: &StoryStore, mgr: &TaskManager, only: Option<&str>) -> s::Result<Vec<Link>> {
    let tasks = mgr.snapshot().await.map_err(|e| Domain(e.code()))?.tasks;
    if tasks.len() < task_core::model::MAX_SNAPSHOT_TASKS || only.is_some_and(|id| tasks.iter().any(|t| t.id == id)) {
        return Ok(tasks
            .into_iter()
            .filter(|t| only.is_none_or(|id| id == t.id) && task_envelope::verify(store, t.spec_version, &t.spec_json).is_ok())
            .filter_map(|t| {
                Some(Link {
                    event: identity(&t)?,
                    task: t.id,
                    request: t.request_id,
                    status: t.status,
                })
            })
            .collect());
    }
    let generation = store.gate.current();
    let path = store.task_path.clone();
    let expected = mgr.meta().database_id.clone();
    let only = only.map(str::to_owned);
    tokio::task::spawn_blocking(move || {
        use s::rusqlite::{Connection, OpenFlags};
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        if !db.prepare("SELECT 1 FROM meta WHERE database_id=?")?.exists([expected])? {
            return Err(s::StoryCoreError::Configuration);
        }
        let mut stmt = db.prepare("SELECT id,request_id,task_type,spec_version,spec_json,status FROM tasks WHERE task_type=?1 AND (?2 IS NULL OR id=?2)")?;
        let mut rows = stmt.query((PROACTIVE_DELIVER, only))?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let request: String = r.get(1)?;
            let json: String = r.get(4)?;
            if task_envelope::decode(r.get(3)?, &json)?.0 != generation {
                continue;
            }
            if let Some(event) = parse_identity(&r.get::<_, String>(2)?, r.get(3)?, &json, &request) {
                out.push(Link {
                    task: r.get(0)?,
                    request,
                    event,
                    status: TaskStatus::parse(&r.get::<_, String>(5)?).ok_or(s::INVALID)?,
                });
            }
        }
        Ok(out)
    })
    .await
    .map_err(|_| s::StoryCoreError::ActorLost)?
}

fn map(e: s::StoryCoreError) -> IpcErrorV1 {
    error(e.code())
}

async fn check_receipt(store: &StoryStore, task: &TaskRecord, id: String) -> s::Result<Option<s::GenerationReceipt>> {
    let key = task.request_id.clone();
    let task = task.id.clone();
    store
        .db
        .execute_control_read(move |tx| {
            if !q::matches_request(tx, &id, &key)? {
                return Err(s::INVALID);
            }
            q::receipt(tx, &id, &key, &task)
        })
        .await
}

pub(super) async fn guard(store: &StoryStore, mgr: &TaskManager, id: &str) -> Result<Option<OwnedMutexGuard<()>>, IpcErrorV1> {
    let Some(link) = links(store, mgr, Some(id)).await.map_err(map)?.pop() else {
        return Ok(None);
    };
    let guard = store.coordinator.lock(&link.request).await;
    let r = store
        .db
        .execute_control_read(move |tx| {
            if !q::matches_request(tx, &link.event, &link.request)? {
                return Err(s::INVALID);
            }
            q::receipt(tx, &link.event, &link.request, &link.task)
        })
        .await
        .map_err(map)?;
    if let Some(r) = r {
        promote(mgr, r).await.map_err(ipc::convert::map_error)?
    }
    Ok(Some(guard))
}

async fn end(store: &StoryStore, id: String, status: &'static str, reason: &'static str) -> s::Result<()> {
    store
        .db
        .execute_control_write(move |tx| {
            q::terminal(tx, &id, &format!("proactive:{id}"), status, reason, None)?;
            Ok(())
        })
        .await
}

/// Caller holds the transition guard until this write commits.
pub(crate) async fn cancelled(store: &StoryStore, task: &TaskRecord) -> Result<(), IpcErrorV1> {
    if task_envelope::verify(store, task.spec_version, &task.spec_json).is_err() {
        return Ok(());
    }
    if let Some(id) = identity(task) {
        end(store, id, "cancelled", "").await.map_err(map)?
    }
    Ok(())
}

pub(super) async fn terminated(store: &StoryStore, mgr: &TaskManager, id: &str, status: TaskStatus) -> s::Result<()> {
    if let Some(Link { event, .. }) = links(store, mgr, Some(id)).await?.pop() {
        end(store, event, if status == TaskStatus::Cancelled { "cancelled" } else { "failed" }, "").await?;
    }
    Ok(())
}

pub(super) async fn initialize(mgr: &Arc<TaskManager>, store: &StoryStore) -> s::Result<()> {
    let tasks = links(store, mgr, None).await?;
    for link in tasks.iter().filter(|t| !t.status.is_terminal()) {
        let _guard = store.coordinator.lock(&link.request).await;
        let task = link.task.clone();
        let request = link.request.clone();
        let id = link.event.clone();
        if let Some(r) = store.db.execute_control_read(move |tx| q::receipt(tx, &id, &request, &task)).await? {
            promote(mgr, r).await.map_err(|e| Domain(e.code()))?;
        }
    }
    for e in store.db.execute_control_read(q::dispatched).await? {
        let key = e.request();
        let _guard = store.coordinator.lock(&key).await;
        let task = tasks.iter().find(|t| t.request == key && t.event == e.id);
        match task.map(|t| t.status) {
            Some(TaskStatus::Running | TaskStatus::Pending) => continue,
            Some(TaskStatus::Cancelled) => end(store, e.id, "cancelled", "").await?,
            Some(_) => end(store, e.id, "failed", "interrupted").await?,
            None => end(store, e.id, "failed", "admission_interrupted").await?,
        }
    }
    task_envelope::register(mgr, store, ProactiveDeliverExecutor);
    Ok(())
}

pub(crate) async fn cancel(store: &StoryStore, mgr: &Arc<TaskManager>, id: String) -> Result<q::Event, IpcErrorV1> {
    let store = &store.operation().await;
    let key = format!("proactive:{id}");
    let _guard = store.coordinator.lock(&key).await;
    let event = id.clone();
    let current = store
        .db
        .execute_control_write(move |tx| {
            tx.execute(
                "UPDATE scheduled_events SET status='cancelled',updated_at=? WHERE id=? AND status='pending'",
                (s::now_ms(), &event),
            )?;
            q::get(tx, &event)
        })
        .await
        .map_err(map)?;
    loop {
        let tasks = mgr.snapshot().await.map_err(ipc::convert::map_error)?.tasks;
        let Some(t) = tasks.iter().find(|t| t.request_id == key && identity(t).as_ref() == Some(&id)) else {
            if let Some(task) = current.task.as_deref() {
                if let Some(link) = links(store, mgr, Some(task)).await.map_err(map)?.pop().filter(|l| l.event == id) {
                    if let Some(r) = store
                        .db
                        .execute_control_read(move |tx| q::receipt(tx, &link.event, &link.request, &link.task))
                        .await
                        .map_err(map)?
                    {
                        promote(mgr, r).await.map_err(ipc::convert::map_error)?;
                        return Ok(current);
                    }
                }
            }
            if current.status == "dispatched" {
                end(store, id.clone(), "cancelled", "admission_conflict").await.map_err(map)?
            }
            break;
        };
        if let Some(receipt) = check_receipt(store, t, id.clone()).await.map_err(map)? {
            promote(mgr, receipt).await.map_err(ipc::convert::map_error)?;
            return Ok(current);
        }
        if current.status != "dispatched" {
            break;
        }
        if matches!(t.status, TaskStatus::Pending | TaskStatus::Running) {
            match mgr.cancel(&t.id, t.version).await.map_err(ipc::convert::map_error)? {
                CancelOutcome::VersionConflict { .. } => continue,
                CancelOutcome::Cancelled {
                    cancelled_attempt_id: Some(a), ..
                } => {
                    let state = mgr.lookup_attempt_dispatch_state(&a).await.map_err(ipc::convert::map_error)?;
                    if state == Some(DispatchState::NotDispatched) {
                        reconcile(&store.db, &a, state).await.map_err(map)?
                    }
                }
                _ => (),
            }
        }
        end(store, id.clone(), "cancelled", "").await.map_err(map)?;
        break;
    }
    store.db.execute_control_read(move |tx| q::get(tx, &id)).await.map_err(map)
}

pub(super) fn validate_overrides(input: &ipc::EvaluateProactiveInputV1, allow: bool) -> Result<(), IpcErrorV1> {
    if (!allow && (input.now_real_ms.is_some() || input.deterministic_roll_milli.is_some())) || input.deterministic_roll_milli.is_some_and(|v| v >= 1000) {
        return Err(invalid());
    }
    Ok(())
}
fn roll(story: &str, actor: &str, channel: &str, now: i64) -> u32 {
    let hash = Sha256::digest(format!("{story}{actor}{channel}{}", now.div_euclid(3600000)));
    hash.iter().fold(0u32, |v, &b| (v * 256 + u32::from(b)) % 1000)
}

pub(crate) async fn schedule_delayed_reply(
    store: &StoryStore,
    x: ipc::stage12_contract::ScheduleDelayedReplyInputV1,
) -> Result<ipc::ScheduledEventV1, IpcErrorV1> {
    let store = &store.operation().await;
    let now = Utc::now().timestamp_millis();
    let fence = ipc::fence(x.expected_visibility_epoch, x.expected_restore_generation)?;
    let real_due_at_ms = decimal(x.real_due_at_ms)?;
    let story = required(x.story_id)?;
    let channel = required(x.channel)?;
    let actor = required(x.actor_id)?;
    let profile = required(x.profile_id)?;
    let model = normalize_optional_id(x.model_override);
    let audience = ids(x.audience_ids)?;
    let event = q::Event {
        id: s::new_id(),
        story,
        channel,
        actor,
        kind: "delayed_reply".into(),
        profile,
        model,
        audience,
        due: 0,
        real_due: real_due_at_ms,
        status: String::new(),
        reason: String::new(),
        task: None,
        seq: None,
        nudges: 0,
        created: now,
        updated: now,
    };
    let saved = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            q::schedule_delayed_reply(tx, event, real_due_at_ms, now)
        })
        .await
        .map_err(map)?;
    scheduled(saved)
}

/// Polls all stories for pending scheduled events whose `real_due_at_ms <= now`
/// and submits them to the `TaskManager`. Returns total tasks submitted.
pub(crate) async fn poll_all_due(store: &StoryStore, mgr: &Arc<TaskManager>) -> usize {
    let store = store.operation().await;
    let now = Utc::now().timestamp_millis();
    let Ok(story_ids) = store.db.execute_read(move |tx| q::list_due_story_ids(tx, now)).await else {
        return 0;
    };
    let mut submitted = 0usize;
    for story_id in story_ids {
        let sid = story_id.clone();
        let Ok(claims) = store.db.execute_write(move |tx| q::claim(tx, &sid, now, None)).await else {
            continue;
        };
        for event in claims {
            if let Ok(Some(_)) = submit(&store, mgr, event).await {
                submitted += 1;
            }
        }
    }
    submitted
}

fn wall_clock(now: i64) -> q::WallClock {
    let offset = chrono::DateTime::from_timestamp_millis(now).map_or(0, |t| t.with_timezone(&chrono::Local).offset().local_minus_utc());
    q::WallClock {
        now,
        utc_offset_ms: i64::from(offset) * 1000,
    }
}

pub(crate) async fn evaluate(store: &StoryStore, mgr: &Arc<TaskManager>, x: ipc::EvaluateProactiveInputV1) -> Result<ipc::ProactiveEvalResultV1, IpcErrorV1> {
    let store = &store.operation().await;
    validate_overrides(&x, cfg!(test))?;
    let now = x.now_real_ms.map(decimal).transpose()?.unwrap_or_else(|| Utc::now().timestamp_millis());
    let story = required(x.story_id)?;
    let mut eval = if x.mode == Mode::PollDue {
        let claims = store.db.execute_write(move |tx| q::claim(tx, &story, now, None)).await.map_err(map)?;
        q::Evaluation {
            decision: if claims.is_empty() { "no_due" } else { "submitted" },
            routine: "free".into(),
            event: None,
            claims,
        }
    } else {
        let actor = required(x.actor_id.ok_or_else(invalid)?)?;
        let channel = required(x.channel.ok_or_else(invalid)?)?;
        let n = x.deterministic_roll_milli.unwrap_or_else(|| roll(&story, &actor, &channel, now));
        let event = q::Event {
            id: s::new_id(),
            story,
            channel,
            actor,
            kind: encode(x.kind.unwrap_or(ipc::ScheduledEventKindV1::ProactiveDm))?,
            profile: required(x.profile_id.ok_or_else(invalid)?)?,
            model: normalize_optional_id(x.model_override),
            audience: ids(x.audience_ids)?,
            due: 0,
            real_due: 0,
            status: String::new(),
            reason: String::new(),
            task: None,
            seq: None,
            nudges: 0,
            created: now,
            updated: now,
        };
        store
            .db
            .execute_write(move |tx| q::evaluate(tx, event, x.mode == Mode::BusyWake, wall_clock(now), n))
            .await
            .map_err(map)?
    };
    let mut submitted_tasks = vec![];
    let mut failed = None;
    for event in eval.claims {
        match submit(store, mgr, event).await {
            Ok(Some(res)) => submitted_tasks.push(ipc::TaskSubmitResultV1 {
                task: ipc::convert::from_task(res.task),
                deduplicated: res.deduplicated,
            }),
            Ok(None) => (),
            Err(err) => failed = Some(err),
        }
    }
    if let Some(err) = failed {
        return Err(err);
    }
    if let Some(event) = eval.event.as_mut() {
        if let Some(t) = submitted_tasks.iter().find(|t| t.task.request_id == event.request()) {
            event.task = Some(t.task.id.clone())
        }
    }
    Ok(ipc::ProactiveEvalResultV1 {
        decision: eval.decision.into(),
        routine_status: serde_json::from_value(serde_json::Value::String(eval.routine)).map_err(|_| invalid())?,
        scheduled_event: eval.event.map(scheduled).transpose()?,
        submitted_tasks,
    })
}
async fn submit(store: &StoryStore, mgr: &Arc<TaskManager>, e: q::Event) -> Result<Option<task_core::SubmitResult>, IpcErrorV1> {
    let key = e.request();
    let _guard = store.coordinator.lock(&key).await;
    let id = e.id.clone();
    if store.db.execute_control_read(move |tx| q::get(tx, &id)).await.map_err(map)?.status != "dispatched" {
        return Ok(None);
    }
    let spec = serde_json::to_string(&Spec {
        scheduled_event_id: e.id.clone(),
    })
    .map_err(|_| invalid())?;
    let (version, spec) = task_envelope::encode(store, spec)?;
    match mgr
        .submit_custom(key, PROACTIVE_DELIVER.into(), format!("story:{}:{}", e.story, e.channel), version, spec)
        .await
    {
        Ok(res) => Ok(Some(res)),
        Err(err) => {
            end(store, e.id, "failed", "admission_failed").await.map_err(map)?;
            Err(ipc::convert::map_error(err))
        }
    }
}

struct ProactiveDeliverExecutor(StoryStore);

#[async_trait::async_trait]
impl TaskExecutor for ProactiveDeliverExecutor {
    fn task_type(&self) -> &'static str {
        PROACTIVE_DELIVER
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        let Some(id) = identity(task) else {
            return ExecutorOutcome::Failed(TaskErrorInfo::new("VALIDATION_ERROR", "Invalid schedule", false));
        };
        match self.run(task, ctx, id.clone()).await {
            Ok(outcome) => outcome,
            Err(err) => {
                let _guard = self.0.coordinator.lock(&task.request_id).await;
                let status = if ctx.is_cancelled() { "cancelled" } else { "failed" };
                let code = match end(&self.0, id, status, err.code()).await {
                    Ok(()) => err.code(),
                    Err(e) => e.code(),
                };
                if ctx.is_cancelled() {
                    ExecutorOutcome::Cancelled
                } else {
                    ExecutorOutcome::Failed(TaskErrorInfo::new(code, code, false))
                }
            }
        }
    }
}

fn complete(tx: &Tx<'_>, e: &q::Event, attempt: &str, seq: Option<i64>, skip: Option<&str>, amount: i64) -> s::Result<String> {
    let status = if skip.is_some() {
        ipc::ScheduledEventStatusV1::Skipped
    } else {
        ipc::ScheduledEventStatusV1::Delivered
    };
    let result = serde_json::to_string(&ipc::ProactiveDeliverOutcomePayloadV1 {
        scheduled_event_id: e.id.clone(),
        story_id: e.story.clone(),
        channel: e.channel.clone(),
        status,
        delivered_event_seq: seq.map(|n| n.to_string()),
        skip_reason: skip.map(str::to_owned),
        settled_microusd: amount.to_string(),
    })
    .map_err(|_| s::INVALID)?;
    if !q::terminal(
        tx,
        &e.id,
        &e.request(),
        if skip.is_some() { "skipped" } else { "delivered" },
        skip.unwrap_or_default(),
        seq,
    )? {
        return Err(s::INVALID);
    }
    q::save_receipt(tx, e, attempt, &result)?;
    Ok(result)
}
/// Tells the character that they write first. A reply that was put off answers something instead.
pub(super) async fn direction(store: &StoryStore, story: &str, kind: &str) -> s::Result<prompt::Direction> {
    if kind == "delayed_reply" {
        return Ok(Default::default());
    }
    let asked = prompt::utility_prompts(store, Some(story.to_owned())).await?.proactive_dm;
    Ok(prompt::Direction {
        input: Some(asked.trim().to_owned()).filter(|t| !t.is_empty()),
        no_search: true,
        ..Default::default()
    })
}
fn generation_spec(e: &q::Event) -> s::Result<GenerateTaskSpecV1> {
    validate(GenerateTaskSpecV1 {
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        story_id: e.story.clone(),
        channel: e.channel.clone(),
        request_id: e.request(),
        profile_id: e.profile.clone(),
        model_override: e.model.clone(),
        speaker_ids: vec![e.actor.clone()],
        audience_ids: e.audience.clone(),
        user_actor_id: None,
        place: None,
        user_message_literal: false,
        user_message_body: None,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        attachments: vec![],
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
        group_secret_filter: false,
    })
    .map_err(|_| s::INVALID)
}

impl ProactiveDeliverExecutor {
    async fn run(&self, task: &TaskRecord, ctx: &TaskContext, id: String) -> s::Result<ExecutorOutcome> {
        let store = &self.0;
        let db = &store.db;
        let coord = &task.request_id;
        let e = {
            let _guard = store.coordinator.lock(coord).await;
            if let Some(r) = check_receipt(store, task, id.clone()).await? {
                return Ok(ExecutorOutcome::Completed { result_text: r.result_json });
            }
            let t = task.id.clone();
            let request = task.request_id.clone();
            db.execute_control_write(move |tx| {
                let e = q::bind(tx, &id, &request, &t)?;
                e.authorize(tx)?;
                Ok((e, s::VisibilityFence::default().pinned(tx)?))
            })
            .await?
        };
        let (e, fence) = e;
        store.note_task_epoch(&task.id, fence.visibility_epoch);
        let mut prepared = prompt::prepare_directed(store, generation_spec(&e)?, direction(store, &e.story, &e.kind).await?).await?;
        let adapter = adapter(store, &prepared.profile, prepared.key.as_deref()).map_err(provider_error)?;
        let key = format!("attempt:{}", ctx.attempt_id);
        let reserve = key.clone();
        let epoch = prepared.snapshot.diag.epoch;
        let rollover = prepared.rollover;
        let estimate = prepared.estimate;
        let claim = e.clone();
        let attempt = ctx.attempt_id.clone();
        let reservation;
        {
            let _guard = store.coordinator.lock(coord).await;
            if ctx.is_cancelled() {
                end(store, e.id, "cancelled", "").await?;
                return Ok(ExecutorOutcome::Cancelled);
            }
            // Rejecting a budget or rollover rolls the dispatch stamp back too.
            let result = db
                .execute_control_write(move |tx| {
                    let now = Utc::now();
                    let start = tx.total_changes();
                    let e = claim;
                    if fence.check(tx).is_err() {
                        return Ok(Err("authorization_changed"));
                    }
                    if let Some(reason) = q::live_gate(tx, &e, wall_clock(now.timestamp_millis()))? {
                        return Ok(Err(reason));
                    }
                    apply_rollover(tx, &e.story, epoch, rollover)?;
                    BudgetLedger::reserve(tx, &e.profile, &reserve, "proactive_contact", estimate, now).map_err(provider_error)?;
                    Ok(Ok((start, tx.total_changes())))
                })
                .await;
            let gate = match result {
                Err(Domain(code @ ("BUDGET_EXCEEDED" | "PROVIDER_MANUAL_ONLY" | "CACHE_EPOCH_CHANGED"))) => Err(code),
                other => other?,
            };
            reservation = match gate {
                Ok(changes) => changes,
                Err(reason) => {
                    if ctx.is_cancelled() {
                        end(store, e.id, "cancelled", "").await?;
                        return Ok(ExecutorOutcome::Cancelled);
                    }
                    let result = db.execute_control_write(move |tx| complete(tx, &e, &attempt, None, Some(reason), 0)).await?;
                    return finish(ctx, result).await;
                }
            };
        }
        if let Err(err) = ctx.authorize_dispatch().await {
            let _guard = store.coordinator.lock(coord).await;
            reconcile(db, &ctx.attempt_id, Some(DispatchState::NotDispatched)).await?;
            end(store, e.id, if ctx.is_cancelled() { "cancelled" } else { "failed" }, err.code()).await?;
            return Err(Domain(err.code()));
        }
        if let Err(err) = dispatch_scripts(store, &mut prepared, &ctx.attempt_id, reservation, fence).await {
            end(store, e.id, "failed", err.code()).await?;
            return Err(err);
        }
        let Reply {
            text,
            usage,
            making,
            unanswered,
            ..
        } = match generate_once(&*adapter, &prepared, ctx, None, None, false).await {
            Ok(out) => out,
            Err(err) => {
                let _guard = store.coordinator.lock(coord).await;
                let released = err.billing_certainty == p::BillingCertainty::DefinitivelyUnbilled;
                if matches!(err.error, p::ProviderError::Unreachable) {
                    // Without a connection nothing was tried, so it is no failure either.
                    let attempt = ctx.attempt_id.clone();
                    let result = db
                        .execute_control_write(move |tx| {
                            BudgetLedger::reconcile_if_reserved(tx, &key, released, Utc::now()).map_err(provider_error)?;
                            complete(tx, &e, &attempt, None, Some("offline"), 0)
                        })
                        .await?;
                    return finish(ctx, result).await;
                }
                db.execute_control_write(move |tx| {
                    BudgetLedger::reconcile_if_reserved(tx, &key, released, Utc::now()).map_err(provider_error)?;
                    q::terminal(tx, &e.id, &e.request(), "failed", "provider_error", None)?;
                    Ok(())
                })
                .await?;
                return Err(provider_error(err.error));
            }
        };
        let amount = usage.and_then(|u| prepared.pricing.settle(&u).ok());
        let snapshot = prepared.snapshot;
        let scripts = if unanswered || ctx.is_cancelled() {
            None
        } else {
            let input = crate::script_runtime::ReplyInput {
                spec: snapshot.spec.clone(),
                viewers: snapshot.viewers.clone(),
                kind: crate::script_runtime::ReplyKind::New(format!("gen:{}", ctx.attempt_id)),
                reply_text: text.clone(),
                added_text: text.clone(),
                trim_prev_bytes: 0,
                bridge_effects: vec![],
                projection: None,
            };
            crate::script_runtime::after_reply(store, input).await
        };
        ctx.hit_failpoint("before_proactive_finalize");
        let _guard = store.coordinator.lock(coord).await;
        let cancel = ctx.is_cancelled();
        let settled = if cancel { amount } else { Some(amount.unwrap_or(estimate)) };
        let auto_story = e.story.clone();
        let auto_channel = e.channel.clone();
        let hook = store.hook.clone();
        let prompts = store.settings.get().utility_prompts;
        let result = db
            .execute_control_write(move |tx| {
                BudgetLedger::finish_with_usage(
                    tx,
                    &key,
                    if settled.is_some() { "settled" } else { "unresolved" },
                    settled,
                    usage.as_ref().filter(|_| amount.is_some()),
                    Utc::now(),
                )
                .map_err(provider_error)?;
                if cancel {
                    q::terminal(tx, &e.id, &e.request(), "cancelled", "", None)?;
                    return Ok(None);
                }
                if unanswered {
                    q::terminal(tx, &e.id, &e.request(), "failed", "provider_error", None)?;
                    return Ok(None);
                }
                let current = q::get(tx, &e.id)?;
                if current.status != "dispatched" || !q::matches_request(tx, &e.id, &e.request())? {
                    return Ok(None);
                }
                let reason = match current.authorize(tx).and_then(|()| fence.check(tx)) {
                    Err(Domain(_)) => Some("authorization_changed"),
                    Err(err) => return Err(err),
                    Ok(()) if current.actor != e.actor || current.audience != e.audience || current.story != e.story || current.channel != e.channel => {
                        Some("destination_changed")
                    }
                    Ok(()) => snapshot.conflict(tx, &prompts)?.0,
                };
                let current = reason.is_none() && scripts.as_ref().is_some_and(|s| s.current(tx));
                let seq = if reason.is_none() {
                    s::ensure_thread(tx, &e.story, &e.channel, &e.audience)?;
                    let mut told = event(&snapshot.spec, text, Some(&attempt));
                    let base_meta = making.keep("{}", false)?;
                    let with_recalled = memory_core::recall::keep_recalled_meta(&base_meta, &snapshot.recall.used_memories)?;
                    told.meta_json = (with_recalled != "{}").then_some(with_recalled);
                    let delivered = s::append_event(tx, told)?;
                    hook.note_committed(tx, &delivered)?;
                    memory_core::recall::record(tx, &s::GenerationTarget::Event(&delivered), &snapshot.recall.used_memories)?;
                    Some(delivered.seq)
                } else {
                    None
                };
                let delivered = seq.is_some();
                let result = complete(tx, &e, &attempt, seq, reason, settled.unwrap_or(0))?;
                if let (Some(scripts), Some(seq)) = (scripts, seq) {
                    scripts.apply(tx, current, hook.as_ref(), &e.story, seq)?;
                }
                Ok(Some((result, delivered)))
            })
            .await?;
        match result {
            Some((result, delivered)) => {
                let out = finish(ctx, result).await?;
                if delivered {
                    memory_jobs::maybe_auto_extract(store, &auto_story, &auto_channel).await;
                }
                Ok(out)
            }
            None if unanswered && !cancel => Err(Domain(UNANSWERED)),
            None => Ok(ExecutorOutcome::Cancelled),
        }
    }
}
async fn finish(ctx: &TaskContext, result: String) -> s::Result<ExecutorOutcome> {
    ctx.hit_failpoint("after_proactive_receipt");
    ctx.finalize_completed_now(result).await.map_err(|e| Domain(e.code()))?;
    Ok(ExecutorOutcome::AlreadyFinalized)
}
