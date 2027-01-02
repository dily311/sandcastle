//! Now and then someone may write first. It is asked here and not on the screen, whose clock stands still in the background.

use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc,
};

use provider_core as p;
use story_core::{self as s, schedule as q, StoryTransaction as Tx};
use task_core::TaskManager;

use crate::{
    generation::proactive,
    ipc::phase5_contract::{EvaluateProactiveInputV1, ProactiveEvalModeV1, ScheduledEventKindV1},
    media,
    story_store::StoryStore,
};

const EVERY_MS: i64 = 10 * 60_000;
static LOOKED_AT: AtomicI64 = AtomicI64::new(0);

pub fn wait_from_now() {
    LOOKED_AT.store(s::now_ms(), Ordering::Release);
}
/// By the clock on the wall, because sleeping stops while the device does.
pub async fn look_when_due(store: StoryStore, mgr: Arc<TaskManager>) {
    let (last, now) = (LOOKED_AT.load(Ordering::Acquire), s::now_ms());
    if now - last >= EVERY_MS && LOOKED_AT.compare_exchange(last, now, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        look(store, mgr).await;
    }
}
/// Whether first messages, or answers that were put off, may still come anywhere.
pub fn is_wanted(tx: &Tx<'_>) -> s::Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM proactive_policies p JOIN story ON story.id=p.story_id WHERE p.enabled AND deleted_at IS NULL AND purged=0)",
        [],
        |r| r.get(0),
    )?)
}

/// The story that was worked on last, and every phone, where first messages are allowed.
fn allowed(tx: &Tx<'_>) -> s::Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "WITH live AS (SELECT id,updated_at,coalesce(meta_json->>'$.daily',0)=1 daily FROM story WHERE deleted_at IS NULL AND purged=0)
         SELECT id FROM live JOIN proactive_policies p ON p.story_id=id
         WHERE p.enabled AND (daily OR id=(SELECT id FROM live WHERE NOT daily ORDER BY updated_at DESC,id LIMIT 1)) ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<s::rusqlite::Result<_>>()?)
}

pub async fn look(store: StoryStore, mgr: Arc<TaskManager>) {
    let Ok(stories) = store.db.execute_read(allowed).await else {
        return;
    };
    for story in stories {
        // Nobody asked for it, so its failure is nobody's concern. The task list keeps what went wrong.
        let _ = ask(&store, &mgr, story, s::VisibilityFence::default()).await;
    }
}

struct Plan {
    persona: String,
    profile: String,
    model: String,
    people: Vec<String>,
    /// Those without a week who were never tried. A failure is not paid for again and again.
    untried: Vec<String>,
}
fn plan(tx: &Tx<'_>, store: &StoryStore, id: &str) -> s::Result<Option<Plan>> {
    let story = s::story(tx, id)?;
    let meta: serde_json::Value = serde_json::from_str(&story.meta_json).unwrap_or_default();
    let listed = |list: &serde_json::Value, who: &str| list.as_array().is_some_and(|all| all.iter().any(|x| x == who));
    let profiles = p::list_profiles(tx, store.secrets.as_ref()).map_err(crate::ipc::phase1_commands::provider_error)?;
    let find = |id: Option<&str>| profiles.iter().find(|x| Some(x.id.as_str()) == id);
    let own = find(meta["generation"]["profileId"].as_str());
    let profile = own.or_else(|| find(store.settings.get().default_profile_id.as_deref())).or(profiles.first());
    let (Some(persona), Some(profile), true) = (story.persona_id, profile, q::policy(tx, id)?.0.enabled) else {
        return Ok(None);
    };
    let model = own
        .and(meta["generation"]["model"].as_str())
        .filter(|m| !m.is_empty())
        .unwrap_or(&profile.default_model);
    let cast = s::list_cast(tx, id)?.into_iter().filter(|c| c.kind != "persona");
    let people: Vec<String> = cast.map(|c| c.person_id).filter(|who| !listed(&meta["contacts"]["hidden"], who)).collect();
    let mut untried = vec![];
    for who in &people {
        if !listed(&meta["routinesAsked"], who) && q::list_routines(tx, id, Some(who))?.is_empty() {
            untried.push(who.clone());
        }
    }
    Ok(Some(Plan {
        persona,
        profile: profile.id.clone(),
        model: model.to_owned(),
        people,
        untried,
    }))
}

