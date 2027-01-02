//! A try that stopped partway can still be kept, word for word, while it is its group's current
//! try and nothing it was written against has changed. Keeping it never bills again.
use super::*;
use crate::script_runtime::{self as scripts, ReplyInput, ReplyKind, ReplyScripts, TargetEventBinding};
use actions::{check_target, continue_reply, keep_making, save_recall};
use ipc::stage12_contract::GenerateActionOutcomePayloadV1;

const NOT_FOUND: s::StoryCoreError = Domain("PARTIAL_REPLY_NOT_FOUND");
const UNAVAILABLE: s::StoryCoreError = Domain("PARTIAL_REPLY_UNAVAILABLE");
const STALE: s::StoryCoreError = Domain("PARTIAL_REPLY_STALE");
const UNSAFE: s::StoryCoreError = Domain("PARTIAL_REPLY_UNSAFE");
const KEEPABLE: [TaskStatus; 3] = [TaskStatus::Failed, TaskStatus::Cancelled, TaskStatus::Interrupted];

/// What a try was written against, so keeping it later can tell whether that still holds.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct KeptSnapshot {
    spec: GenerateTaskSpecV1,
    viewers: Vec<String>,
    notes_enabled: bool,
    clock: (String, i64, Option<i64>, bool, Option<u32>),
    latest_channel_seq: i64,
    speaker_latest_seqs: Vec<i64>,
    library_fingerprint: [u8; 32],
    memory_fingerprint: [u8; 32],
    handoff_digest: [u8; 32],
    epoch: i64,
    used_memories: Vec<(u32, String, String, String, String)>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    pub bgm_prompt_fingerprint: Option<String>,
}
impl KeptSnapshot {
    pub(super) fn json(snapshot: &GenerationSnapshot, model: &str) -> s::Result<String> {
        let c = &snapshot.clock;
        let kept = Self {
            spec: snapshot.spec.clone(),
            viewers: snapshot.viewers.clone(),
            notes_enabled: snapshot.notes_enabled,
            clock: (c.driver.clone(), c.at, c.anchor_real_at, c.paused, c.cap_hours),
            latest_channel_seq: snapshot.latest_channel_seq,
            speaker_latest_seqs: snapshot.speaker_latest_seqs.clone(),
            library_fingerprint: snapshot.library_fingerprint,
            memory_fingerprint: snapshot.memory_fingerprint,
            handoff_digest: snapshot.handoff_digest,
            epoch: snapshot.diag.epoch,
            used_memories: snapshot
                .recall
                .used_memories
                .iter()
                .map(|u| (u.position, u.memory_kind.clone(), u.memory_id.clone(), u.label.clone(), u.story_date.clone()))
                .collect(),
            model: Some(model.to_owned()),
            bgm_prompt_fingerprint: snapshot.bgm_prompt_fingerprint.clone(),
        };
        serde_json::to_string(&kept).map_err(|_| s::INVALID)
    }
    pub(crate) fn parse(json: &str) -> s::Result<Self> {
        serde_json::from_str(json).map_err(|_| s::INVALID)
    }
    /// How long a stopped reply took is not known.
    fn making(&self) -> Making {
        Making {
            game_var_skipped: false,
            bridge_effects: vec![],
            reasoning: None,
            written: self.model.clone().map(|model| Written { model, ms: None }),
        }
    }
    pub(crate) fn audience(&self) -> &[String] {
        &self.spec.audience_ids
    }
    fn restore(self) -> GenerationSnapshot {
        let (driver, at, anchor_real_at, paused, cap_hours) = self.clock;
        GenerationSnapshot {
            // Adoption itself is a Standard write and is already gated by the actor.
            android_write_gate: Default::default(),
            recall: prompt::Recall::kept(
                self.used_memories
                    .into_iter()
                    .map(|(position, memory_kind, memory_id, label, story_date)| memory_core::recall::UsedMemoryRef {
                        position,
                        memory_kind,
                        memory_id,
                        label,
                        story_date,
                    })
                    .collect(),
            ),
            notes_enabled: self.notes_enabled,
            viewers: self.viewers,
            spec: self.spec,
            clock: s::ClockConfig {
                driver,
                at,
                anchor_real_at,
                paused,
                cap_hours,
            },
            latest_channel_seq: self.latest_channel_seq,
            speaker_latest_seqs: self.speaker_latest_seqs,
            library_fingerprint: self.library_fingerprint,
            memory_fingerprint: self.memory_fingerprint,
            handoff_digest: self.handoff_digest,
            bgm_prompt_fingerprint: self.bgm_prompt_fingerprint,
            diag: p::CacheDiagnostics {
                epoch: self.epoch,
                prefix_hash: String::new(),
                prefix_tokens: 0,
                dynamic_tokens: 0,
                actual_cached_tokens: None,
                cache_write_tokens: None,
                break_reason: None,
            },
        }
    }
}

