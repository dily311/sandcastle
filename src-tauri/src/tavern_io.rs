//! Moves characters, images, chats, and library items between the store and SillyTavern files.
//! Images are staged as blobs first; the rows that name them commit together afterwards.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufReader, Read},
    path::Path,
    time::{Duration, Instant},
};

use serde_json::Value;
use sha2::{Digest, Sha256};
use story_core::{self as s, StoryCoreError::Domain, StoryTransaction as Tx};
use sync_core::blobs::{self, Blob};
use tavern::{self as t, Archive, ArchiveWriter, CharxImage, ImageSlot, UserFile};
use tokio::runtime::Handle;

use crate::{ipc::*, story_store::StoryStore};

pub type Progress<'a> = &'a dyn Fn(u32, u32);
const PARSE: s::StoryCoreError = Domain("TAVERN_PARSE_ERROR");
const EXPORT: s::StoryCoreError = Domain("TAVERN_EXPORT_ERROR");
const EVERY: Duration = Duration::from_millis(100);

fn parse_error(err: t::TavernError) -> s::StoryCoreError {
    match err {
        t::TavernError::Limit => Domain("TAVERN_IMPORT_TOO_LARGE"),
        t::TavernError::Regex => s::INVALID,
        _ => PARSE,
    }
}

struct Ticker<'a> {
    report: Progress<'a>,
    total: u32,
    done: u32,
    last: Option<Instant>,
}
impl<'a> Ticker<'a> {
    fn new(report: Progress<'a>, total: usize) -> Self {
        Self {
            report,
            total: total as u32,
            done: 0,
            last: None,
        }
    }
    fn tick(&mut self) {
        self.done += 1;
        if self.done == self.total || self.last.is_none_or(|at| at.elapsed() >= EVERY) {
            self.last = Some(Instant::now());
            (self.report)(self.done, self.total);
        }
    }
}

// ---------------------------------------------------------------------------
// Single files
// ---------------------------------------------------------------------------

pub struct Decoded {
    pub kind: t::Kind,
    pub person: Option<s::CreatePersonInput>,
    pub items: Vec<s::LibraryInput>,
    pub greetings: u32,
    pub warnings: Vec<String>,
    /// The picture that carried the card.
    pub avatar: Option<Vec<u8>>,
}

fn json(value: impl serde::Serialize) -> s::Result<String> {
    serde_json::to_string(&value).map_err(|_| s::INVALID)
}

/// `scope` applies to library files. Everything inside a character belongs to that character.
pub fn decode(bytes: Vec<u8>, name: &str, scope: (&str, Option<String>)) -> s::Result<Decoded> {
    let kind = t::detect(&bytes).map_err(parse_error)?;
    let mut out = Decoded {
        kind,
        person: None,
        items: vec![],
        greetings: 0,
        warnings: vec![],
        avatar: None,
    };
    let (mut scope, mut owner) = (scope.0.to_owned(), scope.1);
    let mut rows: Vec<(&str, String, Option<String>)> = vec![];
    if kind == t::Kind::Character {
        let imported = t::parse_card_import(&bytes).map_err(parse_error)?;
        let card = imported.value;
        out.warnings = imported.warnings;
        out.greetings = card.alternate_greetings.len() as u32;
        let id = s::new_id();
        scope = "character".into();
        owner = Some(id.clone());
        out.person = Some(s::CreatePersonInput {
            id: Some(id),
            kind: "character".into(),
            name: card.name.clone(),
            card_json: Some(json(&card)?),
            meta_json: Some(json(serde_json::json!({"creator_notes":card.creator_notes,"tags":card.tags}))?),
        });
        if let Some(book) = card.character_book {
            rows.push(("lorebook", json(book)?, None));
        }
        if !card.regex_scripts.is_empty() || !out.warnings.is_empty() {
            let raw = imported.original_regex.map(json).transpose()?;
            rows.push(("regex", json(card.regex_scripts)?, raw));
        }
        out.avatar = t::image_type(&bytes).is_some().then_some(bytes);
    } else {
        let raw = String::from_utf8(bytes).map_err(|_| PARSE)?;
        let bytes = raw.as_bytes();
        let (label, data) = match kind {
            t::Kind::Preset => {
                let imported = t::parse_preset_import(bytes).map_err(parse_error)?;
                out.warnings = imported.warnings;
                ("preset", json(imported.value)?)
            }
            t::Kind::Lorebook => ("lorebook", json(t::parse_lorebook(bytes).map_err(parse_error)?)?),
            t::Kind::Regex => {
                let imported = t::parse_regex_scripts_import(bytes).map_err(parse_error)?;
                out.warnings = imported.warnings;
                ("regex", json(imported.value)?)
            }
            t::Kind::QuickReply => ("quick_reply", json(t::parse_quick_replies(bytes).map_err(parse_error)?)?),
            t::Kind::Character => return Err(s::INVALID),
        };
        rows.insert(0, (label, data, Some(raw)));
    }
    for warning in &mut out.warnings {
        *warning = format!("{name}: {warning}");
    }
    out.items = rows
        .into_iter()
        .map(|(kind, data_json, raw_json)| s::LibraryInput {
            id: None,
            kind: kind.into(),
            name: name.to_owned(),
            scope: scope.clone(),
            scope_id: owner.clone(),
            enabled: true,
            sort_order: 0,
            data_json,
            raw_json,
        })
        .collect();
    Ok(out)
}

fn stage_image(dir: &Path, bytes: &[u8]) -> s::Result<Blob> {
    let (mime, _) = t::image_type(bytes).ok_or(s::INVALID)?;
    Blob::stage(dir, mime, bytes)
}

fn place(assets: &mut s::EntityAssets, slot: ImageSlot, sha: String) {
    match slot {
        ImageSlot::Avatar => assets.avatar_blob_sha256 = Some(sha),
        ImageSlot::Background => assets.background_blob_sha256 = Some(sha),
        ImageSlot::Expression(label) => match assets.expressions.iter_mut().find(|(l, _)| *l == label) {
            Some((_, old)) => *old = sha,
            None => assets.expressions.push((label, sha)),
        },
    }
}

fn register(tx: &Tx<'_>, assets: &mut s::EntityAssets, images: Vec<(ImageSlot, Blob)>) -> s::Result<()> {
    for (slot, blob) in images {
        blob.register(tx)?;
        place(assets, slot, blob.sha256);
    }
    Ok(())
}

pub type Created = (Option<s::PersonRecord>, Vec<s::LibraryItem>);
/// Active rows in the same namespace as the decoded file's primary object.
pub fn conflicts(tx: &Tx<'_>, decoded: &Decoded) -> s::Result<Vec<TavernImportConflictV1>> {
    let matched = if let Some(person) = &decoded.person {
        s::list_people(tx, false)?
            .into_iter()
            .filter(|p| p.kind == person.kind && p.name == person.name)
            .map(|p| TavernImportConflictV1 {
                id: p.id,
                name: p.name,
                updated_at_ms: p.updated_at_ms.to_string(),
                chat_replace_token: None,
            })
            .collect()
    } else if let Some(item) = decoded.items.first() {
        matching_items(tx, item)?
            .into_iter()
            .map(|i| TavernImportConflictV1 {
                id: i.id,
                name: i.name,
                updated_at_ms: i.updated_at.to_string(),
                chat_replace_token: None,
            })
            .collect()
    } else {
        vec![]
    };
    Ok(matched)
}

fn matching_items(tx: &Tx<'_>, item: &s::LibraryInput) -> s::Result<Vec<s::LibraryItem>> {
    Ok(s::library_list(tx, Some(&item.kind), false)?
        .into_iter()
        .filter(|i| i.name == item.name && i.scope == item.scope && i.scope_id == item.scope_id)
        .collect())
}

fn replace_item(item: &mut s::LibraryInput, existing: s::LibraryItem) {
    item.id = Some(existing.id);
    item.enabled = existing.enabled;
    item.sort_order = existing.sort_order;
    if item.raw_json.is_none() {
        item.raw_json = Some(item.data_json.clone());
    }
}

#[cfg(test)]
pub async fn commit(store: &StoryStore, decoded: Decoded, images: Vec<(ImageSlot, Blob)>) -> s::Result<Created> {
    commit_with_overwrite(store, decoded, images, None).await
}

pub async fn commit_with_overwrite(
    store: &StoryStore,
    decoded: Decoded,
    mut images: Vec<(ImageSlot, Blob)>,
    overwrite: Option<TavernImportConflictV1>,
) -> s::Result<Created> {
    if let Some(avatar) = &decoded.avatar {
        if !images.iter().any(|(slot, _)| *slot == ImageSlot::Avatar) {
            images.push((ImageSlot::Avatar, stage_image(&store.data_dir, avatar)?));
        }
    }
    store
        .db
        .execute_write(move |tx| {
            if let Some(target) = &overwrite {
                if !conflicts(tx, &decoded)?.contains(target) {
                    return Err(s::INVALID);
                }
            }
            let Decoded { person, mut items, .. } = decoded;
            let mut person = if let Some(p) = person {
                if let Some(target) = &overwrite {
                    let previous = s::person(tx, &target.id)?;
                    let mut meta: Value = serde_json::from_str(&previous.meta_json).map_err(|_| s::INVALID)?;
                    let patch: Value = serde_json::from_str(p.meta_json.as_deref().unwrap_or("{}")).map_err(|_| s::INVALID)?;
                    let fields = meta.as_object_mut().ok_or(s::INVALID)?;
                    for (key, value) in patch.as_object().ok_or(s::INVALID)? {
                        fields.insert(key.clone(), value.clone());
                    }
                    for item in &mut items {
                        item.scope_id = Some(target.id.clone());
                        let mut candidates = matching_items(tx, item)?;
                        if candidates.len() > 1 {
                            // Never guess which of the character's same-name library entries to replace.
                            return Err(s::INVALID);
                        }
                        if let Some(existing) = candidates.pop() {
                            replace_item(item, existing);
                        }
                    }
                    Some(s::update_person(
                        tx,
                        s::UpdatePersonInput {
                            id: target.id.clone(),
                            name: Some(p.name),
                            card_json: p.card_json,
                            meta_json: Some(json(meta)?),
                        },
                    )?)
                } else {
                    Some(s::create_person(tx, p)?)
                }
            } else {
                if let Some(target) = &overwrite {
                    let item = items.first_mut().ok_or(s::INVALID)?;
                    let existing = matching_items(tx, item)?.into_iter().find(|i| i.id == target.id).ok_or(s::INVALID)?;
                    replace_item(item, existing);
                }
                None
            };
            if let Some(created) = person.as_mut().filter(|_| !images.is_empty()) {
                let mut assets = s::EntityAssets::from_meta(&created.meta_json);
                register(tx, &mut assets, images)?;
                *created = s::set_person_assets(tx, &created.id, &assets)?;
            }
            let items = items.into_iter().map(|x| s::library_upsert(tx, x)).collect::<s::Result<_>>()?;
            Ok((person, items))
        })
        .await
}

