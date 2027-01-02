//! Frozen v1 commands. Validate strings before admission to the story actor.
use crate::{
    ipc::{contract::IpcErrorV1, phase1_contract::*},
    lifecycle::AppLifecycleState,
    story_store::StoryStore,
    AppState,
};
use memory_core as m;
use provider_core as p;
use story_core as s;
use tauri::State;

pub(crate) fn error(code: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: code.into(),
        message: code.into(),
        retryable: matches!(code, "STORY_STORE_UNAVAILABLE" | "STORY_DB_QUEUE_FULL"),
    }
}
pub(crate) fn ready(state: &AppState) -> Result<&StoryStore, IpcErrorV1> {
    state
        .store
        .get()
        .filter(|_| matches!(state.lifecycle.current_state(), AppLifecycleState::Ready))
        .ok_or_else(|| error("STORY_STORE_UNAVAILABLE"))
}
pub(crate) fn track(state: &AppState, err: s::StoryCoreError) -> IpcErrorV1 {
    if matches!(err, s::StoryCoreError::ActorLost) {
        state.lifecycle.enter_degraded(err.code());
    }
    error(err.code())
}
pub(crate) fn provider_error(e: p::ProviderError) -> s::StoryCoreError {
    use p::ProviderError::*;
    s::StoryCoreError::Domain(match e {
        ModelUnpriced => "MODEL_UNPRICED",
        SecretMissing => "SECRET_MISSING",
        Auth => "PROVIDER_AUTH_FAILED",
        Http => "PROVIDER_HTTP_ERROR",
        Unreachable => "PROVIDER_UNREACHABLE",
        Stream => "PROVIDER_STREAM_ERROR",
        Cancelled => "TASK_CANCELLED",
        SecretStoreError => "SECRET_STORE_ERROR",
        ProfileNotFound => "PROVIDER_PROFILE_NOT_FOUND",
        ManualOnly => "PROVIDER_MANUAL_ONLY",
        BudgetExceeded => "BUDGET_EXCEEDED",
        ContextLimitExceeded { .. } => "CONTEXT_LIMIT_EXCEEDED",
        Validation | InvalidUsage => "VALIDATION_ERROR",
        Sql(err) => return err.into(),
    })
}
pub(crate) fn invalid() -> IpcErrorV1 {
    error("VALIDATION_ERROR")
}
pub(crate) fn normalize_optional_id(id: Option<String>) -> Option<String> {
    id.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}
pub(crate) fn required(s: String) -> Result<String, IpcErrorV1> {
    normalize_optional_id(Some(s)).ok_or_else(invalid)
}
pub(crate) fn content(value: String) -> Result<String, IpcErrorV1> {
    if value.trim().is_empty() {
        return Err(invalid());
    }
    Ok(value)
}
pub(crate) fn ids(values: Vec<String>) -> Result<Vec<String>, IpcErrorV1> {
    values.into_iter().map(required).collect()
}
pub(crate) fn decimal(value: String) -> Result<i64, IpcErrorV1> {
    if !value.strip_prefix('-').unwrap_or(&value).bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    value.parse().map_err(|_| invalid())
}
fn amount(value: String) -> Result<i64, IpcErrorV1> {
    if value.starts_with('-') {
        return Err(invalid());
    }
    decimal(value)
}
pub(crate) fn encode(value: impl serde::Serialize) -> Result<String, IpcErrorV1> {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(s)) => Ok(s),
        _ => Err(invalid()),
    }
}
fn convert_all<T, U: TryFrom<T, Error = IpcErrorV1>>(rows: Vec<T>) -> Result<Vec<U>, IpcErrorV1> {
    rows.into_iter().map(TryInto::try_into).collect()
}
// ============================================================================
// Story Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub async fn story_create_person_v1(state: State<'_, AppState>, input: CreatePersonInputV1) -> Result<PersonRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let x = s::CreatePersonInput {
        id: normalize_optional_id(input.id),
        kind: encode(input.kind)?,
        name: required(input.name)?,
        card_json: input.card_json,
        meta_json: input.meta_json,
    };
    let result = store
        .db
        .execute_write(move |tx| s::create_person(tx, x))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_list_people_v1(state: State<'_, AppState>, include_deleted: bool) -> Result<Vec<PersonRecordV1>, IpcErrorV1> {
    let store = ready(&state)?;

    let result = store
        .db
        .execute_read(move |tx| s::list_people(tx, include_deleted))
        .await
        .map_err(|err| track(&state, err))?;
    convert_all(result)
}

