//! IPC handlers for story variables.

use story_core as s;
use tauri::State;

use super::phase1_commands::{decimal, ready, required, track};
use super::*;
use crate::variables;

/// Values and filled panels after `at_seq`, or now without it.
#[tauri::command]
#[specta::specta]
pub async fn story_variables_v1(
    state: State<'_, AppState>,
    story_id: String,
    at_seq: Option<String>,
) -> Result<StoryVariablesV1, IpcErrorV1> {
    let story = required(story_id)?;
    let upto = at_seq.map(decimal).transpose()?;
    ready(&state)?
        .db
        .execute_read(move |tx| view(tx, &story, upto))
        .await
        .map_err(|e| track(&state, e))
}

pub(crate) fn view(tx: &s::StoryTransaction<'_>, story: &str, upto: Option<i64>) -> s::Result<StoryVariablesV1> {
    let record = s::story(tx, story)?;
    let panels = variables::panels(tx, story)?;
    let (values, steps) = variables::replay(tx, story, &panels, upto)?;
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
            .map(|key| StoryVariableV1 {
                key: key.clone(),
                value_json: values.get(key).unwrap_or_default().to_string(),
                defined: values.defs.contains_key(key),
                changed_seq: steps.iter().rev().find(|x| x.change.key == *key).map(|x| x.seq.to_string()),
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

/// Every change in story order, for graphs and "back to this message".
#[tauri::command]
#[specta::specta]
pub async fn story_variable_history_v1(state: State<'_, AppState>, story_id: String) -> Result<Vec<VariableStepV1>, IpcErrorV1> {
    let story = required(story_id)?;
    let steps = ready(&state)?
        .db
        .execute_read(move |tx| {
            s::story(tx, &story)?;
            let panels = variables::panels(tx, &story)?;
            Ok(variables::replay(tx, &story, &panels, None)?.1)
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

/// Changes values by hand. The change belongs to this branch, like a message.
#[tauri::command]
#[specta::specta]
pub async fn story_variables_set_v1(
    state: State<'_, AppState>,
    story_id: String,
    values: Vec<VariableValueV1>,
) -> Result<StoryVariablesV1, IpcErrorV1> {
    let story = required(story_id)?;
    let values = values
        .into_iter()
        .map(|x| Ok((x.key, serde_json::from_str(&x.value_json).map_err(|_| super::phase1_commands::invalid())?)))
        .collect::<Result<serde_json::Map<_, _>, IpcErrorV1>>()?;
    let store = ready(&state)?.operation().await;
    store
        .db
        .execute_write(move |tx| {
            variables::set(tx, &story, values)?;
            view(tx, &story, None)
        })
        .await
        .map_err(|e| track(&state, e))
}