// ---------------------------------------------------------------------------
// Chats
// ---------------------------------------------------------------------------

pub struct ChatTarget {
    pub story_id: Option<String>,
    pub title: Option<String>,
    pub persona_id: String,
    pub character_id: String,
    pub channel: String,
}
pub struct ImportedChat {
    pub story_id: String,
    pub events: u32,
    pub swipes: u32,
    pub warnings: Vec<String>,
    /// Fresh placeholders created in the same transaction as the chat, never an existing identity.
    pub created_people: Vec<(String, String)>,
}

/// Missing selections are explicit placeholders. Existing selected IDs must still resolve and have
/// the requested kind. This helper never accepts a story ID or appends to an existing chat.
pub struct NewChatTarget {
    pub title: Option<String>,
    pub persona_id: Option<String>,
    pub character_id: Option<String>,
    pub channel: String,
    pub source_owner: Option<String>,
}

// Keep source references inert, even when a label is a 64-hex token recognized by blob indexing.
fn reference_parts(value: &str) -> Vec<String> {
    let mut chunks = vec![];
    let mut part = String::new();
    for (i, ch) in value.chars().take(512).enumerate() {
        if i.is_multiple_of(32) && !part.is_empty() {
            chunks.push(std::mem::take(&mut part));
        }
        part.push(ch);
    }
    if !part.is_empty() {
        chunks.push(part);
    }
    chunks
}

fn character_source(log: &t::TavernChatLog, owner: Option<&str>) -> String {
    let header = log.header.character_name.trim();
    if !header.is_empty() && header != "Character" {
        return header.to_owned();
    }
    log.messages
        .iter()
        .find(|m| !m.is_user && !m.is_system && !m.name.trim().is_empty())
        .map(|m| m.name.trim().to_owned())
        .or_else(|| owner.filter(|name| !name.trim().is_empty()).map(str::to_owned))
        .unwrap_or_else(|| "Unknown character".into())
}

fn new_chat_person(
    tx: &Tx<'_>,
    selected: Option<String>,
    kind: &str,
    source: &str,
    owner: Option<&str>,
    made: &mut Vec<(String, String)>,
) -> s::Result<String> {
    if let Some(id) = selected {
        let person = s::person(tx, &id)?;
        if person.kind != kind {
            return Err(s::INVALID);
        }
        return Ok(id);
    }
    let label: String = source.chars().take(96).collect();
    let missing = if kind == "character" { "missing card" } else { "missing persona" };
    let person = s::create_person(
        tx,
        s::CreatePersonInput {
            id: None,
            kind: kind.into(),
            name: format!("{label} ({missing})"),
            // The descriptive card has not been supplied. Never invent a character's personality.
            card_json: None,
            meta_json: Some(json(serde_json::json!({"tavernImportPlaceholder": {
                "kind": kind, "sourceNameParts": reference_parts(source), "sourceNameTruncated": source.chars().count() > 512, "sourceOwnerParts": owner.map(reference_parts),
            }}))?),
        },
    )?;
    made.push((kind.into(), person.id.clone()));
    Ok(person.id)
}

