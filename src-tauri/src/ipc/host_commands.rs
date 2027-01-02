use serde_json::{json, Value};
use story_core as s;
use tauri::State;
use tavern as t;

use super::phase1_commands::{content, ids, normalize_optional_id, ready, required, track};
use super::*;

fn words(list: Vec<String>) -> Vec<String> {
    list.into_iter().map(|w| w.trim().to_owned()).filter(|w| !w.is_empty()).collect()
}
fn member((person, tie): (s::PersonRecord, s::HostTie)) -> Result<HostMemberV1, IpcErrorV1> {
    Ok(HostMemberV1 {
        person: person.try_into()?,
        always: tie.always,
        keys: tie.keys,
        aliases: tie.aliases,
    })
}
struct Host {
    preset: Option<String>,
    cast: Vec<(s::PersonRecord, s::HostTie)>,
    kinds: Vec<String>,
}
fn read(tx: &s::StoryTransaction<'_>, id: &str) -> s::Result<Host> {
    let meta: Value = serde_json::from_str(&s::person(tx, id)?.meta_json).unwrap_or_default();
    let own = s::library_list(tx, None, false)?;
    Ok(Host {
        preset: meta["presetId"].as_str().map(str::to_owned),
        cast: s::host_cast(tx, id)?,
        kinds: own.into_iter().filter(|i| i.scope_id.as_deref() == Some(id)).map(|i| i.kind).collect(),
    })
}
fn host_v1(person_id: String, host: Host) -> Result<HostV1, IpcErrorV1> {
    let count = |kind: &str| host.kinds.iter().filter(|k| *k == kind).count() as u32;
    Ok(HostV1 {
        lorebooks: count("lorebook"),
        regexes: count("regex"),
        status_panels: count("status_panel"),
        preset_id: host.preset,
        cast: host.cast.into_iter().map(member).collect::<Result<_, _>>()?,
        person_id,
    })
}
/// Changes a card, then tells how it is now.
async fn change(
    state: &State<'_, AppState>,
    host: String,
    write: impl FnOnce(&s::StoryTransaction<'_>, &str) -> s::Result<()> + Send + 'static,
) -> Result<HostV1, IpcErrorV1> {
    let store = ready(state)?.operation().await;
    let id = required(host)?;
    let now = {
        let id = id.clone();
        store.db.execute_write(move |tx| {
            write(tx, &id)?;
            read(tx, &id)
        })
    };
    host_v1(id, now.await.map_err(|e| track(state, e))?)
}

#[tauri::command]
#[specta::specta]
pub async fn host_get_v1(state: State<'_, AppState>, person_id: String) -> Result<HostV1, IpcErrorV1> {
    let id = required(person_id)?;
    let host = {
        let id = id.clone();
        ready(&state)?.db.execute_read(move |tx| read(tx, &id)).await
    };
    host_v1(id, host.map_err(|e| track(&state, e))?)
}

#[tauri::command]
#[specta::specta]
pub async fn host_cast_upsert_v1(state: State<'_, AppState>, input: HostCastUpsertInputV1) -> Result<HostV1, IpcErrorV1> {
    let name = required(input.name)?;
    let id = normalize_optional_id(input.person_id);
    let (always, card_json) = (input.always, input.card_json);
    let (keys, aliases) = (words(input.keys), words(input.aliases));
    change(&state, input.host_id, move |tx, host| {
        let order = match &id {
            Some(id) => s::tie_of(&s::person(tx, id)?).ok_or(s::INVALID)?.order,
            None => 0,
        };
        let tie = s::HostTie {
            id: host.into(),
            order,
            always,
            keys,
            aliases,
        };
        s::upsert_member(tx, s::MemberInput { id, name, card_json, tie }).map(drop)
    })
    .await
}

/// `person_ids` are all of them, in the new order.
#[tauri::command]
#[specta::specta]
pub async fn host_cast_reorder_v1(state: State<'_, AppState>, host_id: String, person_ids: Vec<String>) -> Result<HostV1, IpcErrorV1> {
    let order = ids(person_ids)?;
    change(&state, host_id, move |tx, host| s::order_members(tx, host, &order)).await
}

/// Stories they are already in keep them.
#[tauri::command]
#[specta::specta]
pub async fn host_cast_remove_v1(state: State<'_, AppState>, host_id: String, person_id: String) -> Result<HostV1, IpcErrorV1> {
    let id = required(person_id)?;
    change(&state, host_id, move |tx, host| match s::tie_of(&s::person(tx, &id)?) {
        Some(tie) if tie.id == host => s::release_member(tx, &id),
        _ => Err(s::INVALID),
    })
    .await
}

/// Copies people into a card. Without `to`, copies them out as characters. The copies come back.
#[tauri::command]
#[specta::specta]
pub async fn host_cast_copy_v1(state: State<'_, AppState>, person_ids: Vec<String>, to: Option<String>) -> Result<Vec<PersonRecordV1>, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let people = ids(person_ids)?;
    let to = normalize_optional_id(to);
    let copies = store
        .db
        .execute_write(move |tx| people.iter().map(|id| s::copy_person(tx, id, to.as_deref())).collect::<s::Result<Vec<_>>>())
        .await
        .map_err(|e| track(&state, e))?;
    copies.into_iter().map(TryInto::try_into).collect()
}

pub(crate) fn from_lorebook(tx: &s::StoryTransaction<'_>, host: &str, book: &str, entries: &[String], original: LoreOriginalV1) -> s::Result<()> {
    let item = s::library_list(tx, Some("lorebook"), false)?
        .into_iter()
        .find(|i| i.id == book)
        .ok_or(s::INVALID)?;
    let lore = t::parse_lorebook(item.data_json.as_bytes()).map_err(|_| s::INVALID)?;
    for id in entries {
        let entry = lore.entries.iter().find(|e| e.uid == *id).ok_or(s::INVALID)?;
        let keys = words(entry.keys.clone());
        let name = Some(entry.comment.trim()).filter(|c| !c.is_empty()).or(keys.first().map(String::as_str));
        let input = s::MemberInput {
            id: None,
            name: name.ok_or(s::INVALID)?.to_owned(),
            card_json: Some(json!({ "description": entry.content }).to_string()),
            tie: s::HostTie {
                id: host.into(),
                always: entry.constant,
                keys,
                ..Default::default()
            },
        };
        s::upsert_member(tx, input)?;
    }
    if original == LoreOriginalV1::Keep {
        return Ok(());
    }
    let mut data: Value = serde_json::from_str(&item.data_json).map_err(|_| s::INVALID)?;
    // The same order as the parsed entries, whichever form the book has.
    let chosen: Vec<bool> = lore.entries.iter().map(|e| entries.contains(&e.uid)).collect();
    let mut chosen = chosen.into_iter();
    let mut keep = |entry: &mut Value| {
        let taken = chosen.next().unwrap_or_default();
        if taken {
            entry["enabled"] = false.into();
            if entry.get("disable").is_some() {
                entry["disable"] = true.into();
            }
        }
        !(taken && original == LoreOriginalV1::Delete)
    };
    match &mut data["entries"] {
        Value::Array(list) => list.retain_mut(&mut keep),
        Value::Object(map) => map.retain(|_, e| keep(e)),
        _ => return Err(s::INVALID),
    }
    let input = s::LibraryInput {
        id: Some(item.id),
        kind: item.kind,
        name: item.name,
        scope: item.scope,
        scope_id: item.scope_id,
        enabled: item.enabled,
        sort_order: item.sort_order,
        data_json: data.to_string(),
        raw_json: Some(item.raw_json),
    };
    s::library_upsert(tx, input).map(drop)
}

/// Makes people of a card from entries of a lorebook.
#[tauri::command]
#[specta::specta]
pub async fn host_cast_from_lorebook_v1(state: State<'_, AppState>, input: HostCastFromLorebookInputV1) -> Result<HostV1, IpcErrorV1> {
    let book = required(input.lorebook_id)?;
    let entries = ids(input.entry_ids)?;
    let original = input.original;
    change(&state, input.host_id, move |tx, host| from_lorebook(tx, host, &book, &entries, original)).await
}

/// Starts a story with everything in place, or not at all.
#[tauri::command]
#[specta::specta]
pub async fn story_start_v1(state: State<'_, AppState>, input: StoryStartInputV1) -> Result<StoryRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let start = s::StartInput {
        from: match input.from {
            StoryStartFromV1::Host { id } => s::StartFrom::Host(required(id)?),
            StoryStartFromV1::People { ids: people } => s::StartFrom::People(ids(people)?),
            StoryStartFromV1::Story { id } => s::StartFrom::Story(required(id)?),
        },
        title: input.title,
        persona_id: normalize_optional_id(input.persona_id),
        cast_ids: input.cast_ids.map(ids).transpose()?,
        opener_id: normalize_optional_id(input.opener_id),
        openings: input.openings.into_iter().map(content).collect::<Result<_, _>>()?,
        meta_json: input.meta_json,
        writes_first: input.writes_first,
    };
    store
        .db
        .execute_write(move |tx| s::start_story(tx, start))
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}

/// The people of a story who are not in the scene now.
#[tauri::command]
#[specta::specta]
pub async fn scene_absent_get_v1(state: State<'_, AppState>, story_id: String) -> Result<Vec<String>, IpcErrorV1> {
    let story = required(story_id)?;
    ready(&state)?
        .db
        .execute_read(move |tx| s::absent(tx, &story))
        .await
        .map_err(|e| track(&state, e))
}

/// Writes down who is not in the scene from here on. `body` says it in the words of the person.
#[tauri::command]
#[specta::specta]
pub async fn scene_absent_set_v1(
    state: State<'_, AppState>,
    story_id: String,
    absent_ids: Vec<String>,
    body: String,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<EventRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let (story, absent, body) = (required(story_id)?, ids(absent_ids)?, content(body)?);
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::set_absent(tx, &story, absent, body)
        })
        .await
        .map_err(|e| track(&state, e))?
        .try_into()
}
