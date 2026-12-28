//! One dispatch authorization per paid attempt. No transaction or coordinator
//! guard crosses provider I/O. Even zero-call plans revalidate under the guard.
use super::*;
use crate::app_settings::{AppSettingsV1, UtilityPromptsV1, MAX_MEMORY_EXTRACT_EVERY, MIN_MEMORY_EXTRACT_EVERY};
use ipc::{phase1_commands::decimal, StartMemoryCompressInputV1, StartMemoryExtractInputV1};
use memory_core::{compress, extract};
use story_core::rusqlite::OptionalExtension;
use task_core::CancelOutcome;

const EXTRACT: &str = "memory_extract_v1";
const COMPRESS: &str = "memory_compress_v1";
pub(crate) const AUTO_EXTRACT_PREFIX: &str = "auto-extract:";

fn parse_auto_extract_tip(request_id: &str) -> Option<i64> {
    let rest = request_id.strip_prefix(AUTO_EXTRACT_PREFIX)?;
    let (tip, id) = rest.split_once(':')?;
    (!id.is_empty()).then(|| tip.parse::<i64>().ok()).flatten()
}

pub(crate) fn is_auto_extract(request_id: &str) -> bool {
    parse_auto_extract_tip(request_id).is_some()
}
pub(crate) enum Job {
    Extract(StartMemoryExtractInputV1),
    Compress(StartMemoryCompressInputV1),
}
struct Spec {
    request: String,
    story: String,
    profile: String,
    model: Option<String>,
    channel: Option<String>,
    start: Option<i64>,
    end: Option<i64>,
    operation: Operation,
    /// Pinned at admission. Every paid step and the commit hold the job to it.
    fence: s::VisibilityFence,
}
enum Operation {
    Extract(bool),
    Compress(u8, Option<String>),
}
impl Spec {
    fn kind(&self) -> &'static str {
        match self.operation {
            Operation::Extract(_) => "memory_extract",
            Operation::Compress(..) => "memory_compress",
        }
    }
    fn prepare(&self, tx: &Tx<'_>) -> s::Result<Work> {
        if let Some(channel) = self.channel.as_deref().filter(|c| s::is_private_channel(c)) {
            s::authorize_visibility_scope(tx, &self.story, Some(channel), None)?;
        }
        match &self.operation {
            Operation::Extract(include) => {
                let span = extract::select_span(tx, &self.story, self.channel.as_deref().ok_or(s::INVALID)?, self.start, self.end)?;
                let known = span.known(tx)?;
                Ok(Work::Extract(span, known, *include))
            }
            Operation::Compress(tier, hint) => Ok(Work::Compress(
                Box::new(compress::plan(
                    tx,
                    compress::Scope {
                        story: self.story.clone(),
                        channel: self.channel.clone(),
                        tier: *tier,
                        start: self.start.ok_or(s::INVALID)?,
                        end: self.end.ok_or(s::INVALID)?,
                    },
                )?),
                hint.clone(),
            )),
        }
    }
}
impl Job {
    fn validate(self) -> Result<Spec, IpcErrorV1> {
        let spec = match self {
            Self::Extract(x) => Spec {
                request: required(x.request_id)?,
                story: required(x.story_id)?,
                profile: required(x.profile_id)?,
                model: normalize_optional_id(x.model_override),
                channel: Some(required(x.channel)?),
                start: x.start_seq.map(decimal).transpose()?,
                end: x.end_seq.map(decimal).transpose()?,
                operation: Operation::Extract(x.include_episode),
                fence: ipc::fence(x.expected_visibility_epoch, x.expected_restore_generation)?,
            },
            Self::Compress(x) => {
                if !matches!(x.tier, 2 | 3) || x.title_hint.as_ref().is_some_and(|t| t.len() > extract::MAX_MEMORY_TEXT_BYTES) {
                    return Err(invalid());
                }
                Spec {
                    request: required(x.request_id)?,
                    story: required(x.story_id)?,
                    profile: required(x.profile_id)?,
                    model: normalize_optional_id(x.model_override),
                    channel: x.channel.map(required).transpose()?,
                    start: Some(decimal(x.start_seq)?),
                    end: Some(decimal(x.end_seq)?),
                    operation: Operation::Compress(x.tier, x.title_hint),
                    fence: ipc::fence(x.expected_visibility_epoch, x.expected_restore_generation)?,
                }
            }
        };
        if spec.start.is_some_and(|n| n < 1)
            || spec.end.is_some_and(|n| n < spec.start.unwrap_or(1))
            || spec.channel.as_deref().is_some_and(|c| s::validate_channel(c).is_err())
        {
            return Err(invalid());
        }
        Ok(spec)
    }
}
pub(crate) async fn admit(store: &StoryStore, mgr: &Arc<TaskManager>, job: Job) -> Result<task_core::SubmitResult, IpcErrorV1> {
    let store = &store.operation().await;
    let (kind, json) = match &job {
        Job::Extract(x) => (EXTRACT, serde_json::to_string(x)),
        Job::Compress(x) => (COMPRESS, serde_json::to_string(x)),
    };
    let spec = job.validate()?;
    if spec.request.starts_with(AUTO_EXTRACT_PREFIX) {
        return Err(invalid());
    }
    let request = spec.request.clone();
    let scope = format!("story:{}:{}", spec.story, spec.channel.as_deref().unwrap_or("*"));
    let pinned = store
        .db
        .execute_read(move |tx| {
            let pinned = spec.fence.pinned(tx)?;
            if s::lookup_receipt(tx, "", Some(&spec.request))?.is_none() {
                spec.prepare(tx)?;
                p::profile_metadata(tx, &spec.profile).map_err(provider_error)?;
            }
            Ok(pinned)
        })
        .await
        .map_err(|e| error(e.code()))?;
    let json = pin(&json.map_err(|_| invalid())?, pinned)?;
    let (version, json) = task_envelope::encode(store, json)?;
    let submitted = mgr
        .submit_custom(request, kind.into(), scope, version, json)
        .await
        .map_err(ipc::convert::map_error)?;
    store.note_task_epoch(&submitted.task.id, pinned.visibility_epoch);
    Ok(submitted)
}

