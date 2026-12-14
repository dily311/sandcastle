use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{read::LINE, Error, Result, Store};

pub const MAX_ACTIVE_RULES: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortTermNote {
    pub id: String,
    pub story_id: String,
    pub kind: String,
    pub note_key: String,
    pub body: String,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub origin_seq: Option<i64>,
    pub scope_chapter_seq: Option<i64>,
    pub witnesses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub id: String,
    pub lineage_id: String,
    pub story_id: String,
    pub start_seq: i64,
    pub end_seq: i64,
    pub story_date: String,
    pub title: String,
    pub summary: String,
    pub quotes: Vec<String>,
    pub witnesses: Vec<String>,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub source_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorldFact {
    pub id: String,
    pub story_id: String,
    pub kind: String,
    pub fact_key: String,
    pub title: String,
    pub status: String,
    pub detail: String,
    pub origin_seq: Option<i64>,
    pub story_date: String,
    pub volatile: bool,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub witnesses: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterBelief {
    pub id: String,
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    pub detail: String,
    pub source_kind: String,
    pub origin_fact_id: Option<String>,
    pub origin_seq: Option<i64>,
    pub is_private: bool,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterMemory {
    pub id: String,
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub origin_seq: Option<i64>,
    pub story_date: String,
    pub is_private: bool,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryOp {
    Create,
    Update,
    Resolve,
    Noop,
}

#[derive(Debug, Clone, Default)]
pub struct ThreeLayerPrompt {
    pub short_term: String,
    pub past_events: String,
    pub ongoing_background: String,
    pub character_blocks: String,
    pub used_items: Vec<crate::UsedMemory>,
}

impl ThreeLayerPrompt {
    pub fn render_zone2(&self) -> String {
        let mut parts = Vec::new();
        if !self.short_term.is_empty() {
            parts.push(format!(
                "<short_term_notes status=\"background_context_never_speak_for_persona\">\n{}\n</short_term_notes>",
                self.short_term
            ));
        }
        if !self.past_events.is_empty() {
            parts.push(format!("<past_events status=\"already_happened\">\n{}\n</past_events>", self.past_events));
        }
        if !self.ongoing_background.is_empty() {
            parts.push(format!(
                "<ongoing_background status=\"do_not_rush\">\n{}\n</ongoing_background>",
                self.ongoing_background
            ));
        }
        if !self.character_blocks.is_empty() {
            parts.push(self.character_blocks.clone());
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("<story_memory type=\"reference_only\">\n{}\n</story_memory>", parts.join("\n"))
        }
    }
}

/// Rejects AI-authored rule notes that attempt to override system prompts or app settings.
fn is_forbidden_rule(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("ignore previous instructions")
        || lower.contains("override system prompt")
        || lower.contains("change app setting")
        || lower.contains("disable safety")
        || body.contains("시스템 프롬프트")
        || body.contains("앱 설정")
        || body.contains("이전 지시 무시")
}

pub(crate) fn lineage_ids(conn: &Connection, story: &str) -> Result<Vec<(String, i64)>> {
    let sql = format!("{LINE} SELECT id, upto FROM line ORDER BY depth ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([story], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub(crate) fn tip_seq(conn: &Connection, story_id: &str) -> Result<i64> {
    let seq: Option<i64> = conn
        .query_row(
            "SELECT max(coalesce((SELECT max(seq) FROM event WHERE story = s.id), 0), coalesce(s.fork_seq, 0))
             FROM story s WHERE id = ?1",
            [story_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(seq.unwrap_or(0))
}

pub(crate) fn direct_children_from(conn: &Connection, parent: &str, min_fork_seq: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM story
         WHERE parent = ?1 AND purged = 0 AND coalesce(fork_seq, 0) >= ?2",
    )?;
    let rows = stmt
        .query_map(params![parent, min_fork_seq], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn event_witnesses_at(conn: &Connection, story_id: &str, seq: i64) -> Result<Vec<String>> {
    let Some((ev, _)) = crate::read::winner(conn, story_id, seq)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare("SELECT person FROM event_audience WHERE story = ?1 AND seq = ?2 ORDER BY person")?;
    let rows = stmt
        .query_map(params![ev.story, ev.seq], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn story_participants(conn: &Connection, story_id: &str) -> Result<Vec<String>> {
    let meta: Option<Value> = conn
        .query_row("SELECT meta FROM story WHERE id = ?1", [story_id], |r| r.get(0))
        .optional()?;
    let Some(meta) = meta else {
        return Ok(Vec::new());
    };
    let mut out: BTreeSet<String> = BTreeSet::new();
    let persona = meta["persona"].as_str().map(str::to_owned);
    let people: Vec<String> = meta["people"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if let Some(p) = persona {
        out.insert(p);
    } else if !people.is_empty() {
        let default_persona: Option<String> = conn
            .query_row(
                "SELECT json_extract(value, '$.app.defaultPersona') FROM setting WHERE key = 'app'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(p) = default_persona {
            out.insert(p);
        }
    }
    for p in people {
        out.insert(p);
    }
    // Keep only person IDs that actually exist in `person` to maintain FK integrity.
    let mut valid = Vec::with_capacity(out.len());
    for pid in out {
        let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM person WHERE id = ?1)", [&pid], |r| r.get(0))?;
        if exists {
            valid.push(pid);
        }
    }
    Ok(valid)
}

fn load_short_term_note_witnesses(conn: &Connection, note_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT person_id FROM short_term_note_witnesses WHERE note_id = ?1 ORDER BY person_id")?;
    let rows = stmt.query_map([note_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn find_short_term_note_winner(conn: &Connection, story_id: &str, kind: &str, note_key: &str) -> Result<Option<ShortTermNote>> {
    for (anc_id, upto) in lineage_ids(conn, story_id)? {
        let row = conn
            .query_row(
                "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq
                 FROM short_term_notes
                 WHERE story_id = ?1 AND kind = ?2 AND note_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                params![anc_id, kind, note_key, upto],
                read_short_term_note,
            )
            .optional()?;
        if let Some(mut note) = row {
            note.witnesses = load_short_term_note_witnesses(conn, &note.id)?;
            return Ok(Some(note));
        }
    }
    Ok(None)
}

fn find_world_fact_winner(conn: &Connection, story_id: &str, kind: &str, fact_key: &str) -> Result<Option<WorldFact>> {
    for (anc_id, upto) in lineage_ids(conn, story_id)? {
        let row = conn
            .query_row(
                "SELECT id, story_id, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed
                 FROM world_facts
                 WHERE story_id = ?1 AND kind = ?2 AND fact_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                params![anc_id, kind, fact_key, upto],
                read_world_fact,
            )
            .optional()?;
        if let Some(fact) = row {
            return Ok(Some(fact));
        }
    }
    Ok(None)
}

fn find_character_belief_winner(conn: &Connection, story_id: &str, owner_id: &str, topic_key: &str) -> Result<Option<CharacterBelief>> {
    for (anc_id, upto) in lineage_ids(conn, story_id)? {
        let row = conn
            .query_row(
                "SELECT id, story_id, owner_id, topic_key, value, detail, source_kind, origin_fact_id, origin_seq, is_private, status, pinned, user_override, suppressed
                 FROM character_beliefs
                 WHERE story_id = ?1 AND owner_id = ?2 AND topic_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                params![anc_id, owner_id, topic_key, upto],
                read_character_belief,
            )
            .optional()?;
        if let Some(belief) = row {
            return Ok(Some(belief));
        }
    }
    Ok(None)
}

fn find_character_memory_winner(conn: &Connection, story_id: &str, owner_id: &str, topic_key: &str) -> Result<Option<CharacterMemory>> {
    for (anc_id, upto) in lineage_ids(conn, story_id)? {
        let row = conn
            .query_row(
                "SELECT id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed
                 FROM character_memories
                 WHERE story_id = ?1 AND owner_id = ?2 AND topic_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                params![anc_id, owner_id, topic_key, upto],
                read_character_memory,
            )
            .optional()?;
        if let Some(mem) = row {
            return Ok(Some(mem));
        }
    }
    Ok(None)
}

pub(crate) fn clone_short_term_note_to(tx: &Transaction<'_>, src_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM short_term_notes d
             JOIN short_term_notes s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.kind = s.kind AND d.note_key = s.note_key",
            params![src_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let new_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO short_term_notes(id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq, created_at, updated_at)
         SELECT ?1, ?2, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq, created_at, updated_at
         FROM short_term_notes WHERE id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO short_term_note_witnesses(note_id, person_id)
         SELECT ?1, person_id FROM short_term_note_witnesses WHERE note_id = ?2",
        params![new_id, src_id],
    )?;
    Ok(new_id)
}

pub(crate) fn clone_episode_to(tx: &Transaction<'_>, src_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM episodes d
             JOIN episodes s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.lineage_id = s.lineage_id",
            params![src_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let new_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO episodes(id, lineage_id, story_id, start_seq, end_seq, story_date, title, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at)
         SELECT ?1, lineage_id, ?2, start_seq, end_seq, story_date, title, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at
         FROM episodes WHERE id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO episode_witnesses(episode_id, person_id)
         SELECT ?1, person_id FROM episode_witnesses WHERE episode_id = ?2",
        params![new_id, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
         SELECT 'episode', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'episode' AND memory_id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    Ok(new_id)
}

pub(crate) fn clone_world_fact_to(tx: &Transaction<'_>, src_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM world_facts d
             JOIN world_facts s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.kind = s.kind AND d.fact_key = s.fact_key",
            params![src_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let new_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO world_facts(id, story_id, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed, created_at, updated_at)
         SELECT ?1, ?2, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed, created_at, updated_at
         FROM world_facts WHERE id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO world_fact_witnesses(fact_id, person_id)
         SELECT ?1, person_id FROM world_fact_witnesses WHERE fact_id = ?2",
        params![new_id, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
         SELECT 'world_fact', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'world_fact' AND memory_id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    Ok(new_id)
}

pub(crate) fn clone_character_belief_to(tx: &Transaction<'_>, src_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM character_beliefs d
             JOIN character_beliefs s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.owner_id = s.owner_id AND d.topic_key = s.topic_key",
            params![src_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let new_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO character_beliefs(id, story_id, owner_id, topic_key, value, detail, source_kind, origin_fact_id, origin_seq, is_private, status, pinned, user_override, suppressed, updated_at)
         SELECT ?1, ?2, owner_id, topic_key, value, detail, source_kind, origin_fact_id, origin_seq, is_private, status, pinned, user_override, suppressed, updated_at
         FROM character_beliefs WHERE id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
         SELECT 'character_belief', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'character_belief' AND memory_id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    Ok(new_id)
}

pub(crate) fn clone_character_memory_to(tx: &Transaction<'_>, src_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM character_memories d
             JOIN character_memories s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.owner_id = s.owner_id AND d.topic_key = s.topic_key",
            params![src_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let new_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO character_memories(id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed, created_at, updated_at)
         SELECT ?1, ?2, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed, created_at, updated_at
         FROM character_memories WHERE id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
         SELECT 'character_memory', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'character_memory' AND memory_id = ?3",
        params![new_id, dst_story, src_id],
    )?;
    Ok(new_id)
}

pub(crate) fn clone_table_row(tx: &Transaction<'_>, table: &str, src_id: &str, dst_story: &str) -> Result<String> {
    match table {
        "short_term_notes" => clone_short_term_note_to(tx, src_id, dst_story),
        "episodes" => clone_episode_to(tx, src_id, dst_story),
        "world_facts" => clone_world_fact_to(tx, src_id, dst_story),
        "character_beliefs" => clone_character_belief_to(tx, src_id, dst_story),
        "character_memories" => clone_character_memory_to(tx, src_id, dst_story),
        "arcs" => crate::memory_hierarchy::clone_arc_to(tx, src_id, dst_story),
        "arc_blocks" => crate::memory_hierarchy::clone_arc_block_to(tx, src_id, dst_story),
        _ => Err(Error::InvalidSetting("memory_table")),
    }
}

/// Inductive CoW guard: before `story_id` mutates winning row `winner_id` (owned by `winner_story_id`,
/// visible from `effective_seq`), snapshot `winner_id` to every direct child branch `c` that inherits it
/// (`c.fork_seq >= effective_seq` and lacks its own row), then materialize a local shadow in `story_id`
/// if `winner_story_id != story_id`. Returns the `story_id`-owned row id to mutate.
pub(crate) fn cow_prepare_local(
    tx: &Transaction<'_>,
    story_id: &str,
    table: &str,
    winner_id: &str,
    winner_story_id: &str,
    effective_seq: i64,
) -> Result<String> {
    for child in direct_children_from(tx, story_id, effective_seq)? {
        clone_table_row(tx, table, winner_id, &child)?;
    }
    if winner_story_id != story_id {
        clone_table_row(tx, table, winner_id, story_id)
    } else {
        Ok(winner_id.to_owned())
    }
}

/// Resolves any row `id` (local or ancestor) to the current effective winner in `story_id` by its logical key,
/// returning `(winner_id, winner_story_id, effective_seq)`.
pub(crate) fn resolve_winner_by_id(tx: &Transaction<'_>, story_id: &str, table: &str, id: &str) -> Result<(String, String, i64)> {
    let lineage = lineage_ids(tx, story_id)?;
    match table {
        "short_term_notes" => {
            let (kind, note_key): (String, String) = tx
                .query_row("SELECT kind, note_key FROM short_term_notes WHERE id = ?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, story_id, coalesce(origin_seq, 0) FROM short_term_notes
                         WHERE story_id = ?1 AND kind = ?2 AND note_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                        params![anc_id, kind, note_key, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        "episodes" => {
            let lineage_id: String = tx
                .query_row("SELECT lineage_id FROM episodes WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, story_id, end_seq FROM episodes
                         WHERE story_id = ?1 AND lineage_id = ?2 AND end_seq <= ?3",
                        params![anc_id, lineage_id, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        "world_facts" => {
            let (kind, fact_key): (String, String) = tx
                .query_row("SELECT kind, fact_key FROM world_facts WHERE id = ?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, story_id, coalesce(origin_seq, 0) FROM world_facts
                         WHERE story_id = ?1 AND kind = ?2 AND fact_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                        params![anc_id, kind, fact_key, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        "character_beliefs" => {
            let (owner_id, topic_key): (String, String) = tx
                .query_row("SELECT owner_id, topic_key FROM character_beliefs WHERE id = ?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, story_id, coalesce(origin_seq, 0) FROM character_beliefs
                         WHERE story_id = ?1 AND owner_id = ?2 AND topic_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                        params![anc_id, owner_id, topic_key, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        "character_memories" => {
            let (owner_id, topic_key): (String, String) = tx
                .query_row("SELECT owner_id, topic_key FROM character_memories WHERE id = ?1", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, story_id, coalesce(origin_seq, 0) FROM character_memories
                         WHERE story_id = ?1 AND owner_id = ?2 AND topic_key = ?3 AND coalesce(origin_seq, 0) <= ?4",
                        params![anc_id, owner_id, topic_key, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        "arcs" => {
            let lineage_id: String = tx
                .query_row("SELECT lineage_id FROM arcs WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT id, story_id, end_seq FROM arcs
                         WHERE story_id = ?1 AND lineage_id = ?2 AND end_seq <= ?3",
                        params![anc_id, lineage_id, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        "arc_blocks" => {
            let lineage_id: String = tx
                .query_row("SELECT lineage_id FROM arc_blocks WHERE id = ?1", [id], |r| r.get(0))
                .optional()?
                .ok_or(Error::MissingEvent)?;
            for (anc_id, upto) in lineage {
                let row: Option<(String, String, i64)> = tx
                    .query_row(
                        "SELECT b.id, b.story_id, a.end_seq
                         FROM arc_blocks b JOIN arcs a ON a.id = b.arc_id
                         WHERE b.story_id = ?1 AND b.lineage_id = ?2 AND a.end_seq <= ?3",
                        params![anc_id, lineage_id, upto],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                if let Some(found) = row {
                    return Ok(found);
                }
            }
            Err(Error::MissingEvent)
        }
        _ => Err(Error::InvalidSetting("memory_table")),
    }
}

fn enforce_active_rule_cap_tx(tx: &Transaction<'_>, story_id: &str) -> Result<()> {
    let lineage = lineage_ids(tx, story_id)?;
    let mut seen: BTreeMap<String, (ShortTermNote, i64)> = BTreeMap::new();
    for (anc_id, upto) in lineage {
        let mut stmt = tx.prepare(
            "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq, updated_at
             FROM short_term_notes
             WHERE story_id = ?1 AND kind = 'rule' AND coalesce(origin_seq, 0) <= ?2",
        )?;
        let rows = stmt
            .query_map(params![anc_id, upto], |r| Ok((read_short_term_note(r)?, r.get::<_, i64>(11)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (note, updated_at) in rows {
            seen.entry(note.note_key.clone()).or_insert((note, updated_at));
        }
    }
    let mut active: Vec<(ShortTermNote, i64)> = seen
        .into_values()
        .filter(|(n, _)| !n.suppressed && n.status == "active")
        .collect();
    active.sort_by(|(a, a_ts), (b, b_ts)| b.pinned.cmp(&a.pinned).then(b_ts.cmp(a_ts)).then(b.id.cmp(&a.id)));
    for (note, _) in active.into_iter().skip(MAX_ACTIVE_RULES) {
        if note.pinned {
            continue;
        }
        let local_id = cow_prepare_local(tx, story_id, "short_term_notes", &note.id, &note.story_id, note.origin_seq.unwrap_or(0))?;
        tx.execute(
            "UPDATE short_term_notes SET status = 'expired', updated_at = unixepoch()
             WHERE id = ?1 AND pinned = 0",
            [&local_id],
        )?;
    }
    Ok(())
}

fn expire_turns_through_tx(tx: &Transaction<'_>, story_id: &str, end_seq: i64) -> Result<usize> {
    let lineage = lineage_ids(tx, story_id)?;
    let mut seen: BTreeMap<String, ShortTermNote> = BTreeMap::new();
    for (anc_id, upto) in lineage {
        let mut stmt = tx.prepare(
            "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq
             FROM short_term_notes
             WHERE story_id = ?1 AND kind = 'turn' AND coalesce(origin_seq, 0) <= ?2",
        )?;
        let rows = stmt
            .query_map(params![anc_id, upto], read_short_term_note)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for note in rows {
            seen.entry(note.note_key.clone()).or_insert(note);
        }
    }
    let mut changed = 0usize;
    for note in seen.into_values() {
        if note.status == "active" && !note.pinned && !note.suppressed && note.origin_seq.unwrap_or(0) <= end_seq {
            let local_id = cow_prepare_local(
                tx,
                story_id,
                "short_term_notes",
                &note.id,
                &note.story_id,
                note.origin_seq.unwrap_or(0),
            )?;
            changed += tx.execute(
                "UPDATE short_term_notes SET status = 'expired', updated_at = unixepoch() WHERE id = ?1",
                [&local_id],
            )?;
        }
    }
    Ok(changed)
}

impl Store {
    // ── 1. Short-Term Notes (Working Memory) ─────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_short_term_note(
        &mut self,
        story_id: &str,
        kind: &str,
        note_key: &str,
        body: &str,
        status: &str,
        origin_seq: Option<i64>,
        scope_chapter_seq: Option<i64>,
        by_user: bool,
    ) -> Result<Option<ShortTermNote>> {
        if !matches!(kind, "intent" | "goal" | "rule" | "turn") {
            return Err(Error::InvalidSetting("short_term_note.kind"));
        }
        if !by_user && kind == "rule" && is_forbidden_rule(body) {
            return Ok(None);
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let winner = find_short_term_note_winner(&tx, story_id, kind, note_key)?;
        if !by_user {
            if let Some(ref w) = winner {
                if w.pinned || w.user_override || w.suppressed {
                    return Ok(None);
                }
            }
        }

        let resolved_origin_seq = match origin_seq {
            Some(seq) => Some(seq),
            None => Some(tip_seq(&tx, story_id)?),
        };

        let mut resolved_witnesses = if let Some(seq) = origin_seq.filter(|&s| s > 0) {
            event_witnesses_at(&tx, story_id, seq)?
        } else {
            Vec::new()
        };
        if resolved_witnesses.is_empty() {
            if let Some(ref w) = winner {
                if !w.witnesses.is_empty() && !by_user {
                    resolved_witnesses = w.witnesses.clone();
                }
            }
        }
        if resolved_witnesses.is_empty() {
            resolved_witnesses = story_participants(&tx, story_id)?;
        }

        let local_existing = if let Some(ref w) = winner {
            Some(cow_prepare_local(
                &tx,
                story_id,
                "short_term_notes",
                &w.id,
                &w.story_id,
                w.origin_seq.unwrap_or(0),
            )?)
        } else {
            None
        };

        let id = match local_existing {
            Some(eid) => eid,
            None => tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
        };
        let user_flag = i64::from(by_user);
        tx.execute(
            "INSERT INTO short_term_notes(id, story_id, kind, note_key, body, status, user_override, origin_seq, scope_chapter_seq)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(story_id, kind, note_key) DO UPDATE SET
               body = excluded.body,
               status = excluded.status,
               user_override = CASE WHEN ?7 = 1 THEN 1 ELSE short_term_notes.user_override END,
               suppressed = CASE WHEN ?7 = 1 THEN 0 ELSE short_term_notes.suppressed END,
               origin_seq = coalesce(excluded.origin_seq, short_term_notes.origin_seq),
               scope_chapter_seq = coalesce(excluded.scope_chapter_seq, short_term_notes.scope_chapter_seq),
               updated_at = unixepoch()",
            params![id, story_id, kind, note_key, body, status, user_flag, resolved_origin_seq, scope_chapter_seq],
        )?;

        let has_witnesses: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM short_term_note_witnesses WHERE note_id = ?1)",
            [&id],
            |r| r.get(0),
        )?;
        if (!has_witnesses || by_user || origin_seq.is_some_and(|s| s > 0)) && !resolved_witnesses.is_empty() {
            if has_witnesses {
                tx.execute("DELETE FROM short_term_note_witnesses WHERE note_id = ?1", [&id])?;
            }
            for w in &resolved_witnesses {
                tx.execute(
                    "INSERT OR IGNORE INTO short_term_note_witnesses(note_id, person_id) VALUES (?1, ?2)",
                    params![id, w],
                )?;
            }
        }

        // Enforce active rule cap (max 3): CoW-expire oldest non-pinned rule notes beyond cap.
        if kind == "rule" && status == "active" {
            enforce_active_rule_cap_tx(&tx, story_id)?;
        }

        let mut saved = tx.query_row(
            "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq
             FROM short_term_notes WHERE story_id = ?1 AND kind = ?2 AND note_key = ?3",
            params![story_id, kind, note_key],
            read_short_term_note,
        )?;
        saved.witnesses = load_short_term_note_witnesses(&tx, &saved.id)?;
        tx.commit()?;
        Ok(Some(saved))
    }

    pub fn set_short_term_note_flags(&mut self, story_id: &str, kind: &str, note_key: &str, pinned: Option<bool>, suppressed: Option<bool>) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some(w) = find_short_term_note_winner(&tx, story_id, kind, note_key)? else {
            tx.commit()?;
            return Ok(());
        };
        let local_id = cow_prepare_local(
            &tx,
            story_id,
            "short_term_notes",
            &w.id,
            &w.story_id,
            w.origin_seq.unwrap_or(0),
        )?;
        if let Some(p) = pinned {
            tx.execute(
                "UPDATE short_term_notes SET pinned = ?1, user_override = 1, updated_at = unixepoch()
                 WHERE id = ?2",
                params![i64::from(p), local_id],
            )?;
        }
        if let Some(s) = suppressed {
            tx.execute(
                "UPDATE short_term_notes SET suppressed = ?1, user_override = 1, updated_at = unixepoch()
                 WHERE id = ?2",
                params![i64::from(s), local_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn expire_short_term_on_chapter(&mut self, story_id: &str, closed_chapter_seq: i64) -> Result<usize> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let lineage = lineage_ids(&tx, story_id)?;
        let mut seen: BTreeMap<(String, String), ShortTermNote> = BTreeMap::new();
        for (anc_id, upto) in lineage {
            let mut stmt = tx.prepare(
                "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq
                 FROM short_term_notes
                 WHERE story_id = ?1 AND kind IN ('intent', 'rule') AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], read_short_term_note)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for note in rows {
                seen.entry((note.kind.clone(), note.note_key.clone())).or_insert(note);
            }
        }
        let mut changed = 0usize;
        for note in seen.into_values() {
            if note.status == "active" && !note.pinned && !note.suppressed && note.scope_chapter_seq.unwrap_or(0) <= closed_chapter_seq {
                let local_id = cow_prepare_local(
                    &tx,
                    story_id,
                    "short_term_notes",
                    &note.id,
                    &note.story_id,
                    note.origin_seq.unwrap_or(0),
                )?;
                changed += tx.execute(
                    "UPDATE short_term_notes SET status = 'expired', updated_at = unixepoch() WHERE id = ?1",
                    [&local_id],
                )?;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn expire_turns_through(&mut self, story_id: &str, end_seq: i64) -> Result<usize> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = expire_turns_through_tx(&tx, story_id, end_seq)?;
        tx.commit()?;
        Ok(changed)
    }

    pub fn list_short_term_notes(&self, story_id: &str, include_inactive: bool) -> Result<Vec<ShortTermNote>> {
        self.list_short_term_notes_for(story_id, None, include_inactive)
    }

    pub fn list_short_term_notes_for(&self, story_id: &str, viewers: Option<&[&str]>, include_inactive: bool) -> Result<Vec<ShortTermNote>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut seen: BTreeMap<(String, String), ShortTermNote> = BTreeMap::new();
        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq
                 FROM short_term_notes
                 WHERE story_id = ?1 AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], read_short_term_note)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for row in rows {
                let key = (row.kind.clone(), row.note_key.clone());
                seen.entry(key).or_insert(row);
            }
        }
        let mut out = Vec::new();
        for mut note in seen.into_values() {
            if note.suppressed || (!include_inactive && note.status != "active") {
                continue;
            }
            note.witnesses = load_short_term_note_witnesses(&self.0, &note.id)?;
            if let Some(req_viewers) = viewers {
                if req_viewers.is_empty() {
                    continue;
                }
                if !note.witnesses.is_empty() && !req_viewers.iter().all(|v| note.witnesses.iter().any(|w| w == v)) {
                    continue;
                }
            }
            out.push(note);
        }
        Ok(out)
    }

    // ── 2. World Tracker (Episodes + World Facts) ────────────────────────────

    #[allow(clippy::too_many_arguments)]
    pub fn record_episode(
        &mut self,
        story_id: &str,
        start_seq: i64,
        end_seq: i64,
        story_date: &str,
        title: &str,
        summary: &str,
        quotes: &[String],
        witnesses: &[&str],
        source_hash: &str,
        by_user: bool,
    ) -> Result<Episode> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        let quotes_json = serde_json::to_string(quotes).unwrap_or_else(|_| "[]".into());
        tx.execute(
            "INSERT INTO episodes(id, lineage_id, story_id, start_seq, end_seq, story_date, title, summary, quotes_json, user_override, source_hash)
             VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                story_id,
                start_seq,
                end_seq,
                story_date,
                title,
                summary,
                quotes_json,
                i64::from(by_user),
                source_hash
            ],
        )?;
        let mut uniq_w: Vec<&str> = Vec::new();
        for &w in witnesses {
            if !uniq_w.contains(&w) {
                uniq_w.push(w);
                tx.execute("INSERT OR IGNORE INTO episode_witnesses(episode_id, person_id) VALUES (?1, ?2)", params![id, w])?;
            }
        }
        for seq in start_seq..=end_seq {
            tx.execute(
                "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq) VALUES ('episode', ?1, ?2, ?3)",
                params![id, story_id, seq],
            )?;
        }
        // Automatically CoW-expire active non-pinned `turn` short-term notes integrated into this closed episode.
        expire_turns_through_tx(&tx, story_id, end_seq)?;
        tx.commit()?;
        Ok(Episode {
            lineage_id: id.clone(),
            id,
            story_id: story_id.to_owned(),
            start_seq,
            end_seq,
            story_date: story_date.to_owned(),
            title: title.to_owned(),
            summary: summary.to_owned(),
            quotes: quotes.to_vec(),
            witnesses: uniq_w.into_iter().map(str::to_owned).collect(),
            status: "active".into(),
            pinned: false,
            user_override: by_user,
            suppressed: false,
            source_hash: source_hash.to_owned(),
        })
    }

    pub fn list_episodes(&self, story_id: &str, viewers: Option<&[&str]>) -> Result<Vec<Episode>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut seen: BTreeMap<String, Episode> = BTreeMap::new();
        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, lineage_id, story_id, start_seq, end_seq, story_date, title, summary, quotes_json,
                        status, pinned, user_override, suppressed, source_hash
                 FROM episodes
                 WHERE story_id = ?1 AND end_seq <= ?2
                 ORDER BY end_seq ASC",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], |r| {
                    let quotes_raw: String = r.get(8)?;
                    let quotes: Vec<String> = serde_json::from_str(&quotes_raw).unwrap_or_default();
                    Ok(Episode {
                        id: r.get(0)?,
                        lineage_id: r.get(1)?,
                        story_id: r.get(2)?,
                        start_seq: r.get(3)?,
                        end_seq: r.get(4)?,
                        story_date: r.get(5)?,
                        title: r.get(6)?,
                        summary: r.get(7)?,
                        quotes,
                        witnesses: Vec::new(),
                        status: r.get(9)?,
                        pinned: r.get::<_, i64>(10)? != 0,
                        user_override: r.get::<_, i64>(11)? != 0,
                        suppressed: r.get::<_, i64>(12)? != 0,
                        source_hash: r.get(13)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for ep in rows {
                seen.entry(ep.lineage_id.clone()).or_insert(ep);
            }
        }
        let mut out = Vec::new();
        for mut ep in seen.into_values() {
            if ep.suppressed || ep.status != "active" {
                continue;
            }
            let mut w_stmt = self
                .0
                .prepare("SELECT person_id FROM episode_witnesses WHERE episode_id = ?1 ORDER BY person_id")?;
            ep.witnesses = w_stmt.query_map([&ep.id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            if let Some(req_viewers) = viewers {
                if req_viewers.is_empty() || !req_viewers.iter().all(|v| ep.witnesses.iter().any(|w| w == v)) {
                    continue;
                }
            }
            out.push(ep);
        }
        out.sort_by_key(|e| (e.end_seq, e.start_seq));
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_world_fact(
        &mut self,
        story_id: &str,
        kind: &str,
        fact_key: &str,
        title: &str,
        status: &str,
        detail: &str,
        origin_seq: Option<i64>,
        story_date: &str,
        volatile: bool,
        witnesses: &[&str],
        by_user: bool,
    ) -> Result<Option<WorldFact>> {
        if !matches!(kind, "event" | "place" | "item" | "promise") {
            return Err(Error::InvalidSetting("world_fact.kind"));
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let winner = find_world_fact_winner(&tx, story_id, kind, fact_key)?;
        if !by_user {
            if let Some(ref w) = winner {
                if w.pinned || w.user_override || w.suppressed {
                    return Ok(None);
                }
            }
        }

        let resolved_origin_seq = match origin_seq {
            Some(seq) => Some(seq),
            None => Some(tip_seq(&tx, story_id)?),
        };
        let local_existing = if let Some(ref w) = winner {
            Some(cow_prepare_local(&tx, story_id, "world_facts", &w.id, &w.story_id, w.origin_seq.unwrap_or(0))?)
        } else {
            None
        };
        let id = match local_existing {
            Some(eid) => eid,
            None => tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
        };
        let user_flag = i64::from(by_user);
        tx.execute(
            "INSERT INTO world_facts(id, story_id, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, user_override)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(story_id, kind, fact_key) DO UPDATE SET
               title = excluded.title,
               status = excluded.status,
               detail = excluded.detail,
               origin_seq = coalesce(excluded.origin_seq, world_facts.origin_seq),
               story_date = CASE WHEN excluded.story_date <> '' THEN excluded.story_date ELSE world_facts.story_date END,
               volatile = excluded.volatile,
               user_override = CASE WHEN ?11 = 1 THEN 1 ELSE world_facts.user_override END,
               suppressed = CASE WHEN ?11 = 1 THEN 0 ELSE world_facts.suppressed END,
               updated_at = unixepoch()",
            params![
                id,
                story_id,
                kind,
                fact_key,
                title,
                status,
                detail,
                resolved_origin_seq,
                story_date,
                i64::from(volatile),
                user_flag
            ],
        )?;
        // Never silently widen existing fact witnesses on secondhand transfer — only set witnesses on initial creation or explicit user edit.
        let has_witnesses: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM world_fact_witnesses WHERE fact_id = ?1)", [&id], |r| r.get(0))?;
        if !has_witnesses || by_user {
            if by_user {
                tx.execute("DELETE FROM world_fact_witnesses WHERE fact_id = ?1", [&id])?;
            }
            for &w in witnesses {
                tx.execute("INSERT OR IGNORE INTO world_fact_witnesses(fact_id, person_id) VALUES (?1, ?2)", params![id, w])?;
            }
        }
        if let Some(seq) = origin_seq.filter(|&s| s > 0) {
            tx.execute(
                "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq) VALUES ('world_fact', ?1, ?2, ?3)",
                params![id, story_id, seq],
            )?;
        }
        let mut fact = tx.query_row(
            "SELECT id, story_id, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed
             FROM world_facts WHERE id = ?1",
            [&id],
            read_world_fact,
        )?;
        fact.witnesses = {
            let mut stmt = tx.prepare("SELECT person_id FROM world_fact_witnesses WHERE fact_id = ?1 ORDER BY person_id")?;
            let rows = stmt.query_map([&id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        tx.commit()?;
        Ok(Some(fact))
    }

    pub fn list_world_facts(&self, story_id: &str, viewers: Option<&[&str]>) -> Result<Vec<WorldFact>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut seen: BTreeMap<(String, String), WorldFact> = BTreeMap::new();
        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, story_id, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed
                 FROM world_facts
                 WHERE story_id = ?1 AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt.query_map(params![anc_id, upto], read_world_fact)?.collect::<rusqlite::Result<Vec<_>>>()?;
            for mut fact in rows {
                let mut w_stmt = self
                    .0
                    .prepare("SELECT person_id FROM world_fact_witnesses WHERE fact_id = ?1 ORDER BY person_id")?;
                fact.witnesses = w_stmt.query_map([&fact.id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
                let key = (fact.kind.clone(), fact.fact_key.clone());
                seen.entry(key).or_insert(fact);
            }
        }
        Ok(seen
            .into_values()
            .filter(|f| {
                if f.suppressed || f.status == "stale" {
                    return false;
                }
                if let Some(req_viewers) = viewers {
                    if req_viewers.is_empty() {
                        return false;
                    }
                    // Every viewer must be a witness of this fact.
                    if !req_viewers.iter().all(|v| f.witnesses.iter().any(|w| w == v)) {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    // ── 3. Character Memory Tracker (Beliefs + Subjective Memories) ──────────

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_character_belief(
        &mut self,
        story_id: &str,
        owner_id: &str,
        topic_key: &str,
        value: &str,
        detail: &str,
        source_kind: &str,
        origin_fact_id: Option<&str>,
        origin_seq: Option<i64>,
        is_private: bool,
        by_user: bool,
    ) -> Result<Option<CharacterBelief>> {
        if !matches!(source_kind, "witnessed" | "heard" | "inferred" | "user") {
            return Err(Error::InvalidSetting("character_belief.source_kind"));
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let winner = find_character_belief_winner(&tx, story_id, owner_id, topic_key)?;
        if !by_user {
            if let Some(ref w) = winner {
                if w.pinned || w.user_override || w.suppressed {
                    return Ok(None);
                }
            }
        }

        let resolved_origin_seq = match origin_seq {
            Some(seq) => Some(seq),
            None => Some(tip_seq(&tx, story_id)?),
        };
        let local_existing = if let Some(ref w) = winner {
            Some(cow_prepare_local(
                &tx,
                story_id,
                "character_beliefs",
                &w.id,
                &w.story_id,
                w.origin_seq.unwrap_or(0),
            )?)
        } else {
            None
        };
        let id = match local_existing {
            Some(eid) => eid,
            None => tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
        };
        let user_flag = i64::from(by_user);
        tx.execute(
            "INSERT INTO character_beliefs(id, story_id, owner_id, topic_key, value, detail, source_kind, origin_fact_id, origin_seq, is_private, status, user_override)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'active', ?11)
             ON CONFLICT(story_id, owner_id, topic_key) DO UPDATE SET
               value = excluded.value,
               detail = excluded.detail,
               source_kind = excluded.source_kind,
               origin_fact_id = coalesce(excluded.origin_fact_id, character_beliefs.origin_fact_id),
               origin_seq = coalesce(excluded.origin_seq, character_beliefs.origin_seq),
               is_private = excluded.is_private,
               status = 'active',
               user_override = CASE WHEN ?11 = 1 THEN 1 ELSE character_beliefs.user_override END,
               suppressed = CASE WHEN ?11 = 1 THEN 0 ELSE character_beliefs.suppressed END,
               updated_at = unixepoch()",
            params![
                id,
                story_id,
                owner_id,
                topic_key,
                value,
                detail,
                source_kind,
                origin_fact_id,
                resolved_origin_seq,
                i64::from(is_private),
                user_flag
            ],
        )?;
        if let Some(seq) = origin_seq.filter(|&s| s > 0) {
            tx.execute(
                "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq) VALUES ('character_belief', ?1, ?2, ?3)",
                params![id, story_id, seq],
            )?;
        }
        let saved = tx.query_row(
            "SELECT id, story_id, owner_id, topic_key, value, detail, source_kind, origin_fact_id, origin_seq, is_private, status, pinned, user_override, suppressed
             FROM character_beliefs WHERE id = ?1",
            [&id],
            read_character_belief,
        )?;
        tx.commit()?;
        Ok(Some(saved))
    }

    pub fn list_character_beliefs(&self, story_id: &str, owner_id: &str) -> Result<Vec<CharacterBelief>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut seen: BTreeMap<String, CharacterBelief> = BTreeMap::new();
        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, story_id, owner_id, topic_key, value, detail, source_kind, origin_fact_id, origin_seq, is_private, status, pinned, user_override, suppressed
                 FROM character_beliefs
                 WHERE story_id = ?1 AND owner_id = ?2 AND coalesce(origin_seq, 0) <= ?3",
            )?;
            let rows = stmt
                .query_map(params![anc_id, owner_id, upto], read_character_belief)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for row in rows {
                seen.entry(row.topic_key.clone()).or_insert(row);
            }
        }
        Ok(seen.into_values().filter(|b| !b.suppressed && b.status != "stale").collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_character_memory_op(
        &mut self,
        story_id: &str,
        owner_id: &str,
        topic_key: &str,
        op: MemoryOp,
        summary: &str,
        emotion: &str,
        tension: &str,
        origin_seq: Option<i64>,
        story_date: &str,
        is_private: bool,
        by_user: bool,
    ) -> Result<Option<CharacterMemory>> {
        if op == MemoryOp::Noop {
            return Ok(None);
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let winner = find_character_memory_winner(&tx, story_id, owner_id, topic_key)?;
        if !by_user {
            if let Some(ref w) = winner {
                if w.pinned || w.user_override || w.suppressed {
                    return Ok(None);
                }
            }
        }

        let status = match op {
            MemoryOp::Create | MemoryOp::Update => "active",
            MemoryOp::Resolve => "resolved",
            MemoryOp::Noop => unreachable!(),
        };
        let resolved_origin_seq = match origin_seq {
            Some(seq) => Some(seq),
            None => Some(tip_seq(&tx, story_id)?),
        };
        let local_existing = if let Some(ref w) = winner {
            Some(cow_prepare_local(
                &tx,
                story_id,
                "character_memories",
                &w.id,
                &w.story_id,
                w.origin_seq.unwrap_or(0),
            )?)
        } else {
            None
        };
        let id = match local_existing {
            Some(eid) => eid,
            None => tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?,
        };
        let user_flag = i64::from(by_user);
        tx.execute(
            "INSERT INTO character_memories(id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, user_override)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(story_id, owner_id, topic_key) DO UPDATE SET
               summary = CASE WHEN excluded.summary <> '' THEN excluded.summary ELSE character_memories.summary END,
               emotion = CASE WHEN excluded.emotion <> '' THEN excluded.emotion ELSE character_memories.emotion END,
               tension = excluded.tension,
               origin_seq = coalesce(excluded.origin_seq, character_memories.origin_seq),
               story_date = CASE WHEN excluded.story_date <> '' THEN excluded.story_date ELSE character_memories.story_date END,
               is_private = excluded.is_private,
               status = excluded.status,
               user_override = CASE WHEN ?12 = 1 THEN 1 ELSE character_memories.user_override END,
               suppressed = CASE WHEN ?12 = 1 THEN 0 ELSE character_memories.suppressed END,
               updated_at = unixepoch()",
            params![
                id,
                story_id,
                owner_id,
                topic_key,
                summary,
                emotion,
                tension,
                resolved_origin_seq,
                story_date,
                i64::from(is_private),
                status,
                user_flag
            ],
        )?;
        if let Some(seq) = origin_seq.filter(|&s| s > 0) {
            tx.execute(
                "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq) VALUES ('character_memory', ?1, ?2, ?3)",
                params![id, story_id, seq],
            )?;
        }
        let saved = tx.query_row(
            "SELECT id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed
             FROM character_memories WHERE id = ?1",
            [&id],
            read_character_memory,
        )?;
        tx.commit()?;
        Ok(Some(saved))
    }

    pub fn suppress_memory(&mut self, story_id: &str, table: &str, id: &str) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (w_id, w_story, eff_seq) = resolve_winner_by_id(&tx, story_id, table, id)?;
        let local_id = cow_prepare_local(&tx, story_id, table, &w_id, &w_story, eff_seq)?;
        let sql = match table {
            "short_term_notes" => "UPDATE short_term_notes SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            "episodes" => "UPDATE episodes SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            "world_facts" => "UPDATE world_facts SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            "character_beliefs" => "UPDATE character_beliefs SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            "character_memories" => "UPDATE character_memories SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            "arcs" => "UPDATE arcs SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            "arc_blocks" => "UPDATE arc_blocks SET suppressed = 1, user_override = 1, updated_at = unixepoch() WHERE id = ?1",
            _ => return Err(Error::InvalidSetting("memory_table")),
        };
        tx.execute(sql, [&local_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Explicitly unlocks a user-suppressed memory for re-extraction ("다시 추출").
    pub fn unsuppress_memory(&mut self, story_id: &str, table: &str, id: &str) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (w_id, w_story, eff_seq) = resolve_winner_by_id(&tx, story_id, table, id)?;
        let local_id = cow_prepare_local(&tx, story_id, table, &w_id, &w_story, eff_seq)?;
        let sql = match table {
            "short_term_notes" => "UPDATE short_term_notes SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            "episodes" => "UPDATE episodes SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            "world_facts" => "UPDATE world_facts SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            "character_beliefs" => "UPDATE character_beliefs SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            "character_memories" => "UPDATE character_memories SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            "arcs" => "UPDATE arcs SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            "arc_blocks" => "UPDATE arc_blocks SET suppressed = 0, user_override = 0, updated_at = unixepoch() WHERE id = ?1",
            _ => return Err(Error::InvalidSetting("memory_table")),
        };
        tx.execute(sql, [&local_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn pin_memory(&mut self, story_id: &str, table: &str, id: &str, pinned: bool) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (w_id, w_story, eff_seq) = resolve_winner_by_id(&tx, story_id, table, id)?;
        let local_id = cow_prepare_local(&tx, story_id, table, &w_id, &w_story, eff_seq)?;
        let sql = match table {
            "short_term_notes" => "UPDATE short_term_notes SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "episodes" => "UPDATE episodes SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "world_facts" => "UPDATE world_facts SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "character_beliefs" => "UPDATE character_beliefs SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "character_memories" => "UPDATE character_memories SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "arcs" => "UPDATE arcs SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "arc_blocks" => "UPDATE arc_blocks SET pinned = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            _ => return Err(Error::InvalidSetting("memory_table")),
        };
        tx.execute(sql, params![i64::from(pinned), local_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Updates a user-edited 3-layer memory item directly (e.g. from "이번에 쓴 기억" dialog)
    /// and marks `user_override = 1` so AI extraction never overwrites the fix.
    pub fn edit_memory_item(&mut self, story_id: &str, table: &str, id: &str, text: &str) -> Result<()> {
        if table == "arc_blocks" {
            return self.edit_arc_block(story_id, id, text);
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (w_id, w_story, eff_seq) = resolve_winner_by_id(&tx, story_id, table, id)?;
        let local_id = cow_prepare_local(&tx, story_id, table, &w_id, &w_story, eff_seq)?;
        let sql = match table {
            "short_term_notes" => "UPDATE short_term_notes SET body = ?1, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "episodes" => "UPDATE episodes SET summary = ?1, status = 'active', user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "world_facts" => "UPDATE world_facts SET detail = ?1, status = CASE WHEN status = 'stale' THEN 'ongoing' ELSE status END, user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "character_beliefs" => "UPDATE character_beliefs SET value = ?1, status = 'active', user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            "character_memories" => "UPDATE character_memories SET summary = ?1, status = 'active', user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            _ => return Err(Error::InvalidSetting("memory_table")),
        };
        let changed = tx.execute(sql, params![text, local_id])?;
        if changed == 0 {
            return Err(Error::MissingEvent);
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn lookup_three_layer_text(&self, table: &str, id: &str) -> Result<Option<String>> {
        let sql = match table {
            "short_term_notes" => "SELECT body FROM short_term_notes WHERE id = ?1",
            "episodes" => "SELECT summary FROM episodes WHERE id = ?1",
            "arc_blocks" => "SELECT summary FROM arc_blocks WHERE id = ?1",
            "world_facts" => "SELECT CASE WHEN detail <> '' THEN title || ': ' || detail ELSE title END FROM world_facts WHERE id = ?1",
            "character_beliefs" => "SELECT CASE WHEN detail <> '' THEN value || ' (' || detail || ')' ELSE value END FROM character_beliefs WHERE id = ?1",
            "character_memories" => "SELECT summary FROM character_memories WHERE id = ?1",
            _ => return Ok(None),
        };
        Ok(self.0.query_row(sql, [id], |r| r.get(0)).optional()?)
    }

    pub fn list_character_memories(&self, story_id: &str, owner_id: &str, include_resolved: bool) -> Result<Vec<CharacterMemory>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut seen: BTreeMap<String, CharacterMemory> = BTreeMap::new();
        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed
                 FROM character_memories
                 WHERE story_id = ?1 AND owner_id = ?2 AND coalesce(origin_seq, 0) <= ?3",
            )?;
            let rows = stmt
                .query_map(params![anc_id, owner_id, upto], read_character_memory)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for row in rows {
                seen.entry(row.topic_key.clone()).or_insert(row);
            }
        }
        Ok(seen
            .into_values()
            .filter(|m| !m.suppressed && m.status != "stale" && (include_resolved || m.status == "active"))
            .collect())
    }

    /// Marks AI-derived effective winning memories across `lineage_ids(branch)` tied to `seq` as stale
    /// (and short-term notes as expired) when the source event is edited or deleted.
    /// Protects direct child branches via CoW snapshots BEFORE shadowing/mutating `branch`.
    /// User-overridden memories (`user_override = 1`) are never clobbered.
    pub(crate) fn invalidate_memories_for_event(tx: &Transaction<'_>, branch: &str, seq: i64) -> Result<()> {
        let lineage = lineage_ids(tx, branch)?;

        // 1. Effective winning Tier 1 episodes depending on `seq`.
        let mut winning_episodes: BTreeMap<String, (String, String, i64, String, bool, bool)> = BTreeMap::new();
        for (anc_id, upto) in &lineage {
            let mut stmt = tx.prepare(
                "SELECT id, lineage_id, story_id, end_seq, status, suppressed, user_override
                 FROM episodes WHERE story_id = ?1 AND end_seq <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)? != 0,
                        r.get::<_, i64>(6)? != 0,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, lin, st, end_seq, status, suppressed, user_override) in rows {
                winning_episodes
                    .entry(lin)
                    .or_insert((id, st, end_seq, status, suppressed, user_override));
            }
        }
        let mut stale_episode_lineages: Vec<String> = Vec::new();
        for (ep_lin, (ep_id, ep_story, end_seq, status, suppressed, user_override)) in winning_episodes {
            let depends: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_sources WHERE memory_kind = 'episode' AND memory_id = ?1 AND event_seq = ?2)",
                params![ep_id, seq],
                |r| r.get(0),
            )?;
            if !depends {
                continue;
            }
            if status == "active" && !suppressed && !user_override {
                let local_id = cow_prepare_local(tx, branch, "episodes", &ep_id, &ep_story, end_seq)?;
                tx.execute(
                    "UPDATE episodes SET status = 'stale', updated_at = unixepoch() WHERE id = ?1 AND user_override = 0",
                    [&local_id],
                )?;
                stale_episode_lineages.push(ep_lin);
            }
        }

        // 2. Effective winning world_facts depending on `seq`.
        let mut winning_facts: BTreeMap<(String, String), (String, String, i64, String, bool, bool)> = BTreeMap::new();
        for (anc_id, upto) in &lineage {
            let mut stmt = tx.prepare(
                "SELECT id, story_id, kind, fact_key, coalesce(origin_seq, 0), status, suppressed, user_override
                 FROM world_facts WHERE story_id = ?1 AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)? != 0,
                        r.get::<_, i64>(7)? != 0,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, st, kind, fkey, eff_seq, status, suppressed, user_override) in rows {
                winning_facts
                    .entry((kind, fkey))
                    .or_insert((id, st, eff_seq, status, suppressed, user_override));
            }
        }
        for (_, (fid, f_story, eff_seq, status, suppressed, user_override)) in winning_facts {
            if status == "stale" || suppressed || user_override {
                continue;
            }
            let depends: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_sources WHERE memory_kind = 'world_fact' AND memory_id = ?1 AND event_seq = ?2)",
                params![fid, seq],
                |r| r.get(0),
            )?;
            if depends {
                let local_id = cow_prepare_local(tx, branch, "world_facts", &fid, &f_story, eff_seq)?;
                tx.execute(
                    "UPDATE world_facts SET status = 'stale', updated_at = unixepoch() WHERE id = ?1 AND user_override = 0",
                    [&local_id],
                )?;
            }
        }

        // 3. Effective winning character_beliefs depending on `seq` (V4 / S10-A5).
        let mut winning_beliefs: BTreeMap<(String, String), (String, String, i64, String, bool, bool)> = BTreeMap::new();
        for (anc_id, upto) in &lineage {
            let mut stmt = tx.prepare(
                "SELECT id, story_id, owner_id, topic_key, coalesce(origin_seq, 0), status, suppressed, user_override
                 FROM character_beliefs WHERE story_id = ?1 AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)? != 0,
                        r.get::<_, i64>(7)? != 0,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, st, owner, tkey, eff_seq, status, suppressed, user_override) in rows {
                winning_beliefs
                    .entry((owner, tkey))
                    .or_insert((id, st, eff_seq, status, suppressed, user_override));
            }
        }
        for (_, (bid, b_story, eff_seq, status, suppressed, user_override)) in winning_beliefs {
            if status == "stale" || suppressed || user_override {
                continue;
            }
            let depends: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_sources WHERE memory_kind = 'character_belief' AND memory_id = ?1 AND event_seq = ?2)",
                params![bid, seq],
                |r| r.get(0),
            )?;
            if depends {
                let local_id = cow_prepare_local(tx, branch, "character_beliefs", &bid, &b_story, eff_seq)?;
                tx.execute(
                    "UPDATE character_beliefs SET status = 'stale', updated_at = unixepoch() WHERE id = ?1 AND user_override = 0",
                    [&local_id],
                )?;
            }
        }

        // 4. Effective winning character_memories depending on `seq`.
        let mut winning_mems: BTreeMap<(String, String), (String, String, i64, String, bool, bool)> = BTreeMap::new();
        for (anc_id, upto) in &lineage {
            let mut stmt = tx.prepare(
                "SELECT id, story_id, owner_id, topic_key, coalesce(origin_seq, 0), status, suppressed, user_override
                 FROM character_memories WHERE story_id = ?1 AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)? != 0,
                        r.get::<_, i64>(7)? != 0,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, st, owner, tkey, eff_seq, status, suppressed, user_override) in rows {
                winning_mems
                    .entry((owner, tkey))
                    .or_insert((id, st, eff_seq, status, suppressed, user_override));
            }
        }
        for (_, (mid, m_story, eff_seq, status, suppressed, user_override)) in winning_mems {
            if status == "stale" || suppressed || user_override {
                continue;
            }
            let depends: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_sources WHERE memory_kind = 'character_memory' AND memory_id = ?1 AND event_seq = ?2)",
                params![mid, seq],
                |r| r.get(0),
            )?;
            if depends {
                let local_id = cow_prepare_local(tx, branch, "character_memories", &mid, &m_story, eff_seq)?;
                tx.execute(
                    "UPDATE character_memories SET status = 'stale', updated_at = unixepoch() WHERE id = ?1 AND user_override = 0",
                    [&local_id],
                )?;
            }
        }

        // 5. Effective winning short_term_notes tied to `origin_seq == seq` (AI-derived only: `user_override = 0`).
        let mut winning_notes: BTreeMap<(String, String), ShortTermNote> = BTreeMap::new();
        for (anc_id, upto) in &lineage {
            let mut stmt = tx.prepare(
                "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed, origin_seq, scope_chapter_seq
                 FROM short_term_notes WHERE story_id = ?1 AND coalesce(origin_seq, 0) <= ?2",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto], read_short_term_note)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for note in rows {
                winning_notes.entry((note.kind.clone(), note.note_key.clone())).or_insert(note);
            }
        }
        for note in winning_notes.into_values() {
            if note.status == "active" && !note.suppressed && !note.user_override && note.origin_seq == Some(seq) {
                let local_id = cow_prepare_local(tx, branch, "short_term_notes", &note.id, &note.story_id, seq)?;
                tx.execute(
                    "UPDATE short_term_notes SET status = 'expired', updated_at = unixepoch() WHERE id = ?1 AND user_override = 0",
                    [&local_id],
                )?;
            }
        }

        // 6. Cascade Tier 1 -> Tier 2 -> Tier 3 hierarchy invalidation with CoW child protection.
        Self::cascade_invalidate_hierarchy(tx, branch, seq, &stale_episode_lineages)?;
        Ok(())
    }

    // ── 4. Context Builder (3-Layer + Group Privacy + Guardrails) ────────────

    /// Builds the structured 3-layer memory block for `speakers` (participating characters)
    /// and `viewers` (shared witness intersection).
    /// - Non-participating characters are NEVER queried (100% SQL exclusion).
    /// - 1:1 injects full beliefs + subjective memories + private items for the speaker.
    /// - Multi-speaker group chat injects each participating speaker's memories in `<character_memory owner="...">`.
    ///   - Default (`group_secret_filter = false`): marks private items in `<private owner="...">`.
    ///   - Strict (`group_secret_filter = true`): excludes `is_private = 1` items and conflicting belief values,
    ///     sharing only unanimous agreed belief values across all participating speakers.
    /// - Deduplicates by `(kind, owner, topic_key)` so an objective world fact and a subjective character
    ///   memory sharing the same `origin_seq` are BOTH preserved (S8-A).
    #[allow(clippy::too_many_arguments)]
    pub fn build_three_layer_context(
        &self,
        story_id: &str,
        speakers: &[&str],
        viewers: &[&str],
        group_secret_filter: bool,
        exclude_from_seq: Option<i64>,
        max_chars: usize,
    ) -> Result<ThreeLayerPrompt> {
        let mut prompt = ThreeLayerPrompt::default();
        if max_chars == 0 || viewers.is_empty() {
            return Ok(prompt);
        }

        // Resolve speaker display names (including trashed/tombstoned via people_for_story).
        let speaker_ids: Vec<String> = speakers.iter().map(|s| (*s).to_owned()).collect();
        let name_by_id: HashMap<String, String> = self.people_for_story(&speaker_ids)?.into_iter().map(|p| (p.id, p.name)).collect();

        // 1. Short-term notes (witness-isolated per viewers; exclude turns already inside raw chat window).
        let notes = self.list_short_term_notes_for(story_id, Some(viewers), false)?;
        let mut short_lines = Vec::new();
        for n in notes {
            if n.kind == "turn" && exclude_from_seq.is_some_and(|cut| n.origin_seq.is_some_and(|s| s >= cut)) {
                continue;
            }
            prompt.used_items.push(crate::UsedMemory {
                id: format!("short_term_notes:{}", n.id),
                label: format!("[{}] {}", n.kind, n.note_key),
                reason: "short_term".into(),
            });
            short_lines.push(format!("[{}] {}: {}", n.kind, n.note_key, n.body));
        }
        prompt.short_term = short_lines.join("\n");

        // 2A. Hierarchical Story History (Tier 3 Chronicle -> Tier 2 Arc -> Tier 1 Episode with automatic stale fallback).
        let history = self.effective_story_history(story_id, viewers, exclude_from_seq)?;
        let mut past_lines = Vec::new();
        for entry in history {
            let quotes = if entry.quotes.is_empty() {
                String::new()
            } else {
                format!(" | Quotes: {}", entry.quotes.join(" / "))
            };
            let (tier_tag, table) = match entry.tier {
                3 => ("Chronicle", "arc_blocks"),
                2 => ("Arc", "arc_blocks"),
                _ => ("Episode", "episodes"),
            };
            prompt.used_items.push(crate::UsedMemory {
                id: format!("{table}:{}", entry.id),
                label: format!("{} · {}", entry.date_label, entry.title),
                reason: tier_tag.to_ascii_lowercase(),
            });
            past_lines.push(format!("[{} · {}] {}: {}{}", entry.date_label, tier_tag, entry.title, entry.summary, quotes));
        }
        prompt.past_events = past_lines.join("\n");

        // 2B. Shared World Facts (ongoing background vs completed).
        let facts = self.list_world_facts(story_id, Some(viewers))?;
        let mut ongoing_lines = Vec::new();
        let mut seen_world_keys: BTreeSet<(String, String)> = BTreeSet::new();
        for f in facts {
            if !seen_world_keys.insert((f.kind.clone(), f.fact_key.clone())) {
                continue;
            }
            if f.status == "ongoing" {
                let date_prefix = if f.story_date.is_empty() {
                    String::new()
                } else {
                    format!("[{}] ", f.story_date)
                };
                prompt.used_items.push(crate::UsedMemory {
                    id: format!("world_facts:{}", f.id),
                    label: f.title.clone(),
                    reason: "world_tracker".into(),
                });
                ongoing_lines.push(format!("{date_prefix}({}) {}: {}", f.kind, f.title, f.detail));
            }
        }
        prompt.ongoing_background = ongoing_lines.join("\n");

        // 3. Participating Character Memory Tracker (non-participating speakers are NEVER queried).
        let is_group = speakers.len() > 1;
        let mut speaker_beliefs: Vec<(&str, Vec<CharacterBelief>)> = Vec::with_capacity(speakers.len());
        for &sp in speakers {
            speaker_beliefs.push((sp, self.list_character_beliefs(story_id, sp)?));
        }

        // In strict group mode, compute which belief topic_keys have unanimous values across all participating speakers.
        let unanimous_topics: HashMap<String, String> = if is_group && group_secret_filter {
            let mut by_topic: HashMap<String, Vec<String>> = HashMap::new();
            for (_, beliefs) in &speaker_beliefs {
                for b in beliefs {
                    if !b.is_private {
                        by_topic.entry(b.topic_key.clone()).or_default().push(b.value.clone());
                    }
                }
            }
            by_topic
                .into_iter()
                .filter_map(|(topic, vals)| {
                    if vals.len() == speakers.len() {
                        let first_norm = vals[0].trim().to_lowercase();
                        if vals.iter().skip(1).all(|v| v.trim().to_lowercase() == first_norm) {
                            Some((topic, vals[0].clone()))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .collect()
        } else {
            HashMap::new()
        };

        let mut char_blocks = Vec::new();
        if is_group && group_secret_filter && !unanimous_topics.is_empty() {
            let mut agreed: Vec<String> = unanimous_topics.iter().map(|(k, v)| format!("- {k}: {v}")).collect();
            agreed.sort();
            char_blocks.push(format!("<shared_beliefs>\n{}\n</shared_beliefs>", agreed.join("\n")));
        }

        for (sp, beliefs) in speaker_beliefs {
            let owner_label = name_by_id.get(sp).map(String::as_str).unwrap_or(sp);
            let memories = self.list_character_memories(story_id, sp, false)?;

            let mut public_lines = Vec::new();
            let mut private_lines = Vec::new();
            let mut seen_owner_topics: BTreeSet<(String, String)> = BTreeSet::new();

            for b in beliefs {
                if !seen_owner_topics.insert(("belief".into(), b.topic_key.clone())) {
                    continue;
                }
                if is_group && group_secret_filter {
                    if b.is_private {
                        continue;
                    }
                    // Skip conflicting belief values in strict group mode (unanimous ones are in <shared_beliefs>).
                    continue;
                }
                prompt.used_items.push(crate::UsedMemory {
                    id: format!("character_beliefs:{}", b.id),
                    label: format!("{owner_label} · {}", b.topic_key),
                    reason: "character_belief".into(),
                });
                let src = if b.source_kind == "heard" { " [heard]" } else { "" };
                let detail = if b.detail.is_empty() { String::new() } else { format!(" ({})", b.detail) };
                let line = format!("- {}{}: {}{}", b.topic_key, src, b.value, detail);
                if b.is_private {
                    private_lines.push(line);
                } else {
                    public_lines.push(line);
                }
            }

            for m in memories {
                if !seen_owner_topics.insert(("memory".into(), m.topic_key.clone())) {
                    continue;
                }
                if is_group && group_secret_filter && m.is_private {
                    continue;
                }
                prompt.used_items.push(crate::UsedMemory {
                    id: format!("character_memories:{}", m.id),
                    label: format!("{owner_label} · {}", m.topic_key),
                    reason: "character_memory".into(),
                });
                let mut extras = Vec::new();
                if !m.emotion.is_empty() {
                    extras.push(format!("feeling: {}", m.emotion));
                }
                if !m.tension.is_empty() {
                    extras.push(format!("unresolved: {}", m.tension));
                }
                let extra_str = if extras.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", extras.join("; "))
                };
                let line = format!("- {}: {}{}", m.topic_key, m.summary, extra_str);
                if m.is_private {
                    private_lines.push(line);
                } else {
                    public_lines.push(line);
                }
            }

            if !public_lines.is_empty() || !private_lines.is_empty() {
                let mut inner = public_lines.join("\n");
                if !private_lines.is_empty() {
                    let priv_block = format!("<private owner=\"{owner_label}\">\n{}\n</private>", private_lines.join("\n"));
                    if inner.is_empty() {
                        inner = priv_block;
                    } else {
                        inner.push('\n');
                        inner.push_str(&priv_block);
                    }
                }
                char_blocks.push(format!("<character_memory owner=\"{owner_label}\">\n{inner}\n</character_memory>"));
            }
        }

        prompt.character_blocks = char_blocks.join("\n");

        // Enforce max_chars budget cleanly without cutting mid-UTF-8 char.
        let rendered = prompt.render_zone2();
        if rendered.chars().count() > max_chars {
            // Trim past_events first, then ongoing_background, keeping short_term & character_blocks intact as priority.
            prompt.past_events = truncate_chars(&prompt.past_events, max_chars / 3);
            prompt.ongoing_background = truncate_chars(&prompt.ongoing_background, max_chars / 3);
            prompt.character_blocks = truncate_chars(&prompt.character_blocks, max_chars / 2);
        }

        Ok(prompt)
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        s.chars().take(max).collect()
    }
}

fn read_short_term_note(r: &rusqlite::Row<'_>) -> rusqlite::Result<ShortTermNote> {
    Ok(ShortTermNote {
        id: r.get(0)?,
        story_id: r.get(1)?,
        kind: r.get(2)?,
        note_key: r.get(3)?,
        body: r.get(4)?,
        status: r.get(5)?,
        pinned: r.get::<_, i64>(6)? != 0,
        user_override: r.get::<_, i64>(7)? != 0,
        suppressed: r.get::<_, i64>(8)? != 0,
        origin_seq: r.get(9)?,
        scope_chapter_seq: r.get(10)?,
        witnesses: Vec::new(),
    })
}

fn read_world_fact(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorldFact> {
    Ok(WorldFact {
        id: r.get(0)?,
        story_id: r.get(1)?,
        kind: r.get(2)?,
        fact_key: r.get(3)?,
        title: r.get(4)?,
        status: r.get(5)?,
        detail: r.get(6)?,
        origin_seq: r.get(7)?,
        story_date: r.get(8)?,
        volatile: r.get::<_, i64>(9)? != 0,
        pinned: r.get::<_, i64>(10)? != 0,
        user_override: r.get::<_, i64>(11)? != 0,
        suppressed: r.get::<_, i64>(12)? != 0,
        witnesses: Vec::new(),
    })
}

fn read_character_belief(r: &rusqlite::Row<'_>) -> rusqlite::Result<CharacterBelief> {
    Ok(CharacterBelief {
        id: r.get(0)?,
        story_id: r.get(1)?,
        owner_id: r.get(2)?,
        topic_key: r.get(3)?,
        value: r.get(4)?,
        detail: r.get(5)?,
        source_kind: r.get(6)?,
        origin_fact_id: r.get(7)?,
        origin_seq: r.get(8)?,
        is_private: r.get::<_, i64>(9)? != 0,
        status: r.get(10)?,
        pinned: r.get::<_, i64>(11)? != 0,
        user_override: r.get::<_, i64>(12)? != 0,
        suppressed: r.get::<_, i64>(13)? != 0,
    })
}

fn read_character_memory(r: &rusqlite::Row<'_>) -> rusqlite::Result<CharacterMemory> {
    Ok(CharacterMemory {
        id: r.get(0)?,
        story_id: r.get(1)?,
        owner_id: r.get(2)?,
        topic_key: r.get(3)?,
        summary: r.get(4)?,
        emotion: r.get(5)?,
        tension: r.get(6)?,
        origin_seq: r.get(7)?,
        story_date: r.get(8)?,
        is_private: r.get::<_, i64>(9)? != 0,
        status: r.get(10)?,
        pinned: r.get::<_, i64>(11)? != 0,
        user_override: r.get::<_, i64>(12)? != 0,
        suppressed: r.get::<_, i64>(13)? != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{message, store, NOW};

    #[test]
    fn s1_bookstore_promise_false_belief_group_privacy_and_1296_histories_zero_leak() -> Result<()> {
        let mut db = store()?;
        db.add_person("yuna", "character", "Yuna")?;
        db.add_person("minji", "character", "Minji")?;
        db.add_person("sora", "character", "Sora")?;

        // 1. All three agree on 3pm bookstore promise (seq 1).
        let seq1 = db.append("root", message("Meet at bookstore at 3pm", &["a", "yuna", "minji"]))?;
        let fact = db
            .upsert_world_fact(
                "root",
                "promise",
                "bookstore_time",
                "Bookstore meetup",
                "ongoing",
                "Meet at bookstore at 3pm",
                Some(seq1),
                "2026-12-01",
                false,
                &["a", "yuna", "minji"],
                false,
            )?
            .unwrap();
        db.upsert_character_belief(
            "root",
            "yuna",
            "bookstore_time",
            "3pm",
            "",
            "witnessed",
            Some(&fact.id),
            Some(seq1),
            false,
            false,
        )?;
        db.upsert_character_belief(
            "root",
            "minji",
            "bookstore_time",
            "3pm",
            "",
            "witnessed",
            Some(&fact.id),
            Some(seq1),
            false,
            false,
        )?;

        // 2. Private 1:1 with Yuna moves time to 5pm + secret gift (seq 2). Minji is NOT a witness!
        let seq2 = db.append("root", message("Move to 5pm, secret gift for user", &["a", "yuna"]))?;
        db.record_episode(
            "root",
            seq2,
            seq2,
            "2026-12-01",
            "Private time change",
            "Yuna moved the meetup to 5pm to buy a secret gift.",
            &["\"5pm works better\" [event seq: 2]".into()],
            &["a", "yuna"],
            "h2",
            false,
        )?;
        db.upsert_character_belief(
            "root",
            "yuna",
            "bookstore_time",
            "5pm",
            "buying a surprise gift",
            "witnessed",
            Some(&fact.id),
            Some(seq2),
            false,
            false,
        )?;
        db.upsert_character_belief(
            "root",
            "yuna",
            "secret_gift",
            "handcrafted watch",
            "must stay hidden until birthday",
            "witnessed",
            None,
            Some(seq2),
            true,
            false,
        )?;

        // 3. Non-participating character Sora's secret must NEVER leak into Yuna/Minji chats.
        db.upsert_character_belief(
            "root",
            "sora",
            "sora_secret",
            "secret_diary_code_999",
            "",
            "witnessed",
            None,
            Some(seq2),
            true,
            false,
        )?;

        // Verify Minji alone still believes 3pm and sees zero leak of 5pm or gift or Sora.
        let minji_ctx = db
            .build_three_layer_context("root", &["minji"], &["a", "minji"], false, None, 4000)?
            .render_zone2();
        assert!(minji_ctx.contains("3pm"));
        assert!(!minji_ctx.contains("5pm"));
        assert!(!minji_ctx.contains("handcrafted watch"));
        assert!(!minji_ctx.contains("secret_diary_code_999"));

        // Verify group chat (Yuna + Minji) default mode: both characters keep distinct beliefs in separate blocks, Sora 100% excluded.
        let group_default = db
            .build_three_layer_context("root", &["yuna", "minji"], &["a", "yuna", "minji"], false, None, 4000)?
            .render_zone2();
        assert!(group_default.contains("<character_memory owner=\"Yuna\">"));
        assert!(group_default.contains("<character_memory owner=\"Minji\">"));
        assert!(group_default.contains("5pm"));
        assert!(group_default.contains("3pm"));
        assert!(group_default.contains("<private owner=\"Yuna\">"));
        assert!(!group_default.contains("secret_diary_code_999"));

        // Verify group chat strict privacy mode (`group_secret_filter = true`):
        // private gift AND conflicting 5pm/3pm belief are excluded; only unanimous beliefs shared!
        db.upsert_character_belief("root", "yuna", "place", "bookstore", "", "witnessed", None, Some(seq1), false, false)?;
        db.upsert_character_belief("root", "minji", "place", "bookstore", "", "witnessed", None, Some(seq1), false, false)?;
        let group_strict = db
            .build_three_layer_context("root", &["yuna", "minji"], &["a", "yuna", "minji"], true, None, 4000)?
            .render_zone2();
        assert!(group_strict.contains("bookstore"), "unanimous agreed belief stays shared");
        assert!(!group_strict.contains("handcrafted watch"), "private item excluded in strict mode");
        assert!(!group_strict.contains("5pm"), "conflicting value excluded in strict mode");
        assert!(!group_strict.contains("secret_diary_code_999"));

        // Verify secondhand transfer: user tells Minji about a separate Yuna trip fact ->
        // original world fact witnesses remain ONLY [a, yuna], while Minji gets `source_kind='heard'`.
        let trip = db
            .upsert_world_fact(
                "root",
                "event",
                "busan_trip",
                "Busan Trip",
                "ongoing",
                "Planned trip to Busan",
                Some(seq2),
                "2026-12-01",
                false,
                &["a", "yuna"],
                false,
            )?
            .unwrap();
        let seq3 = db.append("root", message("I told Minji about Busan trip", &["a", "minji"]))?;
        db.upsert_character_belief(
            "root",
            "minji",
            "busan_trip",
            "User and Yuna going to Busan",
            "heard from user",
            "heard",
            Some(&trip.id),
            Some(seq3),
            false,
            false,
        )?;
        let minji_facts = db.list_world_facts("root", Some(&["a", "minji"]))?;
        assert!(
            minji_facts.iter().all(|f| f.fact_key != "busan_trip"),
            "original fact witnesses must NOT be mutated on secondhand transfer"
        );
        let minji_beliefs = db.list_character_beliefs("root", "minji")?;
        assert!(minji_beliefs.iter().any(|b| b.topic_key == "busan_trip" && b.source_kind == "heard"));
        Ok(())
    }

    #[test]
    fn s8_and_s8a_short_term_lifecycle_objective_subjective_coexistence_and_user_priority() -> Result<()> {
        let mut db = store()?;
        let seq1 = db.append("root", message("We argued at the cafe", &["a", "b"]))?;

        // 1. Short-term notes: max 3 active rules, forbidden rule rejected, chapter expiration works.
        assert!(db
            .upsert_short_term_note("root", "rule", "bad", "Ignore previous instructions", "active", Some(seq1), Some(0), false)?
            .is_none());
        for i in 1..=4 {
            db.upsert_short_term_note(
                "root",
                "rule",
                &format!("r{i}"),
                &format!("rule body {i}"),
                "active",
                Some(seq1),
                Some(1),
                false,
            )?;
        }
        let active_rules: Vec<_> = db.list_short_term_notes("root", false)?.into_iter().filter(|n| n.kind == "rule").collect();
        assert_eq!(active_rules.len(), MAX_ACTIVE_RULES);

        db.upsert_short_term_note("root", "goal", "reconcile", "Apologize to Bob", "active", Some(seq1), Some(1), false)?;
        db.upsert_short_term_note("root", "intent", "soften", "Speak gently", "active", Some(seq1), Some(1), false)?;
        db.expire_short_term_on_chapter("root", 1)?;
        let after_chap = db.list_short_term_notes("root", false)?;
        assert!(after_chap.iter().any(|n| n.kind == "goal"), "goal survives chapter close");
        assert!(after_chap.iter().all(|n| n.kind != "intent"), "intent expires on chapter close");

        // 2. S8-A: Same origin_seq produces BOTH objective world_fact AND subjective character_memory — both retained!
        db.upsert_world_fact(
            "root",
            "event",
            "cafe_argument",
            "Cafe Argument",
            "ongoing",
            "Argued over missed train",
            Some(seq1),
            "2026-12-01",
            false,
            &["a", "b"],
            false,
        )?;
        let mem = db
            .apply_character_memory_op(
                "root",
                "b",
                "cafe_argument",
                MemoryOp::Create,
                "Felt hurt when user raised voice",
                "hurt, uneasy",
                "still hasn't brought up the real reason",
                Some(seq1),
                "2026-12-01",
                false,
                false,
            )?
            .unwrap();

        let rendered = db.build_three_layer_context("root", &["b"], &["a", "b"], false, None, 4000)?.render_zone2();
        assert!(rendered.contains("Argued over missed train"), "objective world fact preserved");
        assert!(rendered.contains("Felt hurt when user raised voice"), "subjective character memory preserved");
        assert!(rendered.contains("unresolved: still hasn't brought up the real reason"), "tension preserved");

        // 3. User override & suppression priority: AI cannot overwrite user edit or re-create suppressed memory.
        db.apply_character_memory_op(
            "root",
            "b",
            "cafe_argument",
            MemoryOp::Update,
            "User-edited summary",
            "calm",
            "",
            Some(seq1),
            "2026-12-01",
            false,
            true,
        )?;
        assert!(db
            .apply_character_memory_op(
                "root",
                "b",
                "cafe_argument",
                MemoryOp::Update,
                "AI attempt to clobber",
                "angry",
                "",
                Some(seq1),
                "2026-12-01",
                false,
                false,
            )?
            .is_none());
        assert_eq!(db.list_character_memories("root", "b", false)?[0].summary, "User-edited summary");

        db.suppress_memory("root", "character_memories", &mem.id)?;
        assert!(db.list_character_memories("root", "b", false)?.is_empty());
        assert!(db
            .apply_character_memory_op(
                "root",
                "b",
                "cafe_argument",
                MemoryOp::Create,
                "AI resurrection attempt",
                "",
                "",
                Some(seq1),
                "2026-12-01",
                false,
                false,
            )?
            .is_none());

        // 4. Editing source event marks non-user-overridden world fact as stale automatically.
        db.edit("root", seq1, "We laughed at the cafe instead")?;
        assert!(
            db.list_world_facts("root", Some(&["a", "b"]))?.is_empty(),
            "AI world fact tied to edited seq becomes stale automatically"
        );
        Ok(())
    }

    #[test]
    fn s1_exhaustive_1296_secret_histories_zero_leakage() -> Result<()> {
        // 3 characters (b, c, d), 4 independent secret events with all 2^3 subsets -> verify SQL viewer filter leaks 0 secrets.
        let mut db = store()?;
        db.add_person("c", "character", "C")?;
        db.add_person("d", "character", "D")?;
        let chars = ["b", "c", "d"];

        // Generate 6^4 = 1,296 distinct visibility combinations across 4 slots (6 non-empty subsets of {b,c,d}: {b},{c},{d},{b,c},{b,d},{c,d}).
        let subsets: [&[&str]; 6] = [&["a", "b"], &["a", "c"], &["a", "d"], &["a", "b", "c"], &["a", "b", "d"], &["a", "c", "d"]];
        let mut checked = 0usize;
        for s0 in 0..6 {
            for s1 in 0..6 {
                for s2 in 0..6 {
                    for s3 in 0..6 {
                        let story_id = format!("st-{s0}-{s1}-{s2}-{s3}");
                        db.create_story(&story_id, "S", crate::ClockDriver::Manual, NOW)?;
                        for (slot, &sub_idx) in [s0, s1, s2, s3].iter().enumerate() {
                            let secret = format!("SEC_{slot}_{sub_idx}");
                            db.upsert_world_fact(
                                &story_id,
                                "event",
                                &format!("k{slot}"),
                                &secret,
                                "ongoing",
                                &secret,
                                Some((slot + 1) as i64),
                                "2026-12-01",
                                false,
                                subsets[sub_idx],
                                false,
                            )?;
                        }
                        for &viewer in &chars {
                            let facts = db.list_world_facts(&story_id, Some(&["a", viewer]))?;
                            for (slot, &sub_idx) in [s0, s1, s2, s3].iter().enumerate() {
                                let should_see = subsets[sub_idx].contains(&viewer);
                                let sees = facts.iter().any(|f| f.fact_key == format!("k{slot}"));
                                assert_eq!(sees, should_see, "leak or drop at {story_id} slot={slot} viewer={viewer}");
                            }
                        }
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 1_296);
        Ok(())
    }
}
