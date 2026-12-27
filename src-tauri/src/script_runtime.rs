//! The read and commit phases share snapshot(). Neither transaction runs user code.
use crate::{
    ipc::*,
    story_store::StoryStore,
    variables::{self, VisibilityScope},
};
use script_core::{HookExecution, Participant, ScriptContext, ScriptEffect, ScriptHook, ScriptRunStatus};
use serde_json::{json, Value};
use std::time::Instant;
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
fn version(tx: &Tx<'_>, e: &s::EventRecord) -> s::Result<String> {
    let (hash, parent): (Option<String>, Option<String>) = tx.query_row(
        "SELECT max(version_hash),parent_hash FROM event_version_ancestry WHERE story_id=? AND seq=? AND rev=?",
        (&e.owner_story_id, e.seq, e.rev),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let actual = s::event_version_hash(e, &s::sync_swipes(tx, &e.owner_story_id, e.seq)?, parent.as_deref())?;
    Ok(s::payload_hash(&json!([hash, actual])))
}
fn snapshot(tx: &Tx<'_>, req: &Request, sample_real_at_ms: i64) -> s::Result<Snapshot> {
    req.fence.check(tx)?;
    let id = &req.story;
    let channel = &req.channel;
    if !script_core::is_script_channel(channel) {
        return Err(s::INVALID);
    }
    let story = s::story(tx, id)?;
    let (paused, mut scripts) = s::list_story_scripts(tx, id)?;
    scripts.retain(|item| item.data.matches_channel(channel) && item.data.matches_hook(req.hook));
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
    if let Some(key) = &req.script {
        scripts.retain(|s| s.id == *key);
        if scripts.is_empty() {
            return Err(s::StoryCoreError::Domain("SCRIPT_NOT_FOUND"));
        }
    }
    let private = s::is_private_channel(channel);
    let audience = if private {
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
    let speakers = people.iter().filter(|p| Some(&p.id) != story.persona_id.as_ref()).cloned().collect();
    let user = people
        .iter()
        .find(|p| Some(&p.id) == story.persona_id.as_ref())
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let target = req
        .target_seq
        .map(|seq| {
            let e = s::authorize_event_access(tx, id, seq)?;
            if e.channel != *channel || e.kind != "assistant" || s::literal_draft(&e.meta_json) || e.deleted || e.purged || e.audience_ids != audience {
                return Err(s::INVALID);
            }
            let active = tx.query_row(
                "SELECT coalesce(max(swipe_index),0) FROM event_swipes WHERE story_id=? AND seq=? AND is_active=1",
                (&e.owner_story_id, seq),
                |r| r.get::<_, i64>(0),
            )?;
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
    let replay = variables::replay_for_viewers(tx, id, &panels, scope, req.target_seq)?;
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
    s::walk(tx, id, Some(channel), &sight.viewers, (1, req.target_seq.unwrap_or(i64::MAX)), true, |e| {
        if sight.sees(&e) {
            if let Some(p) = &e.place {
                if places.len() < 2 {
                    places.push(p.clone());
                }
            }
            if recent.len() < 20 {
                recent.push((e.seq, version(tx, &e)?));
                ctx.push_recent(&tavern::event_text(&e.body));
            }
        }
        Ok(recent.len() < 20 || places.len() < 2)
    })?;
    ctx.recent_messages.reverse();
    ctx.place = places.first().cloned().unwrap_or_default();
    ctx.prev_place = places.get(1).cloned().unwrap_or_default();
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
        target
    ])));
    Ok(Snapshot {
        ctx,
        scripts,
        paused,
        fingerprint,
        persona: story.persona_id,
        audience,
    })
}

