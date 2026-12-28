//! The read and commit phases share snapshot(). Neither transaction runs user code.
use crate::{
    ipc::*,
    story_store::StoryStore,
    variables::{self, VisibilityScope},
};
use script_core::{HookExecution, Participant, ScriptContext, ScriptEffect, ScriptHook, ScriptRunStatus};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};
mod actions;
mod clock;
mod generation;
mod reply;
pub(crate) use actions::*;
pub(crate) use clock::*;
pub(crate) use generation::*;
pub(crate) use reply::*;
use story_core::{self as s, StoryTransaction as Tx};

#[derive(PartialEq, Eq)]
struct ScriptExecutionFingerprint(String);

#[derive(Clone)]
struct Request {
    story: String,
    channel: String,
    script: Option<String>,
    hook: ScriptHook,
    trigger: String,
    fence: s::VisibilityFence,
    target_seq: Option<i64>,
}
struct Snapshot {
    watchers: Vec<s::StoryScript>,
    daily: Vec<s::StoryScript>,
    credited: BTreeSet<(String, String)>,
    next_seq: i64,
    ctx: ScriptContext,
    scripts: Vec<s::StoryScript>,
    paused: bool,
    fingerprint: ScriptExecutionFingerprint,
    persona: Option<String>,
    audience: Vec<String>,
}
fn date(clock: i64, offset: i32) -> s::Result<String> {
    let ms = clock.checked_add(i64::from(offset) * 60000).ok_or(s::INVALID)?;
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|t| t.format("%Y-%m-%d").to_string())
        .ok_or(s::INVALID)
}

