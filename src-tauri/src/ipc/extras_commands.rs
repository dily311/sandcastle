//! IPC command handlers for extended v3 backend features:
//! global search, 30-day trash management, SillyTavern export, cast management,
//! structured SNS feed, and persisted chapters.

use std::collections::BTreeSet;

use story_core as s;
use tauri::State;
use tavern as t;

use crate::{
    ipc::{contract::IpcErrorV1, extras_contract::*, phase1_contract::EventRecordV1},
    tavern_io, AppState,
};

use super::phase1_commands::{content, decimal, encode, error, ids, invalid, ready, required, track};

fn decode<T: serde::de::DeserializeOwned>(value: String) -> Result<T, IpcErrorV1> {
    serde_json::from_value(serde_json::Value::String(value)).map_err(|_| invalid())
}

fn sanitize_file_stem(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim().replace(' ', "_");
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn map_tavern_export_error(err: t::TavernError) -> IpcErrorV1 {
    match err {
        t::TavernError::Limit => error("TAVERN_EXPORT_TOO_LARGE"),
        t::TavernError::Invalid | t::TavernError::InvalidChunk => invalid(),
        _ => error("TAVERN_EXPORT_ERROR"),
    }
}

fn cast_member_v1(c: s::CastMember) -> Result<CastMemberV1, IpcErrorV1> {
    Ok(CastMemberV1 {
        person_id: c.person_id,
        name: c.name,
        kind: decode(c.kind)?,
        added_at_ms: c.added_at_ms.to_string(),
    })
}

fn chapter_marker_v1(m: s::ChapterMarker) -> ChapterMarkerV1 {
    ChapterMarkerV1 {
        seq: m.seq.to_string(),
        uid: m.uid,
        title: m.title,
        after_seq: m.after_seq.to_string(),
        at_ms: m.at_ms.to_string(),
        auto_generated: m.auto_generated,
    }
}

// ---------------------------------------------------------------------------
// 1. Global Cross-Story Search
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn story_search_global_v1(state: State<'_, AppState>, input: GlobalSearchInputV1) -> Result<Vec<GlobalSearchHitV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let query = required(input.query)?;
    let viewers = ids(input.viewer_ids)?;
    if viewers.is_empty() {
        return Err(invalid());
    }
    let limit = input.limit.unwrap_or(50);
    let rows = store
        .db
        .execute_read(move |tx| s::search_global(tx, &query, &viewers, limit))
        .await
        .map_err(|e| track(&state, e))?;
    rows.into_iter()
        .map(|h| {
            Ok(GlobalSearchHitV1 {
                story_id: h.story_id,
                story_title: h.story_title,
                event: h.event.try_into()?,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 2. Trash Listing, Restore & 30-Day Permanent Purge
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn trash_list_v1(state: State<'_, AppState>, retention_days: Option<u32>) -> Result<Vec<TrashItemV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let days = retention_days.unwrap_or(s::DEFAULT_TRASH_RETENTION_DAYS);
    let now = s::now_ms();
    let rows = store
        .db
        .execute_read(move |tx| s::list_trash(tx, days, now))
        .await
        .map_err(|e| track(&state, e))?;
    rows.into_iter()
        .map(|t| {
            Ok(TrashItemV1 {
                entity_kind: decode(t.entity_kind)?,
                id: t.id,
                label: t.label,
                deleted_at_ms: t.deleted_at_ms.to_string(),
                purge_after_ms: t.purge_after_ms.to_string(),
                expired: t.expired,
            })
        })
        .collect()
}

#[tauri::command]
#[specta::specta]
pub async fn trash_restore_v1(
    state: State<'_, AppState>,
    entity_kind: TrashEntityKindV1,
    id: String,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<(), IpcErrorV1> {
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let kind = encode(entity_kind)?;
    let target = required(id)?;
    store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            s::restore_trash(tx, &kind, &target)
        })
        .await
        .map_err(|e| track(&state, e))?;
    store.refresh_visibility_epoch().await;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn trash_purge_v1(
    state: State<'_, AppState>,
    input: TrashPurgeInputV1,
    expected_visibility_epoch: Option<String>,
    expected_restore_generation: Option<String>,
) -> Result<TrashPurgeResultV1, IpcErrorV1> {
    let fence = super::fence(expected_visibility_epoch, expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let scope = match input {
        TrashPurgeInputV1::Items { items } => s::PurgeScope::Items(
            items
                .into_iter()
                .map(|x| {
                    Ok(s::TrashKey {
                        entity_kind: encode(x.entity_kind)?,
                        id: required(x.id)?,
                    })
                })
                .collect::<Result<_, IpcErrorV1>>()?,
        ),
        TrashPurgeInputV1::Expired { retention_days } => s::PurgeScope::Expired {
            retention_days: retention_days.unwrap_or(s::DEFAULT_TRASH_RETENTION_DAYS),
            now: s::now_ms(),
        },
        TrashPurgeInputV1::All => s::PurgeScope::All,
    };
    let res = s::purge_trash(&store.db, store.hook.clone(), scope, fence)
        .await
        .map_err(|e| track(&state, e))?;
    store.refresh_visibility_epoch().await;
    Ok(TrashPurgeResultV1 {
        purged_stories: res.purged_stories,
        purged_people: res.purged_people,
        purged_library_items: res.purged_library_items,
        scrubbed_referenced_people: res.scrubbed_referenced_people,
        skipped: res.skipped,
    })
}

// ---------------------------------------------------------------------------
// 3. SillyTavern Character / Lorebook / Bundle Export
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn tavern_export_character_v1(state: State<'_, AppState>, input: TavernExportCharacterInputV1) -> Result<TavernExportResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let person_id = required(input.person_id)?;
    let include_lib = input.include_character_library.unwrap_or(true);
    let base_png = match input.base_png_base64 {
        Some(ref b64) if !b64.trim().is_empty() => Some(t::decode_import(b64).map_err(map_tavern_export_error)?),
        _ => None,
    };
    let pid_for_read = person_id.clone();
    let (person, lib_items) = store
        .db
        .execute_read(move |tx| {
            let p = s::person(tx, &pid_for_read)?;
            let items = if include_lib { s::library_list(tx, None, false)? } else { Vec::new() };
            Ok((p, items))
        })
        .await
        .map_err(|e| track(&state, e))?;
    let base_png = base_png.or_else(|| tavern_io::avatar_png(&store.data_dir, &person));

    let card = tavern_io::card_of(&person, &lib_items);
    let stem = sanitize_file_stem(&card.name, "character");
    let (file_name, mime_type, bytes) = match input.format {
        TavernExportFormatV1::JsonV2 => (
            format!("{stem}.json"),
            "application/json".to_owned(),
            t::export_card_json(&card, false).map_err(map_tavern_export_error)?.into_bytes(),
        ),
        TavernExportFormatV1::JsonV3 => (
            format!("{stem}.v3.json"),
            "application/json".to_owned(),
            t::export_card_json(&card, true).map_err(map_tavern_export_error)?.into_bytes(),
        ),
        TavernExportFormatV1::PngV2 => (
            format!("{stem}.png"),
            "image/png".to_owned(),
            t::export_card_png(&card, base_png.as_deref(), false).map_err(map_tavern_export_error)?,
        ),
        TavernExportFormatV1::PngV3 => (
            format!("{stem}.png"),
            "image/png".to_owned(),
            t::export_card_png(&card, base_png.as_deref(), true).map_err(map_tavern_export_error)?,
        ),
    };
    let size_bytes = u32::try_from(bytes.len()).map_err(|_| error("TAVERN_EXPORT_TOO_LARGE"))?;
    Ok(TavernExportResultV1 {
        file_name,
        mime_type,
        payload_base64: t::encode_base64(&bytes),
        size_bytes,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_export_lorebook_v1(state: State<'_, AppState>, library_item_id: String) -> Result<TavernExportResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let item_id = required(library_item_id)?;
    let item = store
        .db
        .execute_read(move |tx| {
            s::library_list(tx, Some("lorebook"), false)?
                .into_iter()
                .find(|x| x.id == item_id)
                .ok_or(s::StoryCoreError::Domain("LIBRARY_ITEM_NOT_FOUND"))
        })
        .await
        .map_err(|e| track(&state, e))?;

    let book: t::Lorebook = serde_json::from_str(&item.data_json)
        .or_else(|_| t::parse_lorebook(item.data_json.as_bytes()).map_err(|_| invalid()))
        .map_err(|_| invalid())?;
    let json_text = t::export_lorebook_json(&book).map_err(map_tavern_export_error)?;
    let bytes = json_text.into_bytes();
    let size_bytes = u32::try_from(bytes.len()).map_err(|_| error("TAVERN_EXPORT_TOO_LARGE"))?;
    let stem = sanitize_file_stem(&item.name, "lorebook");
    Ok(TavernExportResultV1 {
        file_name: format!("{stem}.lorebook.json"),
        mime_type: "application/json".into(),
        payload_base64: t::encode_base64(&bytes),
        size_bytes,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn tavern_export_bundle_v1(state: State<'_, AppState>, input: TavernExportBundleInputV1) -> Result<TavernExportResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    let person_id = required(input.person_id)?;
    let requested_lorebooks: BTreeSet<String> = ids(input.lorebook_ids)?.into_iter().collect();
    let include_char_lib = input.include_character_library.unwrap_or(true);
    let include_png = input.include_png.unwrap_or(false);
    let base_png = match input.base_png_base64 {
        Some(ref b64) if !b64.trim().is_empty() => Some(t::decode_import(b64).map_err(map_tavern_export_error)?),
        _ => None,
    };

    let pid_for_read = person_id.clone();
    let (person, all_items) = store
        .db
        .execute_read(move |tx| {
            let p = s::person(tx, &pid_for_read)?;
            let items = s::library_list(tx, None, false)?;
            Ok((p, items))
        })
        .await
        .map_err(|e| track(&state, e))?;
    let base_png = base_png.or_else(|| tavern_io::avatar_png(&store.data_dir, &person));

    let card = tavern_io::card_of(&person, if include_char_lib { &all_items } else { &[] });
    let character_card = t::export_card_value(&card, true).map_err(map_tavern_export_error)?;
    let character_png_b64 = if include_png {
        let png = t::export_card_png(&card, base_png.as_deref(), true).map_err(map_tavern_export_error)?;
        Some(t::encode_base64(&png))
    } else {
        None
    };

    let mut lorebooks = Vec::new();
    let mut regex_scripts = Vec::new();
    let mut seen_lore = BTreeSet::new();
    for item in &all_items {
        let owned_by_char = include_char_lib && item.scope == "character" && item.scope_id.as_deref() == Some(&person.id);
        if item.kind == "lorebook" && (requested_lorebooks.contains(&item.id) || owned_by_char) {
            if !seen_lore.insert(item.id.clone()) {
                continue;
            }
            let book: t::Lorebook = serde_json::from_str(&item.data_json)
                .or_else(|_| t::parse_lorebook(item.data_json.as_bytes()).map_err(|_| invalid()))
                .map_err(|_| invalid())?;
            let canonical_str = t::export_lorebook_json(&book).map_err(map_tavern_export_error)?;
            let data: serde_json::Value = serde_json::from_str(&canonical_str).map_err(|_| invalid())?;
            lorebooks.push(t::ExportedLorebookEntry {
                id: item.id.clone(),
                name: item.name.clone(),
                data,
            });
        } else if item.kind == "regex" && owned_by_char {
            let data: serde_json::Value = serde_json::from_str(&item.data_json).map_err(|_| invalid())?;
            regex_scripts.push(t::ExportedRegexBundleItem {
                id: item.id.clone(),
                name: item.name.clone(),
                data,
            });
        }
    }

    let bundle = t::TavernBundle {
        format: "sandcastle_tavern_bundle_v1".into(),
        format_version: 1,
        exported_at_ms: s::now_ms(),
        character_card,
        character_png_b64,
        lorebooks,
        regex_scripts,
    };
    let json_text = t::export_bundle_json(&bundle).map_err(map_tavern_export_error)?;
    let bytes = json_text.into_bytes();
    let size_bytes = u32::try_from(bytes.len()).map_err(|_| error("TAVERN_EXPORT_TOO_LARGE"))?;
    let stem = sanitize_file_stem(&card.name, "bundle");
    Ok(TavernExportResultV1 {
        file_name: format!("{stem}.sandcastle-bundle.json"),
        mime_type: "application/json".into(),
        payload_base64: t::encode_base64(&bytes),
        size_bytes,
    })
}

// ---------------------------------------------------------------------------
// 4. Direct Multi-Bot Cast (`story_cast`) Management
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn story_list_cast_v1(state: State<'_, AppState>, story_id: String) -> Result<Vec<CastMemberV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let rows = store.db.execute_read(move |tx| s::list_cast(tx, &sid)).await.map_err(|e| track(&state, e))?;
    rows.into_iter().map(cast_member_v1).collect()
}

#[tauri::command]
#[specta::specta]
pub async fn story_add_cast_member_v1(state: State<'_, AppState>, story_id: String, person_id: String) -> Result<Vec<CastMemberV1>, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(story_id)?;
    let pid = required(person_id)?;
    let rows = store
        .db
        .execute_write(move |tx| s::add_cast_member(tx, &sid, &pid))
        .await
        .map_err(|e| track(&state, e))?;
    rows.into_iter().map(cast_member_v1).collect()
}

#[tauri::command]
#[specta::specta]
pub async fn story_remove_cast_member_v1(state: State<'_, AppState>, story_id: String, person_id: String) -> Result<Vec<CastMemberV1>, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(story_id)?;
    let pid = required(person_id)?;
    let rows = store
        .db
        .execute_write(move |tx| s::remove_cast_member(tx, &sid, &pid))
        .await
        .map_err(|e| track(&state, e))?;
    rows.into_iter().map(cast_member_v1).collect()
}

// ---------------------------------------------------------------------------
// 5. Structured SNS Feed (`feed` / `board:*`)
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn surface_sns_post_v1(state: State<'_, AppState>, input: SnsCreatePostInputV1) -> Result<EventRecordV1, IpcErrorV1> {
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let req = s::SnsPostInput {
        story_id: required(input.story_id)?,
        channel: required(input.channel)?,
        actor_id: required(input.actor_id)?,
        audience_ids: ids(input.audience_ids)?,
        body: content(input.body)?,
        tags: input
            .tags
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect(),
        repost_of_seq: input.repost_of_seq.map(decimal).transpose()?,
        at_ms: input.at_ms.map(decimal).transpose()?,
    };
    let ev = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::authorize_write_audience(tx, &req.story_id, &req.channel, Some(&req.actor_id), &req.audience_ids)?;
            s::sns_create_post(tx, req)
        })
        .await
        .map_err(|e| track(&state, e))?;
    ev.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn surface_sns_comment_v1(state: State<'_, AppState>, input: SnsCreateCommentInputV1) -> Result<EventRecordV1, IpcErrorV1> {
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let req = s::SnsCommentInput {
        story_id: required(input.story_id)?,
        channel: required(input.channel)?,
        parent_event_seq: decimal(input.parent_event_seq)?,
        actor_id: required(input.actor_id)?,
        audience_ids: ids(input.audience_ids)?,
        body: content(input.body)?,
        at_ms: input.at_ms.map(decimal).transpose()?,
    };
    let ev = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            s::authorize_write_audience(tx, &req.story_id, &req.channel, Some(&req.actor_id), &req.audience_ids)?;
            s::authorize_event_access(tx, &req.story_id, req.parent_event_seq)?;
            s::sns_create_comment(tx, req)
        })
        .await
        .map_err(|e| track(&state, e))?;
    ev.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn surface_sns_react_v1(state: State<'_, AppState>, input: SnsReactInputV1) -> Result<EventRecordV1, IpcErrorV1> {
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let seq = decimal(input.post_seq)?;
    let actor = required(input.actor_id)?;
    let reaction = required(input.reaction)?;
    let hook = store.hook.clone();
    let ev = store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            let post = s::authorize_event_access(tx, &sid, seq)?;
            let persona = s::active_persona(tx, &sid)?;
            if persona.as_deref() != Some(actor.as_str()) && !s::non_persona_cast(tx, &sid)?.contains(&actor) {
                return Err(s::INVALID);
            }
            if post.channel == "feed" && !post.audience_ids.contains(&actor) {
                return Err(s::INVALID);
            }
            s::sns_toggle_reaction(tx, hook.as_ref(), &sid, seq, &actor, &reaction)
        })
        .await
        .map_err(|e| track(&state, e))?;
    ev.try_into()
}

#[tauri::command]
#[specta::specta]
pub async fn surface_sns_list_feed_v1(state: State<'_, AppState>, input: SnsListFeedInputV1) -> Result<Vec<SnsFeedPostV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(input.story_id)?;
    let channel = required(input.channel)?;
    let viewers = ids(input.viewer_ids)?;
    let limit = input.limit.unwrap_or(50);
    let posts = store
        .db
        .execute_read(move |tx| {
            let sight = s::authorize_visibility_scope(tx, &sid, Some(&channel), Some(&viewers))?;
            s::sns_list_feed(tx, &sid, &channel, &sight.viewers, limit)
        })
        .await
        .map_err(|e| track(&state, e))?;
    posts
        .into_iter()
        .map(|p| {
            let reactions = p
                .reactions
                .into_iter()
                .map(|(reaction, actor_ids)| SnsReactionBucketV1 { reaction, actor_ids })
                .collect();
            let comments = p
                .comments
                .into_iter()
                .map(|c| {
                    Ok(SnsCommentV1 {
                        event: c.event.try_into()?,
                        parent_event_seq: c.parent_event_seq.to_string(),
                    })
                })
                .collect::<Result<Vec<_>, IpcErrorV1>>()?;
            Ok(SnsFeedPostV1 {
                event: p.event.try_into()?,
                tags: p.tags,
                repost_of_seq: p.repost_of_seq.map(|n| n.to_string()),
                reactions,
                comments,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// 6. Persisted Chapters & Idempotent Auto-Splitting
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn chapter_list_v1(state: State<'_, AppState>, story_id: String, viewer_ids: Vec<String>) -> Result<Vec<ChapterMarkerV1>, IpcErrorV1> {
    let store = ready(&state)?;
    let sid = required(story_id)?;
    let viewers = ids(viewer_ids)?;
    let rows = store
        .db
        .execute_read(move |tx| s::list_chapters(tx, &sid, &viewers))
        .await
        .map_err(|e| track(&state, e))?;
    Ok(rows.into_iter().map(chapter_marker_v1).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn chapter_split_v1(state: State<'_, AppState>, input: ChapterSplitInputV1) -> Result<ChapterSplitResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let after_seq = decimal(input.after_seq)?;
    let title = required(input.title)?;
    let audience = ids(input.audience_ids)?;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let hook = store.hook.clone();
    let (marker, expired) = store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            s::split_chapter(tx, hook.as_ref(), &sid, after_seq, &title, audience, false)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(ChapterSplitResultV1 {
        chapter: chapter_marker_v1(marker),
        expired_short_term_count: expired,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn chapter_rename_v1(state: State<'_, AppState>, input: ChapterRenameInputV1) -> Result<ChapterMarkerV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let seq = decimal(input.chapter_seq)?;
    let new_title = required(input.new_title)?;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let hook = store.hook.clone();
    let marker = store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            s::rename_chapter(tx, hook.as_ref(), &sid, seq, &new_title)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(chapter_marker_v1(marker))
}

#[tauri::command]
#[specta::specta]
pub async fn chapter_delete_v1(state: State<'_, AppState>, input: ChapterDeleteInputV1) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let seq = decimal(input.chapter_seq)?;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let hook = store.hook.clone();
    store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            s::delete_chapter(tx, hook.as_ref(), &sid, seq)
        })
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn chapter_auto_split_v1(state: State<'_, AppState>, input: ChapterAutoSplitInputV1) -> Result<ChapterAutoSplitResultV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sid = required(input.story_id)?;
    let viewers = ids(input.viewer_ids)?;
    let gap_hours = input.gap_hours.unwrap_or(6);
    let max_events = input.max_events_per_chapter.unwrap_or(40);
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let hook = store.hook.clone();
    let (markers, expired) = store
        .db
        .execute_write(move |tx| {
            fence.check_restore_first(tx)?;
            s::auto_split_chapters(tx, hook.as_ref(), &sid, &viewers, gap_hours, max_events)
        })
        .await
        .map_err(|e| track(&state, e))?;
    Ok(ChapterAutoSplitResultV1 {
        chapters: markers.into_iter().map(chapter_marker_v1).collect(),
        expired_short_term_count: expired,
    })
}

/// How long stories are and where they branched, in the order asked. Up to 500 stories.
#[tauri::command]
#[specta::specta]
pub async fn story_lengths_v1(state: State<'_, AppState>, story_ids: Vec<String>) -> Result<Vec<StoryLengthV1>, IpcErrorV1> {
    if story_ids.len() > 500 {
        return Err(invalid());
    }
    ready(&state)?
        .db
        .execute_read(move |tx| {
            story_ids
                .into_iter()
                .map(|story_id| {
                    let (entries, forked_at) = crate::previews::length(tx, &story_id)?;
                    Ok(StoryLengthV1 { story_id, entries, forked_at })
                })
                .collect()
        })
        .await
        .map_err(|e| track(&state, e))
}

/// Last words for story cards, in the order asked. Up to 500 stories.
#[tauri::command]
#[specta::specta]
pub async fn story_previews_v1(state: State<'_, AppState>, story_ids: Vec<String>) -> Result<Vec<StoryPreviewV1>, IpcErrorV1> {
    if story_ids.len() > 500 {
        return Err(invalid());
    }
    ready(&state)?
        .db
        .execute_read(move |tx| {
            story_ids
                .into_iter()
                .map(|story_id| {
                    let text = crate::previews::last_words(tx, &story_id)?;
                    Ok(StoryPreviewV1 { story_id, text })
                })
                .collect()
        })
        .await
        .map_err(|e| track(&state, e))
}

/// Who appears in each story, for grouping and filtering the list. Stories without characters are left out.
#[tauri::command]
#[specta::specta]
pub async fn story_casts_v1(state: State<'_, AppState>) -> Result<Vec<StoryCastV1>, IpcErrorV1> {
    let rows = ready(&state)?.db.execute_read(s::all_casts).await.map_err(|e| track(&state, e))?;
    let mut casts: Vec<StoryCastV1> = vec![];
    for (story_id, person_id) in rows {
        match casts.last_mut() {
            Some(last) if last.story_id == story_id => last.person_ids.push(person_id),
            _ => casts.push(StoryCastV1 {
                story_id,
                person_ids: vec![person_id],
            }),
        }
    }
    Ok(casts)
}