#[tauri::command]
#[specta::specta]
pub async fn story_create_v1(state: State<'_, AppState>, mut input: CreateStoryInputV1) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    crate::game::settle_change(None, input.persona_id.as_deref(), &mut input.meta_json, &mut None).map_err(|e| track(&state, e))?;
    crate::story_bgm::check_bgm_change(None, input.meta_json.as_deref(), None).map_err(|e| track(&state, e))?;
    let x = s::CreateStoryInput {
        id: normalize_optional_id(input.id),
        title: required(input.title)?,
        persona_id: normalize_optional_id(input.persona_id),
        clock_driver: encode(input.clock_driver)?,
        initial_clock_at_ms: decimal(input.initial_clock_at_ms)?,
        clock_cap_hours: input.clock_cap_hours,
        meta_json: input.meta_json,
    };
    let result = crate::script_runtime::create(&store, x, input.initial_scripts.unwrap_or_default())
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_list_v1(state: State<'_, AppState>, include_deleted: bool) -> Result<Vec<StoryRecordV1>, IpcErrorV1> {
    let store = ready(&state)?;

    let (result, epoch, generation) = store
        .db
        .execute_read(move |tx| {
            Ok((
                s::list_stories(tx, include_deleted)?,
                s::current_visibility_epoch(tx)?,
                s::current_restore_generation(tx)?,
            ))
        })
        .await
        .map_err(|err| track(&state, err))?;
    let mut stories: Vec<StoryRecordV1> = convert_all(result)?;
    for story in &mut stories {
        story.visibility_epoch = Some(epoch.to_string());
        story.restore_generation = Some(generation.to_string());
    }
    Ok(stories)
}

#[tauri::command]
#[specta::specta]
pub async fn story_append_event_v1(state: State<'_, AppState>, input: AppendEventInputV1) -> Result<EventRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let playing = store.settings.get().game_enabled;
    let x = s::AppendEventInput {
        story_id: required(input.story_id)?,
        uid: normalize_optional_id(input.uid),
        channel: required(input.channel)?,
        kind: required(input.kind)?,
        actor_id: normalize_optional_id(input.actor_id),
        place: input.place,
        body: content(input.body)?,
        audience_ids: ids(input.audience_ids)?,
        at_ms: input.at_ms.map(decimal).transpose()?,
        meta_json: input.meta_json,
    };
    let result = crate::script_runtime::place_event(&store, x.story_id.clone(), x.channel.clone(), x.place.clone(), fence, move |tx| {
        s::guard_generic_event_write(&x.channel, &x.kind, x.meta_json.as_deref())?;
        s::authorize_write_audience(tx, &x.story_id, &x.channel, x.actor_id.as_deref(), &x.audience_ids)?;
        let mut x = x.clone();
        if crate::variables::skips(tx, &x.story_id, playing)? {
            x.meta_json = crate::variables::mark_skipped(x.meta_json)?;
        }
        s::append_event(tx, x)
    })
    .await
    .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_mutate_event_v1(state: State<'_, AppState>, input: MutateEventInputV1) -> Result<EventRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let id = required(input.story_id)?;
    let seq = decimal(input.seq)?;
    let hook = store.hook.clone();
    let op = match input.mutation {
        EventMutationOpV1::EditBody { body } => s::EventMutation::EditBody(content(body)?),
        EventMutationOpV1::SoftDelete => s::EventMutation::SoftDelete,
        EventMutationOpV1::Purge => s::EventMutation::Purge,
    };
    let result = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::guard_bookkeeping_mutation(&s::authorize_event_access(tx, &id, seq)?)?;
            s::mutate_event(tx, hook.as_ref(), &id, seq, op)
        })
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_fork_v1(state: State<'_, AppState>, input: ForkStoryInputV1) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let parent = required(input.parent_story_id)?;
    let seq = input.fork_seq.map(decimal).transpose()?;
    let title = required(input.title)?;
    let result = store
        .db
        .execute_write(move |tx| s::fork_story(tx, &parent, seq, &title))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_timeline_v1(
    state: State<'_, AppState>,
    story_id: String,
    channel: Option<String>,
    viewer_ids: Option<Vec<String>>,
    limit: u32,
) -> Result<StoryTimelineV1, IpcErrorV1> {
    let store = ready(&state)?;
    let id = required(story_id)?;
    let viewers = viewer_ids.map(ids).transpose()?;
    let channel = normalize_optional_id(channel);
    let result = store
        .db
        .execute_read(move |tx| {
            let sight = s::authorize_visibility_scope(tx, &id, channel.as_deref(), viewers.as_deref())?;
            s::timeline_for(tx, &id, &sight, limit)
        })
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_search_v1(
    state: State<'_, AppState>,
    story_id: String,
    query: String,
    viewer_ids: Option<Vec<String>>,
    limit: u32,
) -> Result<Vec<EventRecordV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let id = required(story_id)?;
    let viewers = viewer_ids.map(ids).transpose()?;
    let query = required(query)?;
    let result = store
        .db
        .execute_read(move |tx| {
            let sight = s::authorize_visibility_scope(tx, &id, None, viewers.as_deref())?;
            s::search_for(tx, &id, &query, &sight, limit)
        })
        .await
        .map_err(|err| track(&state, err))?;
    convert_all(result)
}

#[tauri::command]
#[specta::specta]
pub async fn story_set_clock_v1(state: State<'_, AppState>, input: SetClockInputV1) -> Result<StoryClockSnapshotV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let x = s::SetClockInput {
        story_id: required(input.story_id)?,
        driver: input.driver.map(encode).transpose()?,
        clock_at_ms: input.clock_at_ms.map(decimal).transpose()?,
        paused: input.paused,
        story_cap_hours: input.story_cap_hours,
        clear_story_cap: input.clear_story_cap,
    };
    let result = crate::script_runtime::change_clock(&store, x, None, input.clock_op_id, fence)
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

/// Follows the "delete permanently" setting for items that were just moved to the trash.
/// Going through the trash keeps the first step all-or-nothing and a failed purge recoverable.
pub(crate) async fn purge_if_permanent(store: &StoryStore, kind: &str, ids: &[String], held: s::VisibilityFence) -> s::Result<bool> {
    if crate::device_link::rpc::chat_peer() || !store.settings.get().delete_permanently {
        return Ok(false);
    }
    let items = ids
        .iter()
        .map(|id| s::TrashKey {
            entity_kind: kind.into(),
            id: id.clone(),
        })
        .collect();
    s::purge_trash(&store.db, store.hook.clone(), s::PurgeScope::Items(items), held).await?;
    Ok(true)
}

/// The purge that may follow is held to the restore generation the move to the trash saw.
pub(crate) async fn delete(store: &StoryStore, kind: &str, ids: &[String], fence: s::VisibilityFence) -> s::Result<(i64, bool)> {
    let (table, targets) = (kind.to_owned(), ids.to_vec());
    let (at, held) = store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            Ok((s::soft_delete_all(tx, &table, &targets)?, s::VisibilityFence::held_generation(tx)?))
        })
        .await?;
    Ok((at, purge_if_permanent(store, kind, ids, held).await?))
}