/// current_event_hash may seed an ancestry row. Previews must remain read-only even on
/// imported stories with missing ancestry.
pub(crate) fn version(tx: &Tx<'_>, e: &s::EventRecord) -> s::Result<String> {
    let (hash, parent): (Option<String>, Option<String>) = tx.query_row(
        "SELECT max(version_hash),parent_hash FROM event_version_ancestry WHERE story_id=? AND seq=? AND rev=?",
        (&e.owner_story_id, e.seq, e.rev),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let actual = s::event_version_hash(e, &s::sync_swipes(tx, &e.owner_story_id, e.seq)?, parent.as_deref())?;
    Ok(s::payload_hash(&json!([hash, actual])))
}
fn snapshot(tx: &Tx<'_>, req: &Request, sample_real_at_ms: i64) -> s::Result<Snapshot> {
    scoped_snapshot(tx, req, sample_real_at_ms, req.target_seq, None, None, None)
}
fn scoped_snapshot(
    tx: &Tx<'_>,
    req: &Request,
    sample_real_at_ms: i64,
    upto: Option<i64>,
    generation: Option<(&StartGenerateInputV1, &[String])>,
    projection: Option<&Projection>,
    pending: Option<&PendingContinuation>,
) -> s::Result<Snapshot> {
    req.fence.check(tx)?;
    let id = &req.story;
    let channel = &req.channel;
    if !script_core::is_script_channel(channel) {
        return Err(s::INVALID);
    }
    let story = s::story(tx, id)?;
    let (paused, mut scripts) = s::list_story_scripts(tx, id)?;
    let writes = !matches!(req.hook, ScriptHook::BeforeSend | ScriptHook::BeforeGenerate);
    scripts.retain(|item| {
        item.data.matches_channel(channel)
            && (item.data.matches_hook(req.hook)
                || (writes && item.data.matches_hook(ScriptHook::VariablesChanged))
                || (req.hook == ScriptHook::ClockChanged && item.data.matches_hook(ScriptHook::DayChanged)))
    });
    let enabled = |hook| {
        scripts
            .iter()
            .filter(|i| !paused && i.enabled && i.approved && i.data.matches_hook(hook))
            .cloned()
            .collect::<Vec<_>>()
    };
    let watchers = enabled(ScriptHook::VariablesChanged);
    let daily = enabled(ScriptHook::DayChanged);
    let order: Vec<_> = scripts
        .iter()
        .map(|i| {
            json!([
                i.sort_order,
                i.order_key,
                i.id,
                i.data.logical_id,
                i.current_sha256,
                i.approved,
                i.enabled,
                i.updated_at
            ])
        })
        .collect();
    scripts.retain(|item| item.data.matches_hook(req.hook));
    if let Some(key) = &req.script {
        scripts.retain(|s| s.id == *key);
        if scripts.is_empty() {
            return Err(s::StoryCoreError::Domain("SCRIPT_NOT_FOUND"));
        }
    }
    let private = s::is_private_channel(channel);
    let audience = if let Some((spec, viewers)) = generation {
        if private {
            viewers.to_vec()
        } else {
            let mut ids = spec.audience_ids.clone();
            ids.extend(spec.speaker_ids.clone());
            ids.extend(story.persona_id.clone());
            ids.sort();
            ids.dedup();
            ids
        }
    } else if private {
        s::room_audience(tx, id, channel)?
    } else {
        let mut ids = s::non_persona_cast(tx, id)?;
        ids.extend(story.persona_id.clone());
        ids.into_iter().collect()
    };
    let sight = s::authorize_visibility_scope(tx, id, Some(channel), private.then_some(audience.as_slice()))?;
    let people = audience
        .iter()
        .map(|pid| {
            Ok(Participant {
                id: pid.clone(),
                name: s::person_name(tx, pid)?,
            })
        })
        .collect::<s::Result<Vec<_>>>()?;
    let speakers = if let Some((spec, _)) = generation {
        spec.speaker_ids.iter().filter_map(|id| people.iter().find(|p| &p.id == id).cloned()).collect()
    } else {
        people.iter().filter(|p| Some(&p.id) != story.persona_id.as_ref()).cloned().collect()
    };
    let user = people
        .iter()
        .find(|p| Some(&p.id) == story.persona_id.as_ref())
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let projected = |e: &s::EventRecord| projection.filter(|p| p.seq == e.seq);
    let target = req
        .target_seq
        .map(|seq| {
            let e = s::authorize_event_access(tx, id, seq)?;
            if e.channel != *channel || e.kind != "assistant" || s::literal_draft(&e.meta_json) || e.deleted || e.purged {
                return Err(s::INVALID);
            }
            if let Some(p) = projected(&e) {
                return Ok(json!([seq, e.uid, e.origin_uid, p.swipe_index, "projected", s::payload_hash(&json!(p.body))]));
            }
            let active = active_swipe(tx, &e)?;
            Ok(json!([seq, e.uid, e.origin_uid, active, version(tx, &e)?, s::payload_hash(&json!(e.body))]))
        })
        .transpose()?;
    let panels = variables::panels(tx, id)?;
    let scope = if private {
        VisibilityScope::ChannelViewers {
            channel,
            viewers: &sight.viewers,
        }
    } else {
        VisibilityScope::SceneAll
    };
    let mut swapped = match projection {
        Some(p) => {
            let mut e = s::winner(tx, id, p.seq)?;
            e.body.clone_from(&p.body);
            e.meta_json.clone_from(&p.meta_json);
            Some(e)
        }
        None => None,
    };
    if let Some(pending) = pending {
        if swapped.is_none() {
            swapped = Some(s::winner(tx, id, req.target_seq.ok_or(s::INVALID)?)?);
        }
        pending.project(swapped.as_mut().ok_or(s::INVALID)?)?;
    }
    let replay = variables::replay_for_viewers_with_swipe_override(tx, id, &panels, scope, upto, swapped.as_ref())?;
    let credited_days_digest = s::payload_hash(&json!(replay.credited_days));
    let vars_hash = s::payload_hash(&json!([replay.state.defs, replay.state.values]));
    let meta: Value = serde_json::from_str(&story.meta_json).map_err(|_| s::INVALID)?;
    let offset = i32::try_from(meta["calendarOffsetMinutes"].as_i64().unwrap_or_default()).map_err(|_| s::INVALID)?;
    let clock = &story.clock;
    let at = s::effective_clock(clock, sample_real_at_ms).0;
    let mut ctx = ScriptContext {
        story_id: id.clone(),
        channel: channel.clone(),
        hook: req.hook,
        trigger_key: req.trigger.clone(),
        cause_seq: req.target_seq,
        clock_at_ms: at,
        calendar_offset_minutes: offset,
        story_date: date(at, offset)?,
        delta_ms: 0,
        days_passed: 0,
        jump_days: 0,
        place: String::new(),
        prev_place: String::new(),
        speakers,
        audience: people,
        user,
        recent_messages: vec![],
        reply_text: String::new(),
        reply_added_text: String::new(),
        vars: replay.state,
        seed: None,
    };
    let mut recent = vec![];
    let mut places = vec![];
    s::walk(tx, id, Some(channel), &sight.viewers, (1, upto.unwrap_or(i64::MAX)), true, |e| {
        if sight.sees(&e) {
            if let Some(p) = &e.place {
                if places.len() < 2 {
                    places.push(p.clone());
                }
            }
            if recent.len() < 20 {
                match projected(&e) {
                    Some(p) => {
                        recent.push((e.seq, s::payload_hash(&json!([p.swipe_index, p.body, p.meta_json]))));
                        ctx.push_recent(&tavern::event_text(&p.body));
                    }
                    None => {
                        recent.push((e.seq, version(tx, &e)?));
                        ctx.push_recent(&tavern::event_text(&e.body));
                    }
                }
            }
        }
        Ok(recent.len() < 20 || places.len() < 2)
    })?;
    ctx.recent_messages.reverse();
    ctx.place = places.first().cloned().unwrap_or_default();
    ctx.prev_place = places.get(1).cloned().unwrap_or_default();
    let next_seq = s::next_seq(tx, id)?;
    let fingerprint = ScriptExecutionFingerprint(s::payload_hash(&json!([
        id,
        paused,
        req.hook,
        req.trigger,
        clock.driver,
        clock.stored_clock_at_ms,
        clock.anchor_real_at_ms,
        clock.paused,
        clock.story_cap_hours,
        sample_real_at_ms,
        at,
        offset,
        order,
        vars_hash,
        credited_days_digest,
        channel,
        sight.viewers,
        story.persona_id,
        ctx.speakers,
        ctx.audience,
        ctx.place,
        ctx.prev_place,
        recent,
        matches!(req.hook, ScriptHook::PlaceChanged | ScriptHook::VariablesChanged | ScriptHook::AfterReply).then_some(next_seq),
        target
    ])));
    Ok(Snapshot {
        watchers,
        daily,
        credited: replay.credited_days,
        next_seq,
        ctx,
        scripts,
        paused,
        fingerprint,
        persona: story.persona_id,
        audience,
    })
}

// Only owned snapshots cross this boundary. A worker cannot retain a SQLite transaction.
impl Snapshot {
    async fn prepare<T: Send + 'static>(
        mut self,
        run: impl FnOnce(&mut Self, &mut EffectBundle) -> s::Result<T> + Send + 'static,
    ) -> s::Result<(Self, EffectBundle, T)> {
        tokio::task::spawn_blocking(move || {
            let mut effects = EffectBundle::default();
            let output = run(&mut self, &mut effects)?;
            Ok((self, effects, output))
        })
        .await
        .map_err(|_| s::StoryCoreError::Domain("SCRIPT_WORKER_FAILED"))?
    }

    async fn evaluate(self, preview: bool) -> s::Result<UserScriptExecutionV1> {
        let (_, _, report) = self
            .prepare(move |snap, _| Ok(evaluate_group(&snap.ctx, &snap.scripts, snap.paused, preview, &BTreeMap::new())))
            .await?;
        Ok(report)
    }
}

