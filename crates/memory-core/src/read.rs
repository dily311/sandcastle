use super::*;
use std::collections::{BTreeMap, HashSet};
use story_core::{event_audience, tip_seq, StoryCoreError, INVALID};

#[derive(serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub key1: String,
    pub key2: Option<String>,
    pub anchor: i64,
    pub kind: String,
    pub id: String,
    pub status: String,
    pub pinned: bool,
    pub suppressed: bool,
    pub user_override: bool,
}

pub(crate) fn winners(
    tx: &Transaction<'_>,
    story: &str,
    kind: Option<&str>,
) -> Result<Vec<Version>> {
    tip_seq(tx, story)?;
    let sql = format!(
        "{LINE}, ranked AS (
            SELECT v.*, row_number() OVER (
                PARTITION BY v.memory_kind, v.key1, v.key2
                ORDER BY l.depth ASC, v.created_rev DESC
            ) AS rank
            FROM memory_versions v JOIN line l USING(story_id)
            WHERE v.anchor <= l.upto_seq AND v.created_rev <= l.upto_rev
              AND (?2 IS NULL OR v.memory_kind=?2)
        )
        SELECT memory_kind, id, pinned, suppressed, user_override,
            CASE WHEN NOT user_override AND EXISTS (
                SELECT 1 FROM memory_invalidations i JOIN line l USING(story_id)
                WHERE i.memory_kind=w.memory_kind AND i.memory_id=w.id
                  AND i.created_rev<=l.upto_rev AND i.source_event_seq<=l.upto_seq
            ) THEN CASE WHEN memory_kind='short_term_note' THEN 'expired' ELSE 'stale' END
            ELSE status END AS effective_status,key1,key2,anchor
        FROM ranked w WHERE rank=1 ORDER BY created_rev,id"
    );
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map(params![story, kind], |r| {
        Ok(Version {
            kind: r.get(0)?,
            id: r.get(1)?,
            pinned: r.get(2)?,
            suppressed: r.get(3)?,
            user_override: r.get(4)?,
            status: r.get(5)?,
            key1: r.get(6)?,
            key2: r.get(7)?,
            anchor: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn winners_including_deleted(
    tx: &Transaction<'_>,
    story: &str,
    kind: Option<&str>,
) -> Result<Vec<Version>> {
    story_core::tip_seq_including_deleted(tx, story)?;
    let sql = format!(
        "{LINE}, ranked AS (
            SELECT v.*, row_number() OVER (
                PARTITION BY v.memory_kind, v.key1, v.key2
                ORDER BY l.depth ASC, v.created_rev DESC
            ) AS rank
            FROM memory_versions v JOIN line l USING(story_id)
            WHERE v.anchor <= l.upto_seq AND v.created_rev <= l.upto_rev
              AND (?2 IS NULL OR v.memory_kind=?2)
        )
        SELECT memory_kind, id, pinned, suppressed, user_override,
            CASE WHEN NOT user_override AND EXISTS (
                SELECT 1 FROM memory_invalidations i JOIN line l USING(story_id)
                WHERE i.memory_kind=w.memory_kind AND i.memory_id=w.id
                  AND i.created_rev<=l.upto_rev AND i.source_event_seq<=l.upto_seq
            ) THEN CASE WHEN memory_kind='short_term_note' THEN 'expired' ELSE 'stale' END
            ELSE status END AS effective_status,key1,key2,anchor
        FROM ranked w WHERE rank=1 ORDER BY created_rev,id"
    );
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map(params![story, kind], |r| {
        Ok(Version {
            kind: r.get(0)?,
            id: r.get(1)?,
            pinned: r.get(2)?,
            suppressed: r.get(3)?,
            user_override: r.get(4)?,
            status: r.get(5)?,
            key1: r.get(6)?,
            key2: r.get(7)?,
            anchor: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn short_term_note(tx: &Transaction<'_>, id: &str) -> Result<ShortTermNote> {
    let ids = witnesses(tx, "short_term_note", id)?;
    Ok(
        tx.query_row("SELECT * FROM short_term_notes WHERE id=?", [id], |r| {
            Ok(ShortTermNote {
                id: r.get("id")?,
                story_id: r.get("story_id")?,
                kind: r.get("kind")?,
                note_key: r.get("note_key")?,
                body: r.get("body")?,
                status: r.get("status")?,
                pinned: r.get("pinned")?,
                user_override: r.get("user_override")?,
                suppressed: r.get("suppressed")?,
                origin_seq: r.get("origin_seq")?,
                created_rev: r.get("created_rev")?,
                witness_ids: ids,
            })
        })?,
    )
}

pub(crate) fn world_fact(tx: &Transaction<'_>, id: &str) -> Result<WorldFact> {
    let ids = witnesses(tx, "world_fact", id)?;
    Ok(
        tx.query_row("SELECT * FROM world_facts WHERE id=?", [id], |r| {
            Ok(WorldFact {
                id: r.get("id")?,
                story_id: r.get("story_id")?,
                kind: r.get("kind")?,
                fact_key: r.get("fact_key")?,
                title: r.get("title")?,
                status: r.get("status")?,
                detail: r.get("detail")?,
                origin_seq: r.get("origin_seq")?,
                created_rev: r.get("created_rev")?,
                story_date: r.get("story_date")?,
                volatile: r.get("volatile")?,
                pinned: r.get("pinned")?,
                user_override: r.get("user_override")?,
                suppressed: r.get("suppressed")?,
                witness_ids: ids,
            })
        })?,
    )
}

pub(crate) fn character_belief(tx: &Transaction<'_>, id: &str) -> Result<CharacterBelief> {
    Ok(
        tx.query_row("SELECT * FROM character_beliefs WHERE id=?", [id], |r| {
            Ok(CharacterBelief {
                id: r.get("id")?,
                story_id: r.get("story_id")?,
                owner_id: r.get("owner_id")?,
                topic_key: r.get("topic_key")?,
                value: r.get("value")?,
                detail: r.get("detail")?,
                source_kind: r.get("source_kind")?,
                origin_fact_id: r.get("origin_fact_id")?,
                origin_seq: r.get("origin_seq")?,
                created_rev: r.get("created_rev")?,
                is_private: r.get("is_private")?,
                status: r.get("status")?,
                pinned: r.get("pinned")?,
                user_override: r.get("user_override")?,
                suppressed: r.get("suppressed")?,
            })
        })?,
    )
}

pub(crate) fn character_memory(tx: &Transaction<'_>, id: &str) -> Result<CharacterMemory> {
    Ok(
        tx.query_row("SELECT * FROM character_memories WHERE id=?", [id], |r| {
            Ok(CharacterMemory {
                id: r.get("id")?,
                story_id: r.get("story_id")?,
                owner_id: r.get("owner_id")?,
                topic_key: r.get("topic_key")?,
                summary: r.get("summary")?,
                emotion: r.get("emotion")?,
                tension: r.get("tension")?,
                origin_seq: r.get("origin_seq")?,
                created_rev: r.get("created_rev")?,
                story_date: r.get("story_date")?,
                is_private: r.get("is_private")?,
                status: r.get("status")?,
                pinned: r.get("pinned")?,
                user_override: r.get("user_override")?,
                suppressed: r.get("suppressed")?,
            })
        })?,
    )
}

#[derive(serde::Serialize, Debug)]
pub struct Summary {
    pub version: Version,
    pub title: String,
    pub story_date: String,
    pub lineage_id: String,
    pub start_seq: i64,
    pub end_seq: i64,
    pub summary: String,
    pub witness_ids: Vec<String>,
}

#[derive(serde::Serialize, Debug, Default)]
pub struct MemorySnapshot {
    pub revision: i64,
    pub origin_dates: BTreeMap<i64, String>,
    pub short_term_notes: Vec<ShortTermNote>,
    pub world_facts: Vec<WorldFact>,
    pub beliefs: Vec<CharacterBelief>,
    pub character_memories: Vec<CharacterMemory>,
    pub shared_beliefs: Vec<SharedBeliefProjection>,
    pub episodes: Vec<Summary>,
    pub arc_blocks: Vec<Summary>,
    pub arcs: Vec<Version>,
}

fn all_present(viewers: &[String], ids: &[String]) -> bool {
    viewers.iter().all(|v| ids.contains(v))
}

fn safe_for_group(
    tx: &Transaction<'_>,
    story: &str,
    m: &CharacterMemory,
    viewers: &[String],
) -> Result<bool> {
    if m.is_private || m.origin_seq == 0 {
        return Ok(false);
    }
    let mut seqs = sources(tx, "character_memory", &m.id)?;
    if !seqs.contains(&m.origin_seq) {
        seqs.push(m.origin_seq)
    }
    for seq in seqs {
        match event_audience(tx, story, seq) {
            Ok(ids) if all_present(viewers, &ids) => (),
            Ok(_) | Err(StoryCoreError::Domain("EVENT_NOT_FOUND")) => return Ok(false),
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

pub fn list_memories(
    tx: &Transaction<'_>,
    story: &str,
    viewers: &[String],
    group: bool,
    include_inactive: bool,
) -> Result<MemorySnapshot> {
    list_authorized_memories(tx, story, viewers, group, include_inactive, viewers, false)
}

/// Apply the destination audience before projection, including shared beliefs.
pub fn list_authorized_memories(
    tx: &Transaction<'_>,
    story: &str,
    viewers: &[String],
    group: bool,
    include_inactive: bool,
    destination: &[String],
    check_private_sources: bool,
) -> Result<MemorySnapshot> {
    let unique = viewers.iter().collect::<HashSet<_>>().len();
    if group && unique == 0 {
        return Err(INVALID);
    }
    let mut out = MemorySnapshot {
        revision: tx.query_row("SELECT revision FROM story_meta", [], |r| r.get(0))?,
        ..Default::default()
    };
    let mut agreement = BTreeMap::<(String, String), HashSet<String>>::new();
    for v in winners(tx, story, None)? {
        let active = !v.suppressed && matches!(v.status.as_str(), "ongoing" | "active");
        if !active && !include_inactive {
            continue;
        }
        if check_private_sources
            && matches!(v.kind.as_str(), "character_memory" | "character_belief")
        {
            let mut hidden = false;
            let mut seqs = sources(tx, &v.kind, &v.id)?;
            if v.anchor > 0 && !seqs.contains(&v.anchor) {
                seqs.push(v.anchor)
            }
            for seq in seqs {
                let e = story_core::winner(tx, story, seq)?;
                if (e.channel.starts_with("dm:") || e.channel.starts_with("letter:"))
                    && (e.deleted || e.purged || !all_present(destination, &e.audience_ids))
                {
                    hidden = true;
                    break;
                }
            }
            if hidden {
                continue;
            }
        }
        match v.kind.as_str() {
            "short_term_note" => {
                let mut note = short_term_note(tx, &v.id)?;
                note.status = v.status;
                if all_present(destination, &note.witness_ids) {
                    out.short_term_notes.push(note)
                }
            }
            "world_fact" => {
                let mut fact = world_fact(tx, &v.id)?;
                fact.status = v.status;
                if all_present(destination, &fact.witness_ids) {
                    out.world_facts.push(fact)
                }
            }
            "character_belief" => {
                let mut b = character_belief(tx, &v.id)?;
                if !viewers.is_empty() && !viewers.contains(&b.owner_id) {
                    continue;
                }
                if group {
                    if unique >= 2 && active && !b.is_private {
                        agreement
                            .entry((b.topic_key, b.value.trim().to_lowercase()))
                            .or_default()
                            .insert(b.owner_id);
                    }
                } else {
                    b.status = v.status;
                    out.beliefs.push(b);
                }
            }
            "character_memory" => {
                let mut m = character_memory(tx, &v.id)?;
                if !viewers.is_empty() && !viewers.contains(&m.owner_id) {
                    continue;
                }
                if group && !safe_for_group(tx, story, &m, viewers)? {
                    continue;
                }
                m.status = v.status;
                out.character_memories.push(m);
            }
            "episode" | "arc_block" => {
                let witness_ids = witnesses(tx, &v.kind, &v.id)?;
                if !all_present(destination, &witness_ids) {
                    continue;
                }
                let episode = v.kind == "episode";
                let sql = if episode {
                    "SELECT lineage_id,start_seq,end_seq,summary,title,story_date FROM episodes WHERE id=?"
                } else if story_core::memory_ops_installed(tx)? {
                    "SELECT b.lineage_id,b.start_seq,b.end_seq,b.summary,b.title,a.end_date
                        FROM arc_blocks b JOIN arcs a ON a.id=b.arc_id WHERE b.id=?"
                } else {
                    "SELECT lineage_id,start_seq,end_seq,summary,'','' FROM arc_blocks WHERE id=?"
                };
                let (lineage_id, start_seq, end_seq, summary, title, story_date) =
                    tx.query_row(sql, [&v.id], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    })?;
                let item = Summary {
                    title,
                    story_date,
                    version: v,
                    lineage_id,
                    start_seq,
                    end_seq,
                    summary,
                    witness_ids,
                };
                if episode {
                    out.episodes.push(item)
                } else {
                    out.arc_blocks.push(item)
                }
            }
            "arc" if viewers.is_empty() => out.arcs.push(v),
            _ => (),
        }
    }
    for ((topic_key, value), owners) in agreement {
        if viewers.iter().all(|v| owners.contains(v)) {
            out.shared_beliefs.push(SharedBeliefProjection {
                topic_key,
                value,
                speaker_ids: viewers.to_vec(),
            });
        }
    }
    // Notes and beliefs have no stored date. Resolve their branch-local event
    // dates only after projection, so hidden memories cannot affect the snapshot.
    if !viewers.is_empty() && story_core::memory_ops_installed(tx)? {
        let anchors = out
            .short_term_notes
            .iter()
            .map(|n| n.origin_seq)
            .chain(out.beliefs.iter().map(|b| b.origin_seq))
            .chain(
                out.character_memories
                    .iter()
                    .filter(|c| c.story_date.is_empty())
                    .map(|c| c.origin_seq),
            )
            .chain(
                out.world_facts
                    .iter()
                    .filter(|f| f.story_date.is_empty())
                    .map(|f| f.origin_seq),
            );
        for seq in anchors.filter(|&n| n > 0) {
            if let std::collections::btree_map::Entry::Vacant(entry) = out.origin_dates.entry(seq) {
                entry.insert(extract::event_date(
                    story_core::winner(tx, story, seq)?.at_ms,
                ));
            }
        }
    }
    Ok(out)
}

pub fn validate_viewers(tx: &Transaction<'_>, ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(INVALID);
    }
    for id in ids {
        if id.trim().is_empty()
            || !tx
                .prepare("SELECT 1 FROM person WHERE id=? AND deleted_at IS NULL")?
                .exists([id])?
        {
            return Err(INVALID);
        }
    }
    Ok(())
}
pub fn visible_arcs(
    tx: &Transaction<'_>,
    story: &str,
    blocks: &[Summary],
    include_inactive: bool,
) -> Result<Vec<Version>> {
    let mut result = vec![];
    let mut stmt = tx.prepare(
        "SELECT 1 FROM arc_block_memberships WHERE block_id=?1
         AND (arc_id=?2 OR arc_id=(SELECT source_arc_id FROM arc_version_sources WHERE arc_id=?2))",
    )?;
    for v in winners(tx, story, Some("arc"))? {
        if !include_inactive && (v.suppressed || v.status != "active") {
            continue;
        }
        for b in blocks {
            if stmt.exists([&b.version.id, &v.id])? {
                result.push(v);
                break;
            }
        }
    }
    Ok(result)
}

pub fn watermarks(tx: &Transaction<'_>, story: &str, channel: &str) -> Result<(i64, i64, u32)> {
    let mut stale = 0;
    for v in winners(tx, story, None)? {
        if matches!(v.status.as_str(), "stale" | "expired")
            && v.anchor > 0
            && story_core::winner(tx, story, v.anchor)?.channel == channel
        {
            stale += 1;
        }
    }
    Ok(tx.query_row(
        "SELECT coalesce(max(last_extracted_seq),0),coalesce(max(last_compressed_seq),0)
         FROM memory_extraction_watermarks WHERE story_id=? AND channel=?",
        [story, channel],
        |r| Ok((r.get(0)?, r.get(1)?, stale)),
    )?)
}
