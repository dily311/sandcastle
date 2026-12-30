//! A held reply was paid for. Accepting it reuses its receipt and never bills again.
use super::*;
use crate::{
    ipc::HeldDraftActionV1 as Action,
    script_runtime::{self as scripts, Projection, ReplyInput, ReplyKind, TargetEventBinding},
};
use actions::{check_target, continue_reply, keep_making, save_recall};

const NOT_FOUND: s::StoryCoreError = Domain("HELD_DRAFT_NOT_FOUND");
const TARGET_UNAVAILABLE: s::StoryCoreError = Domain("TARGET_UNAVAILABLE");
const SWIPE_CHANGED: s::StoryCoreError = Domain("SWIPE_CHANGED");

fn authorized(tx: &Tx<'_>, d: &s::HeldDraft) -> s::Result<()> {
    if !s::persona_may_see(s::active_persona(tx, &d.story_id)?.as_deref(), &d.channel, &d.audience_ids) {
        return Err(NOT_FOUND);
    }
    s::authorize_visibility_scope(tx, &d.story_id, Some(&d.channel), None).map_err(|_| NOT_FOUND)?;
    Ok(())
}

pub(crate) fn binding_of(d: &s::HeldDraft) -> s::Result<Option<TargetEventBinding>> {
    d.target_binding_json
        .as_deref()
        .map(|j| serde_json::from_str(j).map_err(|_| s::INVALID))
        .transpose()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    NewReply,
    Swipe,
    Continue,
    SwitchAndContinue,
}

fn placement(d: &s::HeldDraft, action: Action) -> s::Result<Option<Placement>> {
    Ok(Some(match (d.action_mode.as_str(), action) {
        (_, Action::Discard) => return Ok(None),
        ("reply", Action::CommitAnyway) | (_, Action::CommitAsNewReply) => Placement::NewReply,
        ("regenerate", Action::CommitAnyway) => Placement::Swipe,
        ("continue", Action::CommitAnyway) => Placement::Continue,
        ("continue", Action::SwitchToOriginalSwipeAndContinue) => Placement::SwitchAndContinue,
        _ => return Err(s::INVALID),
    }))
}

/// The people a held reply was written for, as a generation request.
fn spec_of(d: &s::HeldDraft) -> GenerateTaskSpecV1 {
    GenerateTaskSpecV1 {
        request_id: format!("held:{}", d.id),
        story_id: d.story_id.clone(),
        channel: d.channel.clone(),
        profile_id: String::new(),
        model_override: None,
        speaker_ids: d.actor_id.iter().cloned().collect(),
        audience_ids: d.audience_ids.clone(),
        user_message_literal: false,
        user_message_body: None,
        user_actor_id: None,
        place: d.context().place,
        group_secret_filter: false,
        temperature_milli: None,
        thinking_level: None,
        narrator: None,
        attachments: vec![],
        expected_visibility_epoch: None,
        expected_restore_generation: None,
        user_message_request_id: None,
        retry_of_attempt_id: None,
        acknowledge_unresolved_dispatch: None,
    }
}

fn viewers_of(d: &s::HeldDraft) -> Vec<String> {
    let mut viewers = d.audience_ids.clone();
    viewers.extend(d.actor_id.clone());
    viewers.sort();
    viewers.dedup();
    viewers
}

fn joined(d: &s::HeldDraft, body: &str) -> s::Result<String> {
    joined_reply(body, &d.content, d.consumed_prev_prefix_bytes)
}

/// Reads what the scripts would see, and with `SwitchAndContinue` as if the original try showed.
fn plan(tx: &Tx<'_>, id: &str, action: Action, fence: s::VisibilityFence) -> s::Result<(s::HeldDraft, Option<ReplyInput>)> {
    fence.check(tx)?;
    let d = s::held_draft(tx, id)?;
    authorized(tx, &d)?;
    if d.status != "pending" {
        return Err(Domain("HELD_DRAFT_ALREADY_RESOLVED"));
    }
    let Some(placement) = placement(&d, action)? else { return Ok((d, None)) };
    let binding = binding_of(&d)?;
    let mut projection = None;
    let (kind, reply_text) = match (placement, &binding) {
        (Placement::NewReply, _) => (ReplyKind::New(format!("draft:{}", d.id)), d.content.clone()),
        (Placement::Swipe, Some(b)) => (ReplyKind::Swipe(b.target_seq), d.content.clone()),
        (Placement::Continue, Some(b)) => {
            let cur = s::winner(tx, &d.story_id, b.target_seq)?;
            (ReplyKind::Continue(b.target_seq), joined(&d, &cur.body)?)
        }
        (Placement::SwitchAndContinue, Some(b)) => {
            let original: Projection = scripts::original_swipe(tx, &d.story_id, b)?;
            let text = joined(&d, &original.body)?;
            projection = Some(original);
            (ReplyKind::Continue(b.target_seq), text)
        }
        _ => return Err(s::INVALID),
    };
    let input = ReplyInput {
        spec: spec_of(&d),
        viewers: viewers_of(&d),
        kind,
        reply_text,
        added_text: d.content.clone(),
        trim_prev_bytes: d.consumed_prev_prefix_bytes,
        bridge_effects: Making::of(&d.meta_json).bridge_effects,
        projection,
    };
    Ok((d, Some(input)))
}