fn evaluate_group(ctx: &ScriptContext, scripts: &[s::StoryScript], paused: bool, preview: bool, jumps: &BTreeMap<String, i32>) -> UserScriptExecutionV1 {
    let start = Instant::now();
    let mut hook = HookExecution::new(ctx);
    let mut results = vec![];
    let mut prompt_preview = String::new();
    for item in scripts {
        let mut result = ScriptResultV1 {
            script_id: item.id.clone(),
            status: ScriptRunStatus::Skipped,
            reason: None,
            effects: vec![],
            duration_ms: 0,
            prompt_bytes: 0,
        };
        if !preview && (paused || !item.enabled) {
            result.reason = Some(if paused { "paused" } else { "disabled" }.into());
        } else if !preview && !item.approved {
            result.status = ScriptRunStatus::Unapproved;
            result.reason = Some("unapproved".into());
        } else {
            let run = match jumps.get(&item.data.logical_id) {
                Some(n) => hook.run_for_jump(&item.data, *n),
                None => hook.run(&item.data),
            };
            result.status = run.status;
            result.reason = run.reason.map(Into::into);
            result.effects = run.effects;
            result.duration_ms = run.duration_ms;
            result.prompt_bytes = run.prompt_bytes as u32;
            for effect in &result.effects {
                if let ScriptEffect::Prompt { text } = effect {
                    prompt_preview.push_str(text)
                }
            }
        }
        results.push(result);
    }
    let variables = hook
        .vars
        .values
        .keys()
        .filter_map(|key| {
            let before = ctx.vars.get(key);
            let after = hook.vars.get(key);
            (before != after).then(|| ScriptVariableDiffV1 {
                key: key.clone(),
                before,
                after,
            })
        })
        .collect();
    UserScriptExecutionV1 {
        results,
        variables,
        prompt_bytes: prompt_preview.len() as u32,
        estimated_tokens: if prompt_preview.is_empty() {
            0
        } else {
            provider_core::TokenCounter::new("", "").count(&prompt_preview)
        },
        prompt_preview,
        duration_ms: start.elapsed().as_millis() as u32,
    }
}