/// Gives everyone a week once, then lets one person write if the rules allow it. Tells why a week could not be written.
/// Nothing is paid for once who may see what changed since `fence` was taken.
pub async fn ask(store: &StoryStore, mgr: &Arc<TaskManager>, story: String, fence: s::VisibilityFence) -> s::Result<()> {
    let _one_at_a_time = store.coordinator.lock(&format!("outreach:{story}")).await;
    let (id, own) = (story.clone(), store.clone());
    let Some((plan, fence)) = store
        .db
        .execute_read(move |tx| {
            let fence = fence.pinned(tx)?;
            Ok(plan(tx, &own, &id)?.map(|plan| (plan, fence)))
        })
        .await?
    else {
        return Ok(());
    };
    let weeks = give_weeks(store, &story, &plan, fence).await;
    for actor in &plan.people {
        let (id, persona, who) = (story.clone(), plan.persona.clone(), actor.clone());
        let room = store
            .db
            .execute_read(move |tx| {
                fence.check(tx)?;
                if s::active_persona(tx, &id)?.as_deref() != Some(persona.as_str()) {
                    return Err(s::STALE_VISIBILITY_EPOCH);
                }
                let rooms = s::list_threads(tx, &id, &persona)?;
                Ok(rooms.into_iter().map(|x| x.input).find(|x| x.kind == "dm" && x.participants.contains(&who)))
            })
            .await?;
        // Only those who already exchanged numbers.
        let Some(room) = room else { continue };
        let input = EvaluateProactiveInputV1 {
            story_id: story.clone(),
            mode: ProactiveEvalModeV1::EvaluateProactive,
            channel: Some(room.channel),
            actor_id: Some(actor.clone()),
            audience_ids: vec![plan.persona.clone(), actor.clone()],
            profile_id: Some(plan.profile.clone()),
            model_override: Some(plan.model.clone()),
            kind: Some(ScheduledEventKindV1::ProactiveDm),
            now_real_ms: None,
            deterministic_roll_milli: None,
        };
        match proactive::evaluate(store, mgr, input).await {
            Ok(found) if found.decision != "allowed_scheduled" => {}
            _ => break,
        }
    }
    weeks
}

async fn give_weeks(store: &StoryStore, story: &str, plan: &Plan, fence: s::VisibilityFence) -> s::Result<()> {
    for person in &plan.untried {
        let (id, who, profile) = (story.to_owned(), person.clone(), plan.profile.clone());
        store
            .db
            .execute_write(move |tx| {
                fence.check(tx)?;
                p::BudgetLedger::allow_unasked(tx, &profile).map_err(crate::ipc::phase1_commands::provider_error)?;
                let sql = "UPDATE story SET meta_json=json_set(meta_json,'$.routinesAsked',json_insert(coalesce(meta_json->'$.routinesAsked','[]'),'$[#]',?2)) WHERE id=?1";
                tx.execute(sql, [id, who])?;
                s::bump_revision(tx).map(drop)
            })
            .await?;
        let written = media::write_routine(store, story.to_owned(), person.clone(), plan.profile.clone(), Some(plan.model.clone()), fence).await;
        if matches!(written, Err(s::StoryCoreError::Domain("PROVIDER_UNREACHABLE"))) {
            let (id, who) = (story.to_owned(), person.clone());
            store
                .db
                .execute_write(move |tx| {
                    fence.check(tx)?;
                    let sql = "UPDATE story SET meta_json=json_set(meta_json,'$.routinesAsked',(SELECT json_group_array(value) FROM json_each(meta_json,'$.routinesAsked') WHERE value!=?2)) WHERE id=?1";
                    tx.execute(sql, [id, who])?;
                    s::bump_revision(tx).map(drop)
                })
                .await?;
        }
        written?;
    }
    Ok(())
}