pub(crate) async fn resolve(store: &StoryStore, id: String, action: Action, fence: s::VisibilityFence) -> s::Result<(s::HeldDraft, Option<s::EventRecord>)> {
    let read = id.clone();
    let (draft, input) = store.db.execute_read(move |tx| plan(tx, &read, action, fence)).await?;
    let reply_scripts = match input {
        Some(input) => scripts::after_reply(store, input).await,
        None => None,
    };
    let placement = placement(&draft, action)?;
    let hook = store.hook.clone();
    let playing = store.settings.get().game_enabled;
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            authorized(tx, &s::held_draft(tx, &id)?)?;
            let mut current = false;
            let decide = |current: &mut bool| *current = reply_scripts.as_ref().is_some_and(|r| r.current(tx));
            let hook = hook.as_ref();
            let mut scene_kept = false;
            let (draft, event) = s::resolve_held_draft_with(tx, &id, placement.is_some(), |d, dispatches| {
                let mut dispatch_notice = |before: Option<&str>| {
                    let after = before.map(|body| joined(d, body)).transpose()?;
                    match scene_content(tx, &d.story_id, before, after.as_deref().unwrap_or(&d.content), &d.content, dispatches)? {
                        SceneContent::Empty => Err(Domain(UNANSWERED)),
                        SceneContent::DispatchOnly(text) => Ok(Some(text)),
                        SceneContent::Readable => {
                            scene_kept = true;
                            Ok(None)
                        }
                    }
                };
                s::validate_reserved_event_meta(&d.channel, "assistant", &d.meta_json)?;
                let binding = binding_of(d)?;
                let skipped = crate::variables::skips(tx, &d.story_id, playing)?;
                let making = || {
                    let mut making = Making::of(&d.meta_json);
                    making.game_var_skipped |= skipped;
                    making
                };
                let target = |b: &TargetEventBinding| {
                    check_target(tx, &d.story_id, &d.channel, &d.audience_ids, b.target_seq).map_err(|e| match e {
                        Domain(_) => TARGET_UNAVAILABLE,
                        other => other,
                    })
                };
                match (placement.ok_or(s::INVALID)?, binding) {
                    (Placement::NewReply, _) => {
                        let mut new = d.as_new_event();
                        if let Some(text) = dispatch_notice(None)? {
                            new.body = text.into();
                        }
                        if skipped {
                            new.meta_json = crate::variables::mark_skipped(new.meta_json)?;
                        }
                        decide(&mut current);
                        let ev = s::append_event(tx, new)?;
                        hook.note_committed(tx, &ev)?;
                        Ok((ev, true))
                    }
                    (Placement::Swipe, Some(b)) => {
                        let (_, cur) = target(&b)?;
                        if dispatch_notice(None)?.is_some() {
                            return Ok((cur, false));
                        }
                        decide(&mut current);
                        let (ev, _) = s::append_swipe(tx, hook, &d.story_id, b.target_seq, d.content.clone())?;
                        let ev = keep_making(tx, hook, ev, making(), false)?;
                        let ev = save_recall(tx, hook, ev, memory_core::recall::used_for_held(tx, d)?, false)?;
                        Ok((ev, false))
                    }
                    (Placement::Continue, Some(b)) => {
                        let (now, cur) = target(&b)?;
                        if now.active_swipe_index != b.active_swipe_index || now.semantic_hash != b.semantic_hash {
                            return Err(SWIPE_CHANGED);
                        }
                        if dispatch_notice(Some(&cur.body))?.is_some() {
                            return Ok((cur, false));
                        }
                        decide(&mut current);
                        continue_held(tx, hook, d, &cur, making())
                    }
                    (Placement::SwitchAndContinue, Some(b)) => {
                        let (now, cur) = target(&b)?;
                        let original = scripts::original_swipe(tx, &d.story_id, &b)?;
                        if dispatch_notice(Some(&original.body))?.is_some() {
                            return Ok((cur, false));
                        }
                        if now.active_swipe_index != original.swipe_index {
                            s::mutate_event(tx, hook, &d.story_id, b.target_seq, s::EventMutation::SelectSwipe(original.swipe_index))?;
                        }
                        decide(&mut current);
                        let cur = s::winner(tx, &d.story_id, b.target_seq)?;
                        continue_held(tx, hook, d, &cur, making())
                    }
                    _ => Err(s::INVALID),
                }
            })?;
            if let Some(ev) = &event {
                s::settle_generation_claim(tx, &draft.id, "committed")?;
                if let Some(reply_scripts) = reply_scripts.filter(|_| scene_kept) {
                    reply_scripts.apply(tx, current, hook, &ev.story_id, ev.seq)?;
                }
            }
            let event = event.map(|e| s::winner(tx, &e.story_id, e.seq)).transpose()?;
            Ok((draft, event))
        })
        .await
}

fn continue_held(tx: &Tx<'_>, hook: &dyn s::EventMutationHook, d: &s::HeldDraft, cur: &s::EventRecord, making: Making) -> s::Result<(s::EventRecord, bool)> {
    let (ev, _) = continue_reply(tx, hook, &d.story_id, cur, &d.content, d.consumed_prev_prefix_bytes)?;
    let ev = keep_making(tx, hook, ev, making, true)?;
    let ev = save_recall(tx, hook, ev, memory_core::recall::used_for_held(tx, d)?, true)?;
    Ok((ev, false))
}