/// The same ordered journal can be attached to a standalone event or an S4 swipe.
#[derive(Default)]
pub(crate) struct EffectBundle {
    pub(crate) entries: Vec<Value>,
    runs: Vec<s::ScriptRun>,
    narrations: Vec<String>,
}

impl EffectBundle {
    fn record(&mut self, ctx: &ScriptContext, item: &s::StoryScript, result: &ScriptResultV1) {
        let mut ops = vec![];
        let mut changed_keys = vec![];
        for effect in &result.effects {
            match effect {
                ScriptEffect::Set { key, .. } | ScriptEffect::Add { key, .. } => {
                    ops.push(effect);
                    changed_keys.push(key.clone())
                }
                ScriptEffect::Narrate { text } => self.narrations.push(text.clone()),
                _ => {}
            }
        }
        if !ops.is_empty() || (ctx.hook == ScriptHook::DayChanged && result.status == ScriptRunStatus::Ok) {
            self.entries
                .push(json!({"logicalScriptId":item.data.logical_id,"triggerKey":ctx.trigger_key,"hook":ctx.hook,
                "scriptVersion":&item.current_sha256[..16],"seed":ctx.seed_for(&item.data.logical_id),"ops":ops}));
        }
        self.runs.push(s::ScriptRun {
            id: s::new_id(),
            script_id: item.id.clone(),
            logical_script_id: item.data.logical_id.clone(),
            script_version: item.updated_at,
            hook: ctx.hook,
            channel: ctx.channel.clone(),
            trigger_key: Some(ctx.trigger_key.clone()),
            cause_seq: ctx.cause_seq,
            status: result.status,
            duration_ms: i64::from(result.duration_ms),
            created_at: s::now_ms(),
            summary: s::ScriptRunSummary {
                changed_keys,
                effect_count: result.effects.len() as u32,
                error_code: result.reason.clone().filter(|_| result.status != ScriptRunStatus::Skipped),
                skip_code: result.reason.clone().filter(|_| result.status == ScriptRunStatus::Skipped),
            },
        });
    }

