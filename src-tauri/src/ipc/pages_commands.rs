//! Lists a page at a time, what is asked of a whole story, and deleting many things at once.

use std::collections::{BTreeSet, HashSet};

use story_core as s;
use tauri::State;

use super::{
    pages_contract::*,
    phase1_commands::{decimal, encode, error, ids, invalid, normalize_optional_id, purge_if_permanent, ready, required, track},
};
use crate::{ipc::contract::IpcErrorV1, outline, pages, AppState};

fn asked(state: &AppState, ask: PageAskV1) -> Result<pages::Ask, IpcErrorV1> {
    let cursor = ask.cursor.map(|at| serde_json::from_str(&at)).transpose().map_err(|_| invalid())?;
    Ok(pages::Ask {
        query: ask.query,
        sort: ask.sort,
        descending: ask.descending,
        cursor,
        limit: ask.limit.clamp(1, 200) as usize,
        korean: crate::media::app_language(ready(state)?) == "Korean",
    })
}
fn next(place: Option<pages::Place>) -> Result<Option<String>, IpcErrorV1> {
    place.map(|at| serde_json::to_string(&at)).transpose().map_err(|_| error("STORY_DB_ERROR"))
}
fn named(value: Option<impl serde::Serialize>) -> Result<Option<String>, IpcErrorV1> {
    value.map(encode).transpose()
}

