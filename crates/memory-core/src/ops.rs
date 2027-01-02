use super::*;
use story_core::recompute_all_watermarks;

pub(crate) fn protected(tx: &Transaction<'_>, v: &Version) -> Result<bool> {
    Ok(v.user_override
        || !tx
            .prepare("SELECT 1 FROM memory_auto_origins WHERE memory_kind=? AND memory_id=?")?
            .exists(params![v.kind, v.id])?)
}
pub(crate) fn mark_auto(tx: &Transaction<'_>, kind: &str, id: &str) -> Result<()> {
    tx.execute("INSERT INTO memory_auto_origins VALUES(?,?)", [kind, id])?;
    Ok(())
}

pub(crate) fn invalidate_event(tx: &Transaction<'_>, ctx: &MutationContext<'_>) -> Result<()> {
    tx.execute(
        &format!(
            "{LINE} INSERT INTO memory_extraction_span_invalidations
        SELECT s.id,?1,?3,?2 FROM memory_extraction_spans s JOIN line l USING(story_id)
        JOIN memory_extraction_span_events e ON e.span_id=s.id
        WHERE e.event_seq=?2 AND s.created_rev<=l.upto_rev AND s.end_seq<=l.upto_seq"
        ),
        params![ctx.branch_id, ctx.seq, ctx.new_rev],
    )?;
    invalidate(tx, ctx.branch_id, None, ctx.new_rev, ctx.seq)
}

pub(crate) fn invalidate_downstream_from_versions(
    tx: &Transaction<'_>,
    story: &str,
    ids: &[&str],
    rev: i64,
    anchor: i64,
) -> Result<()> {
    invalidate(tx, story, Some(ids), rev, anchor)
}