    fn group(&mut self, ctx: &mut ScriptContext, scripts: &[s::StoryScript], jumps: &BTreeMap<String, i32>) -> UserScriptExecutionV1 {
        let report = evaluate_group(ctx, scripts, false, false, jumps);
        for (item, result) in scripts.iter().zip(&report.results) {
            self.record(ctx, item, result);
            for op in result.effects.iter().filter_map(ScriptEffect::variable_change) {
                ctx.vars.apply_checked(&op, true);
            }
        }
        report
    }

    /// Select once from the original change set, before any watcher writes. A
    /// script cannot subscribe to the changes it produced itself.
    pub(crate) fn variables_changed(
        &mut self,
        ctx: &mut ScriptContext,
        watchers: &[s::StoryScript],
        changed: &BTreeSet<String>,
        sources: &BTreeSet<String>,
    ) -> UserScriptExecutionV1 {
        let selected: Vec<_> = watchers
            .iter()
            .filter(|i| {
                i.enabled
                    && i.approved
                    && !sources.contains(&i.data.logical_id)
                    && i.data.matches_channel(&ctx.channel)
                    && i.data.matches_hook(ScriptHook::VariablesChanged)
                    && i.data.watch_vars.iter().any(|key| changed.contains(key))
            })
            .cloned()
            .collect();
        let old = ctx.hook;
        ctx.hook = ScriptHook::VariablesChanged;
        let trigger = std::mem::take(&mut ctx.trigger_key);
        ctx.trigger_key = format!("variables:{trigger}");
        let report = self.group(ctx, &selected, &BTreeMap::new());
        ctx.trigger_key = trigger;
        ctx.hook = old;
        report
    }

    fn primary(
        &mut self,
        ctx: &mut ScriptContext,
        scripts: &[s::StoryScript],
        watchers: &[s::StoryScript],
        jumps: &BTreeMap<String, i32>,
    ) -> UserScriptExecutionV1 {
        let mut report = self.group(ctx, scripts, jumps);
        if !report.variables.is_empty() && !watchers.is_empty() {
            let changed = report.variables.iter().map(|v| v.key.clone()).collect();
            let sources = scripts
                .iter()
                .zip(&report.results)
                .filter(|(_, r)| r.effects.iter().any(|e| e.variable_change().is_some()))
                .map(|(i, _)| i.data.logical_id.clone())
                .collect();
            let chain = self.variables_changed(ctx, watchers, &changed, &sources);
            report.results.extend(chain.results);
            report.duration_ms += chain.duration_ms;
            for diff in chain.variables {
                if let Some(prev) = report.variables.iter_mut().find(|v| v.key == diff.key) {
                    prev.after = diff.after
                } else {
                    report.variables.push(diff)
                }
            }
            report.variables.retain(|v| v.before != v.after);
        }
        report
    }

    fn run(&mut self, snap: &mut Snapshot) -> UserScriptExecutionV1 {
        snap.scripts.retain(|i| !snap.paused && i.enabled && i.approved);
        self.primary(&mut snap.ctx, &snap.scripts, &snap.watchers, &BTreeMap::new())
    }