/// The target must still be idle and carry the exact title/identity and previewed state.
/// Retain the prior story as a normal visible version, not as expiring trash.
fn chat_conflict(tx: &Tx<'_>, story: &s::StoryRecord) -> s::Result<TavernImportConflictV1> {
    let cast = s::non_persona_cast(tx, &story.id)?;
    let meta: Value = serde_json::from_str(&story.meta_json).unwrap_or_default();
    let has_work: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM scheduled_events WHERE story_id=?1 AND status IN ('pending','dispatched'))
         OR EXISTS(SELECT 1 FROM proactive_policies WHERE story_id=?1 AND enabled=1)
         OR EXISTS(SELECT 1 FROM held_drafts WHERE story_id=?1 AND status='pending')
         OR EXISTS(SELECT 1 FROM generation_group_reservations WHERE story_id=?1 AND status='reserved')",
        [&story.id],
        |row| row.get(0),
    )?;
    let valid_people = story.persona_id.as_ref().is_some_and(|id| s::person(tx, id).is_ok_and(|p| p.kind == "persona"))
        && cast.iter().any(|id| s::person(tx, id).is_ok_and(|p| p.kind == "character"));
    let token = if has_work || !valid_people || meta["later"].as_array().is_some_and(|items| !items.is_empty()) {
        None
    } else {
        let revs: (i64, i64) = tx.query_row("SELECT count(*),coalesce(sum(rev),0) FROM event WHERE story_id=?", [&story.id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        let version = serde_json::json!({"id":story.id,"name":story.title,"updatedAt":story.updated_at_ms,
            "tip":s::tip_seq_including_deleted(tx,&story.id)?,"eventRevs":revs,"restore":s::current_restore_generation(tx)?,
            "persona":story.persona_id,"cast":cast,"meta":story.meta_json,"parent":story.parent_id,"forkSeq":story.fork_seq,"forkRev":story.fork_revision});
        Some(format!("{:x}", Sha256::digest(version.to_string().as_bytes())))
    };
    Ok(TavernImportConflictV1 {
        id: story.id.clone(),
        name: story.title.clone(),
        updated_at_ms: story.updated_at_ms.to_string(),
        chat_replace_token: token,
    })
}

/// Both standalone preview and replacement parse the very same bounded bytes. The replacement
/// cannot use a different file after the user chooses its target.
pub fn checked_chat_source(bytes: &[u8], expected: Option<&str>) -> s::Result<(String, t::TavernChatLog)> {
    let fingerprint = format!("{:x}", Sha256::digest(bytes));
    if expected.is_some_and(|hash| hash != fingerprint) {
        return Err(s::INVALID);
    }
    Ok((fingerprint, t::parse_chat_jsonl(bytes).map_err(parse_error)?))
}

pub fn preview_chat_replacement(tx: &Tx<'_>, title: &str) -> s::Result<Vec<TavernImportConflictV1>> {
    let mut matches = s::list_stories(tx, false)?
        .into_iter()
        .filter(|story| story.title == title)
        .map(|story| chat_conflict(tx, &story))
        .collect::<s::Result<Vec<_>>>()?;
    matches.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(matches)
}

pub fn replace_chat(
    tx: &Tx<'_>,
    hook: &dyn s::EventMutationHook,
    log: t::TavernChatLog,
    target: NewChatTarget,
    data_dir: &Path,
    confirmed: TavernImportConflictV1,
) -> s::Result<ImportedChat> {
    let prior = s::story(tx, &confirmed.id)?;
    if confirmed.chat_replace_token.is_none()
        || chat_conflict(tx, &prior)? != confirmed
        || target.title.as_deref() != Some(prior.title.as_str())
        || target.channel != "scene"
        || target.persona_id.is_none()
        || target.persona_id != prior.persona_id
        || target
            .character_id
            .as_ref()
            .is_none_or(|id| !s::non_persona_cast(tx, &prior.id).is_ok_and(|cast| cast.contains(id)))
    {
        return Err(s::INVALID);
    }
    // No old content is touched until the new independent import is complete in this transaction.
    let mut result = import_new_chat(tx, hook, log, target, data_dir)?;
    let stamp = chrono::Utc::now().format("%Y-%m-%d %H:%M:%S%.3f UTC").to_string();
    let previous_title = format!("{} (Previous version {stamp})", prior.title);
    s::update_story(
        tx,
        s::UpdateStoryInput {
            id: prior.id.clone(),
            title: Some(previous_title.clone()),
            persona_id: None,
            clear_persona: false,
            meta_json: None,
            meta_patch: None,
        },
    )?;
    // Previous-version pointer is provenance only; never use it to inherit prompt context.
    s::update_story(
        tx,
        s::UpdateStoryInput {
            id: result.story_id.clone(),
            title: None,
            persona_id: None,
            clear_persona: false,
            meta_json: None,
            meta_patch: Some(json(serde_json::json!({"tavernPreviousVersionStoryId":prior.id}))?),
        },
    )?;
    result.warnings.push(format!(
        "Previous story kept without expiry as '{previous_title}'. No earlier history or related records were moved."
    ));
    Ok(result)
}

pub fn import_new_chat(tx: &Tx<'_>, hook: &dyn s::EventMutationHook, log: t::TavernChatLog, target: NewChatTarget, data_dir: &Path) -> s::Result<ImportedChat> {
    let mut made = vec![];
    let user = chat_user(&log);
    let character = character_source(&log, target.source_owner.as_deref());
    let persona_id = new_chat_person(tx, target.persona_id, "persona", &user, None, &mut made)?;
    let character_id = new_chat_person(tx, target.character_id, "character", &character, target.source_owner.as_deref(), &mut made)?;
    let mut result = import_chat_with_assets(
        tx,
        hook,
        log,
        ChatTarget {
            story_id: None,
            title: target.title,
            persona_id,
            character_id,
            channel: target.channel,
        },
        Some(data_dir),
    )?;
    for (kind, _) in &made {
        let source = if kind == "character" { &character } else { &user };
        let name: String = source.chars().take(96).collect();
        result.warnings.push(format!("{name}: missing {kind}; imported with a new marked placeholder."));
    }
    result.created_people = made;
    Ok(result)
}

const MAX_RAW_HEADER: usize = 64 * 1024;
const MAX_RAW_EXTRA: usize = 32 * 1024;
const MAX_RAW_EXTRAS: usize = 128 * 1024;
/// Keys of `chat_metadata` this app writes itself.
const OWN_HEADER: [&str; 3] = ["variables", "sandcastle", "sandcastleStoryId"];
const OWN_EXTRA: &str = "sandcastle";
type Fields = serde_json::Map<String, Value>;

fn within(fields: &Fields, most: usize) -> bool {
    !fields.is_empty() && serde_json::to_string(fields).is_ok_and(|text| text.len() <= most)
}
struct ImportAssets<'a, 'tx> {
    tx: &'a Tx<'tx>,
    story: &'a str,
    channel: &'a str,
    data_dir: Option<&'a Path>,
    people: &'a [String],
}
fn may_show(assets: &ImportAssets<'_, '_>, sha: &str) -> bool {
    let Ok(bytes) = assets
        .tx
        .query_row("SELECT byte_len FROM sync_blobs WHERE sha256=?", [sha], |r| r.get::<_, i64>(0))
    else {
        return false;
    };
    s::authorize_blob_read(assets.tx, sha, Some(assets.story), Some(assets.channel), None).is_ok()
        && assets
            .data_dir
            .is_none_or(|dir| u64::try_from(bytes).ok().is_some_and(|expected| blobs::stored_len(dir, sha) == Some(expected)))
}

/// A missing external reference is retained only as inert pieces, not as a blob/person binding.
fn unavailable_reference(kind: &str, reference: &str, label: &str, position: Option<u32>, context: Option<&str>) -> Value {
    serde_json::json!({"kind":kind,"referenceParts":reference_parts(reference),"labelParts":reference_parts(label),"textOffset":position,"contextParts":context.map(reference_parts)})
}

fn keep_unavailable(refs: Vec<Value>, budget: &mut usize, unavailable_count: &mut usize, retained_count: &mut usize) -> Vec<Value> {
    *unavailable_count += refs.len();
    let mut kept = vec![];
    for reference in refs {
        // The metadata budget includes JSON punctuation and the containing collection.
        let cost = reference.to_string().len().saturating_add(8);
        if cost <= *budget {
            *budget -= cost;
            *retained_count += 1;
            kept.push(reference);
        }
    }
    kept
}

/// Pictures this story cannot show and private variables without an explicitly mapped owner stay
/// inactive. A missing private owner must never become a different person or a public value.
fn game_from(
    assets: &ImportAssets<'_, '_>,
    header: &Value,
    unavailable: &mut Vec<Value>,
    inactive_private: &mut HashSet<String>,
    invalid_game: &mut bool,
) -> Option<Value> {
    let mut game = header["sandcastle"]["game"].clone();
    if game.is_null() {
        return None;
    }
    if crate::game::validate(&game).is_err() {
        // An invalid game may contain private definitions we cannot reliably interpret. Do not
        // promote their current values to unrelated public variables.
        *invalid_game = true;
        return None;
    }
    if let Some(vars) = game.get_mut("variables").and_then(Value::as_array_mut) {
        vars.retain(|var| {
            if var["visibility"] != "private" {
                return true;
            }
            let owner = var["ownerPersonId"].as_str();
            if owner.is_some_and(|id| assets.people.iter().any(|person| person == id)) {
                return true;
            }
            if let Some(key) = var["key"].as_str().filter(|key| t::valid_key(key)) {
                inactive_private.insert(key.to_owned());
                // Keep only owner/key provenance: a private initial or current value must not be
                // copied into public story metadata when its owner cannot be resolved.
                unavailable.push(unavailable_reference("game-private-owner", owner.unwrap_or_default(), key, None, None));
            }
            false
        });
    }
    if let Some(all) = game.get_mut("backgrounds").and_then(Value::as_object_mut) {
        all.retain(|place, image| {
            let Some(sha) = image["blobSha256"].as_str() else { return false };
            if may_show(assets, sha) {
                true
            } else {
                unavailable.push(unavailable_reference(
                    "game-background",
                    sha,
                    image["label"].as_str().unwrap_or_default(),
                    None,
                    Some(place),
                ));
                false
            }
        });
    }
    Some(game)
}
/// The last values of a file become the values after its last message, without anyone having seen
/// how they came about.
fn set_values(tx: &Tx<'_>, story: &str, header: &Value, inactive_private: &HashSet<String>) -> s::Result<()> {
    let known = header["variables"].as_object().into_iter().flatten();
    let values: Vec<_> = known
        .filter(|(key, value)| !inactive_private.contains(*key) && t::valid_key(key) && (value.is_string() || value.is_number() || value.is_boolean()))
        .take(t::MAX_VARIABLES)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    for part in values.chunks(t::MAX_CHANGES) {
        let keys: Vec<_> = part.iter().map(|(key, _)| key.clone()).collect();
        crate::variables::set_with_effects(tx, story, part.iter().cloned().collect(), "scene", &keys, &[])?;
    }
    Ok(())
}
/// What one swipe brought along: its staging, if it was made for these very words, and the rest.
fn extra_from(assets: &ImportAssets<'_, '_>, swipe: u32, body: &str, mut extra: Fields, unavailable: &mut Vec<Value>) -> (Option<Value>, Option<Value>) {
    let own = extra.remove(OWN_EXTRA).unwrap_or_default();
    let stage = crate::game::StageDirection::parse(own["stage"].clone())
        .ok()
        .filter(|stage| stage.text_hash == crate::script_runtime::body_sha256(body))
        .and_then(|mut stage| {
            stage.swipe = swipe;
            for cue in &mut stage.cues {
                let mut filter = |kind: &str, image: crate::game::ImageRef| {
                    if may_show(assets, &image.blob_sha256) {
                        Some(image)
                    } else {
                        unavailable.push(unavailable_reference(kind, &image.blob_sha256, &image.label, Some(cue.text_offset), None));
                        None
                    }
                };
                cue.background = cue.background.take().and_then(|image| filter("stage-background", image));
                cue.cg = cue.cg.take().and_then(|image| filter("stage-cg", image));
                if let Some(people) = cue.characters.as_mut() {
                    people.retain(|person| {
                        if assets.people.contains(&person.person_id) {
                            true
                        } else {
                            unavailable.push(unavailable_reference(
                                "stage-character",
                                &person.person_id,
                                &person.name,
                                Some(cue.text_offset),
                                Some(&person.expression),
                            ));
                            false
                        }
                    });
                }
            }
            serde_json::to_value(stage).ok()
        });
    (stage, within(&extra, MAX_RAW_EXTRA).then(|| extra.into()))
}

#[cfg(test)]
pub fn import_chat(tx: &Tx<'_>, hook: &dyn s::EventMutationHook, log: t::TavernChatLog, target: ChatTarget) -> s::Result<ImportedChat> {
    import_chat_with_assets(tx, hook, log, target, None)
}
fn import_chat_with_assets(
    tx: &Tx<'_>,
    hook: &dyn s::EventMutationHook,
    log: t::TavernChatLog,
    target: ChatTarget,
    data_dir: Option<&Path>,
) -> s::Result<ImportedChat> {
    let ChatTarget {
        story_id,
        title,
        persona_id,
        character_id,
        channel,
    } = target;
    s::guard_generic_event_write(&channel, "user", None)?;
    s::person_name(tx, &persona_id)?;
    s::person_name(tx, &character_id)?;
    let created = story_id.is_none();
    let story_id = match story_id {
        Some(id) => s::story(tx, &id)?.id,
        None => {
            let name = log.header.character_name.trim();
            let title = title.unwrap_or_else(|| match name {
                "" => "Imported Chat".into(),
                name => format!("{name} — Imported"),
            });
            s::create_story(
                tx,
                s::CreateStoryInput {
                    id: None,
                    title,
                    persona_id: Some(persona_id.clone()),
                    clock_driver: "manual".into(),
                    initial_clock_at_ms: log.messages.iter().find_map(|m| m.at_ms).unwrap_or_else(s::now_ms),
                    clock_cap_hours: None,
                    meta_json: None,
                },
            )?
            .id
        }
    };
    s::add_cast_member(tx, &story_id, &character_id)?;
    let audience = vec![persona_id.clone(), character_id.clone()];
    if s::is_private_channel(&channel) && s::active_persona(tx, &story_id)?.as_deref() != Some(persona_id.as_str()) {
        return Err(s::INVALID);
    }
    let mut unavailable_count = 0usize;
    let mut retained_count = 0usize;
    let mut inactive_private = HashSet::new();
    let mut invalid_game = false;
    if created {
        let header = &log.header.chat_metadata;
        let mut rest = header.as_object().cloned().unwrap_or_default();
        rest.retain(|key, _| !OWN_HEADER.contains(&key.as_str()));
        let mut meta = Fields::new();
        let mut header_budget = MAX_RAW_HEADER;
        if within(&rest, header_budget) {
            header_budget = header_budget.saturating_sub(
                rest.iter()
                    .map(|(key, value)| key.len().saturating_add(value.to_string().len()).saturating_add(8))
                    .sum(),
            );
            meta.insert("tavernRaw".into(), rest.into());
        }
        let assets = ImportAssets {
            tx,
            story: &story_id,
            channel: "scene",
            data_dir,
            people: &audience,
        };
        let mut unavailable = vec![];
        if let Some(game) = game_from(&assets, header, &mut unavailable, &mut inactive_private, &mut invalid_game) {
            meta.insert("game".into(), game);
        }
        let kept = keep_unavailable(unavailable, &mut header_budget, &mut unavailable_count, &mut retained_count);
        if !kept.is_empty() {
            meta.insert("tavernUnavailableRefs".into(), Value::Array(kept));
        }
        let names = serde_json::json!({"userParts":reference_parts(&log.header.user_name),"characterParts":reference_parts(&log.header.character_name)});
        if names.to_string().len() <= header_budget {
            meta.insert("tavernSourceNames".into(), names);
        }
        if !meta.is_empty() {
            tx.execute("UPDATE story SET meta_json=? WHERE id=?", (Value::Object(meta).to_string(), &story_id))?;
        }
    }
    let mut out = ImportedChat {
        story_id,
        events: 0,
        swipes: 0,
        warnings: vec![],
        created_people: vec![],
    };
    for mut msg in log.messages {
        msg.extras.resize(msg.swipes.len().max(1), Fields::new());
        let (kind, actor_id) = if msg.is_system {
            ("system", None)
        } else if msg.is_user {
            ("user", Some(persona_id.clone()))
        } else {
            ("assistant", Some(character_id.clone()))
        };
        let body = msg.swipes.first().unwrap_or(&msg.mes).clone();
        if body.trim().is_empty() {
            continue;
        }
        // Story time is parsed as a wall clock; the visible real time should
        // retain the original offset on dates that supply one.
        let original_real_at_ms = msg
            .send_date
            .as_deref()
            .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok())
            .map(|date| date.timestamp_millis())
            .or(msg.at_ms);
        let event = s::append_imported_event(
            tx,
            s::AppendEventInput {
                story_id: out.story_id.clone(),
                uid: None,
                channel: channel.clone(),
                kind: kind.into(),
                actor_id,
                place: None,
                body,
                audience_ids: audience.clone(),
                at_ms: msg.at_ms,
                meta_json: None,
            },
            original_real_at_ms,
        )?;
        out.events += 1;
        let mut chosen = None;
        let mut kept = vec![(0u32, 0usize)];
        for (i, swipe) in msg.swipes.iter().enumerate().skip(1).filter(|(_, swipe)| !swipe.trim().is_empty()) {
            let (_, index) = s::append_swipe(tx, hook, &out.story_id, event.seq, swipe.clone())?;
            out.swipes += 1;
            kept.push((index, i));
            if i == msg.swipe_id {
                chosen = Some(index);
            }
        }
        if msg.swipes.len() > 1 {
            s::mutate_event(tx, hook, &out.story_id, event.seq, s::EventMutation::SelectSwipe(chosen.unwrap_or(0)))?;
        }
        if let Some(text) = msg.reasoning {
            let meta = crate::generation::reasoning_meta(text)?;
            s::mutate_event(tx, hook, &out.story_id, event.seq, s::EventMutation::EditMeta(meta))?;
        }
        let shown = if msg.swipes.len() > 1 { chosen.unwrap_or(0) } else { 0 };
        let now = s::winner(tx, &out.story_id, event.seq)?;
        let mut meta: Value = serde_json::from_str(&now.meta_json).map_err(|_| s::INVALID)?;
        let mut left = MAX_RAW_EXTRAS;
        if !msg.name.trim().is_empty() {
            let source = serde_json::json!(reference_parts(&msg.name));
            left = left.saturating_sub(source.to_string().len());
            meta["tavernSourceNameParts"] = source;
        }
        let assets = ImportAssets {
            tx,
            story: &out.story_id,
            channel: &channel,
            data_dir,
            people: &audience,
        };
        for (index, i) in kept {
            let body = msg.swipes.get(i).unwrap_or(&msg.mes);
            let mut unavailable = vec![];
            let (stage, raw) = extra_from(&assets, index, body, std::mem::take(&mut msg.extras[i]), &mut unavailable);
            let preserved = keep_unavailable(unavailable, &mut left, &mut unavailable_count, &mut retained_count);
            if !preserved.is_empty() {
                meta["tavernUnavailableRefs"][index.to_string()] = Value::Array(preserved);
            }
            let raw = raw.filter(|raw| {
                let size = raw.to_string().len();
                let fits = size <= left;
                left -= if fits { size } else { 0 };
                fits
            });
            for (value, key, other) in [(stage, "stage", "otherStages"), (raw, "tavernExtraRaw", "otherTavernExtraRaw")] {
                match value {
                    Some(value) if index == shown => meta[key] = value,
                    Some(value) => meta[other][index.to_string()] = value,
                    None => {}
                }
            }
        }
        let meta = meta.to_string();
        if meta != now.meta_json {
            s::mutate_event(tx, hook, &out.story_id, event.seq, s::EventMutation::EditMeta(meta))?;
        }
    }
    if unavailable_count > 0 {
        out.warnings.push(format!(
            "{unavailable_count} unavailable asset or person references were left inactive; {retained_count} original references retained as inert metadata."
        ));
    }
    if !inactive_private.is_empty() {
        out.warnings.push(format!(
            "{} private game variables had no mapped owner; their values were not imported or made public. Keep the original file to recover them.",
            inactive_private.len()
        ));
    }
    if invalid_game {
        out.warnings
            .push("Invalid imported game metadata: its values were left inactive; the chat text was imported.".into());
    }
    if created && channel == "scene" && !invalid_game {
        set_values(tx, &out.story_id, &log.header.chat_metadata, &inactive_private)?;
    }
    // A new story continues where the chat ended.
    let last = s::timeline(tx, &out.story_id, None, &[], 1)?.events.pop();
    if let Some(event) = last.filter(|_| created) {
        // Import establishes the baseline. It is not an interactive clock transition.
        let clock = s::ClockState {
            driver: "manual".into(),
            clock_at_ms: event.at_ms,
            anchor_real_at_ms: None,
            paused: false,
            cap_hours: None,
        };
        s::apply_clock(tx, &out.story_id, &clock)?;
        s::set_initial_clock(tx, &out.story_id, &clock)?;
    }
    Ok(out)
}

