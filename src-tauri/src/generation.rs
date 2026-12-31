//! Coordinates the two durable stores. No story transaction or finalization
//! guard survives a provider await.
use crate::{
    ipc::{
        self,
        phase1_commands::{content, error, ids, invalid, normalize_optional_id, provider_error, required},
        GenerateOutcomePayloadV1, IpcErrorV1, NarratorV1, NarratorViewV1, StartGenerateInputV1,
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

#[path = "generation_actions.rs"]
pub(crate) mod actions;
#[path = "generation_frontier.rs"]
pub(crate) mod frontier;
#[path = "generation_held.rs"]
pub(crate) mod held;
#[path = "generation_keep.rs"]
pub(crate) mod keep;
#[path = "memory_jobs.rs"]
pub(crate) mod memory_jobs;
#[path = "proactive.rs"]
pub(crate) mod proactive;
#[path = "prompt.rs"]
pub(crate) mod prompt;
#[path = "sync_jobs.rs"]
pub(crate) mod sync_jobs;
#[path = "task_envelope.rs"]
pub(crate) mod task_envelope;
use prompt::prepare;
pub(crate) use prompt::{chapter_text, is_note, preview_prompt, preview_recall, utility_prompts};
const CHECKPOINT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
/// Pictures that go with one message, and also how many of the latest ones the model is shown.
const MAX_ATTACHMENTS: usize = 4;
const MAX_ASSISTANT_TEXT_BYTES: usize = 1024 * 1024;
type GenerateTaskSpecV1 = StartGenerateInputV1;
const GENERATE: &str = "generate_v1";

#[derive(Default)]
pub struct AttemptFinalizeCoordinator(Mutex<HashMap<String, Weak<AsyncMutex<()>>>>);
impl AttemptFinalizeCoordinator {
    pub(crate) async fn lock(&self, id: &str) -> OwnedMutexGuard<()> {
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
    if let Some(guard) = proactive::guard(store, mgr, id).await? {
        return Ok(guard);
    }
    let guard = store.coordinator.lock(id).await;
    sync_jobs::promote_receipts(store, mgr, Some(id)).await.map_err(|e| error(e.code()))?;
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
    db.execute_control_write_with_class(s::WriteClass::BillingSettlement, move |tx| {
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
        let store = self.store.operation().await;
        let budget = reconcile(&store.db, attempt, Some(dispatch)).await;
        store.assistant.on_attempt_terminated(id);
        if status != TaskStatus::Completed {
            match guard_transition(&store, &mgr, id).await {
                Ok(_guard) => {
                    if proactive::terminated(&store, &mgr, id, status).await.is_err() {
                        mgr.report_observer_failure()
                    }
                }
                Err(_) => mgr.report_observer_failure(),
            }
        }
        if budget.is_err() {
            mgr.report_observer_failure();
        }
    }
}

pub async fn initialize(mgr: &Arc<TaskManager>, store: &StoryStore) -> s::Result<()> {
    let _ = store.tasks.set(Arc::downgrade(mgr));
    let db = &store.db;
    let generation = db
        .execute_control_read(|tx| Ok(tx.query_row("SELECT restore_generation FROM story_meta WHERE id=1", [], |r| r.get::<_, i64>(0))?))
        .await?;
    store.gate.generation.store(generation as u64, std::sync::atomic::Ordering::SeqCst);
    store.refresh_visibility_epoch().await;
    sync_jobs::promote_receipts(store, mgr, None).await?;
    for receipt in db.execute_control_read(s::list_receipts).await? {
        promote(mgr, receipt).await.map_err(|e| Domain(e.code()))?;
    }
    frontier::recover(store, mgr).await?;
    let pending = db.execute_control_read(|tx| BudgetLedger::pending_attempts(tx).map_err(provider_error)).await?;
    for attempt in pending {
        let state = mgr.lookup_attempt_dispatch_state(&attempt).await.map_err(|e| Domain(e.code()))?;
        reconcile(db, &attempt, state).await?;
    }
    crate::media::reconcile_in_flight_on_startup(store).await?;
    mgr.register_completion_observer(Arc::new(BudgetReconciliationObserver {
        mgr: Arc::downgrade(mgr),
        store: store.clone(),
    }));
    proactive::initialize(mgr, store).await?;
    memory_jobs::register(mgr, store);
    crate::story_assistant::register(mgr, store);
    task_envelope::register(mgr, store, GenerateTaskExecutor);
    actions::register(mgr, store);
    task_envelope::register(mgr, store, |_| task_core::FakeTaskExecutor::new());
    sync_jobs::register(mgr, store);
    Ok(())
}

/// Someone has to be the one who writes: a speaker, or in the scene a narrator.
fn has_writer(speakers: &[String], narrator: &Option<NarratorV1>, channel: &str) -> bool {
    if narrator.is_some() {
        channel == "scene"
    } else {
        !speakers.is_empty()
    }
}
fn validate(mut spec: GenerateTaskSpecV1) -> Result<GenerateTaskSpecV1, IpcErrorV1> {
    spec.request_id = required(spec.request_id)?;
    spec.story_id = required(spec.story_id)?;
    spec.profile_id = required(spec.profile_id)?;
    spec.channel = required(spec.channel)?;
    spec.speaker_ids = ids(spec.speaker_ids)?;
    spec.audience_ids = ids(spec.audience_ids)?;
    spec.user_actor_id = normalize_optional_id(spec.user_actor_id);
    spec.user_message_request_id = normalize_optional_id(spec.user_message_request_id);
    spec.retry_of_attempt_id = normalize_optional_id(spec.retry_of_attempt_id);
    spec.model_override = normalize_optional_id(spec.model_override);
    spec.thinking_level = normalize_optional_id(spec.thinking_level);
    spec.user_message_body = spec.user_message_body.map(content).transpose()?;
    spec.place = normalize_optional_id(spec.place);
    if let Some(narrator) = &mut spec.narrator {
        narrator.focus_id = normalize_optional_id(narrator.focus_id.take());
    }
    if !has_writer(&spec.speaker_ids, &spec.narrator, &spec.channel)
        || spec.attachments.len() > MAX_ATTACHMENTS
        || (!spec.attachments.is_empty() && spec.user_message_body.is_none())
        || (spec.user_message_body.is_some() && !spec.speaker_ids.iter().all(|id| spec.audience_ids.contains(id)))
        || spec.speaker_ids.iter().collect::<std::collections::HashSet<_>>().len() != spec.speaker_ids.len()
        || spec.temperature_milli.is_some_and(|v| v > 2000)
        || spec.place.as_deref().is_some_and(|p| spec.channel != "scene" || !s::valid_place(p))
        || s::validate_channel(&spec.channel).is_err()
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
            spec.speaker_ids.first().filter(|_| spec.narrator.is_none()).cloned()
        } else {
            spec.user_actor_id.clone()
        },
        place: spec.place.clone(),
        body,
        audience_ids: spec.audience_ids.clone(),
        at_ms: None,
        meta_json: (attempt.is_none() && (spec.user_message_literal || !spec.attachments.is_empty())).then(|| {
            let mut meta = serde_json::json!({});
            if spec.user_message_literal {
                meta["literalDraft"] = true.into();
            }
            if !spec.attachments.is_empty() {
                meta["attachments"] = serde_json::json!(spec.attachments);
            }
            meta.to_string()
        }),
    }
}
fn authorize(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<()> {
    let mut actors = spec.speaker_ids.clone();
    actors.extend(spec.user_actor_id.clone());
    s::validate_canonical_channel_audience(tx, &spec.story_id, &spec.channel, &actors, &spec.audience_ids)?;
    if s::is_private_channel(&spec.channel) {
        s::authorize_room_audience(tx, &spec.story_id, &spec.audience_ids)?;
    }
    Ok(())
}
/// The fence a request carries. Admission fills it in, so every later step holds it to that moment.
pub(super) fn spec_fence(spec: &GenerateTaskSpecV1) -> s::Result<s::VisibilityFence> {
    let number = |v: &Option<String>| v.as_deref().map(|n| n.parse::<i64>().map_err(|_| s::INVALID)).transpose();
    Ok(s::VisibilityFence {
        visibility_epoch: number(&spec.expected_visibility_epoch)?,
        restore_generation: number(&spec.expected_restore_generation)?,
    })
}
fn ensure(tx: &Tx<'_>, spec: &GenerateTaskSpecV1, playing: bool) -> s::Result<(String, Option<i64>)> {
    spec_fence(spec)?.check(tx)?;
    let mut effective = spec.clone();
    let mut seq = None;
    if let Some(body) = &spec.user_message_body {
        let mut said = event(spec, body.clone(), None);
        if crate::variables::skips(tx, &spec.story_id, playing)? {
            said.meta_json = crate::variables::mark_skipped(said.meta_json)?;
        }
        let (story_id, user) = s::ensure_user_event(tx, spec.effective_user_message_request_id(), said)?;
        effective.story_id = story_id;
        seq = Some(user.seq);
    }
    authorize(tx, &effective)?;
    Ok((effective.story_id, seq))
}
/// Writes what the person said, once. Coming to another place runs the scripts that wait for it
/// together with that, whoever writes it first.
async fn ensure_said(store: &StoryStore, spec: &GenerateTaskSpecV1) -> s::Result<(String, Option<i64>)> {
    let said = spec.clone();
    let playing = store.settings.get().game_enabled;
    if spec.place.is_none() {
        return store.db.execute_control_write(move |tx| ensure(tx, &said, playing)).await;
    }
    let fence = spec_fence(spec)?;
    crate::script_runtime::place_event(store, spec.story_id.clone(), spec.channel.clone(), spec.place.clone(), fence, move |tx| {
        ensure(tx, &said, playing)
    })
    .await
}
pub async fn admit(store: &StoryStore, mgr: &Arc<TaskManager>, spec: GenerateTaskSpecV1) -> Result<task_core::SubmitResult, IpcErrorV1> {
    let mut spec = validate(spec)?;
    memory_jobs::cancel_pending_auto_extract(store, mgr).await;
    let store = &store.operation().await;
    let fingerprint = frontier::fingerprint(&spec)?;
    let mut check = spec.clone();
    let fence = spec_fence(&spec).map_err(|e| error(e.code()))?;
    let pinned = store
        .db
        .execute_read(move |tx| {
            let pinned = fence.pinned(tx)?;
            if check.user_message_body.is_some() {
                if let Some((story, existing)) = s::find_user_event_for_request(tx, &check.story_id, check.effective_user_message_request_id())? {
                    if s::literal_draft(&existing.meta_json) != check.user_message_literal {
                        return Err(s::INVALID);
                    }
                    check.story_id = story;
                }
            }
            s::story(tx, &check.story_id)?;
            authorize(tx, &check)?;
            p::profile_metadata(tx, &check.profile_id).map_err(provider_error)?;
            let mut picture = tx.prepare("SELECT 1 FROM sync_blobs WHERE sha256=? AND mime_type LIKE 'image/%'")?;
            for sha in &check.attachments {
                if !picture.exists([sha])? {
                    return Err(Domain("BLOB_NOT_FOUND"));
                }
                s::authorize_blob_read(tx, sha, Some(&check.story_id), Some(&check.channel), None)?;
            }
            for person in check
                .speaker_ids
                .iter()
                .chain(&check.audience_ids)
                .chain(&check.user_actor_id)
                .chain(check.narrator.iter().filter_map(|n| n.focus_id.as_ref()))
            {
                s::person_name(tx, person)?;
            }
            Ok(pinned)
        })
        .await
        .map_err(|e| error(e.code()))?;
    spec.expected_visibility_epoch = pinned.visibility_epoch.map(|n| n.to_string());
    spec.expected_restore_generation = pinned.restore_generation.map(|n| n.to_string());
    #[cfg(test)]
    if let Some(check) = &store.gate.checkpoint {
        check("before_generation_submit");
    }
    let retry = spec
        .retry_of_attempt_id
        .clone()
        .map(|a| (a, spec.acknowledge_unresolved_dispatch == Some(true)));
    let (request, story) = (spec.request_id.clone(), spec.story_id.clone());
    frontier::admit_in_group(store, mgr, &request, &story, fingerprint, retry, || async move {
        let json = serde_json::to_string(&spec).map_err(|_| invalid())?;
        let (version, json) = task_envelope::encode(store, json)?;
        let result = mgr
            .submit_custom(
                spec.request_id.clone(),
                GENERATE.into(),
                format!("story:{}:{}", spec.story_id, spec.channel),
                version,
                json,
            )
            .await
            .map_err(ipc::convert::map_error)?;
        if spec.user_message_body.is_some() {
            ensure_said(store, &spec).await.map_err(|e| error(e.code()))?;
        }
        Ok(result)
    })
    .await
}

pub(crate) fn adapter_from_verified_credential(
    store: &StoryStore,
    profile: &p::ProviderProfile,
    key: Option<&str>,
    secret: Option<&p::Secret>,
) -> p::Result<Box<dyn ProviderAdapter>> {
    if !profile.enabled {
        return Err(p::ProviderError::Validation);
    }
    let base = profile.pricing_target()?;
    if profile.provider_kind == "fake" {
        return Ok(Box::new(p::FakeProviderAdapter {
            chunks: vec!["The story ".into(), "continues.".into()],
        }));
    }
    if profile.provider_kind == "openai" && base.starts_with("http://") {
        return Ok(Box::new(p::OpenAiCompatAdapter::new(&base, None)?));
    }
    let secret = secret.ok_or(p::ProviderError::SecretMissing)?;
    let raw = secret.expose();
    match profile.provider_kind.as_str() {
        "vertex" => {
            let credential = p::VertexCredential::parse(raw, &profile.base_url)?;
            if credential.location() != base {
                return Err(p::ProviderError::SecretMissing);
            }
            Ok(Box::new(p::VertexGeminiAdapter::new(
                key.ok_or(p::ProviderError::SecretMissing)?,
                credential,
                &store.auth,
            )?))
        }
        "openai" => Ok(Box::new(p::OpenAiCompatAdapter::new(&base, Some(raw))?)),
        "gemini" => Ok(Box::new(p::GeminiAiStudioAdapter::new(&base, raw)?)),
        "claude" => Ok(Box::new(p::ClaudeAdapter::new(&base, raw)?)),
        "novelai" => Ok(Box::new(p::NovelAiAdapter::new(&base, raw)?)),
        _ => Err(p::ProviderError::Validation),
    }
}

pub(crate) fn adapter(store: &StoryStore, profile: &p::ProviderProfile, key: Option<&str>) -> p::Result<Box<dyn ProviderAdapter>> {
    if !profile.enabled {
        return Err(p::ProviderError::Validation);
    }
    let base = profile.pricing_target()?;
    if profile.provider_kind == "fake" || (profile.provider_kind == "openai" && base.starts_with("http://")) {
        return adapter_from_verified_credential(store, profile, key, None);
    }
    let secret = profile.credential(store.secrets.as_ref(), key)?;
    adapter_from_verified_credential(store, profile, key, Some(&secret))
}
pub async fn models(store: &StoryStore, id: String) -> s::Result<Vec<String>> {
    let (profile, key) = store.db.execute_read(move |tx| p::profile_metadata(tx, &id).map_err(provider_error)).await?;
    let a = adapter(store, &profile, key.as_deref()).map_err(provider_error)?;
    if profile.provider_kind == "fake" {
        return Ok(vec![profile.default_model]);
    }
    a.list_models(&Default::default()).await.map_err(provider_error)
}
pub async fn catalog(store: &StoryStore, id: String) -> s::Result<(p::ProviderProfile, Vec<p::ListedModel>)> {
    let (profile, key) = store.db.execute_read(move |tx| p::profile_metadata(tx, &id).map_err(provider_error)).await?;
    let models = adapter(store, &profile, key.as_deref())
        .map_err(provider_error)?
        .catalog(&Default::default())
        .await
        .map_err(provider_error)?;
    Ok((profile, models))
}
struct GenerationSnapshot {
    android_write_gate: crate::story_store::AndroidWriteGate,
    recall: prompt::Recall,
    notes_enabled: bool,
    viewers: Vec<String>,
    spec: GenerateTaskSpecV1,
    clock: s::ClockConfig,
    latest_channel_seq: i64,
    speaker_latest_seqs: Vec<i64>,
    library_fingerprint: [u8; 32],
    memory_fingerprint: [u8; 32],
    handoff_digest: [u8; 32],
    /// What the model was told about music. None when it was told nothing.
    bgm_prompt_fingerprint: Option<String>,
    diag: p::CacheDiagnostics,
}
/// The part of a prompt that is the story so far.
struct HistoryShare {
    tokens: u32,
    messages: u32,
}
struct Prepared {
    scripts: crate::script_runtime::PromptScripts,
    snapshot: GenerationSnapshot,
    profile: p::ProviderProfile,
    key: Option<String>,
    plan: p::ContextPlanResult,
    history: HistoryShare,
    rules: Vec<tavern::RegexScript>,
    bridges: Vec<tavern::RegexBridgeRule>,
    defs: std::collections::BTreeMap<String, tavern::VariableDef>,
    reasoning: crate::app_settings::ReasoningSettingsV1,
    character: String,
    user: String,
    constant: u32,
    keyword: u32,
    lore_report: ipc::LoreReportV1,
    fallback: bool,
    rollover: Option<i64>,
    /// What was asked, when there are memories this prompt has no room for.
    question: Option<String>,
    request: p::GenerateRequest,
    pricing: p::Pricing,
    estimate: i64,
}
fn memories(tx: &Tx<'_>, spec: &GenerateTaskSpecV1, viewers: &[String]) -> s::Result<(memory_core::MemorySnapshot, [u8; 32])> {
    let id = &spec.story_id;
    let mut snapshot = if reads_all(spec) {
        let mut all = memory_core::list_authorized_memories(tx, id, &[], false, false, &[], false)?;
        if came_from_phone(&s::story(tx, id)?) {
            let cast: Vec<_> = s::list_cast(tx, id)?.into_iter().map(|c| c.person_id).collect();
            all.keep_among(&cast);
        }
        all.merge_same_beliefs();
        all
    } else {
        let group = spec.group_secret_filter || spec.channel.starts_with("group:") || viewers.len() >= 2;
        let pair = s::is_pair(&spec.channel);
        let destination = if pair { destination(tx, spec)? } else { viewers.to_vec() };
        memory_core::list_authorized_memories(tx, id, viewers, group, false, &destination, pair)?
    };
    let names = s::list_people(tx, true)?.into_iter().map(|p| (p.id, p.name)).collect();
    snapshot.name_owners(&names);
    let mut value = serde_json::to_value(&snapshot).map_err(|_| s::INVALID)?;
    value.as_object_mut().ok_or(s::INVALID)?.remove("revision");
    let bytes = serde_json::to_vec(&value).map_err(|_| s::INVALID)?;
    Ok((snapshot, Sha256::digest(bytes).into()))
}
use s::came_from_phone;
fn destination(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<Vec<String>> {
    let mut ids = spec.audience_ids.clone();
    ids.extend(spec.speaker_ids.clone());
    if spec.channel == "scene" {
        ids.extend(s::story(tx, &spec.story_id)?.persona_id)
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}
/// In the story itself the model is the author: it reads everything, and what each person lets on is
/// up to its writing. On the phone people know only what they lived through.
fn reads_all(spec: &GenerateTaskSpecV1) -> bool {
    spec.channel == "scene"
}
/// Whose experience bounds what is known. Empty for the author, who knows everything.
fn effective_viewers(tx: &Tx<'_>, spec: &GenerateTaskSpecV1) -> s::Result<Vec<String>> {
    if reads_all(spec) {
        return Ok(vec![]);
    }
    if s::is_pair(&spec.channel) {
        return destination(tx, spec);
    }
    let mut viewers = spec.speaker_ids.clone();
    viewers.extend(spec.audience_ids.iter().cloned());
    viewers.sort();
    viewers.dedup();
    if viewers.is_empty() {
        return Err(s::INVALID);
    }
    Ok(viewers)
}

impl GenerationSnapshot {
    /// Every reply that is kept was written in the story itself, so music is told as there.
    fn conflict(&self, tx: &Tx<'_>, prompts: &crate::app_settings::UtilityPromptsV1) -> s::Result<(Option<&'static str>, i64)> {
        let id = &self.spec.story_id;
        let Some(meta) = s::raw_story_meta(tx, id)?.filter(|m| m.deleted_at.is_none() && !m.purged) else {
            return Ok((Some("story_deleted"), self.latest_channel_seq));
        };
        let seq = s::latest_channel_seq(tx, id, &self.spec.channel)?;
        let reason = if self.android_write_gate.is_active() {
            Some("epub_write_in_progress")
        } else if prompt::library_fingerprint(tx, &self.spec)? != self.library_fingerprint {
            Some("library_changed")
        } else if meta.cache_epoch != self.diag.epoch {
            Some("cache_epoch_changed")
        } else if meta.clock != self.clock {
            Some("clock_changed")
        } else if seq != self.latest_channel_seq {
            Some("channel_advanced")
        } else if effective_viewers(tx, &self.spec)? != self.viewers || s::speaker_latest_seqs(tx, id, &self.viewers)? != self.speaker_latest_seqs {
            Some("speaker_other_channel_advanced")
        } else if prompt::handoff(tx, &self.spec)?.1 != self.handoff_digest {
            Some("handoff_changed")
        } else if memories(tx, &self.spec, &self.viewers)?.1 != self.memory_fingerprint {
            Some("memory_changed")
        } else if prompt::bgm_fingerprint(tx, &self.spec, prompts)? != self.bgm_prompt_fingerprint {
            Some("bgm_changed")
        } else {
            None
        };
        Ok((reason, seq))
    }
    fn commit(
        mut self,
        tx: &Tx<'_>,
        completion: Completion,
        scripts: Option<crate::script_runtime::ReplyScripts>,
        hook: &dyn s::EventMutationHook,
    ) -> s::Result<Option<(String, bool)>> {
        let Completion {
            group,
            task,
            attempt,
            text,
            mut making,
            amount,
            usage,
            dispatches,
            settings,
        } = completion;
        making.game_var_skipped = crate::variables::skips(tx, &self.spec.story_id, settings.game_enabled)?;
        let authorized = authorized_dispatches(tx, &self.spec, dispatches)?;
        BudgetLedger::finish_with_usage(tx, &format!("attempt:{attempt}"), "settled", Some(amount), usage.as_ref(), Utc::now()).map_err(provider_error)?;
        // The provider finished even if the last recipient disappeared. Settle usage
        // in this transaction and report an unanswered task only after it commits.
        let (text, scripts, notice) = match scene_content(tx, &self.spec.story_id, None, &text, &text, &authorized)? {
            SceneContent::Readable => (text, scripts, None),
            SceneContent::DispatchOnly(notice) => (String::new(), None, Some(notice)),
            SceneContent::Empty => return Ok(None),
        };
        let (conflict, seq) = self.conflict(tx, &settings.utility_prompts)?;
        self.diag.actual_cached_tokens = usage.and_then(|u| u.cached_tokens);
        self.diag.cache_write_tokens = usage.and_then(|u| u.cache_write_tokens);
        self.diag
            .record(tx, &self.spec.story_id, &format!("attempt:{attempt}"))
            .map_err(provider_error)?;
        let mut event = event(&self.spec, text, Some(&attempt));
        let base_meta = making.keep("{}", false)?;
        let with_recalled = memory_core::recall::keep_recalled_meta(&base_meta, &self.recall.used_memories)?;
        s::validate_reserved_event_meta(&event.channel, &event.kind, &with_recalled)?;
        event.meta_json = (with_recalled != "{}").then_some(with_recalled);
        if self.spec.channel == "scene" && self.spec.speaker_ids.len() > 1 && s::story_host(tx, &self.spec.story_id)?.is_some() {
            event.actor_id = None;
        }
        let prefix_hash = self.diag.prefix_hash;
        let settled_microusd = amount.to_string();
        let committed;
        let held;
        let current = conflict.is_none() && scripts.as_ref().is_some_and(|s| s.current(tx));
        let (payload, target) = if let Some(reason) = conflict {
            held = s::insert_held_draft(tx, &attempt, &event, reason, self.latest_channel_seq, seq, s::HeldMode::REPLY)?;
            (
                GenerateOutcomePayloadV1::HeldDraft {
                    draft_id: held.clone(),
                    conflict_reason: reason.into(),
                    settled_microusd,
                    prefix_hash,
                },
                s::GenerationTarget::Held(&held),
            )
        } else {
            // Held drafts stay empty until dispatches are authorized again on adoption.
            if let Some(notice) = notice {
                event.body = notice.into();
            }
            committed = s::append_event(tx, event)?;
            if self.notes_enabled {
                memory_core::apply_event_notes(tx, &committed)?;
            }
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
        for (i, d) in authorized.into_iter().enumerate() {
            let draft = match &target {
                s::GenerationTarget::Held(id) => Some(*id),
                _ => None,
            };
            d.save(tx, &self.spec.story_id, draft, i)?;
        }
        let is_committed = matches!(target, s::GenerationTarget::Event(_));
        memory_core::recall::record(tx, &target, &self.recall.used_memories)?;
        let claim = if is_committed { "committed" } else { "held" };
        s::claim_generation_group(tx, &group, &self.spec.story_id, &task, &attempt, claim)?;
        let kept = match &target {
            s::GenerationTarget::Event(e) => Some((e.story_id.clone(), e.seq)),
            _ => None,
        };
        s::insert_receipt(tx, &task, &self.spec.request_id, &attempt, target, &result)?;
        if let (Some(scripts), Some((story, seq))) = (scripts, kept) {
            scripts.apply(tx, current, hook, &story, seq)?;
        }
        Ok(Some((result, is_committed)))
    }
}
struct Completion {
    dispatches: Vec<tavern::SurfaceDispatch>,
    group: String,
    task: String,
    attempt: String,
    text: String,
    making: Making,
    amount: i64,
    usage: Option<p::Usage>,
    /// The app as it is set when the reply is kept.
    settings: crate::app_settings::AppSettingsV1,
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
        let spec = validate(spec).map_err(|_| s::INVALID)?;
        if spec.request_id != task.request_id {
            return Err(s::INVALID);
        }
        store.note_task_epoch(&task.id, spec_fence(&spec)?.visibility_epoch);
        let answers = spec.effective_user_message_request_id().to_owned();
        let mut effective = spec.clone();
        let mut route = None;
        if spec.user_message_body.is_some() {
            let (story, seq) = ensure_said(store, &spec).await?;
            effective.story_id = story;
            route = Some((spec, seq));
        }
        let mut prepared = prepare(store, effective).await?;
        let adapter = adapter(store, &prepared.profile, prepared.key.as_deref()).map_err(provider_error)?;
        let epoch = prepared.snapshot.diag.epoch;
        let story = prepared.snapshot.spec.story_id.clone();
        let key = format!("attempt:{}", ctx.attempt_id);
        let reserve_key = key.clone();
        let profile = prepared.snapshot.spec.profile_id.clone();
        let estimate = prepared.estimate;
        let rollover = prepared.rollover;
        let token = ctx.cancel_token().clone();
        let fence = spec_fence(&prepared.snapshot.spec)?;
        let group = frontier::group_of(store, &task.request_id).await?;
        let partial = frontier::PartialSink {
            previous: None,
            db: db.clone(),
            template: s::PartialReply {
                attempt_id: ctx.attempt_id.clone(),
                group: group.clone(),
                task_id: task.id.clone(),
                request_id: answers,
                story_id: story.clone(),
                channel: prepared.snapshot.spec.channel.clone(),
                mode: "reply".into(),
                generation_snapshot_json: keep::KeptSnapshot::json(&prepared.snapshot, &prepared.request.model)?,
                ..Default::default()
            },
        };
        let in_group = store.groups.lock(&group).await;
        let (barrier_task, attempt) = (task.clone(), ctx.attempt_id.clone());
        let reservation = db
            .execute_control_write(move |tx| {
                let start = tx.total_changes();
                if token.is_cancelled() {
                    return Err(Domain("TASK_CANCELLED"));
                }
                fence.check(tx)?;
                frontier::pass(tx, &group, &story, &barrier_task, &attempt)?;
                if let Some((source, seq)) = &route {
                    let (resolved, event) =
                        s::find_user_event_for_request(tx, &source.story_id, source.effective_user_message_request_id())?.ok_or(s::INVALID)?;
                    if s::literal_draft(&event.meta_json) != source.user_message_literal
                        || resolved != story
                        || Some(event.seq) != *seq
                        || event.deleted
                        || event.purged
                        || Some(&event.body) != source.user_message_body.as_ref()
                    {
                        return Err(s::INVALID);
                    }
                    let mut effective = source.clone();
                    effective.story_id = resolved;
                    authorize(tx, &effective)?;
                }
                apply_rollover(tx, &story, epoch, rollover)?;
                BudgetLedger::reserve(tx, &profile, &reserve_key, "main_generate", estimate, Utc::now()).map_err(provider_error)?;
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
            dispatches,
            usage,
            making,
            unanswered,
            ..
        } = match generate_once(&*adapter, &prepared, ctx, None, Some(&partial), true).await {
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
        let Prepared { snapshot, pricing, .. } = prepared;
        let settled = usage.and_then(|u| pricing.settle(&u).ok().map(|amount| (u, amount)));
        let (usage, amount) = settled.map_or((None, estimate), |(u, n)| (Some(u), n));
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
                bridge_effects: making.bridge_effects.clone(),
                projection: None,
            };
            crate::script_runtime::after_reply(store, input).await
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
        let completion = Completion {
            dispatches,
            group: partial.template.group.clone(),
            task: task.id.clone(),
            attempt: ctx.attempt_id.clone(),
            text,
            making,
            amount,
            usage,
            settings: store.settings.get(),
        };
        let auto_story = snapshot.spec.story_id.clone();
        let auto_channel = snapshot.spec.channel.clone();
        let hook = store.hook.clone();
        let (result, committed) = db
            .execute_control_write_with_class(s::WriteClass::BillingSettlement, move |tx| {
                snapshot.commit(tx, completion, scripts, hook.as_ref())
            })
            .await?
            .ok_or(Domain(UNANSWERED))?;
        ctx.hit_failpoint("after_generation_receipt");
        ctx.finalize_completed_now(result).await.map_err(|e| Domain(e.code()))?;
        if committed {
            memory_jobs::maybe_auto_extract(store, &auto_story, &auto_channel).await;
        }
        Ok(ExecutorOutcome::AlreadyFinalized)
    }
}

fn apply_rollover(tx: &Tx<'_>, story: &str, epoch: i64, rollover: Option<i64>) -> s::Result<()> {
    if let Some(cutoff) = rollover {
        // A concurrent edit must never be overwritten by a prospective rollover.
        let updated = tx.execute(
            "UPDATE story SET cache_epoch=?1 WHERE id=?2 AND cache_epoch=?1-1 AND purged=0 AND deleted_at IS NULL",
            (epoch, &story),
        )?;
        if updated != 1 {
            return Err(Domain("CACHE_EPOCH_CHANGED"));
        }
        tx.execute(
            "INSERT INTO story_library_links(story_id,zone1_cutoff_seq,updated_at) VALUES(?1,?2,?3)
                     ON CONFLICT(story_id) DO UPDATE SET zone1_cutoff_seq=?2,updated_at=?3",
            (&story, cutoff, s::now_ms()),
        )?;
    }
    Ok(())
}

/// Keeps a paid reply through the app being closed. Runs until the reply is finished.
async fn save_while_writing(ctx: &TaskContext, mut unsaved: tokio::sync::watch::Receiver<String>) -> std::convert::Infallible {
    while unsaved.changed().await.is_ok() {
        let text = unsaved.borrow_and_update().clone();
        // A lost checkpoint costs nothing while the app lives.
        let _ = ctx.save_checkpoint(text).await;
        tokio::time::sleep(CHECKPOINT_INTERVAL).await;
    }
    std::future::pending().await
}

struct Reply {
    trim_prev_bytes: usize,
    text: String,
    dispatches: Vec<tavern::SurfaceDispatch>,
    usage: Option<p::Usage>,
    making: Making,
    /// The model ended while it was still reasoning. That text was kept as the checkpoint.
    unanswered: bool,
}
/// What the model thought before it answered. It is kept to be read, and never sent again.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Reasoning {
    text: String,
    ms: u64,
}
/// Which model wrote a reply, and how long it took where that is known.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Written {
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ms: Option<u64>,
}
/// How a reply came to be. Kept with the event for the person to see, and never sent again.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Making {
    #[serde(default, rename = "bridgeEffects", skip_serializing_if = "Vec::is_empty")]
    bridge_effects: Vec<tavern::BridgeEffect>,
    /// Written while the game was off, so it changes none of its values.
    #[serde(default, rename = "gameVarSkipped", skip_serializing_if = "std::ops::Not::not")]
    game_var_skipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reasoning: Option<Reasoning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    written: Option<Written>,
}
impl Making {
    fn of(meta_json: &str) -> Self {
        serde_json::from_str(meta_json).unwrap_or_default()
    }
    /// Puts it with the event. More of the same reply adds to what the first part took.
    fn keep(self, meta_json: &str, more: bool) -> s::Result<String> {
        let mut meta: serde_json::Map<String, serde_json::Value> = serde_json::from_str(meta_json).map_err(|_| s::INVALID)?;
        let before = |key: &str| meta.get(key).filter(|_| more).cloned();
        let reasoning = self
            .reasoning
            .map(|now| match before("reasoning").and_then(|r| serde_json::from_value::<Reasoning>(r).ok()) {
                Some(before) => Reasoning {
                    text: ending(&format!("{}\n\n{}", before.text, now.text)).to_owned(),
                    ms: before.ms.saturating_add(now.ms),
                },
                None => now,
            });
        let written = self.written.map(|now| {
            let first = before("written").and_then(|w| serde_json::from_value::<Written>(w).ok()).and_then(|w| w.ms);
            // The time of a part alone would pass for the time of the whole.
            let ms = if more { first.zip(now.ms).map(|(a, b)| a.saturating_add(b)) } else { now.ms };
            Written { ms, ..now }
        });
        if let Some(reasoning) = reasoning {
            meta.insert("reasoning".into(), serde_json::to_value(reasoning).map_err(|_| s::INVALID)?);
        }
        if let Some(written) = written {
            meta.insert("written".into(), serde_json::to_value(written).map_err(|_| s::INVALID)?);
        }
        let mut part = serde_json::Map::new();
        if !self.bridge_effects.is_empty() {
            part.insert("bridgeEffects".into(), serde_json::to_value(self.bridge_effects).map_err(|_| s::INVALID)?);
        }
        if self.game_var_skipped {
            part.insert(crate::variables::SKIPPED.into(), true.into());
        }
        if more && !part.is_empty() {
            let segment = meta
                .get_mut("continuationJournal")
                .and_then(|v| v.as_array_mut()?.last_mut()?.as_object_mut())
                .ok_or(s::INVALID)?;
            segment.extend(part);
        } else {
            meta.extend(part);
        }
        Ok(serde_json::Value::Object(meta).to_string())
    }
}
pub fn reasoning_of(meta_json: &str) -> Option<String> {
    let meta: serde_json::Value = serde_json::from_str(meta_json).ok()?;
    Some(meta["reasoning"]["text"].as_str()?.to_owned())
}
pub fn reasoning_meta(text: String) -> s::Result<String> {
    let text = ending(&text).to_owned();
    Making {
        reasoning: Some(Reasoning { text, ms: 0 }),
        ..Default::default()
    }
    .keep("{}", false)
}
const MAX_REASONING_BYTES: usize = 64 * 1024;
/// Where it led matters more than where it began.
fn ending(text: &str) -> &str {
    let mut from = text.len().saturating_sub(MAX_REASONING_BYTES);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}
const UNANSWERED: &str = "REPLY_UNANSWERED";

/// Exclude only this attempt's own ledger / rollover writes from the
/// single-connection change counter. With no competing writes, dispatch needs
/// no further script query. Otherwise compare the local consent/definition hash.
async fn dispatch_scripts(store: &StoryStore, prepared: &mut Prepared, attempt: &str, reservation: (u64, u64), fence: s::VisibilityFence) -> s::Result<()> {
    if prepared.scripts.changes == reservation.0 {
        prepared.scripts.changes = reservation.1;
    }
    let result = async {
        if prepared.refresh_scripts(store).await? {
            let estimate = prepared.estimate;
            let key = format!("attempt:{attempt}");
            let spec = prepared.snapshot.spec.clone();
            let hash = prepared.scripts.script_state_hash.clone();
            store
                .db
                .execute_control_write(move |tx| {
                    fence.check(tx)?;
                    if crate::script_runtime::script_state_hash(tx, &spec.story_id, &spec.channel)? != hash {
                        return Err(Domain("STALE_SCRIPT_EXECUTION"));
                    }
                    BudgetLedger::reprice(tx, &key, estimate, Utc::now()).map_err(provider_error)
                })
                .await?;
        }
        Ok(())
    }
    .await;
    if result.is_err() {
        reconcile(&store.db, attempt, Some(DispatchState::NotDispatched)).await?;
    }
    result
}

/// Only private messages that can actually be delivered count toward a reply.
fn authorized_dispatches(tx: &Tx<'_>, spec: &GenerateTaskSpecV1, dispatches: Vec<tavern::SurfaceDispatch>) -> s::Result<Vec<s::Dispatch>> {
    let mut authorized = vec![];
    // Nobody is there to hold the phone when a narrator writes.
    let Some(sender) = spec.speaker_ids.first().filter(|_| spec.channel == "scene" && spec.narrator.is_none()) else {
        return Ok(authorized);
    };
    for d in dispatches {
        let d = s::Dispatch {
            kind: d.kind.into(),
            sender: sender.clone(),
            recipient: d.recipient,
            body: d.body,
        };
        if d.authorized(tx, &spec.story_id)? {
            authorized.push(d)
        }
    }
    Ok(authorized)
}

enum SceneContent {
    Readable,
    /// Only private messages may be committed. Leave any existing swipe intact.
    DispatchOnly(&'static str),
    Empty,
}

fn scene_content(tx: &Tx<'_>, story: &str, before: Option<&str>, after: &str, added: &str, authorized: &[s::Dispatch]) -> s::Result<SceneContent> {
    let cards = (tavern::may_contain_cards(after) || before.is_some_and(tavern::may_contain_cards))
        .then(|| crate::cards::active_cards(tx, story))
        .transpose()?;
    Ok(if worth_keeping(before, after, added, cards.as_deref()) {
        SceneContent::Readable
    } else if let Some(first) = authorized.first() {
        SceneContent::DispatchOnly(if first.kind == "sms" { "[Sent a message]" } else { "[Sent a letter]" })
    } else {
        SceneContent::Empty
    })
}

fn joined_reply(prev: &str, added: &str, trim: usize) -> s::Result<String> {
    let end = prev.len().checked_sub(trim).ok_or(s::INVALID)?;
    Ok(tavern::concat_continuation(prev.get(..end).ok_or(s::INVALID)?, added))
}

/// Whether `after` in place of `before` gives the story something: more to read, or for a
/// continuation, `added` changing values. Tags alone, like `<bgm>off</bgm>`, give nothing, so such
/// a reply is never kept and never changes the music.
fn worth_keeping(before: Option<&str>, after: &str, added: &str, cards: Option<&[tavern::StoryCard]>) -> bool {
    // Streaming checks are provisional. Only the transaction has the active story templates.
    let shown = |text: &str| {
        let mut clean = tavern::strip_variables(text);
        if let Some(cards) = cards.filter(|_| clean.contains('<')) {
            clean = tavern::rendered_content(&clean, cards);
        }
        clean.trim().to_owned()
    };
    let (was, now) = (shown(before.unwrap_or_default()), shown(after));
    let reads = !now.is_empty() && !was.starts_with(&now);
    reads || before.is_some_and(|prev| !tavern::variable_changes(added).is_empty() && tavern::bgm_directives(after) == tavern::bgm_directives(prev))
}

/// The raw reply as it stands, for keeping a try that stops: nothing taken out but private dispatches.
#[derive(Clone)]
struct Partial {
    reply: String,
    reasoning: String,
    consumed: usize,
    dispatches: Vec<tavern::SurfaceDispatch>,
}
impl Partial {
    fn of(filter: &tavern::SceneStreamFilter) -> Self {
        let (reply, dispatches) = filter.partial();
        Self {
            reply,
            reasoning: ending(&filter.thought()).to_owned(),
            consumed: filter.consumed_prev_prefix_bytes(),
            dispatches,
        }
    }
    async fn save(self, sink: &frontier::PartialSink) {
        sink.save(self.reply, self.reasoning, self.consumed, &self.dispatches).await
    }
}
async fn keep_partial_while_writing(
    sink: Option<&frontier::PartialSink>,
    mut unsaved: tokio::sync::watch::Receiver<Option<Partial>>,
) -> std::convert::Infallible {
    if let Some(sink) = sink {
        while unsaved.changed().await.is_ok() {
            let partial = unsaved.borrow_and_update().clone();
            if let Some(partial) = partial {
                partial.save(sink).await;
            }
            tokio::time::sleep(CHECKPOINT_INTERVAL).await;
        }
    }
    std::future::pending().await
}

async fn generate_once(
    adapter: &dyn ProviderAdapter,
    prepared: &Prepared,
    ctx: &TaskContext,
    previous: Option<&str>,
    partial: Option<&frontier::PartialSink>,
    chat_reply: bool,
) -> Result<Reply, p::ProviderCallError> {
    let seed = (prepared.snapshot.spec.channel == "scene").then_some(previous.unwrap_or_default());
    let mut filter = tavern::SceneStreamFilter::new(prepared.reasoning.reader(&prepared.request.model), seed);
    let mut total = 0usize;
    let mut overflow = false;
    let stream_cancel = ctx.cancel_token().child_token();
    let mut last = None;
    let began = std::time::Instant::now();
    let mut thought_for = None;
    let mut chunks = 0u32;
    let (written, unsaved) = tokio::sync::watch::channel(String::new());
    let (raw, raw_unsaved) = tokio::sync::watch::channel(None);
    let mut on_delta = |piece: p::Piece<'_>| {
        if overflow {
            return;
        }
        let bytes = match piece {
            p::Piece::Text(delta) => {
                filter.push(delta);
                delta.len()
            }
            p::Piece::Thought(thought) => {
                filter.think(thought);
                0
            }
        };
        if filter.took_back() {
            written.send_replace(String::new());
            thought_for = None;
            last = None;
        }
        total = total.saturating_add(bytes);
        if total > MAX_ASSISTANT_TEXT_BYTES {
            overflow = true;
            stream_cancel.cancel();
            return;
        }
        if filter.answers() && thought_for.is_none() {
            thought_for = Some(began.elapsed());
        }
        chunks = chunks.saturating_add(1);
        if last.is_none_or(|t: std::time::Instant| t.elapsed().as_millis() >= 50) {
            let thought = ending(&filter.thought()).to_owned();
            let shown = tavern::strip_variables_with(filter.visible(), true);
            if !shown.is_empty() {
                written.send_replace(shown.clone());
            }
            if partial.is_some() {
                raw.send_replace(Some(Partial::of(&filter)));
            }
            ctx.report_reply(chunks, None, shown, thought);
            last = Some(std::time::Instant::now());
        }
    };
    let response = tokio::select! {
        response = adapter.stream_generate(&prepared.request, &stream_cancel, &mut on_delta) => response,
        never = save_while_writing(ctx, unsaved) => match never {},
        never = keep_partial_while_writing(partial, raw_unsaved) => match never {},
    };
    let took = began.elapsed().as_millis() as u64;
    if let Some(sink) = partial {
        Partial::of(&filter).save(sink).await;
    }
    let usage = if overflow {
        Err(p::ProviderCallError {
            error: p::ProviderError::Stream,
            billing_certainty: p::BillingCertainty::Uncertain,
            usage: None,
        })
    } else {
        response
    }?;
    let thought = ending(&filter.thought()).to_owned();
    let unanswered = async |thought: String| {
        ctx.report_progress(chunks, Some(chunks), thought.clone());
        let _ = ctx.save_checkpoint(thought).await;
        Reply {
            trim_prev_bytes: 0,
            text: String::new(),
            dispatches: vec![],
            usage,
            making: Making::default(),
            unanswered: true,
        }
    };
    let trim_prev_bytes = filter.consumed_prev_prefix_bytes();
    let (text, dispatches) = filter.finish();
    if text.trim().is_empty() && !thought.is_empty() && dispatches.is_empty() {
        return Ok(unanswered(thought).await);
    }
    let lint = if previous.is_some() {
        tavern::lint_continuation_segment
    } else {
        tavern::lint_reply_preserving_open_boundary
    };
    let regex_ctx = tavern::RegexContext {
        character: &prepared.character,
        user: &prepared.user,
        depth: 0,
    };
    let text = lint(&text, &prepared.rules, &regex_ctx).text;
    let (text, bridge_effects) = if chat_reply && !prepared.bridges.is_empty() {
        let result = tavern::apply_regex_bridges(&text, &prepared.bridges, &prepared.defs, &regex_ctx, tavern::variable_changes(&text).len());
        (result.clean_body, result.effects)
    } else {
        (text, vec![])
    };
    let visible_text = tavern::strip_variables(&text);
    let gained = match previous {
        Some(prev) => {
            let kept = prev.get(..prev.len().saturating_sub(trim_prev_bytes)).unwrap_or(prev);
            worth_keeping(Some(prev), &tavern::concat_continuation(kept, &text), &text, None)
        }
        None => worth_keeping(None, &text, &text, None),
    };
    if !text.trim().is_empty() && !gained && dispatches.is_empty() {
        if !thought.is_empty() {
            return Ok(unanswered(thought).await);
        }
        return Err(p::ProviderCallError {
            error: p::ProviderError::Stream,
            billing_certainty: p::BillingCertainty::Uncertain,
            usage: None,
        });
    }
    let reasoning = (!thought.is_empty()).then(|| Reasoning {
        text: thought.clone(),
        ms: thought_for.unwrap_or_else(|| began.elapsed()).as_millis() as u64,
    });
    let shown = reasoning.as_ref().map_or_else(String::new, |r| r.text.clone());
    ctx.report_reply(chunks, Some(chunks), visible_text, shown);
    Ok(Reply {
        trim_prev_bytes,
        text,
        dispatches,
        usage,
        making: Making {
            game_var_skipped: false,
            bridge_effects,
            reasoning,
            written: Some(Written {
                model: prepared.request.model.clone(),
                ms: Some(took),
            }),
        },
        unanswered: false,
    })
}
