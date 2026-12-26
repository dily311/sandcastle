use crate::*;
use rusqlite::params;
use std::collections::{HashMap, HashSet};

pub const AUTO_EXTRACT_FAILURES_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 17,
    name: "0017_auto_extract_failures_v1",
    sql: include_str!("../0017_auto_extract_failures_v1.sql"),
};

pub const MEMORY_OPS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 6,
    name: "0006_memory_ops_v1",
    sql: include_str!("../0006_memory_ops_v1.sql"),
};
pub fn memory_ops_installed(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx
        .prepare(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='memory_generation_usages'",
        )?
        .exists([])?)
}

/// How far each channel was read and compressed without a gap. One pass over the story does it for all of them.
pub fn recompute_all_watermarks(tx: &Transaction<'_>, story: &str) -> Result<()> {
    recompute(tx, story, None)
}
pub fn recompute_channel_watermarks(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
) -> Result<()> {
    recompute(tx, story, Some(channel))
}

#[derive(Default)]
struct Covered {
    extracted: i64,
    compressed: i64,
    extraction_gap: bool,
    compression_gap: bool,
}
fn recompute(tx: &Transaction<'_>, story: &str, only: Option<&str>) -> Result<()> {
    if !memory_ops_installed(tx)? {
        return Ok(());
    }
    // Count only complete, visible spans. Rank physical versions before filtering stale
    // blocks so an invalidated winner cannot uncover an older version of the same key.
    let mut extracted: HashMap<String, HashSet<i64>> = HashMap::new();
    let mut stmt = tx.prepare_cached(&format!(
        "{LINE} SELECT s.channel,se.event_seq FROM memory_extraction_spans s JOIN line l USING(story_id)
         JOIN memory_extraction_span_events se ON se.span_id=s.id
         WHERE (?2 IS NULL OR s.channel=?2) AND s.end_seq<=l.upto_seq AND s.created_rev<=l.upto_rev
         AND NOT EXISTS(SELECT 1 FROM memory_extraction_span_invalidations i JOIN line li USING(story_id)
           WHERE i.span_id=s.id AND i.created_rev<=li.upto_rev AND i.source_event_seq<=li.upto_seq)"
    ))?;
    let rows = stmt.query_map(params![story, only], |r| Ok((r.get(0)?, r.get(1)?)))?;
    for row in rows {
        let (channel, seq): (String, i64) = row?;
        extracted.entry(channel).or_default().insert(seq);
    }
    let compressed = tx
        .prepare_cached(&format!(
            "{LINE}, blocks AS (
               SELECT b.*,row_number() OVER (PARTITION BY lineage_id ORDER BY depth,created_rev DESC) rn
               FROM arc_blocks b JOIN line l USING(story_id) WHERE end_seq<=upto_seq AND created_rev<=upto_rev)
             SELECT s.event_seq FROM blocks b JOIN memory_sources s ON s.memory_kind='arc_block' AND s.memory_id=b.id
             WHERE rn=1 AND b.status='active' AND NOT b.suppressed AND (b.user_override OR NOT EXISTS(
               SELECT 1 FROM memory_invalidations i JOIN line l USING(story_id)
               WHERE i.memory_kind='arc_block' AND i.memory_id=b.id AND i.created_rev<=l.upto_rev AND i.source_event_seq<=l.upto_seq))"
        ))?
        .query_map([story], |r| r.get(0))?
        .collect::<rusqlite::Result<HashSet<i64>>>()?;

    let mut channels: HashMap<String, Covered> = HashMap::new();
    if let Some(channel) = only {
        channels.insert(channel.into(), Covered::default());
    }
    let mut events = vec![];
    let mut stmt = tx.prepare_cached(
        "SELECT seq,channel,deleted OR purged FROM event WHERE story_id=? AND seq<=?",
    )?;
    for (owner, depth, upto_seq, _) in lineage_of(tx, story)? {
        let rows = stmt.query_map(params![owner, upto_seq], |r| {
            Ok((r.get(0)?, depth, r.get(1)?, r.get(2)?))
        })?;
        for row in rows {
            events.push(row?);
        }
    }
    events.sort_unstable_by_key(|(seq, depth, _, _): &(i64, i64, String, bool)| (*seq, *depth));
    events.dedup_by_key(|(seq, _, _, _)| *seq);
    for (seq, _, channel, gone) in events {
        if only.is_some_and(|only| only != channel) {
            continue;
        }
        let read = extracted
            .get(&channel)
            .is_some_and(|seqs| seqs.contains(&seq));
        let covered = channels.entry(channel).or_default();
        if gone {
            continue;
        }
        covered.extraction_gap |= !read;
        covered.compression_gap |= !compressed.contains(&seq);
        if !covered.extraction_gap {
            covered.extracted = seq;
        }
        if !covered.compression_gap {
            covered.compressed = seq;
        }
    }
    if only.is_none() {
        let known = tx
            .prepare_cached("SELECT channel FROM memory_extraction_watermarks WHERE story_id=?")?
            .query_map([story], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        for channel in known {
            channels.entry(channel).or_default();
        }
    }
    let mut save = tx.prepare_cached(
        "INSERT INTO memory_extraction_watermarks VALUES(?,?,?,?,?)
         ON CONFLICT(story_id,channel) DO UPDATE SET last_extracted_seq=excluded.last_extracted_seq,
         last_compressed_seq=excluded.last_compressed_seq,updated_at=excluded.updated_at",
    )?;
    for (channel, covered) in channels {
        save.execute(params![
            story,
            channel,
            covered.extracted,
            covered.compressed,
            now_ms()
        ])?;
    }
    Ok(())
}