/// What goes into the head of a file: what came with the story, the values as they are now, and the
/// settings of its game. A file of one private room tells nothing of the rest of the story.
fn header_of(tx: &Tx<'_>, story: &s::StoryRecord, whole: bool) -> s::Result<Value> {
    let own = serde_json::json!({ "sandcastleStoryId": story.id });
    if !whole {
        return Ok(own);
    }
    let mut meta: Value = serde_json::from_str(&story.meta_json).unwrap_or_default();
    let mut header = meta["tavernRaw"].as_object().cloned().unwrap_or_default();
    header.extend(own.as_object().cloned().unwrap_or_default());
    let panels = crate::variables::panels(tx, &story.id)?;
    let mut now = crate::variables::replay_for_viewers(tx, &story.id, &panels, crate::variables::VisibilityScope::SceneAll, None)?;
    let truth = crate::variables::compute(tx, &story.id, &panels, None, None)?;
    crate::variables::with_game(&mut now, &truth, None, true);
    let keys: std::collections::BTreeSet<_> = now.state.defs.keys().chain(now.state.values.keys()).collect();
    let values: Fields = keys
        .into_iter()
        .filter_map(|key| Some((key.clone(), t::text(&now.state.get(key)?).into())))
        .collect();
    if !values.is_empty() {
        header.insert("variables".into(), values.into());
    }
    if meta["game"].is_object() {
        header.insert(OWN_EXTRA.into(), serde_json::json!({ "game": meta["game"].take() }));
    }
    Ok(header.into())
}
/// What goes with one swipe. Its staging is bound anew to the words as they stand in the file.
fn extra_to(meta: &Value, swipe: &s::SwipeRecord, told: &str) -> Fields {
    let slot = |key: &str, other: &str| {
        let value = if swipe.is_active {
            &meta[key]
        } else {
            &meta[other][swipe.swipe_index.to_string()]
        };
        value.clone()
    };
    let mut extra = slot("tavernExtraRaw", "otherTavernExtraRaw").as_object().cloned().unwrap_or_default();
    let stage = crate::game::StageDirection::parse(slot("stage", "otherStages")).ok();
    if let Some(mut stage) = stage.filter(|stage| stage.text_hash == crate::script_runtime::body_sha256(&swipe.body)) {
        stage.text_hash = crate::script_runtime::body_sha256(told);
        extra.insert(OWN_EXTRA.into(), serde_json::json!({ "stage": stage }));
    }
    extra
}

/// `whole` files tell the state of the whole story, not only what one room heard.
pub fn chat_log(tx: &Tx<'_>, story: &s::StoryRecord, events: Vec<s::EventRecord>, whole: bool) -> s::Result<t::TavernChatLog> {
    let persona = story.persona_id.as_deref();
    let user_name = persona.and_then(|id| s::person_name(tx, id).ok()).unwrap_or_else(|| "User".into());
    let mut character_name = None;
    let mut messages = Vec::with_capacity(events.len());
    for event in events
        .into_iter()
        .filter(|e| e.kind != "chapter" && !s::BOOKKEEPING_KINDS.contains(&e.kind.as_str()))
    {
        let is_user = event.kind == "user" || (event.actor_id.is_some() && event.actor_id.as_deref() == persona);
        let is_system = matches!(event.kind.as_str(), "system" | "narrator");
        let name = match event.actor_name {
            Some(name) => name,
            None if is_user => user_name.clone(),
            None if is_system => "System".into(),
            None => character_name.clone().unwrap_or_else(|| story.title.clone()),
        };
        if !is_user && !is_system && character_name.is_none() {
            character_name = Some(name.clone());
        }
        let swipes = s::list_swipes(tx, &story.id, event.seq)?;
        let reasoning = crate::generation::reasoning_of(&event.meta_json);
        let meta: Value = serde_json::from_str(&event.meta_json).unwrap_or_default();
        let told: Vec<_> = swipes.iter().map(|x| t::strip_variables(&x.body)).collect();
        messages.push(t::TavernChatMessage {
            extras: swipes.iter().zip(&told).map(|(swipe, told)| extra_to(&meta, swipe, told)).collect(),
            reasoning,
            name,
            is_user,
            is_system,
            send_date: Some(event.at_ms.to_string()),
            mes: t::strip_variables(&event.body),
            swipe_id: swipes.iter().position(|x| x.is_active).unwrap_or(0),
            swipes: told,
            at_ms: Some(event.at_ms),
        });
    }
    Ok(t::TavernChatLog {
        header: t::TavernChatHeader {
            user_name,
            character_name: character_name.unwrap_or_else(|| story.title.clone()),
            create_date: Some(story.created_at_ms.to_string()),
            chat_metadata: header_of(tx, story, whole)?,
        },
        messages,
    })
}

// ---------------------------------------------------------------------------
// Archive import
// ---------------------------------------------------------------------------

type Source = Archive<BufReader<File>>;
fn open(path: &Path) -> s::Result<Source> {
    Archive::open(BufReader::new(File::open(path)?)).map_err(parse_error)
}

type Decisions = HashMap<String, TavernArchiveDecisionV1>;

fn archive_key(entry: &t::ArchiveEntry) -> String {
    format!("entry:{}", entry.path.join("/"))
}
fn persona_key(avatar: &str) -> String {
    format!("persona:{avatar}")
}
fn fallback_key(name: &str) -> String {
    format!("fallback:{name}")
}
fn chat_user(log: &t::TavernChatLog) -> String {
    let name = log.messages.iter().find(|m| m.is_user).map_or(&log.header.user_name, |m| &m.name);
    if name.trim().is_empty() {
        "User".into()
    } else {
        name.trim().to_owned()
    }
}

fn scan_row(key: String, kind: &str, name: String) -> TavernArchiveCollisionV1 {
    TavernArchiveCollisionV1 {
        key,
        kind: kind.into(),
        name,
        matches: vec![],
    }
}
fn scan_decoded(key: String, decoded: &Decoded) -> Option<TavernArchiveCollisionV1> {
    if let Some(p) = &decoded.person {
        Some(scan_row(key, &p.kind, p.name.clone()))
    } else {
        decoded.items.first().map(|i| scan_row(key, &i.kind, i.name.clone()))
    }
}