/// Writes the fence the job was admitted under into what is kept of it.
fn pin(json: &str, fence: s::VisibilityFence) -> Result<String, IpcErrorV1> {
    let mut v: serde_json::Value = serde_json::from_str(json).map_err(|_| invalid())?;
    let o = v.as_object_mut().ok_or_else(invalid)?;
    if let Some(n) = fence.visibility_epoch {
        o.insert("expectedVisibilityEpoch".into(), n.to_string().into());
    }
    if let Some(n) = fence.restore_generation {
        o.insert("expectedRestoreGeneration".into(), n.to_string().into());
    }
    serde_json::to_string(&v).map_err(|_| invalid())
}

pub(crate) async fn cancel_pending_auto_extract(store: &StoryStore, mgr: &Arc<TaskManager>) {
    let Ok(snap) = mgr.snapshot().await else { return };
    for t in snap.tasks {
        if t.status == TaskStatus::Pending && is_auto_extract(&t.request_id) {
            if let Ok(CancelOutcome::Cancelled {
                cancelled_attempt_id: Some(attempt_id),
                ..
            }) = mgr.cancel(&t.id, t.version).await
            {
                let state = mgr.lookup_attempt_dispatch_state(&attempt_id).await.ok().flatten();
                if state == Some(DispatchState::NotDispatched) {
                    let _ = reconcile(&store.db, &attempt_id, state).await;
                }
            }
        }
    }
}

fn usable_auto_profile(tx: &Tx<'_>, profile_id: &str, model_override: Option<String>) -> Option<(p::ProviderProfile, Option<String>, Option<String>)> {
    let pid = profile_id.trim();
    if pid.is_empty() || BudgetLedger::allow_unasked(tx, pid).is_err() {
        return None;
    }
    let (profile, key) = p::profile_metadata(tx, pid).ok()?;
    if !profile.enabled {
        return None;
    }
    Some((profile, key, normalize_optional_id(model_override)))
}

