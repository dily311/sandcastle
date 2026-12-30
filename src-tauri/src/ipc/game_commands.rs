//! What a game asks of the engine besides telling the story. None of it calls a model.

use super::phase1_commands::{decimal, error, ids, normalize_optional_id, ready, required, track};
use super::*;
use serde::{Deserialize, Serialize};
use specta::Type;
use story_core as s;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageSetInputV1 {
    pub story_id: String,
    pub seq: String,
    /// The try it is for, and the SHA-256 of the words it was made for.
    pub swipe: u32,
    pub text_hash: String,
    /// The whole staging as JSON. Without it the staging is taken away.
    pub stage_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RoutineAtV1 {
    pub person_id: String,
    /// `sleep`, `busy`, or `free`.
    pub status: String,
    /// Empty when the routine names none.
    pub place: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GiveItemInputV1 {
    pub story_id: String,
    /// Made once when the person begins to give. However often it is sent, one thing changes hands.
    pub logical_action_id: String,
    /// The list the thing is taken from.
    pub item_key: String,
    pub item: String,
    pub recipient_id: String,
    /// Who is there and sees it.
    pub audience_ids: Vec<String>,
    /// How the story tells it.
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GiveItemResultV1 {
    pub event_seq: String,
    /// It had been given before, so nothing changed now.
    pub already_given: bool,
}

/// Stages the words of one try, or takes its staging away. What was told stays the same.
#[tauri::command]
#[specta::specta]
pub async fn story_stage_set_v1(state: State<'_, AppState>, input: StageSetInputV1) -> Result<EventRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let (story, seq) = (required(input.story_id)?, decimal(input.seq)?);
    let stage = input
        .stage_json
        .map(|json| serde_json::from_str(&json).map_err(|_| super::phase1_commands::invalid()))
        .transpose()?;
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            crate::game::set_stage(tx, hook.as_ref(), &story, seq, input.swipe, &input.text_hash, stage)
        })
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}

/// What each person of a story is doing at a moment of its clock, or now, as their routines say.
#[tauri::command]
#[specta::specta]
pub async fn story_routines_at_v1(state: State<'_, AppState>, story_id: String, at_ms: Option<String>) -> Result<Vec<RoutineAtV1>, IpcErrorV1> {
    let story = required(story_id)?;
    let at = at_ms.map(decimal).transpose()?;
    let found = ready(&state)?
        .db
        .execute_read(move |tx| s::schedule::routines_at(tx, &story, at))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(found
        .into_iter()
        .map(|(person_id, r)| RoutineAtV1 {
            person_id,
            status: r.status,
            place: r.place,
            label: r.label,
        })
        .collect())
}

/// Gives something the person has to someone who is there: the thing leaves the bag and the story
/// tells it, both or neither.
#[tauri::command]
#[specta::specta]
pub async fn story_give_item_v1(state: State<'_, AppState>, input: GiveItemInputV1) -> Result<GiveItemResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    if !store.settings.get().game_enabled {
        return Err(error("GAME_DISABLED"));
    }
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let gift = crate::game::Gift {
        story: required(input.story_id)?,
        action: required(input.logical_action_id)?,
        key: required(input.item_key)?,
        item: required(input.item)?,
        recipient: required(input.recipient_id)?,
        audience: ids(input.audience_ids)?,
        body: super::phase1_commands::content(input.body)?,
        place: normalize_optional_id(input.place),
    };
    let (event, already_given) = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            crate::game::give(tx, &gift)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(GiveItemResultV1 {
        event_seq: event.seq.to_string(),
        already_given,
    })
}