fn digest_file(path: &Path) -> s::Result<String> {
    let mut file = BufReader::new(File::open(path)?);
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Only name/namespace metadata is retained; each untrusted archive entry is read through the bounded parser.
fn duplicate_personas(people: &[t::Persona]) -> HashSet<String> {
    let mut seen = HashSet::new();
    people.iter().filter(|p| !seen.insert(&p.name)).map(|p| p.name.clone()).collect()
}
fn persona_display(persona: &t::Persona, duplicates: &HashSet<String>) -> String {
    let stem = Path::new(&persona.avatar).file_stem().and_then(|s| s.to_str()).unwrap_or_default().trim();
    if duplicates.contains(&persona.name) && !stem.is_empty() {
        stem.to_owned()
    } else {
        persona.name.clone()
    }
}

fn scan_archive(archive: &mut Source, path: &Path) -> s::Result<Vec<TavernArchiveCollisionV1>> {
    if archive.is_charx() {
        let charx = archive.charx().map_err(parse_error)?;
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("character");
        let decoded = decode(charx.card, name, ("global", None))?;
        if decoded.person.is_none() {
            return Err(PARSE);
        }
        return Ok(scan_decoded("charx:card".into(), &decoded).into_iter().collect());
    }
    if !archive.entries.iter().any(|e| e.user_file().is_some()) {
        return Err(PARSE);
    }
    let mut rows = vec![];
    let mut paths = HashSet::new();
    let mut settings = None;
    let mut personas_file = None;
    let mut chat_users = HashSet::new();
    for entry in archive.entries.clone() {
        let Some(kind) = entry.user_file() else { continue };
        let key = archive_key(&entry);
        // A duplicate path cannot be identified unambiguously by the preview or by the chat-owner map.
        if !paths.insert(key.clone()) {
            return Err(PARSE);
        }
        match kind {
            // The archive owner is its filename. No need to inflate a PNG and parse the
            // embedded card twice just to discover a display name during preview.
            UserFile::Character => rows.push(scan_row(key, "character", entry.stem().into())),
            UserFile::Lorebook | UserFile::Preset | UserFile::Regex | UserFile::QuickReply => {
                if let Ok(decoded) = archive
                    .read(&entry)
                    .map_err(parse_error)
                    .and_then(|b| decode(b, entry.stem(), ("global", None)))
                {
                    if (kind == UserFile::Character) == decoded.person.is_some() {
                        rows.extend(scan_decoded(key, &decoded));
                    }
                }
            }
            UserFile::Chat(_) => {
                if let Ok(log) = archive.read(&entry).and_then(|b| t::parse_chat_jsonl(&b)) {
                    chat_users.insert(chat_user(&log));
                    rows.push(scan_row(key, "chat", entry.stem().into()));
                }
            }
            UserFile::Settings | UserFile::Personas => {
                let slot = if kind == UserFile::Settings { &mut settings } else { &mut personas_file };
                if slot.replace(entry).is_some() {
                    return Err(PARSE);
                }
            }
            _ => {}
        }
    }
    let mut avatars = HashSet::new();
    let mut names = HashSet::new();
    let mut persona_rows = Vec::new();
    for entry in personas_file.iter().chain(&settings) {
        if let Ok(people) = archive.read(entry).and_then(|b| t::parse_personas(&b)) {
            for p in people {
                if avatars.insert(p.avatar.clone()) {
                    names.insert(p.name.clone());
                    persona_rows.push(p);
                }
            }
        }
    }
    let duplicates = duplicate_personas(&persona_rows);
    for p in persona_rows {
        rows.push(scan_row(persona_key(&p.avatar), "persona", persona_display(&p, &duplicates)));
    }
    if let Some(entry) = &settings {
        if let Ok(Some(_)) = archive.read(entry).and_then(|b| t::settings_regex_source(&b)) {
            rows.push(scan_row("settings:regex".into(), "regex", "SillyTavern".into()));
        }
    }
    let mut fallbacks: Vec<_> = chat_users.difference(&names).cloned().collect();
    fallbacks.sort();
    for name in fallbacks {
        rows.push(scan_row(fallback_key(&name), "persona_fallback", name));
    }
    Ok(rows)
}

fn collisions_for(tx: &Tx<'_>, mut rows: Vec<TavernArchiveCollisionV1>) -> s::Result<Vec<TavernArchiveCollisionV1>> {
    let mut known: HashMap<(String, String), Vec<TavernImportConflictV1>> = HashMap::new();
    for person in s::list_people(tx, false)? {
        let candidate = TavernImportConflictV1 {
            id: person.id,
            name: person.name.clone(),
            updated_at_ms: person.updated_at_ms.to_string(),
            chat_replace_token: None,
        };
        // Source-labelled placeholders are deliberately not named like real people. Retain their
        // original alias as an explicit fallback reuse option; never match it automatically.
        if person.kind == "persona" {
            let meta: Value = serde_json::from_str(&person.meta_json).unwrap_or_default();
            let placeholder = &meta["tavernImportPlaceholder"];
            let source = placeholder
                .get("sourceNameParts")
                .filter(|_| placeholder["kind"] == "persona" && placeholder["sourceNameTruncated"] == false)
                .and_then(Value::as_array)
                .and_then(|parts| parts.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
                .map(|pieces| pieces.concat())
                .filter(|name| !name.trim().is_empty());
            if let Some(source) = source {
                known.entry(("persona_fallback".into(), source)).or_default().push(candidate.clone());
            }
        }
        known.entry((person.kind, person.name)).or_default().push(candidate);
    }
    for i in s::library_list(tx, None, false)?
        .into_iter()
        .filter(|i| i.scope == "global" && i.scope_id.is_none())
    {
        known.entry((i.kind, i.name.clone())).or_default().push(TavernImportConflictV1 {
            id: i.id,
            name: i.name,
            updated_at_ms: i.updated_at.to_string(),
            chat_replace_token: None,
        });
    }
    let chat_titles: HashSet<_> = rows.iter().filter(|row| row.kind == "chat").map(|row| row.name.as_str()).collect();
    for story in s::list_stories(tx, false)?
        .into_iter()
        .filter(|story| chat_titles.contains(story.title.as_str()))
    {
        known.entry(("chat".into(), story.title.clone())).or_default().push(chat_conflict(tx, &story)?);
    }
    // Same names inside one archive are distinct sources.
    let mut counts = HashMap::new();
    for row in &rows {
        *counts.entry((row.kind.clone(), row.name.clone())).or_insert(0usize) += 1;
    }
    for row in &mut rows {
        let kind = if row.kind == "persona_fallback" { "persona" } else { &row.kind };
        row.matches = known.get(&(kind.into(), row.name.clone())).cloned().unwrap_or_default();
        if row.kind == "persona_fallback" {
            row.matches
                .extend(known.get(&("persona_fallback".into(), row.name.clone())).into_iter().flatten().cloned());
        }
        row.matches.sort_by(|a, b| a.id.cmp(&b.id));
        row.matches.dedup_by(|a, b| a.id == b.id);
    }
    rows.retain(|r| {
        !r.matches.is_empty() || (!matches!(r.kind.as_str(), "character" | "persona") && counts.get(&(r.kind.clone(), r.name.clone())).is_some_and(|n| *n > 1))
    });
    Ok(rows)
}

pub fn preview_archive(store: &StoryStore, path: &Path) -> s::Result<TavernArchivePreviewV1> {
    let fingerprint = digest_file(path)?;
    let mut archive = open(path)?;
    let mut folders = std::collections::BTreeMap::new();
    if !archive.is_charx() {
        for entry in archive.entries.iter().filter(|entry| entry.user_file().is_some()) {
            let folder = entry.path[..entry.path.len() - 1].join("/");
            *folders.entry(if folder.is_empty() { "/".into() } else { folder }).or_default() += 1;
        }
    }
    let rows = scan_archive(&mut archive, path)?;
    let collisions = Handle::current().block_on(store.db.execute_read(move |tx| collisions_for(tx, rows)))?;
    Ok(TavernArchivePreviewV1 {
        fingerprint,
        collisions,
        folders,
    })
}

fn validate_decisions(preview: &TavernArchivePreviewV1, choices: Vec<TavernArchiveDecisionV1>) -> s::Result<Decisions> {
    if choices.len() != preview.collisions.len() {
        return Err(s::INVALID);
    }
    let rows: HashMap<_, _> = preview.collisions.iter().map(|r| (r.key.as_str(), r)).collect();
    let mut decisions = HashMap::new();
    let mut overwritten = HashSet::new();
    for choice in choices {
        let row = rows.get(choice.key.as_str()).ok_or(s::INVALID)?;
        let valid = match choice.action {
            TavernArchiveActionV1::AddNew | TavernArchiveActionV1::Skip => choice.target.is_none(),
            TavernArchiveActionV1::Overwrite => {
                row.kind != "persona_fallback"
                    && choice
                        .target
                        .as_ref()
                        .is_some_and(|t| row.matches.contains(t) && (row.kind != "chat" || t.chat_replace_token.is_some()) && overwritten.insert(t.id.clone()))
            }
            TavernArchiveActionV1::Reuse => row.kind == "persona_fallback" && choice.target.as_ref().is_some_and(|t| row.matches.contains(t)),
        };
        if !valid || decisions.insert(choice.key.clone(), choice).is_some() {
            return Err(s::INVALID);
        }
    }
    Ok(decisions)
}

pub fn import_archive_checked(
    store: &StoryStore,
    path: &Path,
    fingerprint: &str,
    choices: Vec<TavernArchiveDecisionV1>,
    progress: Progress<'_>,
) -> s::Result<TavernArchiveImportResultV1> {
    let preview = preview_archive(store, path)?;
    if preview.fingerprint != fingerprint {
        return Err(s::INVALID);
    }
    let decisions = validate_decisions(&preview, choices)?;
    import_archive_planned(store, path, progress, Some(decisions))
}

/// Runs on a blocking thread because archives are read synchronously.
pub fn import_archive(store: &StoryStore, path: &Path, progress: Progress<'_>) -> s::Result<TavernArchiveImportResultV1> {
    import_archive_planned(store, path, progress, None)
}
fn import_archive_planned(store: &StoryStore, path: &Path, progress: Progress<'_>, decisions: Option<Decisions>) -> s::Result<TavernArchiveImportResultV1> {
    let mut archive = open(path)?;
    if archive.is_charx() {
        return import_charx(store, &mut archive, path, progress, decisions.as_ref().and_then(|d| d.get("charx:card")));
    }
    if !archive.entries.iter().any(|e| e.user_file().is_some()) {
        return Err(PARSE);
    }
    let mut import = FolderImport {
        store,
        db: Handle::current(),
        out: empty(TavernArchiveKindV1::UserFolder),
        ticker: Ticker::new(progress, archive.entries.len()),
        decisions,
    };
    import.out.counts.warnings.append(&mut archive.skipped);
    import.run(&mut archive)?;
    Ok(import.out)
}

fn empty(kind: TavernArchiveKindV1) -> TavernArchiveImportResultV1 {
    TavernArchiveImportResultV1 {
        kind,
        created_person_ids: vec![],
        created_regex_item_ids: vec![],
        created_story_ids: vec![],
        counts: Default::default(),
    }
}

fn import_charx(
    store: &StoryStore,
    archive: &mut Source,
    path: &Path,
    progress: Progress<'_>,
    decision: Option<&TavernArchiveDecisionV1>,
) -> s::Result<TavernArchiveImportResultV1> {
    let mut out = empty(TavernArchiveKindV1::Charx);
    if decision.is_some_and(|d| d.action == TavernArchiveActionV1::Skip) {
        out.counts.warnings.push("character: skipped".into());
        return Ok(out);
    }
    let charx = archive.charx().map_err(parse_error)?;
    let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("character");
    let decoded = decode(charx.card, name, ("global", None))?;
    if decoded.person.is_none() {
        return Err(PARSE);
    }
    let mut ticker = Ticker::new(progress, charx.images.len());
    let mut images = vec![];
    for (slot, image) in charx.images {
        let staged = match image {
            CharxImage::Entry(entry) => archive.read(&entry).map_err(parse_error),
            CharxImage::Inline(bytes) => Ok(bytes),
        }
        .and_then(|bytes| stage_image(&store.data_dir, &bytes));
        match staged {
            Ok(blob) => images.push((slot, blob)),
            Err(s::StoryCoreError::Io(err)) => return Err(err.into()),
            Err(_) => out.counts.warnings.push(format!("{slot:?}")),
        }
        ticker.tick();
    }
    if charx.skipped > 0 {
        out.counts.warnings.push(format!("{} assets are remote, missing, or not images", charx.skipped));
    }
    out.counts.warnings.append(&mut archive.skipped);
    out.counts.images = images.len() as u32;
    let warnings = decoded.warnings.clone();
    let (person, items) = Handle::current().block_on(commit_with_overwrite(store, decoded, images, decision.and_then(|d| d.target.clone())))?;
    out.counts.warnings.extend(warnings);
    out.counts.characters = 1;
    out.count_items(&items);
    out.created_person_ids.extend(person.map(|p| p.id));
    Ok(out)
}

impl TavernArchiveImportResultV1 {
    fn count_items(&mut self, items: &[s::LibraryItem]) {
        self.counts.count_items(items);
        self.created_regex_item_ids
            .extend(items.iter().filter(|item| item.kind == "regex").map(|item| item.id.clone()));
    }
}

impl TavernArchiveCountsV1 {
    fn count_items(&mut self, items: &[s::LibraryItem]) {
        for item in items {
            match item.kind.as_str() {
                "lorebook" => self.lorebooks += 1,
                "preset" => self.presets += 1,
                "regex" => self.regex_sets += 1,
                _ => self.quick_replies += 1,
            }
        }
    }
}

struct FolderImport<'a> {
    store: &'a StoryStore,
    db: Handle,
    out: TavernArchiveImportResultV1,
    ticker: Ticker<'a>,
    decisions: Option<Decisions>,
}
impl FolderImport<'_> {
    fn decision(&self, key: &str) -> Option<TavernArchiveDecisionV1> {
        self.decisions.as_ref().and_then(|d| d.get(key)).cloned()
    }
    fn skip(&mut self, key: &str, name: &str) -> bool {
        if self.decision(key).is_some_and(|d| d.action == TavernArchiveActionV1::Skip) {
            self.out.counts.warnings.push(format!("{name}: skipped"));
            true
        } else {
            false
        }
    }
    fn overwrite(&self, key: &str) -> Option<TavernImportConflictV1> {
        self.decision(key)
            .filter(|d| d.action == TavernArchiveActionV1::Overwrite)
            .and_then(|d| d.target)
    }
    fn warn(&mut self, name: &str, err: &s::StoryCoreError) {
        self.out.counts.warnings.push(format!("{name}: {}", err.code()));
    }
    /// One broken file does not stop the rest. A lost database or a full disk does.
    fn keep<T>(&mut self, name: &str, result: s::Result<T>) -> s::Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(err @ (s::StoryCoreError::Io(_) | s::StoryCoreError::ActorLost | s::StoryCoreError::Unavailable)) => Err(err),
            Err(err) => {
                self.warn(name, &err);
                Ok(None)
            }
        }
    }
    fn run(&mut self, archive: &mut Source) -> s::Result<()> {
        let mut files: Vec<(UserFile, t::ArchiveEntry)> = vec![];
        let mut backgrounds = 0;
        for entry in &archive.entries {
            match entry.user_file() {
                Some(UserFile::Background) => backgrounds += 1,
                Some(kind) => files.push((kind, entry.clone())),
                None => {}
            }
        }
        if backgrounds > 0 {
            self.out.counts.warnings.push(format!("backgrounds: {backgrounds} images have no place here"));
        }
        let mut images: HashMap<String, Vec<(String, t::ArchiveEntry)>> = HashMap::new();
        let mut avatars = HashMap::new();
        let mut chats = vec![];
        let mut characters = vec![];
        let mut library = vec![];
        let mut settings = None;
        let mut personas_file = None;
        for (kind, entry) in files {
            match kind {
                UserFile::Character => characters.push(entry),
                UserFile::CharacterImage(owner, label) => images.entry(owner).or_default().push((label, entry)),
                UserFile::Chat(owner) => chats.push((owner, entry)),
                UserFile::Settings => settings = Some(entry),
                UserFile::Personas => personas_file = Some(entry),
                UserFile::PersonaAvatar => {
                    avatars.insert(entry.name().to_owned(), entry);
                }
                UserFile::Lorebook | UserFile::Preset | UserFile::QuickReply | UserFile::Regex => library.push(entry),
                UserFile::Background => {}
            }
        }
        self.ticker.total = (characters.len() + library.len() + chats.len() + 1) as u32;

        for entry in library {
            let key = archive_key(&entry);
            if self.skip(&key, entry.name()) {
                self.ticker.tick();
                continue;
            }
            let overwrite = self.overwrite(&key);
            let result = archive.read(&entry).map_err(parse_error).and_then(|bytes| {
                let decoded = decode(bytes, entry.stem(), ("global", None))?;
                if decoded.person.is_some() {
                    return Err(PARSE);
                }
                let warnings = decoded.warnings.clone();
                self.db
                    .block_on(commit_with_overwrite(self.store, decoded, vec![], overwrite))
                    .map(|created| (created, warnings))
            });
            if let Some(((_, items), warnings)) = self.keep(entry.name(), result)? {
                self.out.count_items(&items);
                self.out.counts.warnings.extend(warnings);
            }
            self.ticker.tick();
        }

        let mut ids: HashMap<String, String> = HashMap::new();
        let mut stems = HashMap::new();
        for entry in &characters {
            *stems.entry(entry.stem().to_owned()).or_insert(0usize) += 1;
        }
        for entry in characters {
            if self.skip(&archive_key(&entry), entry.name()) {
                images.remove(entry.stem());
                self.ticker.tick();
                continue;
            }
            let mut owned = images.remove(entry.stem()).unwrap_or_default();
            if stems.get(entry.stem()) != Some(&1) && !owned.is_empty() {
                self.warn(entry.stem(), &Domain("PERSON_NOT_FOUND"));
                owned.clear();
            }
            let result = self.character(archive, &entry, owned);
            if let Some(id) = self.keep(entry.name(), result)? {
                if stems.get(entry.stem()) == Some(&1) {
                    ids.insert(entry.stem().to_owned(), id);
                }
            }
            self.ticker.tick();
        }
        for owner in images.into_keys() {
            self.warn(&owner, &Domain("PERSON_NOT_FOUND"));
        }

        let mut personas = self.personas(archive, settings, personas_file, &avatars)?;
        let mut missing_characters = HashMap::new();
        self.ticker.tick();
        for (owner, entry) in chats {
            if self.skip(&archive_key(&entry), entry.name()) {
                self.ticker.tick();
                continue;
            }
            let result = self.chat(
                archive,
                &entry,
                &owner,
                ids.get(&owner).map(String::as_str),
                &mut personas,
                &mut missing_characters,
            );
            if let Some(chat) = self.keep(&format!("{owner}/{}", entry.name()), result)? {
                self.out.counts.chats += 1;
                self.out.created_story_ids.push(chat.story_id);
                for warning in chat.warnings {
                    self.out.counts.warnings.push(format!("{owner}/{}: {warning}", entry.name()));
                }
                for (kind, id) in chat.created_people {
                    if kind == "character" {
                        self.out.counts.characters += 1;
                    } else {
                        self.out.counts.personas += 1;
                    }
                    self.out.created_person_ids.push(id);
                }
            }
            self.ticker.tick();
        }
        Ok(())
    }
    fn character(&mut self, archive: &mut Source, entry: &t::ArchiveEntry, images: Vec<(String, t::ArchiveEntry)>) -> s::Result<String> {
        let mut decoded = decode(archive.read(entry).map_err(parse_error)?, entry.stem(), ("global", None))?;
        decoded.person.as_mut().ok_or(PARSE)?.name = entry.stem().to_owned();
        let mut taken = HashSet::new();
        let mut staged = vec![];
        for (label, image) in images {
            let result = archive
                .read(&image)
                .map_err(parse_error)
                .and_then(|bytes| stage_image(&self.store.data_dir, &bytes));
            if let Some(blob) = self.keep(image.name(), result)? {
                staged.push((ImageSlot::Expression(t::unique(&label, &mut taken)), blob));
            }
        }
        let count = staged.len() as u32;
        let warnings = decoded.warnings.clone();
        let (person, items) = self
            .db
            .block_on(commit_with_overwrite(self.store, decoded, staged, self.overwrite(&archive_key(entry))))?;
        let id = person.ok_or(PARSE)?.id;
        self.out.counts.characters += 1;
        self.out.counts.warnings.extend(warnings);
        self.out.counts.images += count;
        self.out.count_items(&items);
        self.out.created_person_ids.push(id.clone());
        Ok(id)
    }
    /// Created personas by name.
    fn personas(
        &mut self,
        archive: &mut Source,
        settings: Option<t::ArchiveEntry>,
        file: Option<t::ArchiveEntry>,
        avatars: &HashMap<String, t::ArchiveEntry>,
    ) -> s::Result<HashMap<String, Option<String>>> {
        let mut personas = vec![];
        let mut seen = HashSet::new();
        for entry in file.iter().chain(&settings) {
            let result = archive
                .read(entry)
                .map_err(parse_error)
                .and_then(|b| t::parse_personas(&b).map_err(parse_error));
            for persona in self.keep(entry.name(), result)?.unwrap_or_default() {
                if seen.insert(persona.avatar.clone()) {
                    personas.push(persona);
                }
            }
        }
        if let Some(entry) = &settings {
            let result = archive
                .read(entry)
                .map_err(parse_error)
                .and_then(|b| t::settings_regex_source(&b).map_err(parse_error));
            let scripts = self.keep(entry.name(), result)?.flatten();
            if let Some(scripts) = scripts.filter(|_| !self.skip("settings:regex", "settings.json")) {
                let decoded = decode(json(scripts)?.into_bytes(), "SillyTavern", ("global", None));
                let result = decoded.and_then(|decoded| {
                    let warnings = decoded.warnings.clone();
                    self.db
                        .block_on(commit_with_overwrite(self.store, decoded, vec![], self.overwrite("settings:regex")))
                        .map(|made| (made, warnings))
                });
                if let Some(((_, items), warnings)) = self.keep("settings.json", result)? {
                    self.out.count_items(&items);
                    self.out.counts.warnings.extend(warnings);
                }
            }
        }
        let mut ids = HashMap::new();
        let duplicates = duplicate_personas(&personas);
        for persona in personas {
            let key = persona_key(&persona.avatar);
            if self.skip(&key, &persona.name) {
                ids.insert(persona.name, None);
                continue;
            }
            let mut images = vec![];
            if let Some(entry) = avatars.get(&persona.avatar) {
                let result = archive
                    .read(entry)
                    .map_err(parse_error)
                    .and_then(|bytes| stage_image(&self.store.data_dir, &bytes));
                images.extend(self.keep(entry.name(), result)?.map(|blob| (ImageSlot::Avatar, blob)));
            }
            let missing_avatar = (images.is_empty() && !persona.avatar.trim().is_empty()).then_some(persona.avatar.as_str());
            let result = self.persona(
                &persona_display(&persona, &duplicates),
                &persona.description,
                images,
                self.overwrite(&key),
                missing_avatar,
            );
            let id = self.keep(&persona.name, result)?;
            if id.is_some() && missing_avatar.is_some() {
                self.out
                    .counts
                    .warnings
                    .push(format!("{}: source avatar unavailable; persona imported without that image.", persona.name));
            }
            if duplicates.contains(&persona.name) {
                ids.insert(persona.name, None);
            } else {
                ids.entry(persona.name).or_insert(id);
            }
        }
        Ok(ids)
    }
    fn persona(
        &mut self,
        name: &str,
        description: &str,
        images: Vec<(ImageSlot, Blob)>,
        overwrite: Option<TavernImportConflictV1>,
        missing_avatar: Option<&str>,
    ) -> s::Result<String> {
        let card = t::Card {
            name: name.into(),
            description: description.into(),
            ..Default::default()
        };
        let decoded = Decoded {
            kind: t::Kind::Character,
            person: Some(s::CreatePersonInput {
                id: None,
                kind: "persona".into(),
                name: name.into(),
                card_json: Some(json(card)?),
                meta_json: if overwrite.is_none() {
                    missing_avatar
                        .map(|name| json(serde_json::json!({"tavernUnavailableAvatarParts": reference_parts(name)})))
                        .transpose()?
                } else {
                    None
                },
            }),
            items: vec![],
            greetings: 0,
            warnings: vec![],
            avatar: None,
        };
        let (person, _) = self.db.block_on(commit_with_overwrite(self.store, decoded, images, overwrite))?;
        let id = person.ok_or(PARSE)?.id;
        self.out.counts.personas += 1;
        self.out.created_person_ids.push(id.clone());
        Ok(id)
    }
    fn chat(
        &mut self,
        archive: &mut Source,
        entry: &t::ArchiveEntry,
        owner: &str,
        character: Option<&str>,
        personas: &mut HashMap<String, Option<String>>,
        missing_characters: &mut HashMap<(String, String), String>,
    ) -> s::Result<ImportedChat> {
        let log = t::parse_chat_jsonl(&archive.read(entry).map_err(parse_error)?).map_err(parse_error)?;
        let name = chat_user(&log);
        let missing_key = (owner.to_owned(), character_source(&log, Some(owner)));
        let character_id = character.map(str::to_owned).or_else(|| missing_characters.get(&missing_key).cloned());
        let known = personas.get(&name).cloned();
        let mut share_placeholder = known.is_none();
        let persona_id = match known {
            Some(id) => id,
            None if self.decisions.is_some() => {
                let key = fallback_key(&name);
                if self.skip(&key, &name) {
                    // The user skipped this source record, not the chat. Do not reuse its identity.
                    share_placeholder = false;
                    personas.insert(name.clone(), None);
                    None
                } else if let Some(target) = self.decision(&key).filter(|d| d.action == TavernArchiveActionV1::Reuse).and_then(|d| d.target) {
                    let id = self.db.block_on(self.store.db.execute_read(move |tx| {
                        let p = s::person(tx, &target.id)?;
                        if p.kind != "persona" || p.name != target.name || p.updated_at_ms.to_string() != target.updated_at_ms {
                            return Err(s::INVALID);
                        }
                        Ok(p.id)
                    }))?;
                    personas.insert(name.clone(), Some(id.clone()));
                    Some(id)
                } else {
                    None
                }
            }
            // Never guess an existing person from a matching display name. Only an explicit reuse
            // decision or an unambiguous person imported from this archive can be used.
            None => None,
        };
        let target = NewChatTarget {
            title: Some(entry.stem().to_owned()),
            persona_id,
            character_id,
            source_owner: Some(owner.to_owned()),
            channel: "scene".into(),
        };
        let hook = self.store.hook.clone();
        let data_dir = self.store.data_dir.clone();
        let overwrite = self.overwrite(&archive_key(entry));
        let chat = self.db.block_on(self.store.db.execute_write(move |tx| {
            if let Some(selected) = overwrite {
                replace_chat(tx, hook.as_ref(), log, target, &data_dir, selected)
            } else {
                import_new_chat(tx, hook.as_ref(), log, target, &data_dir)
            }
        }))?;
        for (kind, id) in &chat.created_people {
            if kind == "character" {
                missing_characters.insert(missing_key.clone(), id.clone());
            } else if share_placeholder {
                personas.insert(name.clone(), Some(id.clone()));
            }
        }
        Ok(chat)
    }
}