fn resolve_auto_extract_model(
    tx: &Tx<'_>,
    settings: &AppSettingsV1,
    story_meta_json: &str,
    fallback_profile_id: Option<&str>,
    fallback_model: Option<&str>,
) -> Option<(p::ProviderProfile, Option<String>, Option<String>)> {
    if let Some(mm) = &settings.memory_model {
        if let Some(chosen) = usable_auto_profile(tx, &mm.profile_id, Some(mm.model.clone())) {
            return Some(chosen);
        }
    }
    if let Some(pid) = fallback_profile_id {
        return usable_auto_profile(tx, pid, fallback_model.map(str::to_owned));
    }
    if let Ok(meta) = serde_json::from_str::<serde_json::Value>(story_meta_json) {
        if let Some(pid) = meta["generation"]["profileId"].as_str() {
            let model = meta["generation"]["model"].as_str().map(str::to_owned);
            if let Some(chosen) = usable_auto_profile(tx, pid, model) {
                return Some(chosen);
            }
        }
    }
    if let Some(pid) = settings.default_profile_id.as_deref() {
        if let Some(chosen) = usable_auto_profile(tx, pid, settings.default_model.clone()) {
            return Some(chosen);
        }
    }
    let first_id: Option<String> = tx
        .query_row(
            "SELECT id FROM provider_profiles WHERE enabled=1 AND provider_kind!='novelai' ORDER BY created_at,id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    first_id.and_then(|pid| usable_auto_profile(tx, &pid, None))
}

pub(crate) async fn maybe_auto_extract(store: &StoryStore, story_id: &str, channel: &str, fallback_profile_id: Option<&str>, fallback_model: Option<&str>) {
    let settings = store.settings.get();
    if !settings.memory_summaries || !settings.memory_auto_extract {
        return;
    }
    let Some(mgr) = store.task_manager() else { return };
    let scope = format!("story:{story_id}:{channel}");
    let Ok(snap) = mgr.snapshot().await else { return };
    if snap.tasks.iter().any(|t| {
        matches!(t.status, TaskStatus::Pending | TaskStatus::Running) && ((t.task_type == EXTRACT && t.scope_key == scope) || is_auto_extract(&t.request_id))
    }) {
        return;
    }

    let threshold = settings.memory_extract_every.clamp(MIN_MEMORY_EXTRACT_EVERY, MAX_MEMORY_EXTRACT_EVERY) as usize;
    let op_store = store.operation().await;
    let story_owned = story_id.to_owned();
    let channel_owned = channel.to_owned();
    let fb_profile = fallback_profile_id.map(str::to_owned);
    let fb_model = fallback_model.map(str::to_owned);
    let settings_copy = settings.clone();

    let Ok(Some((input, spec, work, profile, key, budget_snap))) = op_store
        .db
        .execute_read(move |tx| {
            let story_rec = s::story(tx, &story_owned)?;
            if story_rec.deleted_at_ms.is_some() {
                return Ok(None);
            }
            let (last_extracted, _, _) = memory_core::watermarks(tx, &story_owned, &channel_owned)?;
            let failed_after: Option<i64> = tx
                .query_row(
                    "SELECT tip_seq FROM auto_extract_failures WHERE story_id=? AND channel=?",
                    [&story_owned, &channel_owned],
                    |r| r.get(0),
                )
                .optional()?;
            let since = failed_after.map_or(last_extracted, |f| f.max(last_extracted));
            let mut count = 0usize;
            s::walk(tx, &story_owned, Some(&channel_owned), &[], (since.saturating_add(1), i64::MAX), false, |e| {
                if !super::is_note(&e) {
                    count += 1;
                }
                Ok(count < threshold)
            })?;
            if count < threshold {
                return Ok(None);
            }
            let tip_seq = s::latest_channel_seq(tx, &story_owned, &channel_owned)?;
            if tip_seq <= last_extracted {
                return Ok(None);
            }
            let Some((profile, key, model_override)) =
                resolve_auto_extract_model(tx, &settings_copy, &story_rec.meta_json, fb_profile.as_deref(), fb_model.as_deref())
            else {
                return Ok(None);
            };
            let request_id = format!("{AUTO_EXTRACT_PREFIX}{tip_seq}:{}", s::new_id());
            let pinned = s::VisibilityFence::default().pinned(tx)?;
            let input = StartMemoryExtractInputV1 {
                expected_visibility_epoch: pinned.visibility_epoch.map(|n| n.to_string()),
                expected_restore_generation: pinned.restore_generation.map(|n| n.to_string()),
                request_id,
                story_id: story_owned,
                channel: channel_owned,
                profile_id: profile.id.clone(),
                model_override,
                start_seq: None,
                end_seq: None,
                include_episode: true,
            };
            let Ok(spec) = Job::Extract(input.clone()).validate() else {
                return Ok(None);
            };
            let Ok(work) = spec.prepare(tx) else {
                return Ok(None);
            };
            let budget_snap = BudgetLedger::snapshot(tx, Utc::now()).map_err(provider_error)?;
            Ok(Some((input, spec, work, profile, key, budget_snap)))
        })
        .await
    else {
        return;
    };

    let Ok(told) = utility_prompts(&op_store, Some(story_id.to_owned())).await else {
        return;
    };
    let Ok(Some(calls)) = prepare_calls(&op_store, &told, &work, &spec, profile, key) else {
        return;
    };
    for (spent, limit) in [
        (budget_snap.daily_spent_microusd, budget_snap.policy.daily_limit_microusd),
        (budget_snap.monthly_spent_microusd, budget_snap.policy.monthly_limit_microusd),
    ] {
        if spent.checked_add(calls.estimate).is_none_or(|total| total > limit.unwrap_or(i64::MAX)) {
            return;
        }
    }

    let Ok(raw_json) = serde_json::to_string(&input) else { return };
    let Ok((version, encoded)) = task_envelope::encode(&op_store, raw_json) else {
        return;
    };
    if let Ok(submitted) = mgr.submit_custom(input.request_id, EXTRACT.into(), scope, version, encoded).await {
        op_store.note_task_epoch(&submitted.task.id, spec.fence.visibility_epoch);
    }
}

async fn wait_for_active_story_replies(store: &StoryStore, ctx: &TaskContext, story_id: &str) {
    let Some(mgr) = store.task_manager() else { return };
    let prefix = format!("story:{story_id}:");
    while !ctx.is_cancelled() {
        let Ok(snap) = mgr.snapshot().await else { break };
        let reply_running = snap
            .tasks
            .iter()
            .any(|t| t.status == TaskStatus::Running && !t.task_type.starts_with("memory_") && t.scope_key.starts_with(&prefix));
        if !reply_running {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

struct MemoryExtractExecutor(StoryStore);
struct MemoryCompressExecutor(StoryStore);
pub(super) fn register(mgr: &TaskManager, store: &StoryStore) {
    task_envelope::register(mgr, store, MemoryExtractExecutor);
    task_envelope::register(mgr, store, MemoryCompressExecutor);
}
#[async_trait::async_trait]
impl TaskExecutor for MemoryExtractExecutor {
    fn task_type(&self) -> &'static str {
        EXTRACT
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        execute(&self.0, task, ctx).await
    }
}
#[async_trait::async_trait]
impl TaskExecutor for MemoryCompressExecutor {
    fn task_type(&self) -> &'static str {
        COMPRESS
    }
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        execute(&self.0, task, ctx).await
    }
}
async fn execute(store: &StoryStore, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
    match run(store, task, ctx).await {
        Ok(o) => o,
        Err(_) if ctx.is_cancelled() => ExecutorOutcome::Cancelled,
        Err(Domain("MEMORY_OFF")) if is_auto_extract(&task.request_id) => {
            // The supervisor requires a persisted cancellation for this running attempt.
            if let Some(mgr) = store.task_manager() {
                if mgr.cancel(&task.id, task.version).await.is_ok() {
                    return ExecutorOutcome::Cancelled;
                }
            }
            ExecutorOutcome::Failed(TaskErrorInfo::new("MEMORY_OFF", "MEMORY_OFF", false))
        }
        Err(e) => {
            if let Some(tip_seq) = parse_auto_extract_tip(&task.request_id) {
                if let Ok(input) = serde_json::from_str::<StartMemoryExtractInputV1>(&task.spec_json) {
                    if let Err(failure) = store
                        .db
                        .execute_control_write(move |tx| {
                            tx.execute(
                                "INSERT INTO auto_extract_failures(story_id,channel,tip_seq) VALUES(?,?,?)
                                 ON CONFLICT(story_id,channel) DO UPDATE SET tip_seq=max(tip_seq,excluded.tip_seq)",
                                (input.story_id.trim(), input.channel.trim(), tip_seq),
                            )?;
                            Ok(())
                        })
                        .await
                    {
                        return ExecutorOutcome::Failed(TaskErrorInfo::new(failure.code(), failure.code(), false));
                    }
                }
            }
            ExecutorOutcome::Failed(TaskErrorInfo::new(e.code(), e.code(), false))
        }
    }
}

enum Work {
    Extract(extract::Span, extract::Known, bool),
    Compress(Box<compress::Plan>, Option<String>),
}
enum CommitOutcome {
    SourceChanged,
    Committed(String),
}
#[derive(Default)]
struct Responses {
    extraction: Option<extract::Extraction>,
    blocks: Vec<compress::Output>,
}
impl Work {
    fn prompts<'a>(&self, told: &'a UtilityPromptsV1) -> (&'a str, &'static str, Vec<String>, usize) {
        match self {
            Self::Extract(span, known, episode) => (
                &told.memory_extract,
                extract::FORMAT,
                vec![span.prompt(*episode, known)],
                extract::MAX_EXTRACT_RESPONSE_BYTES,
            ),
            Self::Compress(plan, hint) => (
                &told.memory_compress,
                compress::FORMAT,
                plan.prompts(hint.as_deref()),
                compress::MAX_COMPRESS_RESPONSE_BYTES,
            ),
        }
    }
    fn commit(self, tx: &Tx<'_>, spec: &Spec, responses: Responses, amount: i64) -> s::Result<CommitOutcome> {
        let settled_microusd = amount.to_string();
        let story_id = spec.story.clone();
        let json = match self {
            Self::Extract(span, _, include) => {
                if !span.unchanged(tx)? {
                    return Ok(CommitOutcome::SourceChanged);
                }
                let c = extract::apply(tx, &span, responses.extraction.ok_or(s::INVALID)?, include)?;
                serde_json::to_string(&ipc::MemoryExtractOutcomePayloadV1 {
                    story_id,
                    channel: span.channel,
                    start_seq: span.start.to_string(),
                    end_seq: span.end.to_string(),
                    written_short_term: c.notes,
                    written_world_facts: c.facts,
                    written_beliefs: c.beliefs,
                    written_character_memories: c.memories,
                    written_episode: c.episode,
                    skipped_user_overrides: c.overrides,
                    skipped_older_writes: c.older,
                    dropped_invalid_owner: c.invalid_owners,
                    dropped_items: c.dropped,
                    settled_microusd,
                })
            }
            Self::Compress(plan, _) => {
                if !plan.unchanged(tx)? {
                    return Ok(CommitOutcome::SourceChanged);
                }
                let Operation::Compress(tier, _) = spec.operation else {
                    return Err(s::INVALID);
                };
                let (created_blocks, reused_blocks) = plan.apply(tx, responses.blocks)?;
                serde_json::to_string(&ipc::MemoryCompressOutcomePayloadV1 {
                    story_id,
                    tier,
                    start_seq: spec.start.ok_or(s::INVALID)?.to_string(),
                    end_seq: spec.end.ok_or(s::INVALID)?.to_string(),
                    created_blocks,
                    reused_blocks,
                    settled_microusd,
                })
            }
        }
        .map_err(|_| s::INVALID)?;
        Ok(CommitOutcome::Committed(json))
    }
}

