//! Coordinates the two durable stores. No story transaction or finalization
//! guard survives a provider await.
use crate::{
    ipc::{
        self,
        phase1_commands::{content, error, ids, invalid, normalize_optional_id, provider_error, required},
        GenerateOutcomePayloadV1, IpcErrorV1, StartGenerateInputV1,
    },
    story_store::StoryStore,
};
use chrono::Utc;
use provider_core::{self as p, BudgetLedger, ProviderAdapter};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};
use story_core::{self as s, StoryCoreError::Domain, StoryTransaction as Tx};
use task_core::{DispatchState, ExecutorOutcome, TaskCompletionObserver, TaskContext, TaskErrorInfo, TaskExecutor, TaskManager, TaskRecord, TaskStatus};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

#[cfg(test)]
#[path = "generation_tests.rs"]
mod tests;

type GenerateTaskSpecV1 = StartGenerateInputV1;
const GENERATE: &str = "generate_v1";

#[derive(Default)]
pub struct AttemptFinalizeCoordinator(Mutex<HashMap<String, Weak<AsyncMutex<()>>>>);
impl AttemptFinalizeCoordinator {
    async fn lock(&self, id: &str) -> OwnedMutexGuard<()> {
        let lock = {
            let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
            map.retain(|_, v| v.strong_count() > 0);
            let entry = map.entry(id.to_owned()).or_default();
            entry.upgrade().unwrap_or_else(|| {
                let lock = Arc::new(AsyncMutex::new(()));
                *entry = Arc::downgrade(&lock);
                lock
            })
        };
        lock.lock_owned().await
    }
}

async fn promote(mgr: &TaskManager, r: s::GenerationReceipt) -> Result<(), task_core::TaskCoreError> {
    mgr.reconcile_receipt_to_completed(&r.task_id, &r.winning_attempt_id, r.result_json).await
}
pub async fn guard_transition(store: &StoryStore, mgr: &TaskManager, id: &str) -> Result<OwnedMutexGuard<()>, IpcErrorV1> {
    let guard = store.coordinator.lock(id).await;
    let id = id.to_owned();
    if let Some(r) = store
        .db
        .execute_control_read(move |tx| s::lookup_receipt(tx, &id, None))
        .await
        .map_err(|e| error(e.code()))?
    {
        promote(mgr, r).await.map_err(ipc::convert::map_error)?;
    }
    Ok(guard)
}
async fn reconcile(db: &s::StoryDbActor, attempt: &str, dispatch: Option<DispatchState>) -> s::Result<()> {
    let key = format!("attempt:{attempt}");
    db.execute_control_write(move |tx| {
        BudgetLedger::reconcile_if_reserved(tx, &key, dispatch == Some(DispatchState::NotDispatched), Utc::now()).map_err(provider_error)?;
        Ok(())
    })
    .await
}

struct BudgetReconciliationObserver {
    store: StoryStore,
    mgr: Weak<TaskManager>,
}
#[async_trait::async_trait]
impl TaskCompletionObserver for BudgetReconciliationObserver {
    async fn on_attempt_terminated(&self, id: &str, attempt: &str, status: TaskStatus, dispatch: DispatchState) {
        let Some(mgr) = self.mgr.upgrade() else { return };
        let budget = reconcile(&self.store.db, attempt, Some(dispatch)).await;
        if status != TaskStatus::Completed && guard_transition(&self.store, &mgr, id).await.is_err() {
            mgr.report_observer_failure();
        }
        if budget.is_err() {
            mgr.report_observer_failure();
        }
    }
}

pub async fn initialize(mgr: &Arc<TaskManager>, store: &StoryStore) -> s::Result<()> {
    let db = &store.db;
    for receipt in db.execute_control_read(s::list_receipts).await? {
        promote(mgr, receipt).await.map_err(|e| Domain(e.code()))?;
    }
    let pending = db.execute_control_read(|tx| BudgetLedger::pending_attempts(tx).map_err(provider_error)).await?;
    for attempt in pending {
        let state = mgr.lookup_attempt_dispatch_state(&attempt).await.map_err(|e| Domain(e.code()))?;
        reconcile(db, &attempt, state).await?;
    }
    mgr.register_completion_observer(Arc::new(BudgetReconciliationObserver {
        mgr: Arc::downgrade(mgr),
        store: store.clone(),
    }));
    mgr.register_executor(Arc::new(GenerateTaskExecutor(store.clone())));
    Ok(())
}