#[tauri::command]
#[specta::specta]
pub async fn people_page_v1(state: State<'_, AppState>, ask: PageAskV1, filter: PeopleFilterV1) -> Result<PeoplePageV1, IpcErrorV1> {
    let ask = asked(&state, ask)?;
    let filter = pages::PeopleFilter {
        kind: named(filter.kind)?,
        favorite: filter.favorite,
        tag: normalize_optional_id(filter.tag),
    };
    let page = ready(&state)?
        .db
        .execute_read(move |tx| pages::people(tx, &ask, &filter))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(PeoplePageV1 {
        items: page.items,
        next: next(page.next)?,
        total: page.total,
        matched: page.matched,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn library_page_v1(state: State<'_, AppState>, ask: PageAskV1, filter: LibraryFilterV1) -> Result<LibraryPageV1, IpcErrorV1> {
    let ask = asked(&state, ask)?;
    let filter = pages::LibraryFilter {
        kind: named(filter.kind)?,
        scope: named(filter.scope)?,
        scope_id: normalize_optional_id(filter.scope_id),
        enabled: filter.enabled,
    };
    let page = ready(&state)?
        .db
        .execute_read(move |tx| pages::library(tx, &ask, &filter))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(LibraryPageV1 {
        items: page.items,
        next: next(page.next)?,
        total: page.total,
        matched: page.matched,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn story_page_v1(state: State<'_, AppState>, ask: PageAskV1, filter: StoryFilterV1) -> Result<StoryPageV1, IpcErrorV1> {
    let ask = asked(&state, ask)?;
    let filter = pages::StoryFilter {
        persona_id: normalize_optional_id(filter.persona_id),
        person_id: normalize_optional_id(filter.person_id),
        folder: normalize_optional_id(filter.folder),
        branched: filter.branched,
    };
    let page = ready(&state)?
        .db
        .execute_read(move |tx| pages::stories(tx, &ask, &filter))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(StoryPageV1 {
        items: page.items,
        next: next(page.next)?,
        total: page.total,
        matched: page.matched,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn story_outline_v1(state: State<'_, AppState>, input: OutlineInputV1) -> Result<OutlineV1, IpcErrorV1> {
    let seqs = |all: Vec<String>| all.into_iter().map(decimal).collect::<Result<HashSet<_>, _>>();
    let story = required(input.story_id)?;
    let ask = outline::Ask {
        reasoning: state.settings.get().reasoning,
        chapter: input.chapter_seq.map(decimal).transpose()?,
        after: input.after_seq.map(decimal).transpose()?.unwrap_or(0),
        limit: input.limit.min(500) as usize,
        query: input.query,
        only: input.only_seqs.map(seqs).transpose()?,
        hits: seqs(input.hit_seqs)?,
    };
    let found = ready(&state)?
        .db
        .execute_read(move |tx| outline::outline(tx, &story, &ask))
        .await
        .map_err(|e| track(&state, e))?;
    let chapter = |c: outline::Chapter| OutlineChapterV1 {
        seq: c.seq.to_string(),
        title: c.title,
        first: c.first,
        entries: c.entries,
        matched: c.matched,
    };
    let entry = |e: outline::Entry| OutlineEntryV1 {
        number: e.number,
        seq: e.seq.to_string(),
        channel: e.channel,
        words: e.words,
    };
    Ok(OutlineV1 {
        chapters: found.chapters.into_iter().map(chapter).collect(),
        entries: found.entries.into_iter().map(entry).collect(),
        next: found.next.map(|seq| seq.to_string()),
        total: found.total,
        matched: found.matched,
    })
}

/// The number an entry has in its story.
#[tauri::command]
#[specta::specta]
pub async fn story_position_v1(state: State<'_, AppState>, story_id: String, seq: String) -> Result<u32, IpcErrorV1> {
    let (story, seq) = (required(story_id)?, decimal(seq)?);
    let (_, number) = ready(&state)?
        .db
        .execute_read(move |tx| outline::numbers(tx, &story, seq))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(number)
}

#[tauri::command]
#[specta::specta]
pub async fn story_pictures_v1(
    state: State<'_, AppState>,
    story_id: String,
    before_seq: Option<String>,
    limit: u32,
    chapter_seq: Option<String>,
) -> Result<StoryPicturesV1, IpcErrorV1> {
    let chapter = chapter_seq.map(decimal).transpose()?;
    let (story, before) = (required(story_id)?, before_seq.map(decimal).transpose()?);
    let limit = limit.clamp(1, 500) as usize;
    let found = ready(&state)?
        .db
        .execute_read(move |tx| outline::pictures(tx, &story, before, limit, chapter))
        .await
        .map_err(|e| track(&state, e))?;
    let shot = |x: outline::Shot| StoryPictureV1 {
        seq: x.seq.to_string(),
        at_ms: x.at_ms.to_string(),
        sha256: x.sha256,
        channel: x.channel,
        chapter_seq: x.chapter.to_string(),
        source_seq: x.source_seq.map(|s| s.to_string()),
        source_chapter_seq: x.source_chapter.map(|s| s.to_string()),
    };
    Ok(StoryPicturesV1 {
        items: found.shots.into_iter().map(shot).collect(),
        next: found.next.map(|seq| seq.to_string()),
        total: found.total,
    })
}

/// Takes entries out of a story, all of them or none.
#[tauri::command]
#[specta::specta]
pub async fn story_delete_events_v1(
    state: State<'_, AppState>,
    story_id: String,
    seqs: Vec<String>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let story = required(story_id)?;
    let seqs = seqs.into_iter().map(decimal).collect::<Result<BTreeSet<_>, _>>()?;
    let hook = store.hook.clone();
    let seqs: Vec<i64> = seqs.into_iter().collect();
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            for &seq in &seqs {
                s::guard_bookkeeping_mutation(&s::authorize_event_access(tx, &story, seq)?)?;
            }
            s::delete_events(tx, hook.as_ref(), &story, &seqs)
        })
        .await
        .map_err(|e| track(&state, e))
}

/// Deletes presets, books, and the like, all of them or none. `false` means they are in the trash.
#[tauri::command]
#[specta::specta]
pub async fn library_delete_v1(
    state: State<'_, AppState>,
    item_ids: Vec<String>,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<bool, IpcErrorV1> {
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let items: Vec<String> = ids(item_ids)?.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
    let store = ready(&state)?.operation().await;
    let gone = items.clone();
    let held = store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            gone.iter().try_for_each(|id| s::library_soft_delete(tx, id).map(drop))?;
            s::VisibilityFence::held_generation(tx)
        })
        .await
        .map_err(|e| track(&state, e))?;
    purge_if_permanent(&store, "library_item", &items, held).await.map_err(|e| track(&state, e))
}
