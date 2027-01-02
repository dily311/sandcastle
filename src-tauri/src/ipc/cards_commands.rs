//! IPC handlers for story cards.

use story_core as s;
use tauri::State;
use tavern as t;

use super::phase1_commands::{content, invalid, ready, required, track};
use super::*;
use crate::cards;

const MAX_TEXTS: usize = 200;

pub(crate) fn node(x: t::CardNode) -> CardNodeV1 {
    use t::CardNodeKind as K;
    CardNodeV1 {
        kind: match x.kind {
            K::Markdown => CardNodeKindV1::Markdown,
            K::Box => CardNodeKindV1::Box,
            K::Stack => CardNodeKindV1::Stack,
            K::Row => CardNodeKindV1::Row,
            K::Grid => CardNodeKindV1::Grid,
            K::Text => CardNodeKindV1::Text,
            K::Image => CardNodeKindV1::Image,
            K::Badge => CardNodeKindV1::Badge,
            K::Gauge => CardNodeKindV1::Gauge,
            K::Stat => CardNodeKindV1::Stat,
            K::Table => CardNodeKindV1::Table,
            K::Fold => CardNodeKindV1::Fold,
            K::Divider => CardNodeKindV1::Divider,
            K::Button => CardNodeKindV1::Button,
            K::Choice => CardNodeKindV1::Choice,
            K::Speech => CardNodeKindV1::Speech,
        },
        text: x.text,
        props: x.props,
        children: x.children.into_iter().map(node).collect(),
    }
}

/// What to draw for each text, in order. Variable blocks are left out.
#[tauri::command]
#[specta::specta]
pub async fn story_cards_render_v1(state: State<'_, AppState>, input: RenderCardsInputV1) -> Result<Vec<Vec<CardNodeV1>>, IpcErrorV1> {
    let story = required(input.story_id)?;
    if input.texts.len() > MAX_TEXTS {
        return Err(invalid());
    }
    let active = ready(&state)?
        .db
        .execute_read(move |tx| cards::active_cards(tx, &story))
        .await
        .map_err(|e| track(&state, e))?;
    let draw = |text: &String| t::render_cards(&t::strip_variables_with(text, input.streaming), &active, input.streaming);
    Ok(input.texts.iter().map(|text| draw(text).into_iter().map(node).collect()).collect())
}

/// What to draw for entries of a story: the display regexes, then the story cards.
#[tauri::command]
#[specta::specta]
pub async fn story_render_entries_v1(state: State<'_, AppState>, input: RenderEntriesInputV1) -> Result<Vec<Vec<CardNodeV1>>, IpcErrorV1> {
    let story = required(input.story_id)?;
    if input.entries.len() > MAX_TEXTS {
        return Err(invalid());
    }
    let look = ready(&state)?
        .db
        .execute_read(move |tx| cards::look(tx, &story))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(input
        .entries
        .iter()
        .map(|e| look.draw(&e.text, e.from_model, e.depth, input.streaming).into_iter().map(node).collect())
        .collect())
}

/// About how many tokens the model reads each text as, in order. Counted here, without a call.
#[tauri::command]
#[specta::specta]
pub async fn tokens_count_v1(provider_kind: String, model: String, texts: Vec<String>) -> Result<Vec<u32>, IpcErrorV1> {
    if texts.len() > MAX_TEXTS {
        return Err(invalid());
    }
    let counter = provider_core::TokenCounter::new(&provider_kind, &model);
    Ok(texts.iter().map(|text| counter.count(text)).collect())
}

/// Cards the model can use in this story.
#[tauri::command]
#[specta::specta]
pub async fn story_cards_list_v1(state: State<'_, AppState>, story_id: String) -> Result<Vec<ActiveCardV1>, IpcErrorV1> {
    let story = required(story_id)?;
    ready(&state)?
        .db
        .execute_read(move |tx| {
            cards::active(tx, &story)?
                .into_iter()
                .map(|a| {
                    Ok(ActiveCardV1 {
                        item_id: a.item_id,
                        data_json: serde_json::to_string(&a.card).map_err(|_| s::INVALID)?,
                        tag: a.card.tag,
                    })
                })
                .collect()
        })
        .await
        .map_err(|e| track(&state, e))
}

/// Where a page with media of other sites can be seen for a moment. Only that address lets them in.
#[tauri::command]
#[specta::specta]
pub fn html_view_v1(html: String) -> Result<String, IpcErrorV1> {
    crate::html_view::register(html).map_err(|_| invalid())
}

/// The same for a page whose own scripts may run, alone in their frame. `outside` lets pictures of other sites in.
#[tauri::command]
#[specta::specta]
pub fn html_script_view_v1(html: String, outside: bool) -> Result<String, IpcErrorV1> {
    crate::html_view::register_scripts(html, outside).map_err(|_| invalid())
}

/// Draws `sample` with an unsaved card, for the editor. Fails when the card is not valid.
#[tauri::command]
#[specta::specta]
pub async fn story_card_preview_v1(data_json: String, sample: String) -> Result<Vec<CardNodeV1>, IpcErrorV1> {
    let card = t::parse_story_card(data_json.as_bytes()).map_err(|_| invalid())?;
    let sample = content(sample)?;
    Ok(t::render_cards(&sample, &[card], false).into_iter().map(node).collect())
}