#[tauri::command]
#[specta::specta]
pub async fn story_soft_delete_v1(
    state: State<'_, AppState>,
    target_kind: DeleteTargetKindV1,
    target_ids: Vec<String>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<SoftDeleteResultV1, IpcErrorV1> {
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let target_ids = ids(target_ids)?;
    let (deleted_at, permanent) = delete(&store, &encode(target_kind)?, &target_ids, fence)
        .await
        .map_err(|err| track(&state, err))?;
    store.refresh_visibility_epoch().await;
    Ok(SoftDeleteResultV1 {
        target_ids,
        target_kind,
        deleted_at_ms: deleted_at.to_string(),
        permanent,
    })
}

/// Preview is local-only: it exposes only the exact eligible IDs and the database fence.
#[tauri::command]
#[specta::specta]
pub async fn story_preview_solo_trash_v1(state: State<'_, AppState>, person_id: String) -> Result<SoloStoryTrashPreviewV1, IpcErrorV1> {
    let person_id = required(person_id)?;
    let store = ready(&state)?;
    store
        .db
        .execute_read(move |tx| {
            Ok(SoloStoryTrashPreviewV1 {
                story_ids: s::solo_story_ids(tx, &person_id)?,
                visibility_epoch: s::current_visibility_epoch(tx)?.to_string(),
                restore_generation: s::current_restore_generation(tx)?.to_string(),
            })
        })
        .await
        .map_err(|err| track(&state, err))
}

/// Local-only mixed soft-trash, never followed by purge even if settings change concurrently.
#[tauri::command]
#[specta::specta]
pub async fn story_trash_person_with_solo_v1(state: State<'_, AppState>, person_id: String, preview: SoloStoryTrashPreviewV1) -> Result<(), IpcErrorV1> {
    let person_id = required(person_id)?;
    let ids = ids(preview.story_ids)?;
    let fence = super::fence(Some(preview.visibility_epoch), Some(preview.restore_generation))?;
    let store = ready(&state)?.operation().await;
    let settings = store.settings.clone();
    store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            if settings.get().delete_permanently {
                return Err(s::StoryCoreError::Domain("SOLO_STORIES_TRASH_REQUIRED"));
            }
            s::trash_person_with_solo_stories(tx, &person_id, &ids)
        })
        .await
        .map_err(|err| track(&state, err))?;
    store.refresh_visibility_epoch().await;
    Ok(())
}