pub fn import_images(store: &StoryStore, input: AssetImportZipInputV1, progress: Progress<'_>) -> s::Result<AssetImportZipResultV1> {
    let mut archive = open(Path::new(&input.source_path))?;
    let images = archive.labelled_images().map_err(parse_error)?;
    if images.is_empty() {
        return Err(PARSE);
    }
    let mut ticker = Ticker::new(progress, images.len());
    let mut labels = vec![];
    let mut skipped = std::mem::take(&mut archive.skipped);
    let mut staged = vec![];
    for (label, entry) in images {
        let blob = archive.read(&entry).map_err(parse_error).and_then(|bytes| stage_image(&store.data_dir, &bytes));
        match blob {
            Ok(blob) => {
                labels.push(label.clone());
                staged.push((ImageSlot::Expression(label), blob));
            }
            Err(err @ s::StoryCoreError::Io(_)) => return Err(err),
            Err(_) => skipped.push(entry.path.join("/")),
        }
        ticker.tick();
    }
    if staged.is_empty() {
        return Err(PARSE);
    }
    Handle::current().block_on(store.db.execute_write(move |tx| {
        let id = &input.target_id;
        let meta = match input.target_kind {
            AssetTargetKindV1::Person => s::person(tx, id)?.meta_json,
            AssetTargetKindV1::Story => s::story(tx, id)?.meta_json,
        };
        let mut assets = s::EntityAssets::from_meta(&meta);
        if input.replace_all {
            assets.expressions.clear();
        }
        register(tx, &mut assets, staged)?;
        match input.target_kind {
            AssetTargetKindV1::Person => s::set_person_assets(tx, id, &assets).map(drop),
            AssetTargetKindV1::Story => s::set_story_assets(tx, id, &assets).map(drop),
        }
    }))?;
    Ok(AssetImportZipResultV1 { labels, skipped })
}