struct Bill {
    key: String,
    amount: i64,
    usage: Option<p::Usage>,
    valid: bool,
}
impl Bill {
    fn finish(&self, tx: &Tx<'_>, status: &str) -> s::Result<()> {
        let amount = (status == "settled").then_some(self.amount);
        BudgetLedger::finish_with_usage(
            tx,
            &self.key,
            status,
            amount,
            self.usage.as_ref().filter(|_| self.valid && amount.is_some()),
            Utc::now(),
        )
        .map_err(provider_error)
    }
    async fn close(self, store: &StoryStore, status: &'static str) -> s::Result<()> {
        store.db.execute_control_write(move |tx| self.finish(tx, status)).await
    }
    fn add(&mut self, pricing: p::Pricing, usage: Option<p::Usage>, estimate: i64) -> s::Result<()> {
        let cost = usage.and_then(|u| pricing.settle(&u).ok());
        self.amount = self.amount.checked_add(cost.unwrap_or(estimate)).ok_or(s::INVALID)?;
        self.valid &= cost.is_some();
        if let Some(u) = usage.filter(|_| self.valid) {
            let sum = self.usage.get_or_insert_with(Default::default);
            sum.input_tokens = sum.input_tokens.checked_add(u.input_tokens).ok_or(s::INVALID)?;
            sum.output_tokens = sum.output_tokens.checked_add(u.output_tokens).ok_or(s::INVALID)?;
            if let Some(n) = u.cached_tokens {
                sum.cached_tokens = Some(sum.cached_tokens.unwrap_or(0).checked_add(n).ok_or(s::INVALID)?);
            }
            if let Some(n) = u.cache_write_tokens {
                sum.cache_write_tokens = Some(sum.cache_write_tokens.unwrap_or(0).checked_add(n).ok_or(s::INVALID)?);
            }
            sum.input_excludes_cache = u.input_excludes_cache;
        }
        Ok(())
    }
}