    fn commit(self, tx: &Tx<'_>, snap: &Snapshot, standalone: bool) -> s::Result<()> {
        let ctx = &snap.ctx;
        let private = s::is_private_channel(&ctx.channel);
        for run in self.runs {
            s::insert_script_run(tx, &ctx.story_id, &run, if private { &snap.audience } else { &[] })?;
        }
        let write = |channel: &str, kind: &str, body: String, meta: Value| {
            let meta = meta.to_string();
            s::validate_reserved_event_meta(channel, kind, &meta)?;
            s::append_event(
                tx,
                s::AppendEventInput {
                    story_id: ctx.story_id.clone(),
                    uid: None,
                    channel: channel.into(),
                    kind: kind.into(),
                    actor_id: if kind == "system" { None } else { snap.persona.clone() },
                    place: None,
                    body,
                    at_ms: Some(ctx.clock_at_ms),
                    audience_ids: snap.audience.clone(),
                    meta_json: Some(meta),
                },
            )
        };
        if standalone && !self.entries.is_empty() {
            let mut meta = json!({"varScope":"story_public","scriptEffects":self.entries});
            if private {
                meta["varScope"] = "audience".into();
                meta["varChannel"] = json!(ctx.channel);
            }
            write("notice:variables", variables::KIND, String::new(), meta)?;
        }
        for text in self.narrations {
            write(&ctx.channel, "system", text, json!({"scriptNarrate":true}))?;
        }
        Ok(())
    }
}

const STALE: s::StoryCoreError = s::StoryCoreError::Domain("STALE_SCRIPT_EXECUTION");

