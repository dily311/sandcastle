//! IPC handlers for story variables.

use story_core as s;
use tauri::State;

use super::phase1_commands::{decimal, ready, required, track};
use super::*;
use crate::variables::{self, VisibilityScope};

fn room(channel: Option<String>) -> String {
    super::phase1_commands::normalize_optional_id(channel).unwrap_or_else(|| "scene".into())
}

/// The scope the person as played now reads a room with.
pub(crate) fn scope_of<'a>(channel: &'a str, viewers: &'a [String]) -> VisibilityScope<'a> {
    if channel == "scene" {
        VisibilityScope::SceneAll
    } else {
        VisibilityScope::ChannelViewers { channel, viewers }
    }
}

pub(crate) fn readers(tx: &s::StoryTransaction<'_>, story: &str, channel: &str) -> s::Result<Vec<String>> {
    Ok(s::authorize_visibility_scope(tx, story, Some(channel), None)?.viewers)
}

/// Values and filled panels after `at_seq`, or now without it, as one room knows them.
#[tauri::command]
#[specta::specta]
pub async fn story_variables_v1(
    state: State<'_, AppState>,
    story_id: String,
    at_seq: Option<String>,
    channel: Option<String>,
) -> Result<StoryVariablesV1, IpcErrorV1> {
    let story = required(story_id)?;
    let upto = at_seq.map(decimal).transpose()?;
    let channel = room(channel);
    ready(&state)?
        .db
        .execute_read(move |tx| {
            let viewers = readers(tx, &story, &channel)?;
            view(tx, &story, upto, scope_of(&channel, &viewers))
        })
        .await
        .map_err(|e| track(&state, e))
}

pub(crate) fn view(tx: &s::StoryTransaction<'_>, story: &str, upto: Option<i64>, scope: VisibilityScope<'_>) -> s::Result<StoryVariablesV1> {
    let record = s::story(tx, story)?;
    let panels = variables::panels(tx, story)?;
    let replay = variables::replay_for_viewers(tx, story, &panels, scope, upto)?;
    let (values, steps) = (replay.state, replay.steps);
    let user = match &record.persona_id {
        Some(id) => s::person_name(tx, id)?,
        None => "User".into(),
    };
    let cast = s::list_cast(tx, story)?;
    let character = cast.into_iter().find(|c| c.kind != "persona").map_or(record.title, |c| c.name);
    let keys: std::collections::BTreeSet<_> = values.defs.keys().chain(values.values.keys()).collect();
    Ok(StoryVariablesV1 {
        variables: keys
            .into_iter()
            .map(|key| {
                let origin = replay.origins.get(key);
                StoryVariableV1 {
                    key: key.clone(),
                    value_json: values.get(key).unwrap_or_default().to_string(),
                    defined: values.defs.contains_key(key),
                    changed_seq: steps.iter().rev().find(|x| x.change.key == *key).map(|x| x.seq.to_string()),
                    tainted: origin.is_some_and(|o| o.tainted),
                    var_scope: origin.map_or("story_public", |o| o.var_scope).into(),
                }
            })
            .collect(),
        panels: panels
            .into_iter()
            .filter(|p| !p.data.template.trim().is_empty())
            .map(|p| RenderedPanelV1 {
                html: tavern::render_panel(&p.data.template, &values, &character, &user),
                item_id: p.id,
                name: p.name,
            })
            .collect(),
    })
}

/// Every change in story order that one room may know, for graphs and "back to this message".
#[tauri::command]
#[specta::specta]
pub async fn story_variable_history_v1(state: State<'_, AppState>, story_id: String, channel: Option<String>) -> Result<Vec<VariableStepV1>, IpcErrorV1> {
    let story = required(story_id)?;
    let channel = room(channel);
    let steps = ready(&state)?
        .db
        .execute_read(move |tx| {
            s::story(tx, &story)?;
            let viewers = readers(tx, &story, &channel)?;
            let panels = variables::panels(tx, &story)?;
            Ok(variables::replay_for_viewers(tx, &story, &panels, scope_of(&channel, &viewers), None)?.steps)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(steps
        .into_iter()
        .map(|x| VariableStepV1 {
            seq: x.seq.to_string(),
            at_ms: x.at_ms.to_string(),
            key: x.change.key,
            from_json: x.change.from.map(|v| v.to_string()),
            to_json: x.change.to.to_string(),
        })
        .collect())
}

/// Changes values by hand. The change belongs to this branch and this room, like a message.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn story_variables_set_v1(
    state: State<'_, AppState>,
    story_id: String,
    values: Vec<VariableValueV1>,
    channel: Option<String>,
    tainted_keys: Option<Vec<String>>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<StoryVariablesV1, IpcErrorV1> {
    let story = required(story_id)?;
    let channel = room(channel);
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let tainted = tainted_keys.unwrap_or_default();
    let values = values
        .into_iter()
        .map(|x| Ok((x.key, serde_json::from_str(&x.value_json).map_err(|_| super::phase1_commands::invalid())?)))
        .collect::<Result<serde_json::Map<_, _>, IpcErrorV1>>()?;
    let store = ready(&state)?.operation().await;
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            variables::set(tx, &story, values, &channel, &tainted)?;
            let viewers = readers(tx, &story, &channel)?;
            view(tx, &story, None, scope_of(&channel, &viewers))
        })
        .await
        .map_err(|e| track(&state, e))
}