/// The person as played now may see this room and these people, in a story still there.
pub(crate) fn authorized(tx: &Tx<'_>, story: &str, channel: &str, audience: &[String]) -> s::Result<()> {
    if !s::raw_story_meta(tx, story)?.is_some_and(|m| m.deleted_at.is_none() && !m.purged) {
        return Err(NOT_FOUND);
    }
    if !s::persona_may_see(s::active_persona(tx, story)?.as_deref(), channel, audience) {
        return Err(NOT_FOUND);
    }
    s::authorize_visibility_scope(tx, story, Some(channel), None).map_err(|_| NOT_FOUND)?;
    Ok(())
}

pub(crate) fn target_seq(p: &s::PartialReply) -> Option<i64> {
    binding_of(p).ok().flatten().map(|b| b.target_seq)
}

fn binding_of(p: &s::PartialReply) -> s::Result<Option<TargetEventBinding>> {
    p.target_binding_json
        .as_deref()
        .map(|j| serde_json::from_str(j).map_err(|_| s::INVALID))
        .transpose()
}

/// A dispatch finished or cut across the join stays private: what is kept must read the same
/// after dispatches are taken out.
fn safe(channel: &str, text: &str) -> s::Result<()> {
    if channel == "scene" {
        let (clean, found) = tavern::extract_surface_tags(text);
        if clean != text || !found.is_empty() {
            return Err(UNSAFE);
        }
    }
    Ok(())
}

/// The text the story would read after keeping, and what the scripts are told.
fn plan(tx: &Tx<'_>, attempt: &str, fence: s::VisibilityFence) -> s::Result<(s::PartialReply, Option<ReplyInput>, Vec<s::Dispatch>)> {
    fence.check(tx)?;
    let mut p = s::partial_reply(tx, attempt)?.ok_or(NOT_FOUND)?;
    let snapshot = KeptSnapshot::parse(&p.generation_snapshot_json)?;
    authorized(tx, &p.story_id, &p.channel, snapshot.audience())?;
    if !p.open() {
        return Err(UNAVAILABLE);
    }
    let (kind, reply_text, before) = match (p.mode.as_str(), binding_of(&p)?) {
        ("reply", _) => (ReplyKind::New(format!("gen:{attempt}")), p.reply_text.clone(), None),
        ("regenerate", Some(b)) => (ReplyKind::Swipe(b.target_seq), p.reply_text.clone(), None),
        ("continue", Some(b)) => {
            let cur = s::winner(tx, &p.story_id, b.target_seq)?;
            let joined = joined_reply(&cur.body, &p.reply_text, p.consumed_prev_prefix_bytes)?;
            (ReplyKind::Continue(b.target_seq), joined, Some(cur.body))
        }
        _ => return Err(s::INVALID),
    };
    safe(&p.channel, &reply_text)?;
    let mut spec = snapshot.spec;
    spec.story_id = p.story_id.clone();
    let dispatches = authorized_dispatches(tx, &spec, frontier::dispatches_of(&p.dispatches_json)?)?;
    match scene_content(tx, &p.story_id, before.as_deref(), &reply_text, &p.reply_text, &dispatches)? {
        SceneContent::Empty => return Err(UNAVAILABLE),
        SceneContent::DispatchOnly(notice) => {
            p.reply_text = notice.into();
            return Ok((p, None, dispatches));
        }
        SceneContent::Readable => {}
    }
    let input = ReplyInput {
        spec,
        viewers: snapshot.viewers,
        kind,
        reply_text,
        added_text: p.reply_text.clone(),
        trim_prev_bytes: p.consumed_prev_prefix_bytes,
        bridge_effects: vec![],
        projection: None,
    };
    Ok((p, Some(input), dispatches))
}

