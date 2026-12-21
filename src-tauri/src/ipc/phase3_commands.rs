//! Library, import and prompt preview commands.

use tauri::State;

use crate::{
    ipc::{
        contract::IpcErrorV1,
        phase1_contract::{EventRecordV1, StoryTimelineV1},
        phase2_contract::StartGenerateInputV1,
        phase3_contract::*,
    },
    AppState,
};

use super::phase1_commands::{content, decimal, encode, error, ids, invalid, normalize_optional_id, purge_if_permanent, ready, required, track};
use story_core as s;
use tavern as t;
fn json(value: impl serde::Serialize) -> Result<String, IpcErrorV1> {
    serde_json::to_string(&value).map_err(|_| invalid())
}
fn decode<T: serde::de::DeserializeOwned>(s: String) -> Result<T, IpcErrorV1> {
    serde_json::from_value(serde_json::Value::String(s)).map_err(|_| invalid())
}
fn item(x: s::LibraryItem) -> Result<LibraryItemV1, IpcErrorV1> {
    Ok(LibraryItemV1 {
        id: x.id,
        kind: decode(x.kind)?,
        name: x.name,
        scope: decode(x.scope)?,
        scope_id: x.scope_id,
        enabled: x.enabled,
        sort_order: x.sort_order,
        data_json: x.data_json,
        raw_json: x.raw_json,
        created_at_ms: x.created_at.to_string(),
        updated_at_ms: x.updated_at.to_string(),
        deleted_at_ms: x.deleted_at.map(|n| n.to_string()),
    })
}
fn binding(x: s::Binding) -> StoryLibraryBindingV1 {
    StoryLibraryBindingV1 {
        story_id: x.story_id,
        preset_id: x.preset_id,
        lorebook_ids: x.lorebook_ids,
        cache_epoch: x.epoch.to_string(),
        fallback_preset_used: x.fallback,
    }
}
fn validate_data(kind: LibraryKindV1, data: &str) -> Result<(), IpcErrorV1> {
    let b = data.as_bytes();
    match kind {
        LibraryKindV1::Regex => t::parse_regex_scripts(b).map(drop),
        LibraryKindV1::Preset => t::parse_preset(b).map(drop),
        LibraryKindV1::QuickReply => t::parse_quick_replies(b).map(drop),
        LibraryKindV1::Lorebook => t::parse_lorebook(b).map(drop),
    }
    .map_err(|_| invalid())
}
struct Assets {
    kind: TavernDetectedKindV1,
    person: Option<s::CreatePersonInput>,
    items: Vec<s::LibraryInput>,
    count: u32,
}
fn parse_error(e: t::TavernError) -> IpcErrorV1 {
    if matches!(e, t::TavernError::Regex) {
        invalid()
    } else {
        error("TAVERN_PARSE_ERROR")
    }
}
fn decode_assets(input: TavernImportInputV1) -> Result<Assets, IpcErrorV1> {
    let b = t::decode_import(&input.payload_base64).map_err(parse_error)?;
    let name = required(input.file_name)?;
    let mut scope = encode(input.scope.unwrap_or(LibraryScopeV1::Global))?;
    let mut owner = input.scope_id;
    let mut items = vec![];
    let mut person = None;
    let mut count = 0;
    let mut rows = vec![];
    let kind = match t::detect(&b).map_err(parse_error)? {
        t::Kind::Character => {
            let card = t::parse_card(&b).map_err(parse_error)?;
            count = card.alternate_greetings.len() as u32;
            let id = s::new_id();
            scope = "character".into();
            owner = Some(id.clone());
            person = Some(s::CreatePersonInput {
                id: Some(id),
                kind: "character".into(),
                name: card.name.clone(),
                card_json: Some(json(&card)?),
                meta_json: Some(json(serde_json::json!({"creator_notes":card.creator_notes,"tags":card.tags}))?),
            });
            if let Some(book) = card.character_book {
                rows.push(("lorebook", json(book)?, None));
            }
            if !card.regex_scripts.is_empty() {
                rows.push(("regex", json(card.regex_scripts)?, None));
            }
            TavernDetectedKindV1::Character
        }
        kind => {
            let raw = String::from_utf8(b).map_err(|_| error("TAVERN_PARSE_ERROR"))?;
            let bytes = raw.as_bytes();
            let (kind, label, data) = match kind {
                t::Kind::Preset => {
                    let preset = t::parse_preset(bytes).map_err(parse_error)?;
                    if !preset.regex_scripts.is_empty() {
                        rows.push(("regex", json(&preset.regex_scripts)?, None));
                    }
                    (TavernDetectedKindV1::Preset, "preset", json(preset)?)
                }
                t::Kind::Lorebook => (
                    TavernDetectedKindV1::Lorebook,
                    "lorebook",
                    json(t::parse_lorebook(bytes).map_err(parse_error)?)?,
                ),
                t::Kind::Regex => (TavernDetectedKindV1::Regex, "regex", json(t::parse_regex_scripts(bytes).map_err(parse_error)?)?),
                t::Kind::QuickReply => (
                    TavernDetectedKindV1::QuickReply,
                    "quick_reply",
                    json(t::parse_quick_replies(bytes).map_err(parse_error)?)?,
                ),
                _ => return Err(invalid()),
            };
            rows.insert(0, (label, data, Some(raw)));
            kind
        }
    };
    for (label, data_json, raw_json) in rows {
        items.push(s::LibraryInput {
            id: None,
            kind: label.into(),
            name: name.clone(),
            scope: scope.clone(),
            scope_id: owner.clone(),
            enabled: true,
            sort_order: 0,
            data_json,
            raw_json,
        });
    }
    Ok(Assets { kind, person, items, count })
}
fn preview_regex(input: RegexPreviewInputV1, data: Vec<String>) -> Result<RegexPreviewResultV1, IpcErrorV1> {
    if input.sample_text.len() > t::MAX_INPUT_BYTES {
        return Err(invalid());
    }
    let mut rules = vec![];
    for raw in data {
        rules.extend(t::parse_regex_scripts(raw.as_bytes()).map_err(|_| invalid())?);
        if rules.len() > t::MAX_RULES {
            return Err(invalid());
        }
    }
    let placement: t::RegexPlacement = decode(input.placement)?;
    if placement == t::RegexPlacement::Other {
        return Err(invalid());
    }
    let target = match input.target.as_str() {
        "prompt" => t::RegexTarget::Prompt,
        "stored" => t::RegexTarget::Stored,
        _ => return Err(invalid()),
    };
    let ctx = t::RegexContext {
        character: &input.character_name,
        user: &input.user_name,
        depth: 0,
    };
    let sample = if input.apply_response_lint {
        t::normalize_response(&input.sample_text)
    } else {
        input.sample_text
    };
    let out = t::RegexProcessor(&rules).apply(&sample, placement, target, &ctx, false);
    Ok(RegexPreviewResultV1 {
        output_text: out.text,
        applied_rule_count: out.applied_rules,
        skipped_rule_count: out.skipped_rules,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_import_v1(state: State<'_, AppState>, input: TavernImportInputV1) -> Result<TavernImportResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let Assets { kind, person, items, count } = tokio::task::spawn_blocking(move || decode_assets(input)).await.map_err(|_| invalid())??;
    let (person, items) = store
        .db
        .execute_write(move |tx| {
            let created = person.map(|p| s::create_person(tx, p)).transpose()?;
            let rows = items.into_iter().map(|x| s::library_upsert(tx, x)).collect::<s::Result<Vec<_>>>()?;
            Ok((created, rows))
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(TavernImportResultV1 {
        detected_kind: kind,
        created_person: person.map(TryInto::try_into).transpose()?,
        created_items: items.into_iter().map(item).collect::<Result<_, _>>()?,
        alternate_greeting_count: count,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn library_list_v1(state: State<'_, AppState>, kind: Option<LibraryKindV1>, include_deleted: bool) -> Result<Vec<LibraryItemV1>, IpcErrorV1> {
    let kind = kind.map(encode).transpose()?;
    ready(&state)?
        .db
        .execute_read(move |tx| s::library_list(tx, kind.as_deref(), include_deleted))
        .await
        .map_err(|e| track(&state, e))?
        .into_iter()
        .map(item)
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn library_upsert_v1(state: State<'_, AppState>, input: UpsertLibraryItemInputV1) -> Result<LibraryItemV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let x = tokio::task::spawn_blocking(move || {
        validate_data(input.kind, &input.data_json)?;
        if let Some(raw) = &input.raw_json {
            if raw.len() > t::MAX_IMPORT_BYTES || serde_json::from_str::<serde_json::Value>(raw).is_err() {
                return Err(invalid());
            }
        }
        Ok(s::LibraryInput {
            id: input.id.map(required).transpose()?,
            name: required(input.name)?,
            kind: encode(input.kind)?,
            scope: encode(input.scope)?,
            scope_id: input.scope_id.map(required).transpose()?,
            enabled: input.enabled,
            sort_order: input.sort_order,
            data_json: input.data_json,
            raw_json: input.raw_json,
        })
    })
    .await
    .map_err(|_| invalid())??;
    item(store.db.execute_write(move |tx| s::library_upsert(tx, x)).await.map_err(|e| track(&state, e))?)
}

#[tauri::command]
#[specta::specta]
pub async fn library_soft_delete_v1(state: State<'_, AppState>, id: String) -> Result<LibraryDeleteResultV1, IpcErrorV1> {
    let id = required(id)?;
    let key = id.clone();
    let store = ready(&state)?.operation().await;
    let at = store
        .db
        .execute_write(move |tx| s::library_soft_delete(tx, &key))
        .await
        .map_err(|e| track(&state, e))?;
    let permanent = purge_if_permanent(&store, "library_item", std::slice::from_ref(&id))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(LibraryDeleteResultV1 {
        id,
        deleted_at_ms: at.to_string(),
        permanent,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn story_bind_library_v1(state: State<'_, AppState>, input: BindStoryLibraryInputV1) -> Result<StoryLibraryBindingV1, IpcErrorV1> {
    let story = required(input.story_id)?;
    let preset = input.preset_id.map(required).transpose()?;
    let books = ids(input.lorebook_ids)?;
    ready(&state)?.operation().await
        .db
        .execute_write(move |tx| s::story_bind_library(tx, &story, preset.as_deref(), &books))
        .await
        .map(binding)
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn story_get_library_binding_v1(state: State<'_, AppState>, story_id: String) -> Result<StoryLibraryBindingV1, IpcErrorV1> {
    let id = required(story_id)?;
    ready(&state)?
        .db
        .execute_read(move |tx| s::library_binding(tx, &id))
        .await
        .map(binding)
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn story_create_with_greeting_v1(state: State<'_, AppState>, input: CreateStoryWithGreetingInputV1) -> Result<StoryTimelineV1, IpcErrorV1> {
    let a = input.story;
    let x = s::CreateStoryInput {
        id: normalize_optional_id(a.id),
        title: required(a.title)?,
        persona_id: normalize_optional_id(a.persona_id),
        clock_driver: encode(a.clock_driver)?,
        initial_clock_at_ms: decimal(a.initial_clock_at_ms)?,
        clock_cap_hours: a.clock_cap_hours,
        meta_json: a.meta_json,
    };
    let character = required(input.character_id)?;
    let audience = ids(input.audience_ids)?;
    let body = content(input.greeting_body)?;
    let alternates = input.alternate_greetings.into_iter().map(content).collect::<Result<_, _>>()?;
    ready(&state)?.operation().await
        .db
        .execute_write(move |tx| s::story_create_with_greeting(tx, x, character, audience, body, alternates))
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn story_select_swipe_v1(state: State<'_, AppState>, story_id: String, seq: String, swipe_index: u32) -> Result<EventRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let id = required(story_id)?;
    let seq = decimal(seq)?;
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| s::mutate_event(tx, hook.as_ref(), &id, seq, s::EventMutation::SelectSwipe(swipe_index)))
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn library_preview_regex_v1(state: State<'_, AppState>, input: RegexPreviewInputV1) -> Result<RegexPreviewResultV1, IpcErrorV1> {
    if input.sample_text.len() > t::MAX_INPUT_BYTES {
        return Err(invalid());
    }
    let id = input.story_id.clone().map(required).transpose()?;
    let character = input.character_name.clone();
    let rows = ready(&state)?
        .db
        .execute_read(move |tx| {
            if let Some(id) = &id {
                s::story(tx, id)?;
            }
            let mut stmt = tx.prepare(
                "SELECT data_json FROM library_items WHERE kind='regex' AND deleted_at IS NULL AND enabled AND
 (scope='global' OR (scope='story' AND scope_id=?1) OR (scope='character' AND scope_id IN (SELECT id FROM person WHERE name=?2 AND deleted_at IS NULL)))
 ORDER BY CASE scope WHEN 'global' THEN 0 WHEN 'character' THEN 1 ELSE 2 END,sort_order,order_key,id",
            )?;
            let data = stmt.query_map((id, character), |r| r.get(0))?;
            Ok(data.collect::<std::result::Result<Vec<String>, _>>()?)
        })
        .await
        .map_err(|e| track(&state, e))?;
    tokio::task::spawn_blocking(move || preview_regex(input, rows)).await.map_err(|_| invalid())?
}

#[tauri::command]
#[specta::specta]
pub async fn generate_preview_prompt_v1(state: State<'_, AppState>, input: StartGenerateInputV1) -> Result<PromptPreviewV1, IpcErrorV1> {
    crate::generation::preview_prompt(ready(&state)?, input).await.map_err(|e| track(&state, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_assets() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../../../plans/contracts/phase3-v1.fixtures.json")).unwrap();
        let data = decode_assets(serde_json::from_value(v["tavernImportInput"].clone()).unwrap()).unwrap();
        assert_eq!(data.person.unwrap().name, "Yuna");
        assert_eq!(data.count, 1);
        let rows: Vec<LibraryItemV1> = serde_json::from_value(v["libraryItems"].clone()).unwrap();
        for item in &rows {
            validate_data(item.kind, &item.data_json).unwrap();
        }
        let out = preview_regex(serde_json::from_value(v["regexPreviewInput"].clone()).unwrap(), vec![rows[2].data_json.clone()]).unwrap();
        assert_eq!(out, serde_json::from_value(v["regexPreviewResult"].clone()).unwrap());
    }
}
