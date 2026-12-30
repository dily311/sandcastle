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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GameEndingSeenV1 {
    pub id: String,
    /// The entry that reached it.
    pub seq: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryGameStateV1 {
    pub place: Option<String>,
    pub scene_id: Option<String>,
    pub endings: Vec<GameEndingSeenV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageEntryV1 {
    pub seq: String,
    /// The entry as the page parts it. A cue names the line it begins with.
    pub lines: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageDirectInputV1 {
    pub story_id: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    /// At most twelve. All of them are one call.
    pub entries: Vec<StageEntryV1>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageDirectPersonV1 {
    pub person_id: String,
    pub name: String,
    /// Empty when the picture asked for does not exist.
    pub expression: String,
    pub position: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageDirectCueV1 {
    pub line: u32,
    /// The name of a place of the game that has a picture.
    pub background: Option<String>,
    /// Everyone on stage from here on. Absent leaves them as they were.
    pub people: Option<Vec<StageDirectPersonV1>>,
    pub cut: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageDirectEntryV1 {
    pub seq: String,
    pub cues: Vec<StageDirectCueV1>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StageDirectResultV1 {
    pub entries: Vec<StageDirectEntryV1>,
    /// Pictures the story could have used.
    pub missing: Vec<String>,
}

/// Where the game has come to at the end of the story.
#[tauri::command]
#[specta::specta]
pub async fn story_game_state_v1(state: State<'_, AppState>, story_id: String) -> Result<StoryGameStateV1, IpcErrorV1> {
    let story = required(story_id)?;
    let now = ready(&state)?
        .db
        .execute_read(move |tx| {
            let game = crate::game::StoryGameMeta::of(&s::story(tx, &story)?.meta_json).unwrap_or_default();
            game.progress(tx, &story, i64::MAX, None, true)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(StoryGameStateV1 {
        place: now.place,
        scene_id: now.scene,
        endings: now.endings.into_iter().map(|(id, seq)| GameEndingSeenV1 { id, seq: seq.to_string() }).collect(),
    })
}

/// Asks a model how some entries could be staged. Nothing is kept by this.
#[tauri::command]
#[specta::specta]
pub async fn stage_direct_v1(state: State<'_, AppState>, input: StageDirectInputV1) -> Result<StageDirectResultV1, IpcErrorV1> {
    let input = StageDirectInputV1 {
        story_id: required(input.story_id)?,
        profile_id: required(input.profile_id)?,
        model_override: normalize_optional_id(input.model_override),
        ..input
    };
    let store = ready(&state)?.operation().await;
    crate::game_director::direct(&store, input).await.map_err(|e| track(&state, e))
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