async fn stream(
    adapter: &dyn ProviderAdapter,
    request: &p::GenerateRequest,
    ctx: &TaskContext,
    limit: usize,
    mut filter: tavern::StreamingThinkFilter,
) -> Result<(String, Option<p::Usage>), p::ProviderCallError> {
    let mut text = String::new();
    let cancel = ctx.cancel_token().child_token();
    let mut bytes = 0usize;
    let result = adapter
        .stream_generate(request, &cancel, &mut |piece| {
            if ctx.is_cancelled() {
                return;
            }
            let chunk = piece.text();
            bytes = bytes.saturating_add(chunk.len());
            if bytes > limit {
                cancel.cancel();
                return;
            }
            let more = filter.push(chunk);
            if filter.took_back() {
                text.clear();
            }
            text.push_str(&more);
        })
        .await;
    if bytes > limit {
        return Err(p::ProviderCallError {
            error: p::ProviderError::Stream,
            billing_certainty: p::BillingCertainty::Uncertain,
        });
    }
    text.push_str(&filter.finish());
    Ok((text, result?))
}

struct Calls {
    adapter: Box<dyn ProviderAdapter>,
    pricing: p::Pricing,
    requests: Vec<(p::GenerateRequest, i64)>,
    estimate: i64,
    limit: usize,
}
fn prepare_calls(
    store: &StoryStore,
    told: &UtilityPromptsV1,
    work: &Work,
    spec: &Spec,
    profile: p::ProviderProfile,
    key: Option<String>,
) -> s::Result<Option<Calls>> {
    let (asked, format, prompts, limit) = work.prompts(told);
    if prompts.is_empty() {
        return Ok(None);
    }
    let system = format!("{}\n\n{format}", asked.trim());
    let model = spec.model.as_ref().unwrap_or(&profile.default_model);
    let pricing = profile.pricing(model, s::now_ms()).map_err(provider_error)?;
    let counter = p::TokenCounter::new(&profile.provider_kind, model);
    let mut requests = vec![];
    let mut estimate = 0i64;
    for prompt in prompts {
        let tokens = counter.count(&prompt).saturating_add(32);
        let fixed = counter.count(&system).saturating_add(16);
        if prompt.len() > 2 * 1024 * 1024 || tokens.saturating_add(fixed) > profile.max_context_tokens.saturating_sub(profile.max_output_tokens) {
            return Err(Domain("CONTEXT_LIMIT_EXCEEDED"));
        }
        let cost = pricing.estimate_reservation(fixed, tokens, profile.max_output_tokens).map_err(provider_error)?;
        estimate = estimate.checked_add(cost).ok_or(s::INVALID)?;
        let zones = p::PromptZones {
            fixed_system: system.clone(),
            zone2_messages: vec![p::Message {
                images: vec![],
                model: false,
                text: prompt,
            }],
            ..Default::default()
        };
        requests.push((
            p::GenerateRequest {
                zones,
                model: model.clone(),
                max_output_tokens: profile.max_output_tokens,
                pricing: Some(pricing),
                ..Default::default()
            },
            cost,
        ));
    }
    let mut adapter = adapter(store, &profile, key.as_deref()).map_err(provider_error)?;
    if profile.provider_kind == "fake" {
        let sample = match work {
            Work::Extract(..) => r#"{"episode":{"title":"Episode","summary":"Sample episode"}}"#,
            Work::Compress(..) => r#"{"title":"Arc","summary":"Sample summary"}"#,
        };
        adapter = Box::new(p::FakeProviderAdapter { chunks: vec![sample.into()] });
    }
    Ok(Some(Calls {
        adapter,
        pricing,
        requests,
        estimate,
        limit,
    }))
}

