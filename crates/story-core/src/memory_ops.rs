use crate::*;
use rusqlite::params;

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

pub fn recompute_all_watermarks(tx: &Transaction<'_>, story: &str) -> Result<()> {
    if !memory_ops_installed(tx)? {
        return Ok(());
    }
    let mut stmt = tx.prepare(&format!("{LINE}{WINS} SELECT channel FROM wins UNION SELECT channel FROM memory_extraction_watermarks WHERE story_id=?1"))?;
    let channels = stmt
        .query_map(params![story, FIRST_SEQ, LAST_SEQ], |r| {
            r.get::<_, String>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for channel in channels {
        recompute_channel_watermarks(tx, story, &channel)?;
    }
    Ok(())
}

// Count only complete, visible spans. Rank physical versions before filtering stale
// blocks so an invalidated winner cannot uncover an older version of the same key.
pub fn recompute_channel_watermarks(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
) -> Result<()> {
    if !memory_ops_installed(tx)? {
        return Ok(());
    }
    tx.execute(&format!("{LINE}{WINS},
    extracted AS (
        SELECT se.event_seq FROM memory_extraction_spans s JOIN line l USING(story_id)
        JOIN memory_extraction_span_events se ON se.span_id=s.id
        WHERE s.channel=?4 AND s.end_seq<=l.upto_seq AND s.created_rev<=l.upto_rev
        AND NOT EXISTS(SELECT 1 FROM memory_extraction_span_invalidations i JOIN line li USING(story_id)
          WHERE i.span_id=s.id AND i.created_rev<=li.upto_rev AND i.source_event_seq<=li.upto_seq)
    ), blocks AS (
        SELECT b.*,row_number() OVER (PARTITION BY lineage_id ORDER BY depth,created_rev DESC) rn
        FROM arc_blocks b JOIN line l USING(story_id) WHERE end_seq<=upto_seq AND created_rev<=upto_rev
    ), compressed AS (
        SELECT s.event_seq FROM blocks b JOIN memory_sources s ON s.memory_kind='arc_block' AND s.memory_id=b.id
        WHERE rn=1 AND b.status='active' AND NOT b.suppressed AND (b.user_override OR NOT EXISTS(
            SELECT 1 FROM memory_invalidations i JOIN line l USING(story_id)
            WHERE i.memory_kind='arc_block' AND i.memory_id=b.id AND i.created_rev<=l.upto_rev AND i.source_event_seq<=l.upto_seq))
    ), prefix AS (
        SELECT seq, min(seq IN extracted) OVER(ORDER BY seq) ex, min(seq IN compressed) OVER(ORDER BY seq) co
        FROM wins WHERE NOT deleted AND NOT purged AND channel=?4
    )
    INSERT INTO memory_extraction_watermarks
    SELECT ?1,?4,coalesce(max(seq) FILTER(WHERE ex),0),coalesce(max(seq) FILTER(WHERE co),0),?5 FROM prefix WHERE true
    ON CONFLICT(story_id,channel) DO UPDATE SET last_extracted_seq=excluded.last_extracted_seq,
        last_compressed_seq=excluded.last_compressed_seq,updated_at=excluded.updated_at"),
        params![story,FIRST_SEQ,LAST_SEQ,channel,now_ms()])?;
    Ok(())
}