// ============================================================================
// Memory Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_short_term_v1(state: State<'_, AppState>, input: UpsertShortTermNoteInputV1) -> Result<ShortTermNoteV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let x = m::UpsertShortTermNoteInput {
        story_id: required(input.story_id)?,
        kind: encode(input.kind)?,
        note_key: required(input.note_key)?,
        body: content(input.body)?,
        origin_seq: input.origin_seq.map(decimal).transpose()?,
        witness_ids: input.witness_ids.map(ids).transpose()?,
        pinned: input.pinned,
    };
    let result = store
        .db
        .execute_write(move |tx| m::upsert_short_term(tx, x))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_world_fact_v1(state: State<'_, AppState>, input: UpsertWorldFactInputV1) -> Result<WorldFactV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let x = m::UpsertWorldFactInput {
        story_id: required(input.story_id)?,
        kind: encode(input.kind)?,
        fact_key: required(input.fact_key)?,
        title: required(input.title)?,
        detail: input.detail,
        status: input.status.map(encode).transpose()?,
        origin_seq: input.origin_seq.map(decimal).transpose()?,
        story_date: input.story_date,
        volatile: input.volatile,
        witness_ids: input.witness_ids.map(ids).transpose()?,
    };
    let result = store
        .db
        .execute_write(move |tx| m::upsert_world_fact(tx, x))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn memory_upsert_belief_v1(state: State<'_, AppState>, input: UpsertBeliefInputV1) -> Result<CharacterBeliefV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let x = m::UpsertBeliefInput {
        story_id: required(input.story_id)?,
        owner_id: required(input.owner_id)?,
        topic_key: required(input.topic_key)?,
        value: content(input.value)?,
        detail: input.detail,
        source_kind: encode(input.source_kind)?,
        origin_fact_id: normalize_optional_id(input.origin_fact_id),
        origin_seq: input.origin_seq.map(decimal).transpose()?,
        is_private: input.is_private,
    };
    let result = store
        .db
        .execute_write(move |tx| m::upsert_belief(tx, x))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn memory_list_v1(state: State<'_, AppState>, query: MemoryQueryV1) -> Result<MemorySnapshotV1, IpcErrorV1> {
    let store = ready(&state)?;
    let story_id = required(query.story_id)?;
    let id = story_id.clone();
    let viewers = ids(query.viewer_ids.unwrap_or_default())?;
    let result = store
        .db
        .execute_read(move |tx| m::list_memories(tx, &id, &viewers, query.group_secret_filter, query.include_inactive))
        .await
        .map_err(|err| track(&state, err))?;
    Ok(MemorySnapshotV1 {
        story_id,
        revision: result.revision.to_string(),
        short_term_notes: convert_all(result.short_term_notes)?,
        world_facts: convert_all(result.world_facts)?,
        character_memories: convert_all(result.character_memories)?,
        beliefs: convert_all(result.beliefs)?,
        shared_beliefs: convert_all(result.shared_beliefs)?,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn memory_mutate_item_v1(state: State<'_, AppState>, input: MutateMemoryItemInputV1) -> Result<MemoryMutationResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let story_id = required(input.story_id)?;
    let id = story_id.clone();
    let item = required(input.item_id)?;
    let kind = encode(input.kind)?;
    use MemoryMutationActionV1::*;
    let action = match input.action {
        Pin => m::Mutation::Pin,
        Unpin => m::Mutation::Unpin,
        Suppress => m::Mutation::Suppress,
        Unsuppress => m::Mutation::Unsuppress,
        Edit { text } => m::Mutation::Edit(content(text)?),
    };
    let result = store
        .db
        .execute_write(move |tx| m::mutate_item(tx, &id, &kind, &item, action))
        .await
        .map_err(|err| track(&state, err))?;
    let (v, rev) = result;
    Ok(MemoryMutationResultV1 {
        story_id,
        kind: input.kind,
        new_item_id: v.id,
        created_rev: rev.to_string(),
        effective_status: v.status,
        pinned: v.pinned,
        suppressed: v.suppressed,
        user_override: v.user_override,
    })
}

// ============================================================================
// Provider, Secret & Budget Commands
// ============================================================================

#[tauri::command]
#[specta::specta]
pub async fn provider_upsert_profile_v1(state: State<'_, AppState>, input: UpsertProviderProfileInputV1) -> Result<ProviderProfileV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let x = p::UpsertProviderProfileInput {
        id: normalize_optional_id(input.id),
        name: required(input.name)?,
        provider_kind: encode(input.provider_kind)?,
        base_url: input.base_url,
        default_model: required(input.default_model)?,
        max_context_tokens: input.max_context_tokens,
        max_output_tokens: input.max_output_tokens,
        enabled: input.enabled,
    };
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_write(move |tx| p::upsert_profile(tx, secrets.as_ref(), x).map_err(provider_error))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_list_profiles_v1(state: State<'_, AppState>) -> Result<Vec<ProviderProfileV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_read(move |tx| p::list_profiles(tx, secrets.as_ref()).map_err(provider_error))
        .await
        .map_err(|err| track(&state, err))?;
    convert_all(result)
}

#[tauri::command]
#[specta::specta]
pub async fn provider_set_secret_v1(state: State<'_, AppState>, profile_id: String, secret: Option<String>) -> Result<SecretStatusV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let profile_id = required(profile_id)?;
    let id = profile_id.clone();
    let auth = store.auth.clone();
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_write(move |tx| {
            let old_refs = p::profile_secret_refs(tx, &id).map_err(provider_error)?;
            let has = p::set_secret(tx, secrets.as_ref(), &id, secret.as_deref()).map_err(provider_error)?;
            for key in old_refs {
                auth.clear(&key);
            }
            Ok(has)
        })
        .await
        .map_err(|err| track(&state, err))?;
    Ok(SecretStatusV1 {
        profile_id,
        has_secret: result,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn provider_add_api_key_v1(
    state: State<'_, AppState>,
    profile_id: String,
    label: String,
    secret: String,
    activate: bool,
) -> Result<ProviderProfileV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let profile_id = required(profile_id)?;
    let secret = content(secret)?;
    let auth = store.auth.clone();
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_write(move |tx| {
            let (_, before_ref) = p::profile_metadata(tx, &profile_id).map_err(provider_error)?;
            let updated = p::add_api_key(tx, secrets.as_ref(), &profile_id, &label, &secret, activate).map_err(provider_error)?;
            let (_, after_ref) = p::profile_metadata(tx, &profile_id).map_err(provider_error)?;
            if before_ref != after_ref {
                if let Some(old) = before_ref {
                    auth.clear(&old);
                }
            }
            Ok(updated)
        })
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_rename_api_key_v1(
    state: State<'_, AppState>,
    profile_id: String,
    key_id: String,
    label: String,
) -> Result<ProviderProfileV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let profile_id = required(profile_id)?;
    let key_id = required(key_id)?;
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_write(move |tx| p::rename_api_key(tx, secrets.as_ref(), &profile_id, &key_id, &label).map_err(provider_error))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_delete_api_key_v1(state: State<'_, AppState>, profile_id: String, key_id: String) -> Result<ProviderProfileV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let profile_id = required(profile_id)?;
    let key_id = required(key_id)?;
    let auth = store.auth.clone();
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_write(move |tx| {
            let (_, before_ref) = p::profile_metadata(tx, &profile_id).map_err(provider_error)?;
            let deleted_ref = p::api_key_secret_ref(tx, &profile_id, &key_id).map_err(provider_error)?;
            let updated = p::delete_api_key(tx, secrets.as_ref(), &profile_id, &key_id).map_err(provider_error)?;
            let (_, after_ref) = p::profile_metadata(tx, &profile_id).map_err(provider_error)?;
            if let Some(old) = deleted_ref {
                auth.clear(&old);
            }
            if before_ref != after_ref {
                if let Some(old) = before_ref {
                    auth.clear(&old);
                }
            }
            Ok(updated)
        })
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_select_api_key_v1(state: State<'_, AppState>, profile_id: String, key_id: String) -> Result<ProviderProfileV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let profile_id = required(profile_id)?;
    let key_id = required(key_id)?;
    let auth = store.auth.clone();
    let secrets = store.secrets.clone();
    let result = store
        .db
        .execute_write(move |tx| {
            let (_, before_ref) = p::profile_metadata(tx, &profile_id).map_err(provider_error)?;
            let updated = p::select_api_key(tx, secrets.as_ref(), &profile_id, &key_id).map_err(provider_error)?;
            let (_, after_ref) = p::profile_metadata(tx, &profile_id).map_err(provider_error)?;
            if before_ref != after_ref {
                if let Some(old) = before_ref {
                    auth.clear(&old);
                }
            }
            Ok(updated)
        })
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_get_budget_v1(state: State<'_, AppState>) -> Result<BudgetSnapshotV1, IpcErrorV1> {
    let store = ready(&state)?;

    let result = store
        .db
        .execute_read(move |tx| p::BudgetLedger::snapshot(tx, chrono::Utc::now()).map_err(provider_error))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_set_budget_policy_v1(state: State<'_, AppState>, input: SetBudgetPolicyInputV1) -> Result<BudgetPolicyV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let policy = p::BudgetPolicy {
        daily_limit_microusd: input.daily_limit_microusd.map(amount).transpose()?,
        monthly_limit_microusd: input.monthly_limit_microusd.map(amount).transpose()?,
        updated_at_ms: s::now_ms(),
    };
    let result = store
        .db
        .execute_write(move |tx| p::BudgetLedger::set_policy(tx, policy).map_err(provider_error))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn provider_plan_context_v1(state: State<'_, AppState>, input: ContextPlanInputV1) -> Result<ContextPlanResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let x = p::ContextPlanInput {
        max_context_tokens: input.max_context_tokens,
        max_output_tokens: input.max_output_tokens,
        static_system_tokens: input.static_system_tokens,
        current_user_input_tokens: input.current_user_input_tokens,
        pinned_memory_tokens: input.pinned_memory_tokens,
        active_short_term_tokens: input.active_short_term_tokens,
        recent_k_tokens: input.recent_k_tokens,
    };
    let result = store
        .db
        .execute_read(move |_| p::plan_four_buckets(&x).map_err(provider_error))
        .await
        .map_err(|err| track(&state, err))?;
    result.try_into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_ids_and_decimal_strings() {
        assert_eq!(normalize_optional_id(Some(" \t ".into())), None);
        assert_eq!(normalize_optional_id(Some(" id ".into())).as_deref(), Some("id"));
        assert_eq!(required(" ".into()).unwrap_err().code, "VALIDATION_ERROR");
        for invalid in ["", "1e3", "1.0", "+1", " 1", "1 ", "-", "9223372036854775808", "--1"] {
            assert_eq!(decimal(invalid.into()).unwrap_err().code, "VALIDATION_ERROR");
        }
        for n in [i64::MIN, 0, i64::MAX] {
            assert_eq!(decimal(n.to_string()).unwrap(), n);
        }
        assert!(amount("-1".into()).is_err());
    }
    #[test]
    fn lost_actor_degrades_only_domain_commands() {
        let dir = tempfile::tempdir().unwrap();
        let _lock = crate::diag::instance_lock::InstanceLock::acquire(dir.path()).unwrap();
        let music = std::sync::Arc::new(crate::music::MusicService::new_unloaded(dir.path()));
        music.activate_after_lock().unwrap();
        let state = AppState {
            music,
            yt_bridge: Default::default(),
            device_link: std::sync::Arc::new(crate::device_link::DeviceLinkManager::new(
                std::path::Path::new(""),
                std::sync::Arc::new(p::InMemorySecretStore::default()),
            )),
            lifecycle: crate::lifecycle::LifecycleController::new(Default::default()),
            app_data_dir: Default::default(),
            notify: std::sync::Arc::new(crate::notify::NotifyService::open(std::path::Path::new(""))),
            settings: std::sync::Arc::new(crate::app_settings::AppSettingsService::open(std::path::Path::new(""))),
            oauth: std::sync::Arc::new(sync_core::oauth::OAuthSessionManager::default()),
            engine: Default::default(),
            store: Default::default(),
        };
        assert_eq!(track(&state, s::StoryCoreError::ActorLost).code, "STORY_DB_ACTOR_LOST");
        assert!(matches!(state.lifecycle.current_state(), AppLifecycleState::Degraded { .. }));
        let err = ready(&state).err().unwrap();
        assert!(err.retryable);
        assert_eq!(err.code, "STORY_STORE_UNAVAILABLE");
    }
    #[test]
    fn shared_projection_physically_omits_provenance() {
        let item = SharedBeliefProjectionV1::try_from(m::SharedBeliefProjection {
            topic_key: "time".into(),
            value: "5pm".into(),
            speaker_ids: vec!["y".into(), "m".into()],
        })
        .unwrap();
        assert_eq!(
            serde_json::to_value(item).unwrap(),
            serde_json::json!({"topicKey":"time","value":"5pm","speakerIds":["y","m"]})
        );
    }
}
