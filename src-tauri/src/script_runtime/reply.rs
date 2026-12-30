//! `after_reply` and its watchers. They are worked out before the reply is kept and attached
//! after it, so a script that fails or went stale never costs the paid reply.
use super::*;
use sha2::{Digest, Sha256};

/// A try shown in place of the active one, read without writing.
#[derive(Clone)]
pub(crate) struct Projection {
    pub(crate) seq: i64,
    pub(crate) swipe_index: u32,
    pub(crate) body: String,
    pub(crate) meta_json: String,
}

pub(crate) fn active_swipe(tx: &Tx<'_>, e: &s::EventRecord) -> s::Result<u32> {
    Ok(tx.query_row(
        "SELECT coalesce(max(swipe_index),0) FROM event_swipes WHERE story_id=? AND seq=? AND is_active=1",
        (&e.owner_story_id, e.seq),
        |r| r.get(0),
    )?)
}

pub(crate) fn body_sha256(body: &str) -> String {
    format!("{:x}", Sha256::digest(body.as_bytes()))
}

/// The reply a regeneration or continuation was asked for, as it was then.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TargetEventBinding {
    pub(crate) target_seq: i64,
    pub(crate) logical_identity: String,
    /// Stays the same while only the staging of the reply changes.
    #[serde(default)]
    pub(crate) semantic_hash: String,
    pub(crate) active_swipe_index: u32,
    pub(crate) original_swipe_body_sha256: String,
    pub(crate) audience_ids: Vec<String>,
    pub(crate) channel: String,
}

impl TargetEventBinding {
    pub(crate) fn capture(tx: &Tx<'_>, story: &str, seq: i64) -> s::Result<(Self, s::EventRecord)> {
        let e = s::winner(tx, story, seq)?;
        let mut audience_ids = e.audience_ids.clone();
        audience_ids.sort();
        audience_ids.dedup();
        let active_swipe_index = active_swipe(tx, &e)?;
        let binding = Self {
            target_seq: seq,
            logical_identity: s::sync_logical_identity(&e.uid, e.origin_uid.as_deref()).to_owned(),
            semantic_hash: s::semantic_hash(&e, active_swipe_index),
            active_swipe_index,
            original_swipe_body_sha256: body_sha256(&e.body),
            audience_ids,
            channel: e.channel.clone(),
        };
        Ok((binding, e))
    }
}

/// The try a held continuation was written for may show again only as it was.
pub(crate) fn original_swipe(tx: &Tx<'_>, story: &str, binding: &TargetEventBinding) -> s::Result<Projection> {
    const MODIFIED: s::StoryCoreError = s::StoryCoreError::Domain("ORIGINAL_SWIPE_MODIFIED");
    let e = s::winner(tx, story, binding.target_seq)?;
    let swipe = s::list_swipes(tx, story, binding.target_seq)?
        .into_iter()
        .find(|w| w.swipe_index == binding.active_swipe_index)
        .ok_or(MODIFIED)?;
    if body_sha256(&swipe.body) != binding.original_swipe_body_sha256 {
        return Err(MODIFIED);
    }
    let from = active_swipe(tx, &e)?;
    let meta_json = if from == swipe.swipe_index {
        e.meta_json
    } else {
        projected_meta(&e.meta_json, from, swipe.swipe_index)?
    };
    Ok(Projection {
        seq: binding.target_seq,
        swipe_index: swipe.swipe_index,
        body: swipe.body,
        meta_json,
    })
}

/// What selecting another try would leave in the event's metadata.
fn projected_meta(meta: &str, from: u32, to: u32) -> s::Result<String> {
    let mut meta: serde_json::Map<String, Value> = serde_json::from_str(meta).map_err(|_| s::INVALID)?;
    for (current, other) in s::TRY_META_KEYS {
        let shown = meta.remove(current);
        let mut waiting = match meta.remove(other) {
            Some(Value::Object(waiting)) => waiting,
            _ => serde_json::Map::new(),
        };
        if let Some(shown) = shown {
            waiting.insert(from.to_string(), shown);
        }
        if let Some(next) = waiting.remove(&to.to_string()) {
            meta.insert(current.into(), next);
        }
        if !waiting.is_empty() {
            meta.insert(other.into(), waiting.into());
        }
    }
    Ok(Value::Object(meta).to_string())
}

pub(crate) enum ReplyKind {
    /// A new reply event, by the uid it will have.
    New(String),
    /// A new try of the reply at this place.
    Swipe(i64),
    Continue(i64),
}

