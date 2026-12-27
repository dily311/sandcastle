use super::*;

pub(crate) async fn before_send(store: &StoryStore, input: UserScriptBeforeSendInputV1) -> s::Result<UserScriptBeforeSendResultV1> {
    let fence = fence(Some(input.expected_visibility_epoch), Some(input.expected_restore_generation)).map_err(|_| s::INVALID)?;
    let req = Request {
        story: input.story_id,
        channel: input.channel,
        script: None,
        hook: ScriptHook::BeforeSend,
        trigger: format!("before_send:{}", s::new_id()),
        fence,
        target_seq: None,
    };
    let mut snap = store.db.execute_read(move |tx| snapshot(tx, &req, s::now_ms())).await?;
    snap.ctx.reply_text = input.body;
    let results = evaluate(&snap, false).results;
    let mut draft = None;
    let mut cancel = None;
    let mut notices = Vec::new();
    for effect in results.iter().flat_map(|r| &r.effects) {
        match effect {
            ScriptEffect::Draft { text, literal: true } => draft = Some(text.clone()),
            ScriptEffect::CancelSend { reason } => {
                cancel.get_or_insert_with(|| reason.clone());
            }
            ScriptEffect::Notice { text } => notices.push(text.clone()),
            _ => return Err(s::INVALID),
        }
    }
    let decision = if cancel.is_some() {
        draft = None;
        BeforeSendDecisionV1::CancelSend
    } else if draft.is_some() {
        BeforeSendDecisionV1::Draft
    } else {
        BeforeSendDecisionV1::Allow
    };
    Ok(UserScriptBeforeSendResultV1 {
        decision,
        literal_draft: draft.is_some(),
        draft_text: draft,
        cancel_reason: cancel,
        notices,
        results,
    })
}

#[derive(Clone)]
struct Creation {
    input: s::CreateStoryInput,
    scripts: Vec<(String, InitialStoryScriptInputV1)>,
    request: Request,
}
impl Creation {
    fn stage(&self, tx: &Tx<'_>, sample: i64) -> s::Result<Snapshot> {
        let story = s::create_story_at(tx, self.input.clone(), sample)?;
        for (id, item) in &self.scripts {
            let input = s::StoryScriptInput {
                id: None,
                name: item.name.clone(),
                enabled: item.enabled,
                sort_order: item.sort_order,
                data: item.data.clone(),
            };
            s::insert_initial_script(tx, &story.id, input, id.clone(), sample)?;
            if let Some(hash) = &item.approved_sha256 {
                s::set_script_approval(tx, &story.id, id, true, hash)?;
            }
        }
        snapshot(tx, &self.request, sample)
    }
}

pub(crate) async fn create(store: &StoryStore, mut input: s::CreateStoryInput, scripts: Vec<InitialStoryScriptInputV1>) -> s::Result<s::StoryRecord> {
    if scripts.is_empty() {
        return store.db.execute_write(move |tx| s::create_story(tx, input)).await;
    }
    let story = input.id.get_or_insert_with(s::new_id).clone();
    let creation = Creation {
        input,
        scripts: scripts.into_iter().map(|item| (s::new_id(), item)).collect(),
        request: Request {
            trigger: format!("story_created:{story}"),
            story,
            channel: "scene".into(),
            hook: ScriptHook::StoryCreated,
            script: None,
            target_seq: None,
            fence: Default::default(),
        },
    };
    for _ in 0..2 {
        let read = creation.clone();
        // Project the real cast, panel scope and approval ordering, without publishing a story.
        let (mut snap, sample) = store
            .db
            .execute_read(move |tx| {
                let sample = s::now_ms();
                tx.execute_batch("SAVEPOINT new_story")?;
                let snap = read.stage(tx, sample)?;
                tx.execute_batch("ROLLBACK TO new_story; RELEASE new_story")?;
                Ok((snap, sample))
            })
            .await?;
        let mut effects = EffectBundle::default();
        if snap.scripts.iter().any(|item| item.enabled && item.approved) && !snap.paused {
            effects.run(&mut snap);
        }
        let write = creation.clone();
        let result = store
            .db
            .execute_write(move |tx| {
                if write.stage(tx, sample)?.fingerprint != snap.fingerprint {
                    return Err(STALE);
                }
                effects.commit(tx, &snap, true)?;
                s::story(tx, &snap.ctx.story_id)
            })
            .await;
        if !matches!(result, Err(s::StoryCoreError::Domain("STALE_SCRIPT_EXECUTION"))) {
            return result;
        }
    }
    Err(STALE)
}

pub(crate) async fn set_variables(
    store: &StoryStore,
    story: String,
    channel: String,
    values: serde_json::Map<String, Value>,
    tainted: Vec<String>,
    fence: s::VisibilityFence,
) -> s::Result<StoryVariablesV1> {
    let req = Request {
        story,
        channel,
        script: None,
        hook: ScriptHook::VariablesChanged,
        trigger: format!("set:{}", s::new_id()),
        fence,
        target_seq: None,
    };
    let proposed = values.clone();
    optimistic(
        store,
        req,
        move |snap, effects| {
            let mut changed = BTreeSet::new();
            for (key, value) in &proposed {
                if let Some(applied) = snap.ctx.vars.apply_checked(&tavern::Change::set(key, value.clone()), true) {
                    if applied.from.as_ref() != Some(&applied.to) {
                        changed.insert(key.clone());
                    }
                }
            }
            snap.ctx.cause_seq = Some(snap.next_seq);
            effects.variables_changed(&mut snap.ctx, &snap.watchers, &changed, &BTreeSet::new());
            Ok(())
        },
        move |tx, snap, effects, ()| {
            let (story, channel) = (&snap.ctx.story_id, &snap.ctx.channel);
            variables::set_with_effects(tx, story, values.clone(), channel, &tainted, &effects.entries)?;
            effects.commit(tx, snap, false)?;
            let viewers = readers(tx, story, channel)?;
            view(tx, story, None, scope_of(channel, &viewers))
        },
    )
    .await
}

/// Only a confirmed append may supply a cause sequence. Preview and routine
/// reads bypass this path entirely.
pub(crate) async fn place_event<T: Send + 'static>(
    store: &StoryStore,
    story: String,
    channel: String,
    place: Option<String>,
    fence: s::VisibilityFence,
    append: impl Fn(&Tx<'_>) -> s::Result<T> + Send + Sync + 'static,
) -> s::Result<T> {
    let Some(place) = place.filter(|_| script_core::is_script_channel(&channel)) else {
        return store
            .db
            .execute_write(move |tx| {
                fence.check(tx)?;
                append(tx)
            })
            .await;
    };
    let req = Request {
        story,
        channel,
        script: None,
        hook: ScriptHook::PlaceChanged,
        trigger: s::payload_hash(&json!(place)),
        fence,
        target_seq: None,
    };
    optimistic(
        store,
        req,
        move |snap, effects| {
            if place != snap.ctx.place {
                snap.ctx.prev_place = std::mem::replace(&mut snap.ctx.place, place.clone());
                snap.ctx.cause_seq = Some(snap.next_seq);
                snap.ctx.trigger_key = format!("place:{}:{}", snap.next_seq, snap.ctx.trigger_key);
                effects.run(snap);
            }
            Ok(())
        },
        move |tx, snap, effects, ()| {
            let value = append(tx)?;
            effects.commit(tx, snap, true)?;
            Ok(value)
        },
    )
    .await
}
