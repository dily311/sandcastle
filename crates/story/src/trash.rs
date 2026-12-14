use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{Error, LibraryItem, Person, ProviderProfile, Result, Store};

pub const TRASH_RETENTION_SECS: i64 = 30 * 86400;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrashEntry {
    pub id: String,
    pub kind: String,
    pub item_id: String,
    pub label: String,
    pub deleted_at: f64,
    pub purge_after: f64,
    pub cascade_of: Option<String>,
}

fn unix_now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn read_trash(row: &rusqlite::Row<'_>) -> rusqlite::Result<TrashEntry> {
    Ok(TrashEntry {
        id: row.get(0)?,
        kind: row.get(1)?,
        item_id: row.get(2)?,
        label: row.get(3)?,
        deleted_at: row.get::<_, i64>(4)? as f64,
        purge_after: row.get::<_, i64>(5)? as f64,
        cascade_of: row.get(6)?,
    })
}

fn insert_trash(tx: &Transaction<'_>, kind: &str, item_id: &str, label: &str, snapshot: &Value, cascade_of: Option<&str>, now: i64) -> Result<TrashEntry> {
    let id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    let purge_after = now + TRASH_RETENTION_SECS;
    tx.execute(
        "INSERT INTO trash(id, kind, item_id, label, snapshot, cascade_of, deleted_at, purge_after)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(kind, item_id) DO UPDATE SET
           label = excluded.label,
           snapshot = excluded.snapshot,
           cascade_of = coalesce(trash.cascade_of, excluded.cascade_of),
           deleted_at = excluded.deleted_at,
           purge_after = excluded.purge_after",
        params![id, kind, item_id, label, snapshot.to_string(), cascade_of, now, purge_after],
    )?;
    let entry = tx.query_row(
        "SELECT id, kind, item_id, label, deleted_at, purge_after, cascade_of
         FROM trash WHERE kind = ?1 AND item_id = ?2",
        params![kind, item_id],
        read_trash,
    )?;
    Ok(entry)
}