// ---------------------------------------------------------------------------
// Archive export
// ---------------------------------------------------------------------------

/// The person's card with its own lorebook and scripts put back inside.
pub fn card_of(person: &s::PersonRecord, library: &[s::LibraryItem]) -> t::Card {
    let mut card: t::Card = serde_json::from_str(&person.card_json).unwrap_or_default();
    card.name = person.name.clone();
    let meta: Value = serde_json::from_str(&person.meta_json).unwrap_or_default();
    if let Some(said) = meta["creator_notes"].as_str() {
        card.creator_notes = said.to_owned();
    }
    let owned = library.iter().filter(|x| x.scope == "character" && x.scope_id.as_deref() == Some(&person.id));
    for item in owned {
        if item.kind == "lorebook" && card.character_book.is_none() {
            card.character_book = serde_json::from_str(&item.data_json).ok();
        } else if item.kind == "regex" && card.regex_scripts.is_empty() {
            card.regex_scripts = serde_json::from_str(&item.data_json).unwrap_or_default();
        }
    }
    card
}

fn slots(assets: s::EntityAssets) -> Vec<(ImageSlot, String)> {
    let avatar = assets.avatar_blob_sha256.map(|sha| (ImageSlot::Avatar, sha));
    let background = assets.background_blob_sha256.map(|sha| (ImageSlot::Background, sha));
    let expressions = assets.expressions.into_iter().map(|(label, sha)| (ImageSlot::Expression(label), sha));
    avatar.into_iter().chain(background).chain(expressions).collect()
}