async fn dispatch(store: &StoryStore, task: &TaskRecord, ctx: &TaskContext, spec: &Spec, calls: Calls, responses: &mut Responses) -> s::Result<Bill> {
    let key = format!("attempt:{}", ctx.attempt_id);
    let reserve = key.clone();
    let profile = spec.profile.clone();
    let kind = spec.kind();
    let token = ctx.cancel_token().clone();
    let automatic = is_auto_extract(&task.request_id);
    let allowed = move |settings: &AppSettingsV1| settings.memory_summaries && (!automatic || settings.memory_auto_extract);
    let settings = store.settings.clone();
    let fence = spec.fence;
    store
        .db
        .execute_control_write(move |tx| {
            if token.is_cancelled() {
                return Err(Domain("TASK_CANCELLED"));
            }
            if !allowed(&settings.get()) {
                return Err(Domain("MEMORY_OFF"));
            }
            fence.check(tx)?;
            BudgetLedger::reserve(tx, &profile, &reserve, kind, calls.estimate, Utc::now()).map_err(provider_error)
        })
        .await?;
    if let Err(e) = ctx.authorize_dispatch().await {
        reconcile(&store.db, &ctx.attempt_id, Some(DispatchState::NotDispatched)).await?;
        return Err(Domain(e.code()));
    }
    let mut bill = Bill {
        key,
        valid: true,
        usage: None,
        amount: 0,
    };
    for (index, (request, estimate)) in calls.requests.into_iter().enumerate() {
        if ctx.is_cancelled() {
            let _guard = store.coordinator.lock(&task.id).await;
            let status = if index == 0 {
                "released"
            } else if bill.valid {
                "settled"
            } else {
                "unresolved"
            };
            bill.close(store, status).await?;
            return Err(Domain("TASK_CANCELLED"));
        }
        // Who may see what changed since admission: nothing more is sent. What was sent is paid for.
        if store.db.execute_control_read(move |tx| fence.check(tx)).await.is_err() {
            let _guard = store.coordinator.lock(&task.id).await;
            let status = if index == 0 {
                "released"
            } else if bill.valid {
                "settled"
            } else {
                "unresolved"
            };
            bill.close(store, status).await?;
            return Err(s::STALE_VISIBILITY_EPOCH);
        }
        let settings = store.settings.get();
        if automatic && !allowed(&settings) {
            // An automatic extraction is one request. Authorization may have
            // waited while the user revoked consent. Nothing has been sent yet.
            bill.close(store, "released").await?;
            return Err(Domain("MEMORY_OFF"));
        }
        let reader = settings.reasoning.reader(&request.model);
        let (text, usage) = match stream(calls.adapter.as_ref(), &request, ctx, calls.limit, reader).await {
            Ok(pair) => pair,
            Err(e) => {
                let _guard = store.coordinator.lock(&task.id).await;
                let status = if index == 0 && e.billing_certainty == p::BillingCertainty::DefinitivelyUnbilled {
                    "released"
                } else {
                    "unresolved"
                };
                bill.close(store, status).await?;
                return Err(provider_error(e.error));
            }
        };
        bill.add(calls.pricing, usage, estimate)?;
        let parse = match spec.operation {
            Operation::Extract(include) => extract::parse_extraction(&text, include).map(|x| responses.extraction = Some(x)),
            Operation::Compress(..) => compress::parse(&text).map(|x| responses.blocks.push(x)),
        };
        if let Err(e) = parse {
            let _guard = store.coordinator.lock(&task.id).await;
            // The answer came, so it was paid for whether or not it can be read.
            bill.close(store, "settled").await?;
            return Err(e);
        }
    }
    Ok(bill)
}