fn story_need(tx: &Transaction<'_>, story_id: &str) -> Result<i64> {
    let children: Vec<(String, i64, bool)> = {
        let mut stmt = tx.prepare("SELECT id, coalesce(fork_seq, 0), purged FROM story WHERE parent = ?1")?;
        let rows = stmt
            .query_map([story_id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    let mut need = 0i64;
    for (child_id, fork_seq, child_purged) in children {
        let child_need = if child_purged { fork_seq.min(story_need(tx, &child_id)?) } else { fork_seq };
        need = need.max(child_need);
    }
    Ok(need)
}

fn blank_story_tail(tx: &Transaction<'_>, story_id: &str, need: i64) -> Result<()> {
    tx.execute("DELETE FROM event_audience WHERE story = ?1 AND seq > ?2", params![story_id, need])?;
    tx.execute("DELETE FROM bookmark WHERE event_story = ?1 AND event_seq > ?2", params![story_id, need])?;
    tx.execute("DELETE FROM thread_events WHERE story_id = ?1 AND seq > ?2", params![story_id, need])?;
    tx.execute(
        "UPDATE event SET body = '', meta = '{}', actor_name = NULL, deleted = 1, purged = 1, base_rev = rev, rev = rev + 1
         WHERE story = ?1 AND seq > ?2 AND purged = 0",
        params![story_id, need],
    )?;
    Ok(())
}

fn purge_story_gc(tx: &Transaction<'_>, story_id: &str) -> Result<()> {
    let need = story_need(tx, story_id)?;
    blank_story_tail(tx, story_id, need)?;
    tx.execute("DELETE FROM diary_cache WHERE story = ?1", [story_id])?;
    tx.execute("DELETE FROM diary_user_state WHERE story = ?1", [story_id])?;
    tx.execute("DELETE FROM diary_bundle_cache WHERE story = ?1", [story_id])?;
    tx.execute("DELETE FROM chapter_summary_cache WHERE story = ?1", [story_id])?;
    tx.execute("DELETE FROM diary_pin WHERE story = ?1", [story_id])?;
    tx.execute("DELETE FROM thread_prefs WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM cache_diagnostics WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM memory_edges WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM arc_blocks WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM arcs WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM memory_sources WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM short_term_notes WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM character_beliefs WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM character_memories WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM world_facts WHERE story_id = ?1", [story_id])?;
    tx.execute("DELETE FROM episodes WHERE story_id = ?1", [story_id])?;
    tx.execute("UPDATE story SET deleted = 1, purged = 1, title = '', meta = '{}' WHERE id = ?1", [story_id])?;
    tx.execute("DELETE FROM trash WHERE kind = 'story' AND item_id = ?1", [story_id])?;

    // Walk up purged ancestors and shrink their unshared tails as descendants disappear.
    let mut current: Option<String> = tx
        .query_row("SELECT parent FROM story WHERE id = ?1", [story_id], |r| r.get(0))
        .optional()?
        .flatten();
    while let Some(anc_id) = current {
        let row: Option<(bool, Option<String>)> = tx
            .query_row("SELECT purged, parent FROM story WHERE id = ?1", [&anc_id], |r| {
                Ok((r.get::<_, i64>(0)? != 0, r.get(1)?))
            })
            .optional()?;
        let Some((anc_purged, next_parent)) = row else {
            break;
        };
        if !anc_purged {
            break;
        }
        let anc_need = story_need(tx, &anc_id)?;
        blank_story_tail(tx, &anc_id, anc_need)?;
        current = next_parent;
    }
    Ok(())
}

fn person_has_refs_tx(tx: &Transaction<'_>, id: &str) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM person WHERE kind='cast' AND json_extract(meta, '$.host')=?1)
         OR EXISTS(SELECT 1 FROM event WHERE actor=?1)
         OR EXISTS(SELECT 1 FROM event_audience WHERE person=?1)
         OR EXISTS(SELECT 1 FROM short_term_note_witnesses WHERE person_id=?1)
         OR EXISTS(SELECT 1 FROM episode_witnesses WHERE person_id=?1)
         OR EXISTS(SELECT 1 FROM world_fact_witnesses WHERE person_id=?1)
         OR EXISTS(SELECT 1 FROM arc_block_witnesses WHERE person_id=?1)
         OR EXISTS(SELECT 1 FROM character_beliefs WHERE owner_id=?1)
         OR EXISTS(SELECT 1 FROM character_memories WHERE owner_id=?1)
         OR EXISTS(SELECT 1 FROM story WHERE json_extract(meta, '$.persona')=?1
             OR EXISTS(SELECT 1 FROM json_each(story.meta, '$.people') WHERE value=?1))",
        [id],
        |row| row.get(0),
    )?)
}

impl Store {
    pub fn trash_story(&mut self, id: &str) -> Result<TrashEntry> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let title: String = tx
            .query_row("SELECT title FROM story WHERE id = ?1 AND deleted = 0 AND purged = 0", [id], |r| r.get(0))
            .optional()?
            .ok_or(Error::MissingStory)?;
        let now = unix_now();
        tx.execute(
            "UPDATE story SET deleted = 1, deleted_at = ?1 WHERE id = ?2 AND deleted = 0 AND purged = 0",
            params![now, id],
        )?;
        let entry = insert_trash(&tx, "story", id, &title, &json!({}), None, now)?;
        tx.commit()?;
        Ok(entry)
    }

    pub fn trash_person(&mut self, id: &str, cascade_stories: bool) -> Result<TrashEntry> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let person: Person = tx
            .query_row(
                "SELECT id, kind, name, card, meta FROM person WHERE id = ?1 AND deleted_at IS NULL AND purged = 0",
                [id],
                |r| {
                    Ok(Person {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        name: r.get(2)?,
                        card: r.get(3)?,
                        meta: r.get(4)?,
                    })
                },
            )
            .optional()?
            .ok_or(Error::MissingEvent)?;
        let now = unix_now();
        tx.execute("UPDATE person SET deleted_at = ?1 WHERE id = ?2", params![now, id])?;
        let snap = serde_json::to_value(&person).unwrap_or_else(|_| json!({}));
        let entry = insert_trash(&tx, &person.kind, &person.id, &person.name, &snap, None, now)?;

        // Cascade host's cast members to trash under the host entry.
        let cast_members: Vec<Person> = {
            let mut stmt = tx.prepare(
                "SELECT id, kind, name, card, meta FROM person
                 WHERE kind = 'cast' AND json_extract(meta, '$.host') = ?1 AND deleted_at IS NULL AND purged = 0",
            )?;
            let rows = stmt
                .query_map([id], |r| {
                    Ok(Person {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        name: r.get(2)?,
                        card: r.get(3)?,
                        meta: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for member in &cast_members {
            tx.execute("UPDATE person SET deleted_at = ?1 WHERE id = ?2", params![now, member.id])?;
            let m_snap = serde_json::to_value(member).unwrap_or_else(|_| json!({}));
            insert_trash(&tx, "cast", &member.id, &member.name, &m_snap, Some(&entry.id), now)?;
        }

        if cascade_stories {
            let stories: Vec<(String, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, title FROM story
                     WHERE deleted = 0 AND purged = 0 AND (
                         json_extract(meta, '$.persona') = ?1
                         OR EXISTS(SELECT 1 FROM json_each(story.meta, '$.people') WHERE value = ?1)
                     )",
                )?;
                let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };
            for (sid, title) in stories {
                tx.execute("UPDATE story SET deleted = 1, deleted_at = ?1 WHERE id = ?2", params![now, sid])?;
                insert_trash(&tx, "story", &sid, &title, &json!({}), Some(&entry.id), now)?;
            }
        }

        tx.commit()?;
        Ok(entry)
    }

    pub fn trash_library_item(&mut self, id: &str) -> Result<TrashEntry> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let item: LibraryItem = tx
            .query_row("SELECT id, kind, name, data, raw, created_at FROM library WHERE id = ?1", [id], |r| {
                Ok(LibraryItem {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    name: r.get(2)?,
                    data: r.get(3)?,
                    raw: r.get(4)?,
                    created_at: r.get(5)?,
                })
            })
            .optional()?
            .ok_or(Error::MissingEvent)?;
        let now = unix_now();
        let snap = serde_json::to_value(&item).unwrap_or_else(|_| json!({}));
        let entry = insert_trash(&tx, &item.kind, &item.id, &item.name, &snap, None, now)?;
        tx.execute("DELETE FROM library WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(entry)
    }

    pub fn trash_profile(&mut self, id: &str) -> Result<TrashEntry> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let profile: ProviderProfile = tx
            .query_row(
                "SELECT id, name, provider, base_url, model, is_default, meta FROM provider_profile WHERE id = ?1",
                [id],
                |r| {
                    Ok(ProviderProfile {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        provider: r.get(2)?,
                        base_url: r.get(3)?,
                        model: r.get(4)?,
                        is_default: r.get(5)?,
                        meta: r.get(6)?,
                    })
                },
            )
            .optional()?
            .ok_or(Error::MissingEvent)?;
        let now = unix_now();
        let snap = serde_json::to_value(&profile).unwrap_or_else(|_| json!({}));
        let entry = insert_trash(&tx, "profile", &profile.id, &profile.name, &snap, None, now)?;
        tx.execute("DELETE FROM provider_profile WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(entry)
    }

    pub fn list_trash(&self) -> Result<Vec<TrashEntry>> {
        let mut stmt = self.0.prepare(
            "SELECT id, kind, item_id, label, deleted_at, purge_after, cascade_of
             FROM trash ORDER BY deleted_at DESC, id",
        )?;
        let rows = stmt.query_map([], read_trash)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn restore(&mut self, trash_id: &str) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        restore_recursive(&tx, trash_id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn purge(&mut self, trash_id: &str) -> Result<Option<(String, String)>> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let target: Option<(String, String)> = tx
            .query_row("SELECT kind, item_id FROM trash WHERE id = ?1", [trash_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if target.is_none() {
            return Err(Error::MissingEvent);
        }
        purge_recursive(&tx, trash_id)?;
        tx.commit()?;
        Ok(target)
    }

    pub fn purge_due(&mut self, now_unix: i64) -> Result<usize> {
        let due: Vec<String> = {
            let mut stmt = self
                .0
                .prepare("SELECT id FROM trash WHERE purge_after <= ?1 ORDER BY (cascade_of IS NOT NULL), deleted_at, id")?;
            let rows = stmt.query_map([now_unix], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let mut purged = 0;
        for id in due {
            let exists: Option<i64> = self.0.query_row("SELECT 1 FROM trash WHERE id = ?1", [&id], |r| r.get(0)).optional()?;
            if exists.is_some() {
                self.purge(&id)?;
                purged += 1;
            }
        }
        Ok(purged)
    }
}

fn restore_recursive(tx: &Transaction<'_>, trash_id: &str) -> Result<()> {
    let row: Option<(String, String, String)> = tx
        .query_row("SELECT kind, item_id, snapshot FROM trash WHERE id = ?1", [trash_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((kind, item_id, snapshot_str)) = row else {
        return Err(Error::MissingEvent);
    };

    // Restore cascaded children first so FK constraints (e.g. cascade_of) clear cleanly.
    let children: Vec<String> = {
        let mut stmt = tx.prepare("SELECT id FROM trash WHERE cascade_of = ?1")?;
        let rows = stmt.query_map([trash_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for child in children {
        restore_recursive(tx, &child)?;
    }

    match kind.as_str() {
        "story" => {
            tx.execute("UPDATE story SET deleted = 0, deleted_at = NULL WHERE id = ?1 AND purged = 0", [&item_id])?;
        }
        "character" | "persona" | "cast" => {
            tx.execute("UPDATE person SET deleted_at = NULL WHERE id = ?1 AND purged = 0", [&item_id])?;
        }
        "preset" | "lorebook" | "regex" => {
            if let Ok(item) = serde_json::from_str::<LibraryItem>(&snapshot_str) {
                tx.execute(
                    "INSERT OR REPLACE INTO library(id, kind, name, data, raw, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![item.id, item.kind, item.name, item.data, item.raw, item.created_at],
                )?;
            }
        }
        "profile" => {
            if let Ok(mut profile) = serde_json::from_str::<ProviderProfile>(&snapshot_str) {
                if profile.is_default {
                    let has_default: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM provider_profile WHERE is_default = 1)", [], |r| r.get(0))?;
                    if has_default {
                        profile.is_default = false;
                    }
                }
                tx.execute(
                    "INSERT OR REPLACE INTO provider_profile(id, name, provider, base_url, model, is_default, meta)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        profile.id,
                        profile.name,
                        profile.provider,
                        profile.base_url,
                        profile.model,
                        profile.is_default,
                        profile.meta
                    ],
                )?;
            }
        }
        _ => {}
    }

    tx.execute("DELETE FROM trash WHERE id = ?1", [trash_id])?;
    Ok(())
}

fn purge_recursive(tx: &Transaction<'_>, trash_id: &str) -> Result<()> {
    let row: Option<(String, String)> = tx
        .query_row("SELECT kind, item_id FROM trash WHERE id = ?1", [trash_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((kind, item_id)) = row else {
        return Ok(());
    };

    // Purge cascaded children first (clears `cascade_of` FK and cast references before purging host person).
    let children: Vec<String> = {
        let mut stmt = tx.prepare("SELECT id FROM trash WHERE cascade_of = ?1")?;
        let rows = stmt.query_map([trash_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for child in children {
        purge_recursive(tx, &child)?;
    }

    match kind.as_str() {
        "story" => {
            purge_story_gc(tx, &item_id)?;
        }
        "character" | "persona" | "cast" => {
            if person_has_refs_tx(tx, &item_id)? {
                tx.execute("UPDATE person SET card = '{}', meta = '{}', purged = 1 WHERE id = ?1", [&item_id])?;
            } else {
                tx.execute("DELETE FROM person WHERE id = ?1", [&item_id])?;
            }
            tx.execute("DELETE FROM trash WHERE id = ?1", [trash_id])?;
        }
        _ => {
            tx.execute("DELETE FROM trash WHERE id = ?1", [trash_id])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{
        fixture::{message, store, NOW},
        LibraryItem, ProviderProfile, Result, StoryInfo,
    };

    #[test]
    fn s10_trash_person_restore_cascade_and_purge_due_preserve_fk_and_names() -> Result<()> {
        let mut db = store()?;
        let mut m = message("hello from bob", &["a", "b"]);
        m.actor = Some("b");
        db.append("root", m)?;

        let entry = db.trash_person("b", false)?;
        assert_eq!(entry.kind, "character");
        assert!(db.list_people()?.iter().all(|p| p.id != "b"));
        assert_eq!(db.line("root")?[0].actor_name.as_deref(), Some("Bob"));
        assert_eq!(db.people_for_story(&["b".into()])?[0].name, "Bob");

        db.restore(&entry.id)?;
        assert!(db.list_people()?.iter().any(|p| p.id == "b"));

        // Cascade stories: trashing person with cascade=true also trashes referencing stories;
        // restoring person once brings stories back.
        let s_info = StoryInfo {
            id: "s-bob".into(),
            title: "Bob Story".into(),
            pinned: false,
            persona: Some("a".into()),
            people: vec!["b".into()],
            preset: None,
            profile: None,
        };
        db.create_scene_story(&s_info, NOW)?;
        let c_entry = db.trash_person("b", true)?;
        assert!(db.story_info("s-bob")?.is_none());
        db.restore(&c_entry.id)?;
        assert!(db.story_info("s-bob")?.is_some());
        assert!(db.list_people()?.iter().any(|p| p.id == "b"));

        // 30-day purge_due on referenced person leaves tombstone (purged=1, card='{}') with clean FK.
        let t_entry = db.trash_person("b", false)?;
        let purged_count = db.purge_due(t_entry.purge_after as i64 + 86400)?;
        assert!(purged_count >= 1);
        let (purged, card): (i64, String) =
            db.0.query_row("SELECT purged, card FROM person WHERE id = 'b'", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        assert_eq!(purged, 1);
        assert_eq!(card, "{}");
        let mut fk = db.0.prepare("PRAGMA foreign_key_check")?;
        let violations: Vec<String> = fk.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        assert!(violations.is_empty());
        Ok(())
    }

    #[test]
    fn s10_tombstone_ancestor_gc_blanks_unshared_tail_then_cleans_ancestor_when_last_child_purged() -> Result<()> {
        let mut db = store()?;
        for i in 1..=6 {
            let body = format!("msg {i}");
            db.append("root", message(&body, &["a", "b"]))?;
        }
        let b = db.fork("root", 3, NOW)?;

        let a_trash = db.trash_story("root")?;
        db.purge(&a_trash.id)?;

        // Child B's 1..3 remain intact.
        let b_line = db.line(&b)?;
        assert_eq!(b_line.len(), 3);
        assert_eq!(b_line[0].body, "msg 1");
        assert_eq!(b_line[2].body, "msg 3");

        // A's unshared tail 4..6 are blanked, purged, and gone from FTS.
        let tail_unpurged: i64 = db.0.query_row(
            "SELECT count(*) FROM event WHERE story = 'root' AND seq > 3 AND (body != '' OR purged = 0)",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(tail_unpurged, 0);
        let fts_tail: i64 =
            db.0.query_row("SELECT count(*) FROM event_fts_map WHERE story = 'root' AND seq > 3", [], |r| r.get(0))?;
        assert_eq!(fts_tail, 0);

        // Purging last child B recursively cleans A's remaining 1..3 and audience rows.
        let b_trash = db.trash_story(&b)?;
        db.purge(&b_trash.id)?;
        let a_unpurged: i64 =
            db.0.query_row("SELECT count(*) FROM event WHERE story = 'root' AND (body != '' OR purged = 0)", [], |r| {
                r.get(0)
            })?;
        assert_eq!(a_unpurged, 0);
        let a_aud: i64 = db.0.query_row("SELECT count(*) FROM event_audience WHERE story = 'root'", [], |r| r.get(0))?;
        assert_eq!(a_aud, 0);
        Ok(())
    }

    #[test]
    fn s10_deleted_preset_and_profile_fall_back_and_report_broken_refs() -> Result<()> {
        let mut db = store()?;
        db.save_library_item(&LibraryItem {
            id: "preset-default".into(),
            kind: "preset".into(),
            name: "Default Preset".into(),
            data: json!({}),
            raw: json!({}),
            created_at: NOW.into(),
        })?;
        db.save_library_item(&LibraryItem {
            id: "preset-story".into(),
            kind: "preset".into(),
            name: "Story Preset".into(),
            data: json!({}),
            raw: json!({}),
            created_at: NOW.into(),
        })?;
        db.save_profile(&ProviderProfile {
            id: "prof-default".into(),
            name: "Default".into(),
            provider: "openai".into(),
            base_url: None,
            model: "gpt-4o".into(),
            is_default: true,
            meta: json!({}),
        })?;
        db.save_profile(&ProviderProfile {
            id: "prof-story".into(),
            name: "Story Profile".into(),
            provider: "openai".into(),
            base_url: None,
            model: "gpt-4o-mini".into(),
            is_default: false,
            meta: json!({}),
        })?;
        db.set_app_setting(&json!({"app": {"selectedPreset": "preset-default"}}))?;
        db.create_scene_story(
            &StoryInfo {
                id: "s-ref".into(),
                title: "Ref Story".into(),
                pinned: false,
                persona: Some("a".into()),
                people: vec!["b".into()],
                preset: Some("preset-story".into()),
                profile: Some("prof-story".into()),
            },
            NOW,
        )?;

        let p_trash = db.trash_library_item("preset-story")?;
        let prof_trash = db.trash_profile("prof-story")?;

        let defaults = db.scene_defaults("s-ref")?;
        assert_eq!(defaults.preset.as_deref(), Some("preset-default"));
        assert_eq!(defaults.profile.as_ref().map(|p| p.id.as_str()), Some("prof-default"));
        assert_eq!(defaults.broken.len(), 2);
        assert!(defaults.broken.iter().any(|b| b.kind == "preset" && b.id == "preset-story"));
        assert!(defaults.broken.iter().any(|b| b.kind == "profile" && b.id == "prof-story"));

        // Restoring both resolves cleanly with 0 broken refs.
        db.restore(&p_trash.id)?;
        db.restore(&prof_trash.id)?;
        let restored = db.scene_defaults("s-ref")?;
        assert_eq!(restored.preset.as_deref(), Some("preset-story"));
        assert_eq!(restored.profile.as_ref().map(|p| p.id.as_str()), Some("prof-story"));
        assert!(restored.broken.is_empty());
        Ok(())
    }
}
