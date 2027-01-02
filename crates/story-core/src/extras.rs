//! Extended backend domain capabilities built cleanly on Schema v8:
//! - Global cross-story FTS5 / short-query search
//! - Trash listing, restore, and 30-day permanent purge (FK- & CoW-safe)
//! - Direct multi-bot cast (`story_cast`) management
//! - Structured SNS feed posts, comments, and reactions on `feed` / `board:*`
//! - Persisted chapter splitting, renaming, deleting, and idempotent auto-splitting

use crate::*;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const DEFAULT_TRASH_RETENTION_DAYS: u32 = 30;
const DAY_MS: i64 = 86_400_000;

// ---------------------------------------------------------------------------
// 1. Global Cross-Story Search
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct GlobalSearchHit {
    pub story_id: String,
    pub story_title: String,
    pub event: EventRecord,
}

pub fn search_global(
    tx: &Transaction<'_>,
    query: &str,
    viewers: &[String],
    limit: u32,
) -> Result<Vec<GlobalSearchHit>> {
    if query.trim().is_empty() {
        return Err(INVALID);
    }
    let limit = limit.clamp(1, 500);
    let stories = list_stories(tx, false)?;
    let mut hits = Vec::new();
    for s in stories {
        // Each story is read as the person played in it now.
        let sight = Sight {
            persona: s.persona_id.clone(),
            channel: None,
            viewers: viewers.to_vec(),
        };
        let matches = search_for(tx, &s.id, query, &sight, limit)?;
        for event in matches {
            hits.push(GlobalSearchHit {
                story_id: s.id.clone(),
                story_title: s.title.clone(),
                event,
            });
        }
    }
    hits.sort_by(|a, b| {
        b.event
            .real_at_ms
            .cmp(&a.event.real_at_ms)
            .then_with(|| b.event.seq.cmp(&a.event.seq))
            .then_with(|| a.story_id.cmp(&b.story_id))
    });
    hits.truncate(limit as usize);
    Ok(hits)
}

// ---------------------------------------------------------------------------
// 2. Trash Listing, Restore & 30-Day Permanent Purge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashItem {
    pub entity_kind: String, // "story" | "person" | "library_item"
    pub id: String,
    pub label: String,
    pub deleted_at_ms: i64,
    pub purge_after_ms: i64,
    pub expired: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrashPurgeResult {
    pub purged_stories: u32,
    pub purged_people: u32,
    pub purged_library_items: u32,
    pub scrubbed_referenced_people: u32,
    /// Requested items that were no longer in the trash.
    pub skipped: u32,
}
impl std::ops::AddAssign for TrashPurgeResult {
    fn add_assign(&mut self, other: Self) {
        self.purged_stories += other.purged_stories;
        self.purged_people += other.purged_people;
        self.purged_library_items += other.purged_library_items;
        self.scrubbed_referenced_people += other.scrubbed_referenced_people;
        self.skipped += other.skipped;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashKey {
    pub entity_kind: String,
    pub id: String,
}

pub enum PurgeScope {
    Items(Vec<TrashKey>),
    Expired { retention_days: u32, now: i64 },
    All,
}

pub fn list_trash(tx: &Transaction<'_>, retention_days: u32, now: i64) -> Result<Vec<TrashItem>> {
    let retention_ms = i64::from(retention_days.max(1)).saturating_mul(DAY_MS);
    let mut items = Vec::new();

    {
        let mut st = tx.prepare(
            "SELECT id, title, deleted_at FROM story
             WHERE deleted_at IS NOT NULL AND purged = 0",
        )?;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (id, label, deleted_at_ms) = row?;
            let purge_after_ms = deleted_at_ms.saturating_add(retention_ms);
            items.push(TrashItem {
                entity_kind: "story".into(),
                id,
                label,
                deleted_at_ms,
                purge_after_ms,
                expired: now >= purge_after_ms,
            });
        }
    }

    {
        let mut st = tx.prepare(
            "SELECT id, name, deleted_at FROM person
             WHERE deleted_at IS NOT NULL AND name <> '[Purged]'",
        )?;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (id, label, deleted_at_ms) = row?;
            let purge_after_ms = deleted_at_ms.saturating_add(retention_ms);
            items.push(TrashItem {
                entity_kind: "person".into(),
                id,
                label,
                deleted_at_ms,
                purge_after_ms,
                expired: now >= purge_after_ms,
            });
        }
    }