fn evaluate(snap: &Snapshot, preview: bool) -> UserScriptExecutionV1 {
    let start = Instant::now();
    let mut hook = HookExecution::new(&snap.ctx);
    let mut results = vec![];
    let mut prompt_preview = String::new();
    for item in &snap.scripts {
        let mut result = ScriptResultV1 {
            script_id: item.id.clone(),
            status: ScriptRunStatus::Skipped,
            reason: None,
            effects: vec![],
            duration_ms: 0,
            prompt_bytes: 0,
        };
        if !preview && (snap.paused || !item.enabled) {
            result.reason = Some(if snap.paused { "paused" } else { "disabled" }.into());
        } else if !preview && !item.approved {
            result.status = ScriptRunStatus::Unapproved;
            result.reason = Some("unapproved".into());
        } else {
            let run = hook.run(&item.data);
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
            let before = snap.ctx.vars.get(key);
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

fn commit(tx: &Tx<'_>, snap: &Snapshot, report: &UserScriptExecutionV1) -> s::Result<()> {
    let ctx = &snap.ctx;
    let private = s::is_private_channel(&ctx.channel);
    let mut entries = vec![];
    let mut narrations = vec![];
    for (item, result) in snap.scripts.iter().zip(&report.results) {
        let mut ops = vec![];
        let mut changed_keys = vec![];
        for effect in &result.effects {
            match effect {
                ScriptEffect::Set { key, .. } | ScriptEffect::Add { key, .. } => {
                    ops.push(effect);
                    changed_keys.push(key.clone())
                }
                ScriptEffect::Narrate { text } => narrations.push(text),
                _ => {}
            }
        }
        if !ops.is_empty() || (ctx.hook == ScriptHook::DayChanged && result.status == ScriptRunStatus::Ok) {
            entries.push(json!({"logicalScriptId":item.data.logical_id,"triggerKey":ctx.trigger_key,"hook":ctx.hook,"scriptVersion":&item.current_sha256[..16],"seed":ctx.seed_for(&item.data.logical_id),"ops":ops}));
        }
        let run = s::ScriptRun {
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
        };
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
    if !entries.is_empty() {
        let mut meta = json!({"varScope":"story_public","scriptEffects":entries});
        if private {
            meta["varScope"] = "audience".into();
            meta["varChannel"] = json!(ctx.channel);
        }
        write("notice:variables", variables::KIND, String::new(), meta)?;
    }
    for text in narrations {
        write(&ctx.channel, "system", text.clone(), json!({"scriptNarrate":true}))?;
    }
    Ok(())
}

async fn run_scripts_optimistic(store: &StoryStore, req: Request) -> s::Result<UserScriptExecutionV1> {
    for attempt in 0..2 {
        let read = req.clone();
        let (snap, sample_real_at_ms) = store
            .db
            .execute_read(move |tx| {
                let sample = s::now_ms();
                Ok((snapshot(tx, &read, sample)?, sample))
            })
            .await?;
        if req.hook == ScriptHook::Manual && (snap.paused || snap.scripts.iter().any(|i| !i.approved || !i.enabled)) {
            return Err(s::StoryCoreError::Domain("SCRIPT_NOT_APPROVED"));
        }
        let report = evaluate(&snap, false);
        let check = req.clone();
        let committed = store
            .db
            .execute_write(move |tx| {
                if snapshot(tx, &check, sample_real_at_ms)?.fingerprint != snap.fingerprint {
                    return Ok(None);
                }
                // A failed manual call reports its diagnostics directly and leaves no rows.
                if check.hook != ScriptHook::Manual || report.results.iter().all(|r| r.status == ScriptRunStatus::Ok) {
                    commit(tx, &snap, &report)?;
                }
                Ok(Some(report))
            })
            .await?;
        if let Some(report) = committed {
            return Ok(report);
        }
        if attempt == 1 || req.hook == ScriptHook::AfterReply {
            break;
        }
    }
    Err(s::StoryCoreError::Domain("STALE_SCRIPT_EXECUTION"))
}

pub(crate) async fn manual(store: &StoryStore, input: UserScriptRunManualInputV1) -> s::Result<UserScriptExecutionV1> {
    let fence = fence(Some(input.expected_visibility_epoch), Some(input.expected_restore_generation)).map_err(|_| s::INVALID)?;
    run_scripts_optimistic(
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
    Ok(evaluate(&snap, true))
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
