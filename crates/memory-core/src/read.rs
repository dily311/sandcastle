use super::*;
use std::collections::{BTreeMap, HashSet};
use story_core::{event_audience, tip_seq, StoryCoreError, INVALID};

#[derive(serde::Serialize, Debug)]
pub struct Version {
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
            ELSE status END AS effective_status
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
    pub lineage_id: String,
    pub start_seq: i64,
    pub end_seq: i64,
    pub summary: String,
    pub witness_ids: Vec<String>,
}

#[derive(serde::Serialize, Debug, Default)]
pub struct MemorySnapshot {
    pub revision: i64,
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
    if group && viewers.iter().collect::<HashSet<_>>().len() < 2 {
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
        match v.kind.as_str() {
            "short_term_note" => {
                let mut note = short_term_note(tx, &v.id)?;
                note.status = v.status;
                if all_present(viewers, &note.witness_ids) {
                    out.short_term_notes.push(note)
                }
            }
            "world_fact" => {
                let mut fact = world_fact(tx, &v.id)?;
                fact.status = v.status;
                if all_present(viewers, &fact.witness_ids) {
                    out.world_facts.push(fact)
                }
            }
            "character_belief" => {
                let mut b = character_belief(tx, &v.id)?;
                if !viewers.is_empty() && !viewers.contains(&b.owner_id) {
                    continue;
                }
                if group {
                    if active && !b.is_private {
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
                if !all_present(viewers, &witness_ids) {
                    continue;
                }
                let episode = v.kind == "episode";
                let table = if episode { "episodes" } else { "arc_blocks" };
                let (lineage_id, start_seq, end_seq, summary) = tx.query_row(
                    &format!("SELECT lineage_id,start_seq,end_seq,summary FROM {table} WHERE id=?"),
                    [&v.id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;
                let item = Summary {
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
    Ok(out)
}