pub(crate) struct ReplyInput {
    pub(crate) spec: StartGenerateInputV1,
    pub(crate) viewers: Vec<String>,
    pub(crate) kind: ReplyKind,
    pub(crate) reply_text: String,
    pub(crate) added_text: String,
    pub(crate) trim_prev_bytes: usize,
    pub(crate) bridge_effects: Vec<tavern::BridgeEffect>,
    pub(crate) projection: Option<Projection>,
}

/// Replay the pending segment in the original event so split setters and maxStep
/// have exactly the same boundaries as the committed continuation.
#[derive(Clone)]
pub(super) struct PendingContinuation {
    body: String,
    trim: usize,
    effects: Vec<tavern::BridgeEffect>,
}

impl PendingContinuation {
    pub(super) fn project(&self, event: &mut s::EventRecord) -> s::Result<()> {
        let end = event.body.len().checked_sub(self.trim).ok_or(s::INVALID)?;
        if !self.body.starts_with(event.body.get(..end).ok_or(s::INVALID)?) {
            return Err(s::INVALID);
        }
        let mut meta: serde_json::Map<String, Value> = serde_json::from_str(&event.meta_json).map_err(|_| s::INVALID)?;
        let scripts = meta.remove("scriptEffects").unwrap_or(json!([]));
        let bridges = meta.remove("bridgeEffects").unwrap_or(json!([]));
        let skipped = meta.remove("gameVarSkipped").unwrap_or(json!(false));
        let journal = meta
            .entry("continuationJournal")
            .or_insert_with(|| json!([{"bodyEndByte":end,"scriptEffects":scripts,"bridgeEffects":bridges,"gameVarSkipped":skipped}]))
            .as_array_mut()
            .ok_or(s::INVALID)?;
        for seg in journal.iter_mut() {
            seg["bodyEndByte"] = seg["bodyEndByte"].as_u64().ok_or(s::INVALID)?.min(end as u64).into();
        }
        journal.push(json!({"bodyEndByte":self.body.len(),"bridgeEffects":self.effects}));
        event.body.clone_from(&self.body);
        event.meta_json = Value::Object(meta).to_string();
        Ok(())
    }
}

pub(crate) struct ReplyScripts {
    req: Request,
    spec: StartGenerateInputV1,
    viewers: Vec<String>,
    upto: Option<i64>,
    projection: Option<Projection>,
    sample: i64,
    snap: Snapshot,
    effects: EffectBundle,
    pending: Option<PendingContinuation>,
}

fn runs_after_reply(tx: &Tx<'_>, story: &str, channel: &str) -> s::Result<bool> {
    let (paused, scripts) = s::list_story_scripts(tx, story)?;
    Ok(!paused
        && scripts
            .iter()
            .any(|i| i.enabled && i.approved && i.data.matches_channel(channel) && i.data.matches_hook(ScriptHook::AfterReply)))
}

/// None when no script answers replies here. Reading failures are left to the commit, which
/// then keeps the reply without effects.
pub(crate) async fn after_reply(store: &StoryStore, input: ReplyInput) -> Option<ReplyScripts> {
    prepare_reply(store, input).await.ok().flatten()
}