/// Keeps the current stopped try of its group. The group then has its result.
pub(crate) async fn accept(
    store: &StoryStore,
    mgr: &Arc<TaskManager>,
    attempt: String,
    fence: s::VisibilityFence,
) -> Result<(s::EventRecord, String), IpcErrorV1> {
    let store = &store.operation().await;
    let key = attempt.clone();
    let found = store
        .db
        .execute_control_read(move |tx| s::partial_reply(tx, &key))
        .await
        .map_err(|e| error(e.code()))?
        .ok_or_else(|| error(NOT_FOUND.code()))?;
    let _group = store.groups.lock(&found.group).await;
    let _transition = guard_transition(store, mgr, &found.task_id).await?;
    let task = mgr
        .get_task(&found.task_id)
        .await
        .map_err(ipc::convert::map_error)?
        .ok_or_else(|| error(NOT_FOUND.code()))?;
    task_envelope::verify(store, task.spec_version, &task.spec_json).map_err(|e| error(e.code()))?;
    frontier::reconcile_group_frontier(store, mgr, &found.group)
        .await
        .map_err(|e| error(e.code()))?;
    let task = mgr
        .get_task(&found.task_id)
        .await
        .map_err(ipc::convert::map_error)?
        .ok_or_else(|| error(NOT_FOUND.code()))?;
    if !KEEPABLE.contains(&task.status) {
        return Err(error(UNAVAILABLE.code()));
    }
    let read = attempt.clone();
    let (_, input, _) = store.db.execute_read(move |tx| plan(tx, &read, fence)).await.map_err(|e| error(e.code()))?;
    let reply_scripts = match input {
        Some(input) => scripts::after_reply(store, input).await,
        None => None,
    };
    let hook = store.hook.clone();
    let request = task.request_id.clone();
    let kept = attempt.clone();
    let settings = store.settings.get();
    let (event, result) = store
        .db
        .execute_write(move |tx| commit(tx, hook.as_ref(), &kept, &request, &settings, fence, reply_scripts))
        .await
        .map_err(|e| error(e.code()))?;
    // A task that failed now has its result. A cancelled one stays cancelled.
    if task.status != TaskStatus::Cancelled {
        mgr.reconcile_receipt_to_completed(&task.id, &attempt, result.clone())
            .await
            .map_err(ipc::convert::map_error)?;
    }
    Ok((event, result))
}