// Keep shadowed versions eligible: a subsequent fork can bypass their shadows.
// Explicit roots participate even on Edit of an override, but only descendants
// are invalidated. Legacy lineage edges apply only to unmigrated children.
fn invalidate(
    tx: &Transaction<'_>,
    story: &str,
    roots: Option<&[&str]>,
    rev: i64,
    seq: i64,
) -> Result<()> {
    tx.execute(&format!("{LINE},
        visible AS MATERIALIZED (
          SELECT v.* FROM memory_versions v JOIN line l USING(story_id)
          WHERE v.anchor<=l.upto_seq AND v.created_rev<=l.upto_rev
        ), edges AS MATERIALIZED (
          SELECT e.* FROM memory_version_edges e JOIN line l USING(story_id) WHERE e.created_rev<=l.upto_rev
        ), affected(kind,id,lineage) AS (
          SELECT memory_kind,id,lineage_id FROM visible v
          WHERE (?4 IS NOT NULL AND id IN (SELECT value FROM json_each(?4))) OR
           (?4 IS NULL AND NOT user_override AND (
            (memory_kind='short_term_note' AND (anchor=?2 OR EXISTS(
                SELECT 1 FROM short_term_note_sources WHERE note_id=v.id AND event_seq=?2))) OR EXISTS(
                SELECT 1 FROM memory_sources s WHERE s.memory_kind=v.memory_kind AND s.memory_id=v.id AND s.event_seq=?2)))
          UNION
          SELECT v.memory_kind,v.id,v.lineage_id FROM affected a JOIN edges e ON e.parent_id=a.id AND e.parent_kind=a.kind
          JOIN visible v ON v.id=e.child_id AND v.memory_kind=e.child_kind WHERE NOT v.user_override
          UNION
          SELECT v.memory_kind,v.id,v.lineage_id FROM affected a
          JOIN memory_edges e ON e.parent_kind=a.kind AND e.parent_lineage_id=a.lineage
          JOIN line l ON l.story_id=e.story_id JOIN visible v ON v.memory_kind=e.child_kind AND v.lineage_id=e.child_lineage_id
          WHERE NOT v.user_override AND NOT EXISTS(SELECT 1 FROM edges WHERE child_id=v.id)
          UNION
          SELECT v.memory_kind,v.id,v.lineage_id FROM affected a
          JOIN arc_block_memberships m ON a.kind='arc_block' AND m.block_id=a.id
          JOIN visible v ON v.memory_kind='arc' AND NOT v.user_override
          LEFT JOIN arc_version_sources src ON src.arc_id=v.id
          WHERE v.id=m.arc_id OR src.source_arc_id=m.arc_id
        )
        INSERT OR IGNORE INTO memory_invalidations
        SELECT kind,id,?1,?3,?2 FROM affected WHERE ?4 IS NULL OR id NOT IN (SELECT value FROM json_each(?4))"),
        params![story,seq,rev,roots.map(|ids|serde_json::json!(ids))])?;
    Ok(())
}

pub(crate) fn propagate(
    tx: &Transaction<'_>,
    story: &str,
    old: &str,
    v: &Version,
    rev: i64,
    edited: bool,
    changed: bool,
) -> Result<()> {
    if !edited {
        tx.execute("INSERT INTO memory_auto_origins SELECT memory_kind,? FROM memory_auto_origins WHERE memory_kind=? AND memory_id=?",params![v.id,v.kind,old])?;
    }
    match v.kind.as_str() {
        "short_term_note" => {
            tx.execute("INSERT INTO short_term_note_sources SELECT ?,?,event_seq FROM short_term_note_sources WHERE note_id=?",params![v.id,story,old])?;
        }
        "arc" => {
            tx.execute("INSERT INTO arc_block_memberships SELECT ?,block_id FROM arc_block_memberships WHERE arc_id=?",[&v.id,old])?;
        }
        "arc_block" | "episode" => {
            if v.kind == "arc_block" {
                tx.execute("INSERT INTO arc_block_memberships SELECT arc_id,? FROM arc_block_memberships WHERE block_id=?",[&v.id,old])?;
            }
            tx.execute(&format!("{LINE} INSERT OR IGNORE INTO memory_version_edges
                SELECT parent_kind,CASE WHEN parent_id=?2 THEN ?3 ELSE parent_id END,
                child_kind,CASE WHEN child_id=?2 THEN ?3 ELSE child_id END,?1,?4
                FROM memory_version_edges e JOIN line l USING(story_id)
                WHERE e.created_rev<=l.upto_rev AND ((parent_kind=?5 AND parent_id=?2) OR (child_kind=?5 AND child_id=?2))"),
                params![story,old,v.id,rev,v.kind])?;
            if changed {
                invalidate_downstream_from_versions(tx, story, &[old], rev, v.anchor)?;
                recompute_all_watermarks(tx, story)?;
            }
        }
        _ => (),
    }
    if !edited {
        crate::provenance::propagate_seal(tx, story, &v.kind, old, &v.id)?;
    }
    Ok(())
}

/// Ends the branch's own view of chapter-scoped notes. The rows stay untouched because
/// other branches read the same ones.
pub(crate) fn expire_chapter_notes(
    tx: &Transaction<'_>,
    story: &str,
    after_seq: i64,
    chapter_seq: i64,
) -> Result<u32> {
    let ended: Vec<_> = winners(tx, story, Some("short_term_note"))?
        .into_iter()
        .filter(|v| {
            matches!(v.key1.as_str(), "intent" | "rule")
                && v.anchor <= after_seq
                && v.status == "active"
                && !v.pinned
                && !v.user_override
        })
        .collect();
    if !ended.is_empty() {
        let rev = story_core::bump_revision(tx)?;
        for v in &ended {
            tx.execute(
                "INSERT INTO memory_invalidations VALUES(?,?,?,?,?)",
                params![v.kind, v.id, story, rev, chapter_seq],
            )?;
        }
    }
    Ok(ended.len() as u32)
}

pub(crate) fn erase_story(tx: &Transaction<'_>, story: &str) -> Result<()> {
    const OWNED: &str = "SELECT id FROM memory_versions WHERE story_id=?1";
    let mut deletes = vec![
        "memory_invalidations WHERE story_id=?1".to_owned(),
        format!("memory_invalidations WHERE memory_id IN ({OWNED})"),
        "memory_sources WHERE story_id=?1".into(),
        "memory_edges WHERE story_id=?1".into(),
        format!("arc_version_sources WHERE arc_id IN ({OWNED})"),
    ];
    if story_core::memory_ops_installed(tx)? {
        deletes.extend([
            format!("memory_auto_origins WHERE memory_id IN ({OWNED})"),
            "memory_version_edges WHERE story_id=?1".into(),
            "memory_extraction_span_invalidations WHERE story_id=?1".into(),
            "memory_extraction_spans WHERE story_id=?1".into(),
            "memory_extraction_watermarks WHERE story_id=?1".into(),
        ]);
    }
    if story_core::memory_provenance_installed(tx)? {
        deletes.extend([
            "memory_provenance_seal WHERE owner_story_id=?1".into(),
            format!("memory_provenance_seal WHERE memory_id IN ({OWNED})"),
            "memory_provenance_deps WHERE owner_story_id=?1".into(),
            format!("memory_provenance_deps WHERE child_id IN ({OWNED}) OR parent_id IN ({OWNED})"),
        ]);
    }
    for table in [
        "short_term_notes",
        "character_beliefs",
        "world_facts",
        "character_memories",
        "episodes",
        "arc_blocks",
        "arcs",
    ] {
        deletes.push(format!("{table} WHERE story_id=?1"));
    }
    for target in deletes {
        tx.execute(&format!("DELETE FROM {target}"), [story])?;
    }
    Ok(())
}