async fn prepare_reply(store: &StoryStore, input: ReplyInput) -> s::Result<Option<ReplyScripts>> {
    let ReplyInput {
        spec,
        viewers,
        kind,
        reply_text,
        added_text,
        bridge_effects,
        trim_prev_bytes,
        projection,
    } = input;
    if !script_core::is_script_channel(&spec.channel) {
        return Ok(None);
    }
    let fence = if projection.is_some() {
        s::VisibilityFence::default()
    } else {
        crate::generation::spec_fence(&spec)?
    };
    let pending = matches!(kind, ReplyKind::Continue(_)).then(|| PendingContinuation {
        body: reply_text.clone(),
        trim: trim_prev_bytes,
        effects: bridge_effects.clone(),
    });
    let (spec_read, viewers_read, projection_read) = (spec.clone(), viewers.clone(), projection.clone());
    let read = store
        .db
        .execute_read(move |tx| {
            let (spec, viewers, projection) = (spec_read, viewers_read, projection_read);
            if !runs_after_reply(tx, &spec.story_id, &spec.channel)? {
                return Ok(None);
            }
            let story = &spec.story_id;
            let identity = |e: &s::EventRecord| s::sync_logical_identity(&e.uid, e.origin_uid.as_deref()).to_owned();
            let (trigger, target, upto) = match &kind {
                ReplyKind::New(uid) => (format!("reply:{uid}:swipe:0"), None, None),
                ReplyKind::Swipe(seq) => {
                    let e = s::winner(tx, story, *seq)?;
                    let next: u32 = tx.query_row(
                        "SELECT coalesce(max(swipe_index),0)+1 FROM event_swipes WHERE story_id=? AND seq=?",
                        (&e.owner_story_id, seq),
                        |r| r.get(0),
                    )?;
                    (format!("reply:{}:swipe:{next}", identity(&e)), Some(*seq), Some(seq - 1))
                }
                ReplyKind::Continue(seq) => {
                    let e = s::winner(tx, story, *seq)?;
                    let swipe = match projection.as_ref().filter(|p| p.seq == *seq) {
                        Some(p) => p.swipe_index,
                        None => active_swipe(tx, &e)?,
                    };
                    (format!("continue:{}:swipe:{swipe}:rev:{}", identity(&e), e.rev), Some(*seq), Some(*seq))
                }
            };
            let req = Request {
                story: story.clone(),
                channel: spec.channel.clone(),
                script: None,
                hook: ScriptHook::AfterReply,
                trigger,
                fence,
                target_seq: target,
            };
            let sample = s::now_ms();
            let snap = scoped_snapshot(tx, &req, sample, upto, Some((&spec, &viewers)), projection.as_ref(), pending.as_ref())?;
            Ok(Some((req, sample, upto, pending, snap)))
        })
        .await?;
    let Some((req, sample, upto, pending, mut snap)) = read else {
        return Ok(None);
    };
    snap.ctx.cause_seq = req.target_seq.or(Some(snap.next_seq));
    if pending.is_none() {
        snap.ctx.vars.begin_event();
        for span in tavern::variable_change_spans(&added_text) {
            snap.ctx.vars.apply_checked(&span.change, false);
        }
        for effect in &bridge_effects {
            snap.ctx.vars.apply_bridge_checked(effect);
        }
        snap.ctx.vars.end_event();
    }
    snap.ctx.reply_text = reply_text;
    snap.ctx.reply_added_text = added_text;
    let (snap, effects, _) = snap.prepare(|snap, effects| Ok(effects.run(snap))).await?;
    Ok(Some(ReplyScripts {
        req,
        spec,
        viewers,
        upto,
        projection,
        sample,
        snap,
        effects,
        pending,
    }))
}

impl ReplyScripts {
    /// Asked before the reply is written. Any failure to read counts as stale.
    pub(crate) fn current(&self, tx: &Tx<'_>) -> bool {
        scoped_snapshot(
            tx,
            &self.req,
            self.sample,
            self.upto,
            Some((&self.spec, &self.viewers)),
            self.projection.as_ref(),
            self.pending.as_ref(),
        )
        .is_ok_and(|now| now.fingerprint == self.snap.fingerprint)
    }

    /// Runs inside its own savepoint. Whatever goes wrong there stays there.
    pub(crate) fn apply(self, tx: &Tx<'_>, current: bool, hook: &dyn s::EventMutationHook, story: &str, seq: i64) -> s::Result<()> {
        tx.execute_batch("SAVEPOINT after_reply_effects")?;
        if self.write(tx, current, hook, story, seq).is_err() {
            tx.execute_batch("ROLLBACK TO after_reply_effects")?;
        }
        tx.execute_batch("RELEASE after_reply_effects")?;
        Ok(())
    }

    fn write(mut self, tx: &Tx<'_>, current: bool, hook: &dyn s::EventMutationHook, story: &str, seq: i64) -> s::Result<()> {
        if !current {
            self.effects.entries.clear();
            for run in &mut self.effects.runs {
                run.status = ScriptRunStatus::Stale;
                run.summary.changed_keys.clear();
                run.summary.effect_count = 0;
            }
        }
        if !self.effects.entries.is_empty() {
            let e = s::winner(tx, story, seq)?;
            let mut meta: Value = serde_json::from_str(&e.meta_json).map_err(|_| s::INVALID)?;
            let slot = if self.pending.is_some() {
                meta["continuationJournal"].as_array_mut().and_then(|j| j.last_mut()).ok_or(s::INVALID)?
            } else {
                &mut meta
            };
            let effects = slot
                .as_object_mut()
                .ok_or(s::INVALID)?
                .entry("scriptEffects")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or(s::INVALID)?;
            effects.append(&mut self.effects.entries);
            let encoded = meta.to_string();
            s::validate_reserved_event_meta(&e.channel, &e.kind, &encoded)?;
            s::mutate_event(tx, hook, story, seq, s::EventMutation::EditMeta(encoded))?;
        }
        self.effects.narrations.clear();
        self.effects.commit(tx, &self.snap, false)
    }
}