    {
        let tombstone = if user_scripts_installed(tx)? {
            " AND purged = 0"
        } else {
            ""
        };
        let mut st = tx.prepare(&format!(
            "SELECT id, name, deleted_at FROM library_items
             WHERE deleted_at IS NOT NULL{tombstone}"
        ))?;
        for row in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })? {
            let (id, label, deleted_at_ms) = row?;
            let purge_after_ms = deleted_at_ms.saturating_add(retention_ms);
            items.push(TrashItem {
                entity_kind: "library_item".into(),
                id,
                label,
                deleted_at_ms,
                purge_after_ms,
                expired: now >= purge_after_ms,
            });
        }
    }

    items.sort_by(|a, b| {
        b.deleted_at_ms
            .cmp(&a.deleted_at_ms)
            .then_with(|| a.entity_kind.cmp(&b.entity_kind))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(items)
}

pub fn restore_trash(tx: &Transaction<'_>, entity_kind: &str, id: &str) -> Result<()> {
    let now = now_ms();
    let v18 = user_scripts_installed(tx)?;
    let changed = match entity_kind {
        "story" => {
            let n = tx.execute(
                "UPDATE story SET deleted_at = NULL, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL AND purged = 0",
                params![now, id],
            )?;
            if n > 0 {
                forget_story_approvals(tx, id)?;
                bump_visibility_epoch(tx)?;
            }
            n
        }
        "person" => {
            crate::host::restore_host(tx, id, now)?;
            tx.execute(
                "UPDATE person SET deleted_at = NULL, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL AND name <> '[Purged]'",
                params![now, id],
            )?
        }
        "library_item" => {
            let owner: Option<String> = tx
                .query_row(
                    "SELECT scope_id FROM library_items WHERE id = ?1 AND scope = 'story'",
                    [id],
                    |r| r.get(0),
                )
                .optional()?;
            let sql = if v18 {
                "UPDATE library_items SET deleted_at = NULL, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL AND purged = 0 AND (scope <> 'story' OR EXISTS(
                     SELECT 1 FROM story s WHERE s.id = scope_id AND s.deleted_at IS NULL AND s.purged = 0))"
            } else {
                "UPDATE library_items SET deleted_at = NULL, updated_at = ?1
                 WHERE id = ?2 AND deleted_at IS NOT NULL"
            };
            let n = tx.execute(sql, params![now, id])?;
            if let Some(owner) = owner.filter(|_| n > 0) {
                forget_script_approval(tx, &owner, id)?;
            }
            if n > 0 {
                tx.execute(
                    "UPDATE story SET cache_epoch = cache_epoch + 1
                     WHERE id IN (
                         SELECT story_id FROM story_library_links WHERE preset_id = ?1
                         UNION
                         SELECT story_id FROM story_lorebooks WHERE lorebook_id = ?1
                     )",
                    [id],
                )?;
            }
            n
        }
        _ => return Err(INVALID),
    };
    if changed == 0 {
        return Err(StoryCoreError::Domain("TRASH_ITEM_NOT_FOUND"));
    }
    bump_revision(tx)?;
    Ok(())
}

/// The item stays as a tombstone, so that no other device brings it back.
fn purge_single_library_item(tx: &Transaction<'_>, id: &str) -> Result<bool> {
    if !user_scripts_installed(tx)? {
        let exists = tx
            .prepare("SELECT 1 FROM library_items WHERE id = ?1 AND deleted_at IS NOT NULL")?
            .exists([id])?;
        if exists {
            tx.execute("DELETE FROM story_lorebooks WHERE lorebook_id = ?1", [id])?;
            tx.execute(
                "UPDATE story_library_links SET preset_id = NULL, updated_at = ?2 WHERE preset_id = ?1",
                params![id, now_ms()],
            )?;
            tx.execute("DELETE FROM library_items WHERE id = ?1", [id])?;
        }
        return Ok(exists);
    }
    let owner: Option<Option<String>> = tx
        .query_row(
            "SELECT CASE WHEN scope = 'story' THEN scope_id END FROM library_items
             WHERE id = ?1 AND deleted_at IS NOT NULL AND purged = 0",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(owner) = owner else {
        return Ok(false);
    };
    let now = now_ms();
    scrub_library_item(tx, id, now, now)?;
    if let Some(owner) = owner {
        forget_script_approval(tx, &owner, id)?;
    }
    Ok(true)
}

fn purge_single_story(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
) -> Result<bool> {
    let now = now_ms();
    let purged = tx.execute(
        "UPDATE story SET purged = 1, title = '[Purged]', meta_json = '{}', updated_at = ?2
         WHERE id = ?1 AND deleted_at IS NOT NULL AND purged = 0",
        params![id, now],
    )? > 0;
    if purged {
        if user_scripts_installed(tx)? {
            let items = tx
                .prepare("SELECT id FROM library_items WHERE scope = 'story' AND scope_id = ?1 AND purged = 0")?
                .query_map([id], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for item in items {
                scrub_library_item(tx, &item, now, now)?;
            }
            tx.execute("DELETE FROM story_lorebooks WHERE story_id = ?1", [id])?;
            tx.execute(
                "UPDATE story_library_links SET preset_id = NULL, updated_at = ?2
                 WHERE story_id = ?1 AND preset_id IS NOT NULL",
                params![id, now],
            )?;
            forget_purged_story(tx, id)?;
            bump_visibility_epoch(tx)?;
        }
        scrub_purged_lineage(tx, hook, id)?;
    }
    Ok(purged)
}

/// Erases a purged story, then every purged ancestor it was the last reader of.
/// Stories that a surviving branch still inherits from keep their content.
pub fn scrub_purged_lineage(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
) -> Result<()> {
    let mut survivors = tx.prepare(
        "WITH RECURSIVE branch(id, purged) AS (
             SELECT id, purged FROM story WHERE id = ?1
             UNION ALL
             SELECT s.id, s.purged FROM story s JOIN branch b ON s.parent_id = b.id
         ) SELECT 1 FROM branch WHERE purged = 0",
    )?;
    for (story_id, ..) in lineage_of(tx, id)? {
        if survivors.exists([&story_id])? {
            break;
        }
        erase_events(tx, &story_id, (FIRST_SEQ, LAST_SEQ))?;
        if surfaces_installed(tx)? {
            for table in [
                "read_annotations",
                "read_progress",
                "thread_events",
                "thread_read_states",
                "story_threads",
                "character_routines",
            ] {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE story_id = ?1"),
                    [&story_id],
                )?;
            }
            tx.execute(
                "DELETE FROM held_draft_dispatches
                 WHERE draft_id IN (SELECT id FROM held_drafts WHERE story_id = ?1)",
                [&story_id],
            )?;
            tx.execute(
                "UPDATE held_drafts SET content = '', meta_json = '{}', status = 'discarded', resolved_at = ?2
                 WHERE story_id = ?1 AND content <> ''",
                params![story_id, now_ms()],
            )?;
            tx.execute(
                "UPDATE scheduled_events SET status = 'cancelled', updated_at = ?2
                 WHERE story_id = ?1 AND status = 'pending'",
                params![story_id, now_ms()],
            )?;
        }
        hook.story_purged(tx, &story_id)?;
    }
    Ok(())
}