async fn optimistic<T: Send + 'static, P: Send + 'static>(
    store: &StoryStore,
    req: Request,
    evaluate: impl Fn(&mut Snapshot, &mut EffectBundle) -> s::Result<P> + Clone + Send + 'static,
    write: impl Fn(&Tx<'_>, &Snapshot, EffectBundle, P) -> s::Result<T> + Send + Sync + 'static,
) -> s::Result<T> {
    let write = std::sync::Arc::new(write);
    for _ in 0..2 {
        let read = req.clone();
        let (snap, sample) = store
            .db
            .execute_read(move |tx| {
                let sample = s::now_ms();
                Ok((snapshot(tx, &read, sample)?, sample))
            })
            .await?;
        let (snap, effects, prepared) = snap.prepare(evaluate.clone()).await?;
        let check = req.clone();
        let write = write.clone();
        if let Some(value) = store
            .db
            .execute_write(move |tx| {
                if snapshot(tx, &check, sample)?.fingerprint != snap.fingerprint {
                    return Ok(None);
                }
                write(tx, &snap, effects, prepared).map(Some)
            })
            .await?
        {
            return Ok(value);
        }
    }
    Err(STALE)
}

pub(crate) async fn manual(store: &StoryStore, input: UserScriptRunManualInputV1) -> s::Result<UserScriptExecutionV1> {
    let fence = fence(Some(input.expected_visibility_epoch), Some(input.expected_restore_generation)).map_err(|_| s::INVALID)?;
    optimistic(
        store,
        Request {
            story: input.story_id,
            channel: input.channel,
            script: Some(input.script_id),
            hook: ScriptHook::Manual,
            trigger: format!("manual:{}", s::new_id()),
            fence,
            target_seq: None,
        },
        |snap, effects| {
            if snap.paused || snap.scripts.iter().any(|i| !i.approved || !i.enabled) {
                return Err(s::StoryCoreError::Domain("SCRIPT_NOT_APPROVED"));
            }
            Ok(effects.run(snap))
        },
        |tx, snap, effects, report| {
            if report.results.first().is_some_and(|r| r.status == ScriptRunStatus::Ok) {
                effects.commit(tx, snap, true)?;
            }
            Ok(report)
        },
    )
    .await
}

pub(crate) async fn test_run(store: &StoryStore, input: UserScriptTestRunInputV1) -> s::Result<UserScriptExecutionV1> {
    let fence = fence(input.expected_visibility_epoch, input.expected_restore_generation).map_err(|_| s::INVALID)?;
    let req = Request {
        story: input.story_id,
        channel: input.channel.unwrap_or_else(|| "scene".into()),
        script: if input.data.is_some() { None } else { input.script_id.clone() },
        hook: input.hook,
        trigger: "preview".into(),
        fence,
        target_seq: None,
    };
    let mut snap = store.db.execute_read(move |tx| snapshot(tx, &req, s::now_ms())).await?;
    if let Some(data) = input.data {
        data.validate().map_err(|_| s::INVALID)?;
        if !data.matches_channel(&snap.ctx.channel) || !data.matches_hook(input.hook) {
            return Err(s::INVALID);
        }
        snap.scripts = vec![s::StoryScript {
            id: input.script_id.unwrap_or_else(|| "preview".into()),
            name: String::new(),
            enabled: true,
            sort_order: 0,
            order_key: String::new(),
            current_sha256: data.approval_sha256(),
            data,
            approved: false,
            created_at: 0,
            updated_at: 0,
        }];
    }
    let ctx = &mut snap.ctx;
    if let Some(clock) = input.clock_at_ms {
        ctx.clock_at_ms = clock.parse().map_err(|_| s::INVALID)?;
        ctx.story_date = date(ctx.clock_at_ms, ctx.calendar_offset_minutes)?;
    }
    if let Some(place) = input.place {
        ctx.place = place;
    }
    if let Some(vars) = input.vars {
        for (key, value) in vars {
            ctx.vars.apply_checked(&tavern::Change::set(&key, value), true).ok_or(s::INVALID)?;
        }
    }
    if input.hook == ScriptHook::AfterReply {
        ctx.reply_text = input.reply_text.unwrap_or_default();
        ctx.reply_added_text = ctx.reply_text.clone();
    }
    if input.seed.as_ref().is_some_and(|s| s.len() > 16384) || ctx.place.len() > 16384 {
        return Err(s::INVALID);
    }
    ctx.seed = input.seed;
    snap.evaluate(true).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn script_fingerprint_pins_clock_and_notices_credit_only_history_edits() {
        let dir = tempfile::tempdir().unwrap();
        let store = StoryStore::open_file(dir.path()).unwrap();
        store
            .db
            .execute_write(|tx| {
                tx.execute_batch(
                    "INSERT INTO story(id,title,clock_driver,clock_anchor_real_at,clock_at,created_at,updated_at) VALUES('s','Test','realtime',100,0,0,0)",
                )?;
                let req = Request {
                    story: "s".into(),
                    script: None,
                    channel: "scene".into(),
                    hook: ScriptHook::Manual,
                    trigger: "k".into(),
                    fence: s::VisibilityFence::capture(tx)?,
                    target_seq: None,
                };
                let read = || snapshot(tx, &req, 1100);
                let start = read()?;
                assert_eq!(start.ctx.clock_at_ms, 1000);
                assert!(start.fingerprint == read()?.fingerprint);
                let meta = json!({"varScope":"story_public","scriptEffects":[{"logicalScriptId":"id","triggerKey":"day:2026-12-28","ops":[]} ]});
                let e = s::append_event(
                    tx,
                    s::AppendEventInput {
                        story_id: "s".into(),
                        uid: None,
                        channel: "notice:variables".into(),
                        kind: "variables".into(),
                        actor_id: None,
                        body: String::new(),
                        at_ms: None,
                        audience_ids: vec![],
                        place: None,
                        meta_json: Some(meta.to_string()),
                    },
                )?;
                let credit = read()?;
                assert!(start.fingerprint != credit.fingerprint);
                assert_eq!(credit.ctx.vars.values, start.ctx.vars.values);
                s::mutate_event(
                    tx,
                    &memory_core::MemoryMutationHook,
                    "s",
                    e.seq,
                    s::EventMutation::EditMeta(r#"{"varScope":"story_public","scriptEffects":[]}"#.into()),
                )?;
                assert!(read()?.fingerprint == start.fingerprint);
                s::set_story_scripts_paused(tx, "s", true)?;
                assert!(read()?.fingerprint != start.fingerprint);
                Ok(())
            })
            .await
            .unwrap();
    }
}