fn validate(mut spec: GenerateTaskSpecV1) -> Result<GenerateTaskSpecV1, IpcErrorV1> {
    spec.request_id = required(spec.request_id)?;
    spec.story_id = required(spec.story_id)?;
    spec.profile_id = required(spec.profile_id)?;
    spec.channel = required(spec.channel)?;
    spec.speaker_ids = ids(spec.speaker_ids)?;
    spec.audience_ids = ids(spec.audience_ids)?;
    spec.user_actor_id = normalize_optional_id(spec.user_actor_id);
    spec.model_override = normalize_optional_id(spec.model_override);
    spec.thinking_level = normalize_optional_id(spec.thinking_level);
    spec.user_message_body = spec.user_message_body.map(content).transpose()?;
    if spec.speaker_ids.is_empty()
        || spec.speaker_ids.iter().collect::<std::collections::HashSet<_>>().len() != spec.speaker_ids.len()
        || spec.temperature_milli.is_some_and(|v| v > 2000)
        || !(matches!(spec.channel.as_str(), "scene" | "feed")
            || spec
                .channel
                .split_once(':')
                .is_some_and(|(k, v)| matches!(k, "dm" | "group" | "call") && !v.trim().is_empty()))
    {
        return Err(invalid());
    }
    Ok(spec)
}
fn event(spec: &GenerateTaskSpecV1, body: String, attempt: Option<&str>) -> s::AppendEventInput {
    s::AppendEventInput {
        story_id: spec.story_id.clone(),
        uid: attempt.map(|a| format!("gen:{a}")),
        channel: spec.channel.clone(),
        kind: if attempt.is_some() { "assistant" } else { "user" }.into(),
        actor_id: if attempt.is_some() {
            spec.speaker_ids.first().cloned()
        } else {
            spec.user_actor_id.clone()
        },
        place: None,
        body,
        audience_ids: spec.audience_ids.clone(),
        at_ms: None,
        meta_json: None,
    }
}
fn ensure(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<()> {
    if let Some(body) = &spec.user_message_body {
        s::ensure_user_event(tx, &spec.request_id, event(spec, body.clone(), None))?;
    }
    Ok(())
}
pub async fn admit(store: &StoryStore, mgr: &Arc<TaskManager>, spec: GenerateTaskSpecV1) -> Result<task_core::SubmitResult, IpcErrorV1> {
    let spec = validate(spec)?;
    let check = spec.clone();
    store
        .db
        .execute_read(move |tx| {
            s::story(tx, &check.story_id)?;
            p::profile_metadata(tx, &check.profile_id).map_err(provider_error)?;
            for person in check.speaker_ids.iter().chain(&check.audience_ids).chain(&check.user_actor_id) {
                s::person_name(tx, person)?;
            }
            Ok(())
        })
        .await
        .map_err(|e| error(e.code()))?;
    let json = serde_json::to_string(&spec).map_err(|_| invalid())?;
    let result = mgr
        .submit_custom(
            spec.request_id.clone(),
            GENERATE.into(),
            format!("story:{}:{}", spec.story_id, spec.channel),
            1,
            json,
        )
        .await
        .map_err(ipc::convert::map_error)?;
    if spec.user_message_body.is_some() {
        store.db.execute_control_write(move |tx| ensure(tx, &spec)).await.map_err(|e| error(e.code()))?;
    }
    Ok(result)
}

fn adapter(store: &StoryStore, profile: &p::ProviderProfile, key: Option<String>) -> p::Result<(Box<dyn ProviderAdapter>, String)> {
    if !profile.enabled {
        return Err(p::ProviderError::Validation);
    }
    if profile.provider_kind == "fake" {
        return Ok((
            Box::new(p::FakeProviderAdapter {
                chunks: vec!["The story ".into(), "continues.".into()],
            }),
            "global".into(),
        ));
    }
    if profile.provider_kind != "vertex" {
        return Err(p::ProviderError::ModelUnpriced);
    }
    p::validate_location(&profile.base_url)?;
    let key = key.ok_or(p::ProviderError::SecretMissing)?;
    let secret = store.secrets.get(&key)?.ok_or(p::ProviderError::SecretMissing)?;
    let credential = p::VertexCredential::parse(secret.expose(), &profile.base_url)?;
    let a = p::VertexGeminiAdapter::new(&profile.id, credential, &store.auth)?;
    let loc = a.location().to_owned();
    Ok((Box::new(a), loc))
}
pub async fn models(store: &StoryStore, id: String) -> s::Result<Vec<String>> {
    let copy = store.clone();
    let (a, profile) = store
        .db
        .execute_read(move |tx| {
            let (profile, key) = p::profile_metadata(tx, &id).map_err(provider_error)?;
            Ok((adapter(&copy, &profile, key).map_err(provider_error)?.0, profile))
        })
        .await?;
    if profile.provider_kind == "fake" {
        return Ok(vec![profile.default_model]);
    }
    a.list_models(&Default::default()).await.map_err(provider_error)
}

struct GenerationSnapshot {
    spec: GenerateTaskSpecV1,
    clock: s::ClockConfig,
    latest_channel_seq: i64,
    speaker_latest_seqs: Vec<i64>,
    memory_fingerprint: [u8; 32],
    diag: p::CacheDiagnostics,
}
struct Prepared {
    snapshot: GenerationSnapshot,
    adapter: Box<dyn ProviderAdapter>,
    request: p::GenerateRequest,
    pricing: p::Pricing,
    estimate: i64,
}
fn memories(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<(memory_core::MemorySnapshot, [u8; 32])> {
    let group = spec.speaker_ids.len() >= 2 || spec.group_secret_filter;
    let snapshot = memory_core::list_memories(tx, &spec.story_id, &spec.speaker_ids, group, false)?;
    let bytes = serde_json::to_vec(&snapshot).map_err(|_| s::INVALID)?;
    Ok((snapshot, Sha256::digest(bytes).into()))
}
fn prompt_memory(m: &memory_core::MemorySnapshot) -> s::Result<(Vec<String>, Vec<String>)> {
    let mut pinned = Vec::new();
    let mut others = Vec::new();
    let value = serde_json::to_value(m).map_err(|_| s::INVALID)?;
    for (layer, items) in value.as_object().ok_or(s::INVALID)? {
        if let Some(items) = items.as_array() {
            for item in items {
                let target = if item["pinned"] == true { &mut pinned } else { &mut others };
                target.push(format!("{layer}: {item}\n"));
            }
        }
    }
    Ok((pinned, others))
}

fn prepare(tx: &Tx<'_>, store: &StoryStore, spec: GenerateTaskSpecV1) -> s::Result<Prepared> {
    let id = &spec.story_id;
    let viewers = if spec.speaker_ids.len() >= 2 { spec.speaker_ids.as_slice() } else { &[] };
    let timeline = s::timeline(tx, id, Some(&spec.channel), viewers, u32::MAX)?;
    let story = timeline.story;
    let meta = s::raw_story_meta(tx, id)?.ok_or(Domain("STORY_NOT_FOUND"))?;
    let (memory, memory_fingerprint) = memories(tx, &spec)?;
    let (pinned, memory) = prompt_memory(&memory)?;
    let (profile, key) = p::profile_metadata(tx, &spec.profile_id).map_err(provider_error)?;
    let mut system = "Continue the story in character as the listed speakers.\n".to_string();
    for who in spec.speaker_ids.iter().chain(&story.persona_id) {
        let (name, card): (String, String) = tx.query_row("SELECT name,card_json FROM person WHERE id=? AND deleted_at IS NULL", [who], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        let role = if spec.speaker_ids.contains(who) { "Speaker" } else { "Persona" };
        system.push_str(&format!("{role} {name}: {card}\n"));
    }
    let current = format!("user:{}", spec.request_id);
    let history = timeline
        .events
        .into_iter()
        .filter(|e| e.uid != current)
        .map(|e| p::Turn {
            at_ms: e.at_ms,
            model: e.kind == "assistant",
            text: format!("{}: {}", e.actor_name.unwrap_or(e.kind), e.body),
        })
        .collect();
    let (mut request, diag) = p::PromptZones::assemble(
        p::PromptInput {
            system,
            clock_ms: story.clock.effective_clock_at_ms,
            pinned,
            memory,
            history,
            input: spec.user_message_body.clone(),
        },
        &profile,
        meta.cache_epoch,
    )
    .map_err(provider_error)?;
    if let Some(model) = &spec.model_override {
        request.model = model.clone()
    }
    request.temperature_milli = spec.temperature_milli;
    request.thinking_level = spec.thinking_level.clone();
    let resolve = |loc: &str| p::Pricing::resolve(&profile.provider_kind, &request.model, loc, s::now_ms()).map_err(provider_error);
    // Reject unpriced overrides before touching the credential store.
    resolve("global")?;
    let (adapter, location) = adapter(store, &profile, key).map_err(provider_error)?;
    let pricing = resolve(&location)?;
    let estimate = pricing.cost(diag.prefix_tokens.saturating_add(diag.dynamic_tokens), 0, request.max_output_tokens);
    let snapshot = GenerationSnapshot {
        latest_channel_seq: s::latest_channel_seq(tx, id, &spec.channel)?,
        speaker_latest_seqs: s::speaker_latest_seqs(tx, id, &spec.speaker_ids)?,
        spec,
        clock: meta.clock,
        memory_fingerprint,
        diag,
    };
    Ok(Prepared {
        snapshot,
        request,
        adapter,
        pricing,
        estimate,
    })
}

impl GenerationSnapshot {
    fn conflict(&self, tx: &Tx<'_>) -> s::Result<(Option<&'static str>, i64)> {
        let id = &self.spec.story_id;
        let Some(meta) = s::raw_story_meta(tx, id)?.filter(|m| m.deleted_at.is_none() && !m.purged) else {
            return Ok((Some("story_deleted"), self.latest_channel_seq));
        };
        let seq = s::latest_channel_seq(tx, id, &self.spec.channel)?;
        let reason = if meta.cache_epoch != self.diag.epoch {
            Some("cache_epoch_changed")
        } else if meta.clock != self.clock {
            Some("clock_changed")
        } else if seq != self.latest_channel_seq {
            Some("channel_advanced")
        } else if s::speaker_latest_seqs(tx, id, &self.spec.speaker_ids)? != self.speaker_latest_seqs {
            Some("speaker_other_channel_advanced")
        } else if memories(tx, &self.spec)?.1 != self.memory_fingerprint {
            Some("memory_changed")
        } else {
            None
        };
        Ok((reason, seq))
    }
    fn commit(mut self, tx: &Tx<'_>, completion: Completion) -> s::Result<String> {
        let Completion {
            task,
            attempt,
            text,
            amount,
            usage,
        } = completion;
        let (conflict, seq) = self.conflict(tx)?;
        BudgetLedger::finish_with_usage(tx, &format!("attempt:{attempt}"), "settled", Some(amount), usage.as_ref(), Utc::now()).map_err(provider_error)?;
        self.diag.actual_cached_tokens = usage.and_then(|u| u.cached_tokens);
        self.diag.cache_write_tokens = usage.and_then(|u| u.cache_write_tokens);
        self.diag.record(tx, &self.spec.story_id).map_err(provider_error)?;
        let event = event(&self.spec, text, Some(&attempt));
        let prefix_hash = self.diag.prefix_hash;
        let settled_microusd = amount.to_string();
        let committed;
        let held;
        let (payload, target) = if let Some(reason) = conflict {
            held = s::insert_held_draft(tx, &attempt, &event, reason, self.latest_channel_seq, seq)?;
            (
                GenerateOutcomePayloadV1::HeldDraft {
                    draft_id: held.clone(),
                    conflict_reason: reason.into(),
                    settled_microusd,
                    prefix_hash,
                },
                s::GenerationTarget::Draft(&held),
            )
        } else {
            committed = s::append_event(tx, event)?;
            (
                GenerateOutcomePayloadV1::Committed {
                    event_uid: committed.uid.clone(),
                    event_seq: committed.seq.to_string(),
                    settled_microusd,
                    prefix_hash,
                },
                s::GenerationTarget::Event(&committed),
            )
        };
        let result = serde_json::to_string(&payload).map_err(|_| s::INVALID)?;
        s::insert_receipt(tx, &task, &self.spec.request_id, &attempt, target, &result)?;
        Ok(result)
    }
}
struct Completion {
    task: String,
    attempt: String,
    text: String,
    amount: i64,
    usage: Option<p::Usage>,
}
struct GenerateTaskExecutor(StoryStore);
#[async_trait::async_trait]
impl TaskExecutor for GenerateTaskExecutor {
    fn task_type(&self) -> &'static str {
        GENERATE
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        match self.run(task, ctx).await {
            Ok(outcome) => outcome,
            Err(_) if ctx.is_cancelled() => ExecutorOutcome::Cancelled,
            Err(e) => ExecutorOutcome::Failed(TaskErrorInfo::new(e.code(), e.code(), false)),
        }
    }
}
impl GenerateTaskExecutor {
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
        let spec: GenerateTaskSpecV1 = serde_json::from_str(&task.spec_json).map_err(|_| s::INVALID)?;
        if spec.user_message_body.is_some() {
            let copy = spec.clone();
            db.execute_control_write(move |tx| ensure(tx, &copy)).await?;
        }
        let copy = store.clone();
        let Prepared {
            snapshot,
            request,
            adapter,
            pricing,
            estimate,
        } = db.execute_read(move |tx| prepare(tx, &copy, spec)).await?;
        let key = format!("attempt:{}", ctx.attempt_id);
        let reserve_key = key.clone();
        let profile = snapshot.spec.profile_id.clone();
        let token = ctx.cancel_token().clone();
        db.execute_control_write(move |tx| {
            if token.is_cancelled() {
                return Err(Domain("TASK_CANCELLED"));
            }
            BudgetLedger::reserve(tx, &profile, &reserve_key, "main_generate", estimate, Utc::now()).map_err(provider_error)
        })
        .await?;
        if let Err(err) = ctx.authorize_dispatch().await {
            reconcile(db, &ctx.attempt_id, Some(DispatchState::NotDispatched)).await?;
            if ctx.is_cancelled() || matches!(err, task_core::TaskCoreError::StaleAttemptWrite { .. }) {
                return Ok(ExecutorOutcome::Cancelled);
            }
            return Err(Domain(err.code()));
        }
        let mut text = String::new();
        let mut last = None;
        let mut chunks = 0u32;
        let response = adapter
            .stream_generate(&request, ctx.cancel_token(), &mut |delta| {
                text.push_str(delta);
                chunks = chunks.saturating_add(1);
                if last.is_none_or(|t: std::time::Instant| t.elapsed().as_millis() >= 50) {
                    ctx.report_progress(chunks, None, text.clone());
                    last = Some(std::time::Instant::now());
                }
            })
            .await;
        let usage = match response {
            Ok(usage) => usage,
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
        ctx.report_progress(chunks, Some(chunks), text.clone());
        let amount = usage
            .map(|u| pricing.cost(u.input_tokens, u.cached_tokens.unwrap_or_default(), u.output_tokens))
            .unwrap_or(estimate);
        ctx.hit_failpoint("before_generation_finalize");
        let _guard = store.coordinator.lock(&task.id).await;
        if ctx.is_cancelled() {
            let status = if usage.is_some() { "settled" } else { "unresolved" };
            db.execute_control_write(move |tx| {
                BudgetLedger::finish_with_usage(tx, &key, status, usage.map(|_| amount), usage.as_ref(), Utc::now()).map_err(provider_error)
            })
            .await?;
            return Ok(ExecutorOutcome::Cancelled);
        }
        let completion = Completion {
            task: task.id.clone(),
            attempt: ctx.attempt_id.clone(),
            text,
            amount,
            usage,
        };
        let result = db.execute_control_write(move |tx| snapshot.commit(tx, completion)).await?;
        ctx.hit_failpoint("after_generation_receipt");
        ctx.finalize_completed_now(result).await.map_err(|e| Domain(e.code()))?;
        Ok(ExecutorOutcome::AlreadyFinalized)
    }
}