async fn run(store: &StoryStore, task: &TaskRecord, ctx: &TaskContext) -> s::Result<ExecutorOutcome> {
    let db = &store.db;
    let id = task.id.clone();
    let request = task.request_id.clone();
    if let Some(r) = db.execute_control_read(move |tx| s::lookup_receipt(tx, &id, Some(&request))).await? {
        return Ok(ExecutorOutcome::Completed { result_text: r.result_json });
    }
    let job = match task.task_type.as_str() {
        EXTRACT => Job::Extract(serde_json::from_str(&task.spec_json).map_err(|_| s::INVALID)?),
        COMPRESS => Job::Compress(serde_json::from_str(&task.spec_json).map_err(|_| s::INVALID)?),
        _ => return Err(s::INVALID),
    };
    let spec = job.validate().map_err(|_| s::INVALID)?;
    // Also cover resumed tasks and workers that start before submit_custom returns.
    store.note_task_epoch(&task.id, spec.fence.visibility_epoch);
    if spec.request != task.request_id || task.spec_version != 1 {
        return Err(s::INVALID);
    }
    let (work, spec, (profile, key)) = db
        .execute_read(move |tx| {
            let work = spec.prepare(tx)?;
            let profile = p::profile_metadata(tx, &spec.profile).map_err(provider_error)?;
            Ok((work, spec, profile))
        })
        .await?;
    let told = utility_prompts(store, Some(spec.story.clone())).await?;
    let mut responses = Responses::default();
    let bill = if let Some(calls) = prepare_calls(store, &told, &work, &spec, profile, key)? {
        Some(dispatch(store, task, ctx, &spec, calls, &mut responses).await?)
    } else {
        None
    };
    if is_auto_extract(&task.request_id) {
        wait_for_active_story_replies(store, ctx, &spec.story).await;
    }
    ctx.hit_failpoint("before_memory_job_finalize");
    let _guard = store.coordinator.lock(&task.id).await;
    if ctx.is_cancelled() {
        if let Some(b) = bill {
            let status = if b.valid { "settled" } else { "unresolved" };
            b.close(store, status).await?;
        }
        return Ok(ExecutorOutcome::Cancelled);
    }
    let id = task.id.clone();
    let attempt = ctx.attempt_id.clone();
    let fence = spec.fence;
    let result = db
        .execute_control_write(move |tx| {
            if fence.check(tx).is_err() {
                if let Some(b) = bill {
                    b.finish(tx, if b.valid { "settled" } else { "unresolved" })?;
                }
                return Ok(None);
            }
            let amount = if let Some(b) = bill {
                b.finish(tx, "settled")?;
                b.amount
            } else {
                0
            };
            // A changed source is a successful settlement-only transaction.
            let outcome = work.commit(tx, &spec, responses, amount)?;
            if let CommitOutcome::Committed(json) = &outcome {
                // Manual extraction bypasses backoff. Only a successful commit clears it.
                if let Operation::Extract(_) = spec.operation {
                    tx.execute("DELETE FROM auto_extract_failures WHERE story_id=? AND channel=?", (&spec.story, &spec.channel))?;
                }
                tx.execute(
                    "INSERT INTO memory_job_receipts VALUES(?,?,?,?,?,?,?)",
                    (&id, &spec.request, &attempt, spec.kind(), &spec.story, json, s::now_ms()),
                )?;
            }
            Ok(Some(outcome))
        })
        .await?;
    let Some(result) = result else {
        return Err(s::STALE_VISIBILITY_EPOCH);
    };
    let CommitOutcome::Committed(result) = result else {
        return Err(Domain("MEMORY_SOURCE_CHANGED"));
    };
    ctx.hit_failpoint("after_memory_job_receipt");
    ctx.finalize_completed_now(result).await.map_err(|e| Domain(e.code()))?;
    Ok(ExecutorOutcome::AlreadyFinalized)
}
