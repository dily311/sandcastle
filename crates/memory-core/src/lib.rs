#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod answer;
pub mod compress;
pub mod extract;
mod model;
pub mod notes;
mod ops;
pub mod provenance;
mod read;
pub mod recall;
mod write;
pub use model::*;
pub use notes::apply_event_notes;
use ops::*;
pub use read::*;
use rusqlite::{params, Transaction};
use story_core::{EventMutationHook, MutationContext, Result, LINE};
pub use write::*;

fn hash(value: impl serde::Serialize) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&value).map_err(|_| story_core::INVALID)?)
    ))
}

pub const SCHEMA_V1_SQL: &str = include_str!("../0002_memory_v1.sql");
pub struct MemoryMutationHook;

impl MemoryMutationHook {
    pub fn after_event_mutated_with_notes(
        &self,
        tx: &Transaction<'_>,
        ctx: &MutationContext<'_>,
        write_notes: bool,
    ) -> Result<()> {
        if story_core::memory_ops_installed(tx)? {
            // Cross-channel compression may lose coverage on several channels.
            story_core::recompute_all_watermarks(tx, ctx.branch_id)?;
        }
        notes::sync_mutated_event_notes(tx, ctx, write_notes)
    }
}

impl EventMutationHook for MemoryMutationHook {
    fn before_body_edit(
        &self,
        tx: &Transaction<'_>,
        ctx: &MutationContext<'_>,
        old: &story_core::EventRecord,
        body: &str,
    ) -> Result<bool> {
        if old.body == body {
            return Ok(false);
        }
        if tavern::event_text(&old.body) != tavern::event_text(body) {
            self.before_event_mutated(tx, ctx)?;
            return Ok(true);
        }
        // A swipe can change an inline note without changing the story text.
        if old.kind != "assistant" || !story_core::memory_ops_installed(tx)? {
            return Ok(false);
        }
        let previous = notes::parse_notes(&old.body);
        if previous == notes::parse_notes(body) {
            return Ok(false);
        }
        notes::invalidate_reply_notes(tx, ctx, old, &previous)?;
        Ok(true)
    }

    fn story_purged(&self, tx: &Transaction<'_>, story_id: &str) -> Result<()> {
        erase_story(tx, story_id)
    }
    fn chapter_split(
        &self,
        tx: &Transaction<'_>,
        story_id: &str,
        after_seq: i64,
        chapter_seq: i64,
    ) -> Result<u32> {
        expire_chapter_notes(tx, story_id, after_seq, chapter_seq)
    }
    fn after_event_mutated(&self, tx: &Transaction<'_>, ctx: &MutationContext<'_>) -> Result<()> {
        self.after_event_mutated_with_notes(tx, ctx, true)
    }
    fn before_event_mutated(&self, tx: &Transaction<'_>, ctx: &MutationContext<'_>) -> Result<()> {
        if story_core::memory_ops_installed(tx)? {
            return invalidate_event(tx, ctx);
        }
        // Do not rank these candidates: a later fork may bypass a shadow at a higher seq.
        // UNION (distinct) also terminates if a lineage edge forms a cycle.
        let sql = format!(
            "{LINE},
            eligible AS (
                SELECT v.* FROM memory_versions v JOIN line l USING(story_id)
                WHERE v.created_rev <= l.upto_rev AND v.anchor <= l.upto_seq
                  AND NOT v.user_override
                  AND CASE v.memory_kind
                      WHEN 'short_term_note' THEN status IN ('active','done')
                      WHEN 'world_fact' THEN status IN ('ongoing','done','cancelled')
                      WHEN 'character_memory' THEN status IN ('active','resolved')
                      ELSE status='active' END
            ), affected(kind,id,lineage,arc_id) AS (
                SELECT memory_kind,id,lineage_id,arc_id FROM eligible v
                WHERE (memory_kind='short_term_note' AND anchor=?2) OR EXISTS (
                    SELECT 1 FROM memory_sources s
                    WHERE s.memory_kind=v.memory_kind AND s.memory_id=v.id AND s.event_seq=?2
                )
                UNION
                SELECT v.memory_kind,v.id,v.lineage_id,v.arc_id FROM affected a
                JOIN memory_edges e ON e.parent_kind=a.kind AND e.parent_lineage_id=a.lineage
                JOIN line l ON l.story_id=e.story_id
                JOIN eligible v ON v.memory_kind=e.child_kind AND v.lineage_id=e.child_lineage_id
                UNION
                SELECT v.memory_kind,v.id,v.lineage_id,NULL FROM affected a
                JOIN eligible v ON v.memory_kind='arc'
                LEFT JOIN arc_version_sources src ON src.arc_id=v.id
                WHERE coalesce(src.source_arc_id,v.id)=a.arc_id
            )
            INSERT INTO memory_invalidations(memory_kind,memory_id,story_id,created_rev,source_event_seq)
            SELECT kind,id,?1,?3,?2 FROM affected"
        );
        tx.execute(&sql, params![ctx.branch_id, ctx.seq, ctx.new_rev])?;
        Ok(())
    }
}

/// Drops what the AI wrote from one reading, and all that was made out of it.
pub fn forget_reading(
    tx: &Transaction<'_>,
    story: &str,
    span: &str,
    written: &[(String, String)],
    rev: i64,
    seq: i64,
) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO memory_extraction_span_invalidations VALUES(?,?,?,?)",
        params![span, story, rev, seq],
    )?;
    let ids: Vec<_> = written.iter().map(|(_, id)| id.as_str()).collect();
    invalidate_downstream_from_versions(tx, story, &ids, rev, seq)?;
    for (kind, id) in written {
        tx.execute(
            "INSERT OR IGNORE INTO memory_invalidations VALUES(?,?,?,?,?)",
            params![kind, id, story, rev, seq],
        )?;
    }
    Ok(())
}

fn witness_table(kind: &str) -> Option<(&'static str, &'static str)> {
    match kind {
        "short_term_note" => Some(("short_term_note_witnesses", "note_id")),
        "world_fact" => Some(("world_fact_witnesses", "fact_id")),
        "episode" => Some(("episode_witnesses", "episode_id")),
        "arc_block" => Some(("arc_block_witnesses", "block_id")),
        _ => None,
    }
}

fn witnesses(tx: &Transaction<'_>, kind: &str, id: &str) -> Result<Vec<String>> {
    let Some((table, key)) = witness_table(kind) else {
        return Ok(vec![]);
    };
    let mut stmt = tx.prepare_cached(&format!(
        "SELECT person_id FROM {table} WHERE {key}=? ORDER BY person_id"
    ))?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn sources(tx: &Transaction<'_>, kind: &str, id: &str) -> Result<Vec<i64>> {
    let mut stmt = tx.prepare_cached(
        "SELECT event_seq FROM memory_sources WHERE memory_kind=? AND memory_id=? ORDER BY event_seq",
    )?;
    let rows = stmt.query_map([kind, id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