fn commit(
    tx: &Tx<'_>,
    hook: &crate::story_store::StoreMutationHook,
    attempt: &str,
    request: &str,
    settings: &crate::app_settings::AppSettingsV1,
    fence: s::VisibilityFence,
    reply_scripts: Option<ReplyScripts>,
) -> s::Result<(s::EventRecord, String)> {
    let (p, input, dispatches) = plan(tx, attempt, fence)?;
    let readable = input.is_some();
    let reply_scripts = reply_scripts.filter(|_| readable);
    if s::frontier(tx, &p.group)?.is_none_or(|f| f.attempt_id != attempt || f.story_id != p.story_id) {
        return Err(Domain("FRONTIER_MOVED"));
    }
    if s::group_claimed(tx, &p.group)? || s::lookup_receipt(tx, &p.task_id, Some(request))?.is_some() {
        return Err(Domain("GENERATION_GROUP_CLAIMED"));
    }
    if s::group_reserved_by_other(tx, &p.group, "")? {
        return Err(Domain("GENERATION_GROUP_BUSY"));
    }
    let kept = KeptSnapshot::parse(&p.generation_snapshot_json)?;
    let mut making = kept.making();
    making.game_var_skipped = crate::variables::skips(tx, &p.story_id, settings.game_enabled)?;
    let mut snapshot = kept.restore();
    snapshot.spec.story_id = p.story_id.clone();
    if snapshot.conflict(tx, &settings.utility_prompts)?.0.is_some() {
        return Err(STALE);
    }
    let current = reply_scripts.as_ref().is_some_and(|r| r.current(tx));
    let used = snapshot.recall.used_memories.clone();
    let story = p.story_id.clone();
    let spec = &snapshot.spec;
    let (ev, payload) = match (p.mode.as_str(), binding_of(&p)?) {
        ("reply", _) => {
            let mut new = event(spec, p.reply_text.clone(), Some(attempt));
            let meta = memory_core::recall::keep_recalled_meta(&making.keep("{}", false)?, &used)?;
            new.meta_json = (meta != "{}").then_some(meta);
            if spec.channel == "scene" && spec.speaker_ids.len() > 1 && s::story_host(tx, &story)?.is_some() {
                new.actor_id = None;
            }
            let ev = s::append_event(tx, new)?;
            if snapshot.notes_enabled {
                memory_core::apply_event_notes(tx, &ev)?;
            }
            memory_core::recall::record(tx, &s::GenerationTarget::Event(&ev), &used)?;
            let payload = serde_json::to_string(&GenerateOutcomePayloadV1::Committed {
                event_uid: ev.uid.clone(),
                event_seq: ev.seq.to_string(),
                settled_microusd: "0".into(),
                prefix_hash: String::new(),
            });
            (ev, payload)
        }
        (mode @ ("regenerate" | "continue"), Some(b)) => {
            let (now, cur) = check_target(tx, &story, &p.channel, &spec.audience_ids, b.target_seq).map_err(|e| match e {
                Domain(_) => Domain("TARGET_UNAVAILABLE"),
                other => other,
            })?;
            if now != b {
                return Err(Domain("TARGET_CHANGED"));
            }
            if mode == "continue" {
                let (ev, appended_chars) = if readable {
                    let (ev, chars) = continue_reply(tx, hook, &story, &cur, &p.reply_text, p.consumed_prev_prefix_bytes)?;
                    let ev = keep_making(tx, hook, ev, making, true)?;
                    (save_recall(tx, hook, ev, used, true)?, chars)
                } else {
                    (cur, 0)
                };
                let payload = serde_json::to_string(&GenerateActionOutcomePayloadV1::Continued {
                    event_uid: ev.uid.clone(),
                    event_seq: ev.seq.to_string(),
                    appended_chars,
                    settled_microusd: "0".into(),
                });
                (ev, payload)
            } else {
                let (ev, swipe_index) = if readable {
                    let (ev, index) = s::append_swipe(tx, hook, &story, b.target_seq, p.reply_text.clone())?;
                    let ev = keep_making(tx, hook, ev, making, false)?;
                    (save_recall(tx, hook, ev, used, false)?, index)
                } else {
                    (cur, b.active_swipe_index)
                };
                let payload = serde_json::to_string(&GenerateActionOutcomePayloadV1::SwipeAppended {
                    event_uid: ev.uid.clone(),
                    event_seq: ev.seq.to_string(),
                    swipe_index,
                    settled_microusd: "0".into(),
                });
                (ev, payload)
            }
        }
        _ => return Err(s::INVALID),
    };
    let result = payload.map_err(|_| s::INVALID)?;
    for (i, d) in dispatches.iter().enumerate() {
        d.save(tx, &story, None, i)?;
    }
    s::insert_receipt(tx, &p.task_id, request, attempt, s::GenerationTarget::Event(&ev), &result)?;
    s::claim_generation_group(tx, &p.group, &story, &p.task_id, attempt, "accepted")?;
    s::consume_partial_reply(tx, attempt)?;
    if let Some(reply_scripts) = reply_scripts {
        reply_scripts.apply(tx, current, hook, &story, ev.seq)?;
    }
    Ok((s::winner(tx, &story, ev.seq)?, result))
}

/// Whether the task's stopped try may be kept now. Read with the task as tasks.db has it.
pub(crate) fn eligibility(tx: &Tx<'_>, task: &TaskRecord, story: &str) -> s::Result<Option<s::PartialReply>> {
    if !KEEPABLE.contains(&task.status) || !s::user_scripts_installed(tx)? {
        return Ok(None);
    }
    let Some(f) = s::frontier_of_task(tx, &task.id)? else { return Ok(None) };
    if f.story_id != story || task.attempts.last().is_none_or(|a| a.id != f.attempt_id) {
        return Ok(None);
    }
    let Some(p) = s::partial_reply(tx, &f.attempt_id)? else { return Ok(None) };
    if !p.open() || p.story_id != story || s::group_claimed(tx, &p.group)? || s::group_reserved_by_other(tx, &p.group, "")? {
        return Ok(None);
    }
    Ok(Some(p))
}