fn person_has_references(tx: &Transaction<'_>, id: &str) -> Result<bool> {
    let mut checks = vec![
        "SELECT 1 FROM story WHERE persona_id = ?1",
        "SELECT 1 FROM event WHERE actor_id = ?1",
        "SELECT 1 FROM event_audience WHERE person_id = ?1",
    ];
    if tx
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='character_beliefs'")?
        .exists([])?
    {
        checks.extend([
            "SELECT 1 FROM short_term_note_witnesses WHERE person_id = ?1",
            "SELECT 1 FROM episode_witnesses WHERE person_id = ?1",
            "SELECT 1 FROM world_fact_witnesses WHERE person_id = ?1",
            "SELECT 1 FROM character_beliefs WHERE owner_id = ?1",
            "SELECT 1 FROM arc_block_witnesses WHERE person_id = ?1",
        ]);
    }
    if tx
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='character_memories'")?
        .exists([])?
    {
        checks.push("SELECT 1 FROM character_memories WHERE owner_id = ?1");
    }
    if surfaces_installed(tx)? {
        checks.extend([
            "SELECT 1 FROM character_routines WHERE person_id = ?1",
            "SELECT 1 FROM read_annotations WHERE viewer_id = ?1",
            "SELECT 1 FROM read_progress WHERE viewer_id = ?1",
            "SELECT 1 FROM thread_read_states WHERE viewer_id = ?1",
            "SELECT 1 FROM scheduled_events WHERE actor_id = ?1",
            "SELECT 1 FROM held_draft_dispatches WHERE sender_id = ?1 OR recipient_id = ?1",
        ]);
    }
    for sql in checks {
        if tx.prepare(sql)?.exists([id])? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn purge_single_person(tx: &Transaction<'_>, id: &str) -> Result<(bool, bool)> {
    let exists = tx
        .prepare(
            "SELECT 1 FROM person WHERE id = ?1 AND deleted_at IS NOT NULL AND name <> '[Purged]'",
        )?
        .exists([id])?;
    if !exists {
        return Ok((false, false));
    }
    if surfaces_installed(tx)? {
        tx.execute("DELETE FROM story_cast WHERE person_id = ?1", [id])?;
    }
    if person_has_references(tx, id)? {
        // Still referenced by live historical events/stories: scrub PII in place cleanly.
        tx.execute(
            "UPDATE person SET name = '[Purged]', card_json = '{}', meta_json = '{}', updated_at = ?2 WHERE id = ?1",
            params![id, now_ms()],
        )?;
        Ok((false, true))
    } else {
        tx.execute("DELETE FROM person WHERE id = ?1", [id])?;
        Ok((true, false))
    }
}

pub fn trash_in_scope(tx: &Transaction<'_>, scope: PurgeScope) -> Result<Vec<TrashKey>> {
    let (retention_days, now) = match scope {
        PurgeScope::Items(items) => return Ok(items),
        PurgeScope::Expired {
            retention_days,
            now,
        } => (retention_days, now),
        PurgeScope::All => (DEFAULT_TRASH_RETENTION_DAYS, i64::MAX),
    };
    Ok(list_trash(tx, retention_days, now)?
        .into_iter()
        .filter(|item| item.expired)
        .map(|item| TrashKey {
            entity_kind: item.entity_kind,
            id: item.id,
        })
        .collect())
}

pub fn purge_trash_item(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    item: &TrashKey,
) -> Result<TrashPurgeResult> {
    let mut res = TrashPurgeResult::default();
    match item.entity_kind.as_str() {
        "story" => res.purged_stories = purge_single_story(tx, hook, &item.id)?.into(),
        "library_item" => {
            res.purged_library_items = purge_single_library_item(tx, &item.id)?.into();
        }
        "person" => {
            let (deleted, scrubbed) = purge_single_person(tx, &item.id)?;
            res.purged_people = deleted.into();
            res.scrubbed_referenced_people = scrubbed.into();
        }
        _ => return Err(INVALID),
    }
    if res == TrashPurgeResult::default() {
        res.skipped = 1;
    } else {
        bump_revision(tx)?;
    }
    Ok(res)
}

/// When the item went into the trash, or `None` once it is restored or already purged.
pub fn trashed_at(tx: &Transaction<'_>, item: &TrashKey) -> Result<Option<i64>> {
    let sql = match item.entity_kind.as_str() {
        "story" => "SELECT deleted_at FROM story WHERE id = ?1 AND purged = 0",
        "person" => "SELECT deleted_at FROM person WHERE id = ?1 AND name <> '[Purged]'",
        "library_item" => "SELECT deleted_at FROM library_items WHERE id = ?1",
        _ => return Err(INVALID),
    };
    Ok(tx
        .query_row(sql, [&item.id], |r| r.get::<_, Option<i64>>(0))
        .optional()?
        .flatten())
}

/// Commits each item separately so other reads and writes run in between.
/// Every step is held to the restore generation the caller saw and to the moment each item
/// was trashed then, so an item restored or trashed again in between is skipped, never purged.
/// After an error the finished items stay purged, and the same call can be repeated.
pub async fn purge_trash(
    db: &StoryDbActor,
    hook: Arc<dyn EventMutationHook>,
    scope: PurgeScope,
    fence: VisibilityFence,
) -> Result<TrashPurgeResult> {
    purge_trash_with_protected(db, hook, scope, fence, Arc::default())
        .await
        .map(|(result, _)| result)
}

/// Return only files whose database deletion committed. Device-only covers are not in SQLite.
pub async fn purge_trash_with_protected(
    db: &StoryDbActor,
    hook: Arc<dyn EventMutationHook>,
    scope: PurgeScope,
    fence: VisibilityFence,
    protected: Arc<BTreeSet<String>>,
) -> Result<(TrashPurgeResult, Vec<String>)> {
    let (items, held) = db
        .execute_read(move |tx| {
            fence.check_restore_first(tx)?;
            let items = trash_in_scope(tx, scope)?
                .into_iter()
                .map(|item| Ok((trashed_at(tx, &item)?, item)))
                .collect::<Result<Vec<_>>>()?;
            Ok((items, VisibilityFence::held_generation(tx)?))
        })
        .await?;
    let mut total = TrashPurgeResult::default();
    let mut discarded = Vec::new();
    for (seen, item) in items {
        let hook = hook.clone();
        let protected = protected.clone();
        let (result, files) = db.execute_write(move |tx| {
            held.check_restore_first(tx)?;
            let candidates = if item.entity_kind == "person" && sync_v8_installed(tx)? && tx.prepare("SELECT 1 FROM sqlite_master WHERE name='deleted_blobs'")?.exists([])? {
                tx.query_row("SELECT card_json,meta_json FROM person WHERE id=? AND deleted_at IS NOT NULL AND name <> '[Purged]'", [&item.id],
                    |r| Ok(extract_blob_hashes(&[&r.get::<_,String>(0)?, &r.get::<_,String>(1)?]))).optional()?.unwrap_or_default()
            } else { BTreeSet::new() };
            let result = purge_if_still_trashed(tx, hook.as_ref(), &item, seen)?;
            let mut files = Vec::new();
            if result.skipped == 0 {
                for sha in candidates.difference(&protected) {
                    if !tx.prepare_cached("SELECT 1 FROM sync_blobs WHERE sha256=? AND mime_type LIKE 'image/%'")?.exists([sha])? { continue; }
                    match delete_blob(tx,sha) {
                        Ok(()) => files.push(sha.clone()),
                        Err(StoryCoreError::Domain("BLOB_IN_USE" | "BLOB_NOT_FOUND")) => {}
                        Err(err) => return Err(err),
                    }
                }
            }
            Ok((result, files))
        }).await?;
        total += result;
        discarded.extend(files);
    }
    Ok((total, discarded))
}

/// Purges only while the item is the same trashed copy that was seen at `seen`.
pub fn purge_if_still_trashed(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    item: &TrashKey,
    seen: Option<i64>,
) -> Result<TrashPurgeResult> {
    if seen.is_none() || trashed_at(tx, item)? != seen {
        return Ok(TrashPurgeResult {
            skipped: 1,
            ..Default::default()
        });
    }
    purge_trash_item(tx, hook, item)
}

// ---------------------------------------------------------------------------
// 3. Direct Multi-Bot Cast (`story_cast`) Management
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastMember {
    pub person_id: String,
    pub name: String,
    pub kind: String,
    pub added_at_ms: i64,
}

pub fn list_cast(tx: &Transaction<'_>, story_id: &str) -> Result<Vec<CastMember>> {
    story(tx, story_id)?;
    let mut st = tx.prepare(
        "SELECT c.person_id, p.name, p.kind, c.added_at
         FROM story_cast c
         JOIN person p ON p.id = c.person_id
         WHERE c.story_id = ?1 AND p.deleted_at IS NULL
         ORDER BY c.added_at ASC, c.person_id ASC",
    )?;
    let rows = st.query_map([story_id], |r| {
        Ok(CastMember {
            person_id: r.get(0)?,
            name: r.get(1)?,
            kind: r.get(2)?,
            added_at_ms: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Characters of every story in one read, in the order they joined.
pub fn all_casts(tx: &Transaction<'_>) -> Result<Vec<(String, String)>> {
    let mut st = tx.prepare(
        "SELECT c.story_id, c.person_id
         FROM story_cast c
         JOIN person p ON p.id = c.person_id
         JOIN story s ON s.id = c.story_id
         WHERE p.deleted_at IS NULL AND p.kind <> 'persona' AND s.deleted_at IS NULL AND s.purged = 0
         ORDER BY c.story_id, c.added_at, c.person_id",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn add_cast_member(
    tx: &Transaction<'_>,
    story_id: &str,
    person_id: &str,
) -> Result<Vec<CastMember>> {
    story(tx, story_id)?;
    person_name(tx, person_id)?;
    tx.execute(
        "INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at) VALUES(?1, ?2, ?3)",
        params![story_id, person_id, now_ms()],
    )?;
    crate::host::leave_out(tx, story_id, person_id, false)?;
    bump_revision(tx)?;
    list_cast(tx, story_id)
}

pub fn remove_cast_member(
    tx: &Transaction<'_>,
    story_id: &str,
    person_id: &str,
) -> Result<Vec<CastMember>> {
    let s = story(tx, story_id)?;
    if s.persona_id.as_deref() == Some(person_id) {
        return Err(StoryCoreError::Domain("CANNOT_REMOVE_STORY_PERSONA"));
    }
    tx.execute(
        "DELETE FROM story_cast WHERE story_id = ?1 AND person_id = ?2",
        params![story_id, person_id],
    )?;
    crate::host::leave_out(tx, story_id, person_id, true)?;
    bump_revision(tx)?;
    list_cast(tx, story_id)
}

// ---------------------------------------------------------------------------
// 4. Structured SNS Feed Posts, Comments & Reactions (`feed` / `board:*`)
// ---------------------------------------------------------------------------

fn validate_sns_channel(channel: &str) -> Result<()> {
    if channel == "feed" || channel.starts_with("board:") {
        validate_channel(channel)
    } else {
        Err(INVALID)
    }
}

pub struct SnsPostInput {
    pub story_id: String,
    pub channel: String,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub body: String,
    pub tags: Vec<String>,
    pub repost_of_seq: Option<i64>,
    pub at_ms: Option<i64>,
}

pub struct SnsCommentInput {
    pub story_id: String,
    pub channel: String,
    pub parent_event_seq: i64,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub body: String,
    pub at_ms: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct SnsComment {
    pub event: EventRecord,
    pub parent_event_seq: i64,
}

#[derive(Debug, Clone)]
pub struct SnsFeedPost {
    pub event: EventRecord,
    pub tags: Vec<String>,
    pub repost_of_seq: Option<i64>,
    pub reactions: BTreeMap<String, Vec<String>>,
    pub comments: Vec<SnsComment>,
}

pub fn sns_create_post(tx: &Transaction<'_>, x: SnsPostInput) -> Result<EventRecord> {
    validate_sns_channel(&x.channel)?;
    if x.body.trim().is_empty() {
        return Err(INVALID);
    }
    let meta = json!({
        "snsType": "post",
        "tags": x.tags,
        "reactions": {},
        "repostOfSeq": x.repost_of_seq,
    });
    append_event(
        tx,
        AppendEventInput {
            story_id: x.story_id,
            uid: None,
            channel: x.channel,
            kind: "sns_post".into(),
            actor_id: Some(x.actor_id),
            place: None,
            body: x.body,
            audience_ids: x.audience_ids,
            at_ms: x.at_ms,
            meta_json: Some(meta.to_string()),
        },
    )
}

pub fn sns_create_comment(tx: &Transaction<'_>, x: SnsCommentInput) -> Result<EventRecord> {
    validate_sns_channel(&x.channel)?;
    if x.body.trim().is_empty() {
        return Err(INVALID);
    }
    let parent = winner(tx, &x.story_id, x.parent_event_seq)?;
    if parent.deleted || parent.purged || parent.channel != x.channel {
        return Err(EVENT_NOT_FOUND);
    }
    let meta = json!({
        "snsType": "comment",
        "parentEventSeq": parent.seq,
        "parentEventUid": parent.uid,
    });
    append_event(
        tx,
        AppendEventInput {
            story_id: x.story_id,
            uid: None,
            channel: x.channel,
            kind: "sns_comment".into(),
            actor_id: Some(x.actor_id),
            place: None,
            body: x.body,
            audience_ids: x.audience_ids,
            at_ms: x.at_ms,
            meta_json: Some(meta.to_string()),
        },
    )
}

pub fn sns_toggle_reaction(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    post_seq: i64,
    actor_id: &str,
    reaction: &str,
) -> Result<EventRecord> {
    let reaction = reaction.trim();
    if reaction.is_empty() || reaction.len() > 32 {
        return Err(INVALID);
    }
    person_name(tx, actor_id)?;
    let post = winner(tx, story_id, post_seq)?;
    if post.deleted || post.purged {
        return Err(EVENT_NOT_FOUND);
    }
    validate_sns_channel(&post.channel)?;
    let mut meta: Value = serde_json::from_str(&post.meta_json).map_err(|_| INVALID)?;
    let Some(obj) = meta.as_object_mut() else {
        return Err(INVALID);
    };
    let reactions_obj = obj
        .entry("reactions")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(INVALID)?;
    let mut actors: Vec<String> = reactions_obj
        .get(reaction)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(pos) = actors.iter().position(|a| a == actor_id) {
        actors.remove(pos);
    } else {
        actors.push(actor_id.to_owned());
        actors.sort();
        actors.dedup();
    }
    if actors.is_empty() {
        reactions_obj.remove(reaction);
    } else {
        reactions_obj.insert(reaction.to_owned(), json!(actors));
    }
    let next_meta = Value::Object(obj.clone()).to_string();
    mutate_event(
        tx,
        hook,
        story_id,
        post_seq,
        EventMutation::EditMeta(next_meta),
    )
}

pub fn sns_list_feed(
    tx: &Transaction<'_>,
    story_id: &str,
    channel: &str,
    viewers: &[String],
    limit: u32,
) -> Result<Vec<SnsFeedPost>> {
    validate_sns_channel(channel)?;
    let all = timeline(tx, story_id, Some(channel), viewers, u32::MAX)?.events;
    let mut comments_by_parent: BTreeMap<i64, Vec<SnsComment>> = BTreeMap::new();
    let mut posts = Vec::new();
    for ev in all {
        let meta: Value = serde_json::from_str(&ev.meta_json).unwrap_or_else(|_| json!({}));
        let sns_type = meta["snsType"].as_str().unwrap_or("");
        if sns_type == "comment" || ev.kind == "sns_comment" {
            if let Some(parent_seq) = meta["parentEventSeq"].as_i64() {
                comments_by_parent
                    .entry(parent_seq)
                    .or_default()
                    .push(SnsComment {
                        event: ev,
                        parent_event_seq: parent_seq,
                    });
            }
            continue;
        }
        let tags: Vec<String> = meta["tags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let repost_of_seq = meta["repostOfSeq"].as_i64();
        let mut reactions = BTreeMap::new();
        if let Some(rmap) = meta["reactions"].as_object() {
            for (k, v) in rmap {
                let list: Vec<String> = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                if !list.is_empty() {
                    reactions.insert(k.clone(), list);
                }
            }
        }
        posts.push(SnsFeedPost {
            event: ev,
            tags,
            repost_of_seq,
            reactions,
            comments: Vec::new(),
        });
    }
    for post in &mut posts {
        if let Some(mut cs) = comments_by_parent.remove(&post.event.seq) {
            cs.sort_by_key(|c| c.event.seq);
            post.comments = cs;
        }
    }
    // Return newest posts first, capped at `limit`.
    posts.reverse();
    posts.truncate(limit.clamp(1, 500) as usize);
    Ok(posts)
}

// ---------------------------------------------------------------------------
// 5. Persisted Chapters & Idempotent Auto-Splitting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterMarker {
    pub seq: i64,
    pub uid: String,
    pub title: String,
    pub after_seq: i64,
    pub at_ms: i64,
    pub auto_generated: bool,
}

pub fn parse_chapter_marker(e: &EventRecord) -> ChapterMarker {
    let meta: Value = serde_json::from_str(&e.meta_json).unwrap_or_else(|_| json!({}));
    let after_seq = meta["chapterAfterSeq"].as_i64().unwrap_or(e.seq);
    let auto_generated = meta["auto"].as_bool().unwrap_or(false);
    ChapterMarker {
        seq: e.seq,
        uid: e.uid.clone(),
        title: e.body.clone(),
        after_seq,
        at_ms: e.at_ms,
        auto_generated,
    }
}

pub fn list_chapters(
    tx: &Transaction<'_>,
    story_id: &str,
    viewers: &[String],
) -> Result<Vec<ChapterMarker>> {
    story(tx, story_id)?;
    Ok(scenes_of_kind(tx, story_id, "chapter")?
        .iter()
        .filter(|e| viewers.iter().all(|id| e.audience_ids.contains(id)))
        .map(parse_chapter_marker)
        .collect())
}

pub fn split_chapter(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    after_seq: i64,
    title: &str,
    audience_ids: Vec<String>,
    auto_generated: bool,
) -> Result<(ChapterMarker, u32)> {
    let title = title.trim();
    if title.is_empty() || after_seq < 0 {
        return Err(INVALID);
    }
    let s = story(tx, story_id)?;
    let anchor_at_ms = if after_seq > 0 {
        let e = winner(tx, story_id, after_seq)?;
        if e.deleted || e.purged {
            return Err(EVENT_NOT_FOUND);
        }
        e.at_ms
    } else {
        s.clock.effective_clock_at_ms
    };
    let meta = json!({
        "chapterAfterSeq": after_seq,
        "auto": auto_generated,
    });
    let ev = append_event(
        tx,
        AppendEventInput {
            story_id: story_id.to_owned(),
            uid: None,
            channel: "scene".into(),
            kind: "chapter".into(),
            actor_id: s.persona_id,
            place: None,
            body: title.to_owned(),
            audience_ids,
            at_ms: Some(anchor_at_ms),
            meta_json: Some(meta.to_string()),
        },
    )?;
    let expired = hook.chapter_split(tx, story_id, after_seq, ev.seq)?;
    Ok((parse_chapter_marker(&ev), expired))
}

pub fn rename_chapter(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    chapter_seq: i64,
    new_title: &str,
) -> Result<ChapterMarker> {
    let new_title = new_title.trim();
    if new_title.is_empty() {
        return Err(INVALID);
    }
    let existing = winner(tx, story_id, chapter_seq)?;
    if existing.deleted || existing.purged || existing.kind != "chapter" {
        return Err(EVENT_NOT_FOUND);
    }
    let updated = mutate_event(
        tx,
        hook,
        story_id,
        chapter_seq,
        EventMutation::EditBody(new_title.to_owned()),
    )?;
    Ok(parse_chapter_marker(&updated))
}

pub fn delete_chapter(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    chapter_seq: i64,
) -> Result<()> {
    let existing = winner(tx, story_id, chapter_seq)?;
    if existing.deleted || existing.purged || existing.kind != "chapter" {
        return Err(EVENT_NOT_FOUND);
    }
    mutate_event(tx, hook, story_id, chapter_seq, EventMutation::SoftDelete)?;
    Ok(())
}

/// Automatically inserts persisted chapter markers for un-chaptered scene segments
/// whenever (1) a day boundary or `gap_hours` time gap occurs, OR (2) `max_events_per_chapter`
/// consecutive scene events accumulate. Fully idempotent on repeated calls.
pub fn auto_split_chapters(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    viewers: &[String],
    gap_hours: u32,
    max_events_per_chapter: u32,
) -> Result<(Vec<ChapterMarker>, u32)> {
    let gap_ms = i64::from(gap_hours.clamp(1, 168)).saturating_mul(3_600_000);
    let max_ev = max_events_per_chapter.clamp(5, 500) as usize;
    let events = timeline(tx, story_id, Some("scene"), viewers, u32::MAX)?.events;

    let mut chapter_count = 0usize;
    let mut covered_after_seq = 0i64;
    for e in &events {
        if e.kind == "chapter" {
            chapter_count += 1;
            let m = parse_chapter_marker(e);
            covered_after_seq = covered_after_seq.max(m.after_seq).max(e.seq);
        }
    }

    let mut created = Vec::new();
    let mut total_expired = 0u32;
    let mut segment_count = 0usize;
    let mut prev_at_ms: Option<i64> = None;
    let mut prev_seq = 0i64;
    let mut last_place: Option<String> = None;

    for e in &events {
        if e.kind == "chapter" || e.seq <= covered_after_seq {
            continue;
        }
        let need_split = if let Some(prev) = prev_at_ms {
            let day_changed = story_date(e.at_ms) != story_date(prev);
            let gap_hit = e.at_ms.saturating_sub(prev) >= gap_ms;
            let count_hit = segment_count >= max_ev;
            segment_count > 0 && (day_changed || gap_hit || count_hit)
        } else {
            false
        };

        if need_split {
            chapter_count += 1;
            let date_str = story_date(e.at_ms);
            let title = match e.place.as_deref().or(last_place.as_deref()) {
                Some(place) if !place.trim().is_empty() => {
                    format!("Chapter {chapter_count} — {date_str} ({})", place.trim())
                }
                _ => format!("Chapter {chapter_count} — {date_str}"),
            };
            let (marker, expired) =
                split_chapter(tx, hook, story_id, prev_seq, &title, viewers.to_vec(), true)?;
            total_expired += expired;
            created.push(marker);
            segment_count = 0;
        }

        prev_at_ms = Some(e.at_ms);
        prev_seq = e.seq;
        if e.place.is_some() {
            last_place = e.place.clone();
        }
        segment_count += 1;
    }

    Ok((created, total_expired))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    struct NoopMutationHook;
    impl EventMutationHook for NoopMutationHook {
        fn before_event_mutated(&self, _: &Transaction<'_>, _: &MutationContext<'_>) -> Result<()> {
            Ok(())
        }
    }

    fn open_mem() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1_SQL).unwrap();
        tx.execute_batch(
            "INSERT INTO story_meta VALUES(1,'db',8,0);
             CREATE TABLE provider_profiles(id TEXT PRIMARY KEY);
             CREATE TABLE memory_item(
                id TEXT PRIMARY KEY,
                scope TEXT NOT NULL,
                scope_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                valid_until_at INTEGER,
                updated_at INTEGER NOT NULL,
                deleted_at INTEGER
             );",
        )
        .unwrap();
        tx.execute_batch(GENERATION_MIGRATION.sql).unwrap();
        tx.execute_batch(LIBRARY_MIGRATION.sql).unwrap();
        tx.execute_batch(SURFACES_MIGRATION.sql).unwrap();
        tx.commit().unwrap();
        conn
    }

    #[test]
    fn global_search_trash_cast_sns_and_chapters_end_to_end() {
        let mut conn = open_mem();
        let tx = conn.transaction().unwrap();
        let me = create_person(
            &tx,
            CreatePersonInput {
                id: Some("me".into()),
                kind: "persona".into(),
                name: "User".into(),
                card_json: None,
                meta_json: None,
            },
        )
        .unwrap();
        let yuna = create_person(
            &tx,
            CreatePersonInput {
                id: Some("yuna".into()),
                kind: "character".into(),
                name: "Yuna".into(),
                card_json: None,
                meta_json: None,
            },
        )
        .unwrap();
        let temp_char = create_person(
            &tx,
            CreatePersonInput {
                id: Some("temp".into()),
                kind: "character".into(),
                name: "Disposable".into(),
                card_json: None,
                meta_json: None,
            },
        )
        .unwrap();
        let s1 = create_story(
            &tx,
            CreateStoryInput {
                id: Some("s1".into()),
                title: "Harbor".into(),
                persona_id: Some(me.id.clone()),
                clock_driver: "manual".into(),
                initial_clock_at_ms: 1_766_210_400_000,
                clock_cap_hours: None,
                meta_json: None,
            },
        )
        .unwrap();
        let s2 = create_story(
            &tx,
            CreateStoryInput {
                id: Some("s2".into()),
                title: "Citadel".into(),
                persona_id: Some(me.id.clone()),
                clock_driver: "manual".into(),
                initial_clock_at_ms: 1_766_210_400_000,
                clock_cap_hours: None,
                meta_json: None,
            },
        )
        .unwrap();

        // 1) Cast management
        let cast = add_cast_member(&tx, &s1.id, &yuna.id).unwrap();
        assert_eq!(cast.len(), 2);
        assert!(remove_cast_member(&tx, &s1.id, &me.id).is_err());
        let cast_after = remove_cast_member(&tx, &s1.id, &yuna.id).unwrap();
        assert_eq!(cast_after.len(), 1);
        add_cast_member(&tx, &s1.id, &yuna.id).unwrap();

        // 2) Global search (including 2-char Korean short query + 3+ char FTS5)
        append_event(
            &tx,
            AppendEventInput {
                story_id: s1.id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "user".into(),
                actor_id: Some(me.id.clone()),
                place: Some("Pier 7".into()),
                body: "등대 불빛이 켜졌다".into(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                at_ms: Some(1_766_210_400_000),
                meta_json: None,
            },
        )
        .unwrap();
        append_event(
            &tx,
            AppendEventInput {
                story_id: s2.id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "user".into(),
                actor_id: Some(me.id.clone()),
                place: None,
                body: "멀리 등대 불빛이 보였다".into(),
                audience_ids: vec![me.id.clone()],
                at_ms: Some(1_766_210_400_000),
                meta_json: None,
            },
        )
        .unwrap();
        let hits_short = search_global(&tx, "등대", std::slice::from_ref(&me.id), 20).unwrap();
        assert_eq!(hits_short.len(), 2);
        let hits_fts = search_global(&tx, "등대 불빛", std::slice::from_ref(&me.id), 20).unwrap();
        assert_eq!(hits_fts.len(), 2);

        // 3) SNS Feed Post, Comment & Reaction Toggle
        let post = sns_create_post(
            &tx,
            SnsPostInput {
                story_id: s1.id.clone(),
                channel: "feed".into(),
                actor_id: yuna.id.clone(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                body: "Today's harbor sky is crystal clear!".into(),
                tags: vec!["harbor".into()],
                repost_of_seq: None,
                at_ms: None,
            },
        )
        .unwrap();
        sns_create_comment(
            &tx,
            SnsCommentInput {
                story_id: s1.id.clone(),
                channel: "feed".into(),
                parent_event_seq: post.seq,
                actor_id: me.id.clone(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                body: "Heading down to Pier 7 now!".into(),
                at_ms: None,
            },
        )
        .unwrap();
        sns_toggle_reaction(&tx, &NoopMutationHook, &s1.id, post.seq, &me.id, "like").unwrap();
        let feed = sns_list_feed(&tx, &s1.id, "feed", std::slice::from_ref(&me.id), 20).unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0].comments.len(), 1);
        assert_eq!(feed[0].reactions.get("like"), Some(&vec!["me".to_owned()]));
        // Toggle off removes like
        sns_toggle_reaction(&tx, &NoopMutationHook, &s1.id, post.seq, &me.id, "like").unwrap();
        let feed2 = sns_list_feed(&tx, &s1.id, "feed", std::slice::from_ref(&me.id), 20).unwrap();
        assert!(!feed2[0].reactions.contains_key("like"));

        // 4) Persisted Chapters & Idempotent Auto-Split
        append_event(
            &tx,
            AppendEventInput {
                story_id: s1.id.clone(),
                uid: None,
                channel: "scene".into(),
                kind: "assistant".into(),
                actor_id: Some(yuna.id.clone()),
                place: Some("Lighthouse".into()),
                body: "Six hours later, dawn broke over the shoals.".into(),
                audience_ids: vec![me.id.clone(), yuna.id.clone()],
                at_ms: Some(1_766_210_400_000 + 6 * 3_600_000),
                meta_json: None,
            },
        )
        .unwrap();
        let (auto1, _) = auto_split_chapters(
            &tx,
            &NoopMutationHook,
            &s1.id,
            &[me.id.clone(), yuna.id.clone()],
            4,
            40,
        )
        .unwrap();
        assert_eq!(auto1.len(), 1);
        let (auto2, _) = auto_split_chapters(
            &tx,
            &NoopMutationHook,
            &s1.id,
            &[me.id.clone(), yuna.id.clone()],
            4,
            40,
        )
        .unwrap();
        assert_eq!(auto2.len(), 0, "auto_split_chapters must be idempotent");
        let renamed = rename_chapter(
            &tx,
            &NoopMutationHook,
            &s1.id,
            auto1[0].seq,
            "Dawn at the Lighthouse",
        )
        .unwrap();
        assert_eq!(renamed.title, "Dawn at the Lighthouse");
        delete_chapter(&tx, &NoopMutationHook, &s1.id, auto1[0].seq).unwrap();
        assert!(
            list_chapters(&tx, &s1.id, &[me.id.clone(), yuna.id.clone()])
                .unwrap()
                .is_empty()
        );

        // 5) Trash list, restore, and 30-day permanent purge
        let del_at = soft_delete(&tx, "person", &temp_char.id).unwrap();
        soft_delete(&tx, "story", &s2.id).unwrap();
        let trash_now = list_trash(&tx, DEFAULT_TRASH_RETENTION_DAYS, del_at).unwrap();
        assert_eq!(trash_now.len(), 2);
        assert!(trash_now.iter().all(|t| !t.expired));

        // Restore s2, let temp_char expire past 30 days and purge
        restore_trash(&tx, "story", &s2.id).unwrap();
        assert!(story(&tx, &s2.id).is_ok());

        let after_31_days = del_at + 31 * DAY_MS;
        let expired = trash_in_scope(
            &tx,
            PurgeScope::Expired {
                retention_days: DEFAULT_TRASH_RETENTION_DAYS,
                now: after_31_days,
            },
        )
        .unwrap();
        assert_eq!(expired.len(), 1);
        let purged = purge_trash_item(&tx, &NoopMutationHook, &expired[0]).unwrap();
        assert_eq!(purged.purged_people, 1);
        assert!(list_trash(&tx, DEFAULT_TRASH_RETENTION_DAYS, after_31_days)
            .unwrap()
            .is_empty());

        tx.commit().unwrap();
    }
}
