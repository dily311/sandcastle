//! One dispatch authorization per paid attempt. No transaction or coordinator
//! guard crosses provider I/O. Even zero-call plans revalidate under the guard.
use super::*;
use ipc::{phase1_commands::decimal, StartMemoryCompressInputV1, StartMemoryExtractInputV1};
use memory_core::{compress, extract};

const EXTRACT: &str = "memory_extract_v1";
const COMPRESS: &str = "memory_compress_v1";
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
        match &self.operation {
            Operation::Extract(include) => Ok(Work::Extract(
                extract::select_span(tx, &self.story, self.channel.as_deref().ok_or(s::INVALID)?, self.start, self.end)?,
                *include,
            )),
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
    let request = spec.request.clone();
    let scope = format!("story:{}:{}", spec.story, spec.channel.as_deref().unwrap_or("*"));
    store
        .db
        .execute_read(move |tx| {
            if s::lookup_receipt(tx, "", Some(&spec.request))?.is_none() {
                spec.prepare(tx)?;
                p::profile_metadata(tx, &spec.profile).map_err(provider_error)?;
            }
            Ok(())
        })
        .await
        .map_err(|e| error(e.code()))?;
    let (version, json) = task_envelope::encode(store, json.map_err(|_| invalid())?)?;
    mgr.submit_custom(request, kind.into(), scope, version, json)
        .await
        .map_err(ipc::convert::map_error)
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
        Err(e) => ExecutorOutcome::Failed(TaskErrorInfo::new(e.code(), e.code(), false)),
    }
}

enum Work {
    Extract(extract::Span, bool),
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
    fn prompts(&self) -> (&'static str, Vec<String>, usize) {
        match self {
            Self::Extract(span, episode) => (
                extract::INSTRUCTIONS,
                vec![span.prompt(*episode, tavern::event_text)],
                extract::MAX_EXTRACT_RESPONSE_BYTES,
            ),
            Self::Compress(plan, hint) => (compress::INSTRUCTIONS, plan.prompts(hint.as_deref()), compress::MAX_COMPRESS_RESPONSE_BYTES),
        }
    }
    fn commit(self, tx: &Tx<'_>, spec: &Spec, responses: Responses, amount: i64) -> s::Result<CommitOutcome> {
        let settled_microusd = amount.to_string();
        let story_id = spec.story.clone();
        let json = match self {
            Self::Extract(span, include) => {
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
) -> Result<(String, Option<p::Usage>), p::ProviderCallError> {
    let mut text = String::new();
    let mut filter = tavern::StreamingThinkFilter::default();
    let cancel = ctx.cancel_token().child_token();
    let mut bytes = 0usize;
    let result = adapter
        .stream_generate(request, &cancel, &mut |chunk| {
            if ctx.is_cancelled() {
                return;
            }
            bytes = bytes.saturating_add(chunk.len());
            if bytes > limit {
                cancel.cancel();
                return;
            }
            text.push_str(&filter.push(chunk));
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
fn prepare_calls(store: &StoryStore, work: &Work, spec: &Spec, profile: p::ProviderProfile, key: Option<String>) -> s::Result<Option<Calls>> {
    let (base_system, prompts, limit) = work.prompts();
    if prompts.is_empty() {
        return Ok(None);
    }
    let util_prompts = store.settings.get().utility_prompts;
    let default_prompts = crate::app_settings::UtilityPromptsV1::default();
    let custom_guidance = match work {
        Work::Extract(..) => {
            let v = util_prompts.memory_extract.trim();
            (!v.is_empty() && v != default_prompts.memory_extract.trim()).then_some(v)
        }
        Work::Compress(..) => {
            let v = util_prompts.memory_compress.trim();
            (!v.is_empty() && v != default_prompts.memory_compress.trim()).then_some(v)
        }
    };
    let system = match custom_guidance {
        Some(extra) => format!("{base_system}\n\n[User Utility Prompt]\n{extra}"),
        None => base_system.to_owned(),
    };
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
    // It may have been turned off while this waited.
    if !store.settings.get().memory_summaries {
        return Err(Domain("MEMORY_OFF"));
    }
    store
        .db
        .execute_control_write(move |tx| {
            if token.is_cancelled() {
                return Err(Domain("TASK_CANCELLED"));
            }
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
        let (text, usage) = match stream(calls.adapter.as_ref(), &request, ctx, calls.limit).await {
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
            Operation::Extract(_) => extract::parse_extraction_json(&text).map(|x| responses.extraction = Some(x)),
            Operation::Compress(..) => compress::parse(&text).map(|x| responses.blocks.push(x)),
        };
        if let Err(e) = parse {
            let _guard = store.coordinator.lock(&task.id).await;
            let status = if matches!(spec.operation, Operation::Extract(_)) {
                "settled"
            } else {
                "unresolved"
            };
            bill.close(store, status).await?;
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
    let mut responses = Responses::default();
    let bill = if let Some(calls) = prepare_calls(store, &work, &spec, profile, key)? {
        Some(dispatch(store, task, ctx, &spec, calls, &mut responses).await?)
    } else {
        None
    };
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
    let result = db
        .execute_control_write(move |tx| {
            let amount = if let Some(b) = bill {
                b.finish(tx, "settled")?;
                b.amount
            } else {
                0
            };
            // A changed source is a successful settlement-only transaction.
            let outcome = work.commit(tx, &spec, responses, amount)?;
            if let CommitOutcome::Committed(json) = &outcome {
                tx.execute(
                    "INSERT INTO memory_job_receipts VALUES(?,?,?,?,?,?,?)",
                    (&id, &spec.request, &attempt, spec.kind(), &spec.story, json, s::now_ms()),
                )?;
            }
            Ok(outcome)
        })
        .await?;
    let CommitOutcome::Committed(result) = result else {
        return Err(Domain("MEMORY_SOURCE_CHANGED"));
    };
    ctx.hit_failpoint("after_memory_job_receipt");
    ctx.finalize_completed_now(result).await.map_err(|e| Domain(e.code()))?;
    Ok(ExecutorOutcome::AlreadyFinalized)
}