/// The avatar as PNG, because only PNG can carry a card.
pub fn avatar_png(dir: &Path, person: &s::PersonRecord) -> Option<Vec<u8>> {
    let sha = s::EntityAssets::from_meta(&person.meta_json).avatar_blob_sha256?;
    let bytes = blobs::read(dir, &sha).ok()?;
    if t::image_type(&bytes)?.1 == "png" {
        return Some(bytes);
    }
    let mut png = std::io::Cursor::new(vec![]);
    image::load_from_memory(&bytes).ok()?.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The finished archive replaces `dest` only when every part was written.
/// `grow` takes room a remote peer has left as the archive grows; it stops as soon as none is given.
pub fn export_archive(store: &StoryStore, input: TavernArchiveExportInputV1, progress: Progress<'_>, grow: Option<Grow>) -> s::Result<TavernArchiveCountsV1> {
    let dest = Path::new(&input.dest_path);
    let parent = dest.parent().filter(|p| !p.as_os_str().is_empty()).ok_or(s::INVALID)?.canonicalize()?;
    if parent.starts_with(store.data_dir.canonicalize()?) {
        return Err(s::INVALID);
    }
    let temp = parent.join(format!(".{}.tmp", s::new_id()));
    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let write = || {
        let grow = grow.clone().unwrap_or_else(|| std::sync::Arc::new(|_| true));
        let file = Bounded::new(File::create(&temp)?, grow, over.clone());
        let mut writer = ArchiveWriter::new(std::io::BufWriter::new(file));
        let counts = match &input.person_id {
            Some(id) => export_charx(store, id, &mut writer),
            None => export_folder(store, &mut writer, progress),
        }?;
        let file = writer.finish().map_err(|_| EXPORT)?.into_inner().map_err(|e| e.into_error())?.inner;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, dest)?;
        Ok(counts)
    };
    let result = write();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    if over.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(QUOTA);
    }
    result
}

const QUOTA: s::StoryCoreError = Domain("LINK_FILE_QUOTA");

/// Asks for `n` more bytes of room and says whether they were given.
pub type Grow = std::sync::Arc<dyn Fn(u64) -> bool + Send + Sync>;

/// A file that asks `grow` before it gets longer, refuses a write that is not given room, and says so in `over`.
pub(crate) struct Bounded<W> {
    inner: W,
    at: u64,
    end: u64,
    grow: Grow,
    over: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl<W> Bounded<W> {
    pub(crate) fn new(inner: W, grow: Grow, over: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        Self {
            inner,
            at: 0,
            end: 0,
            grow,
            over,
        }
    }
}
impl<W: std::io::Write> std::io::Write for Bounded<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let end = self.at.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > self.end && !(self.grow)(end - self.end)) {
            self.over.store(true, std::sync::atomic::Ordering::SeqCst);
            return Err(std::io::Error::other("LINK_FILE_QUOTA"));
        }
        self.end = self.end.max(end.unwrap_or(0));
        let n = self.inner.write(buf)?;
        self.at += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
impl<W: std::io::Seek> std::io::Seek for Bounded<W> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.at = self.inner.seek(pos)?;
        Ok(self.at)
    }
}

type Writer = ArchiveWriter<std::io::BufWriter<Bounded<File>>>;

fn export_charx(store: &StoryStore, id: &str, writer: &mut Writer) -> s::Result<TavernArchiveCountsV1> {
    let id = id.to_owned();
    let (person, library) = Handle::current().block_on(store.db.execute_read(move |tx| Ok((s::person(tx, &id)?, s::library_list(tx, None, false)?))))?;
    let mut counts = TavernArchiveCountsV1 {
        characters: 1,
        ..Default::default()
    };
    let mut images = vec![];
    for (slot, sha) in slots(s::EntityAssets::from_meta(&person.meta_json)) {
        if blobs::read(&store.data_dir, &sha).is_ok_and(|b| t::image_type(&b).is_some()) {
            images.push((slot, sha));
        } else {
            counts.warnings.push(format!("{slot:?}"));
        }
    }
    counts.images = images.len() as u32;
    writer
        .add_charx(&card_of(&person, &library), &images, |sha| {
            blobs::read(&store.data_dir, sha).map_err(|_| t::TavernError::Invalid)
        })
        .map_err(|_| EXPORT)?;
    Ok(counts)
}

fn export_folder(store: &StoryStore, writer: &mut Writer, progress: Progress<'_>) -> s::Result<TavernArchiveCountsV1> {
    const ROOT: &str = "default-user";
    let db = Handle::current();
    let (people, library, stories) = db.block_on(store.db.execute_read(|tx| {
        let stories = s::list_stories(tx, false)?;
        let mut cast = vec![];
        for story in stories {
            let mut members = s::list_cast(tx, &story.id)?;
            members.sort_by_key(|m| m.added_at_ms);
            cast.push((story, members));
        }
        Ok((s::list_people(tx, false)?, s::library_list(tx, None, false)?, cast))
    }))?;
    let mut counts = TavernArchiveCountsV1::default();
    let mut ticker = Ticker::new(progress, people.len() + library.len() + stories.len());
    let mut add = |path: String, bytes: &[u8]| writer.add(&format!("{ROOT}/{path}"), bytes).map_err(|_| EXPORT);
    let pretty = |value: &serde_json::Value| serde_json::to_vec_pretty(value).map_err(|_| EXPORT);
    let mut names = [HashSet::new(), HashSet::new()];
    let mut stems = HashMap::new();
    let mut personas = vec![];
    for person in &people {
        let is_persona = person.kind == "persona";
        let stem = t::unique(&t::file_stem(&person.name), &mut names[usize::from(is_persona)]);
        let assets = s::EntityAssets::from_meta(&person.meta_json);
        if is_persona {
            let card = card_of(person, &[]);
            let avatar = format!("{stem}.png");
            if let Some(png) = avatar_png(&store.data_dir, person) {
                add(format!("User Avatars/{avatar}"), &png)?;
            }
            personas.push(t::Persona {
                avatar,
                name: person.name.clone(),
                description: card.description,
            });
            counts.personas += 1;
        } else {
            let base = avatar_png(&store.data_dir, person);
            let card = card_of(person, &library);
            match t::export_card_png(&card, base.as_deref(), true).or_else(|_| t::export_card_png(&card, None, true)) {
                Ok(png) => {
                    add(format!("characters/{stem}.png"), &png)?;
                    counts.characters += 1;
                }
                Err(_) => counts.warnings.push(format!("characters/{stem}")),
            }
            let mut taken = HashSet::new();
            for (label, sha) in assets.expressions {
                let bytes = blobs::read(&store.data_dir, &sha).ok();
                let Some((bytes, ext)) = bytes.and_then(|b| t::image_type(&b).map(|(_, ext)| (b, ext))) else {
                    counts.warnings.push(format!("{stem}/{label}"));
                    continue;
                };
                let label = label.split('/').map(t::file_stem).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/");
                add(format!("characters/{stem}/{}.{ext}", t::unique(&label, &mut taken)), &bytes)?;
                counts.images += 1;
            }
            stems.insert(person.id.clone(), stem);
        }
        ticker.tick();
    }
    if !personas.is_empty() {
        add("personas.json".into(), &pretty(&t::export_personas(&personas))?)?;
    }

    let mut taken: HashMap<&str, HashSet<String>> = HashMap::new();
    for item in library.iter().filter(|x| x.scope != "character") {
        let bytes = item.data_json.as_bytes();
        let (folder, value) = match item.kind.as_str() {
            "lorebook" => (
                "worlds",
                t::parse_lorebook(bytes)
                    .and_then(|x| t::export_lorebook_json(&x))
                    .and_then(|x| Ok(serde_json::from_str(&x)?)),
            ),
            "preset" => ("OpenAI Settings", t::parse_preset(bytes).map(|x| t::export_preset_value(&x, &item.raw_json))),
            "regex" => ("regex", t::parse_regex_scripts(bytes).map(|x| t::export_regex_value(&x))),
            _ => ("QuickReplies", t::parse_quick_replies(bytes).map(|x| t::export_quick_replies_value(&x))),
        };
        let stem = t::unique(&t::file_stem(&item.name), taken.entry(folder).or_default());
        match value {
            Ok(value) => {
                add(format!("{folder}/{stem}.json"), &pretty(&value)?)?;
                counts.count_items(std::slice::from_ref(item));
            }
            Err(_) => counts.warnings.push(format!("{folder}/{stem}")),
        }
        ticker.tick();
    }

    let mut chat_names: HashMap<String, HashSet<String>> = HashMap::new();
    for (story, cast) in stories {
        let title = story.title.clone();
        let Some(owner) = cast.iter().find_map(|m| stems.get(&m.person_id)) else {
            counts.warnings.push(format!("chats/{title}"));
            continue;
        };
        // Phone rooms are separate chats there. They stay separate files.
        let logs = db.block_on(store.db.execute_read(move |tx| {
            let mut channels: Vec<(String, Vec<s::EventRecord>)> = vec![];
            for event in s::timeline(tx, &story.id, None, &[], u32::MAX)?.events {
                if s::BOOKKEEPING_KINDS.contains(&event.kind.as_str()) {
                    continue;
                }
                match channels.iter_mut().find(|(name, _)| *name == event.channel) {
                    Some((_, events)) => events.push(event),
                    None => channels.push((event.channel.clone(), vec![event])),
                }
            }
            channels
                .into_iter()
                .map(|(name, events)| {
                    let whole = events.iter().all(|e| e.channel == "scene");
                    Ok((name, chat_log(tx, &story, events, whole)?))
                })
                .collect::<s::Result<Vec<_>>>()
        }))?;
        for (channel, log) in logs {
            let kind = channel.split(':').next().unwrap_or_default();
            let name = if kind == "scene" { title.clone() } else { format!("{title} - {kind}") };
            let name = t::unique(&t::file_stem(&name), chat_names.entry(owner.clone()).or_default());
            match t::export_chat_jsonl(&log) {
                Ok(text) => {
                    add(format!("chats/{owner}/{name}.jsonl"), text.as_bytes())?;
                    counts.chats += 1;
                }
                Err(_) => counts.warnings.push(format!("chats/{owner}/{name}")),
            }
        }
        ticker.tick();
    }
    Ok(counts)
}

#[cfg(test)]
#[path = "tavern_io_tests.rs"]
mod tests;
