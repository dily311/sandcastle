use super::*;
use rusqlite::OptionalExtension;
use std::collections::{BTreeMap, BTreeSet};
use story_core as s;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvenanceSeal {
    pub memory_kind: String,
    pub memory_id: String,
    pub owner_story_id: String,
    pub channel: String,
    pub max_source_seq: i64,
    pub expected_source_count: i64,
    pub expected_dep_count: i64,
    pub deps_digest: String,
    pub reasoning_digest: String,
    pub cards_policy_digest: String,
    pub system_prompt_clean: bool,
    pub sanitized_input_clean: bool,
    pub source_scope_clean: bool,
}

#[derive(Debug, Clone)]
pub struct StampInput<'a> {
    pub story_id: &'a str,
    pub memory_kind: &'a str,
    pub memory_id: &'a str,
    pub channel: &'a str,
    pub direct_max_seq: i64,
    pub deps: &'a [(String, String)],
    pub reasoning_digest: &'a str,
    pub cards_policy_digest: &'a str,
    pub system_prompt_clean: bool,
    pub sanitized_input_clean: bool,
    pub direct_clean: bool,
}

pub fn load_seal(
    tx: &Transaction<'_>,
    memory_kind: &str,
    memory_id: &str,
) -> Result<Option<ProvenanceSeal>> {
    if !s::memory_provenance_installed(tx)? {
        return Ok(None);
    }
    tx.prepare_cached(
        "SELECT memory_kind, memory_id, owner_story_id, channel, max_source_seq,
                expected_source_count, expected_dep_count, deps_digest,
                reasoning_digest, cards_policy_digest,
                system_prompt_clean, sanitized_input_clean, source_scope_clean
         FROM memory_provenance_seal
         WHERE memory_kind = ?1 AND memory_id = ?2",
    )?
    .query_row(params![memory_kind, memory_id], |r| {
        Ok(ProvenanceSeal {
            memory_kind: r.get(0)?,
            memory_id: r.get(1)?,
            owner_story_id: r.get(2)?,
            channel: r.get(3)?,
            max_source_seq: r.get(4)?,
            expected_source_count: r.get(5)?,
            expected_dep_count: r.get(6)?,
            deps_digest: r.get(7)?,
            reasoning_digest: r.get(8)?,
            cards_policy_digest: r.get(9)?,
            system_prompt_clean: r.get::<_, i64>(10)? == 1,
            sanitized_input_clean: r.get::<_, i64>(11)? == 1,
            source_scope_clean: r.get::<_, i64>(12)? == 1,
        })
    })
    .optional()
    .map_err(Into::into)
}

pub fn load_deps(
    tx: &Transaction<'_>,
    memory_kind: &str,
    memory_id: &str,
) -> Result<Vec<(String, String)>> {
    if !s::memory_provenance_installed(tx)? {
        return Ok(vec![]);
    }
    let mut stmt = tx.prepare_cached(
        "SELECT parent_kind, parent_id FROM memory_provenance_deps
         WHERE child_kind = ?1 AND child_id = ?2
         ORDER BY parent_kind, parent_id",
    )?;
    let rows = stmt.query_map(params![memory_kind, memory_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn direct_source_rows(
    tx: &Transaction<'_>,
    memory_kind: &str,
    memory_id: &str,
) -> Result<Vec<(String, i64)>> {
    let mut out = if memory_kind == "short_term_note" {
        let mut stmt = tx.prepare_cached(
            "SELECT story_id, event_seq FROM short_term_note_sources
             WHERE note_id = ?1 ORDER BY story_id, event_seq",
        )?;
        let rows = stmt.query_map([memory_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        let mut stmt = tx.prepare_cached(
            "SELECT story_id, event_seq FROM memory_sources
             WHERE memory_kind = ?1 AND memory_id = ?2 ORDER BY story_id, event_seq",
        )?;
        let rows = stmt.query_map(params![memory_kind, memory_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    out.sort();
    out.dedup();
    Ok(out)
}

fn lineage_map(tx: &Transaction<'_>, story_id: &str) -> Result<BTreeMap<String, (i64, i64)>> {
    let sql = format!("{LINE} SELECT story_id, upto_seq, upto_rev FROM line");
    let mut stmt = tx.prepare_cached(&sql)?;
    let rows = stmt.query_map([story_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            (r.get::<_, i64>(1)?, r.get::<_, i64>(2)?),
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn row_snapshot_json(
    tx: &Transaction<'_>,
    memory_kind: &str,
    memory_id: &str,
) -> Result<Option<serde_json::Value>> {
    match memory_kind {
        "episode" => {
            let row = tx
                .prepare_cached(
                    "SELECT story_id, lineage_id, title, summary, start_seq, end_seq,
                            story_date, created_rev, user_override
                     FROM episodes WHERE id = ?1",
                )?
                .query_row([memory_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, i64>(8)?,
                    ))
                })
                .optional()?;
            let Some(v) = row else { return Ok(None) };
            let mut w = witnesses(tx, "episode", memory_id)?;
            w.sort();
            Ok(Some(serde_json::json!(["episode", v, w])))
        }
        "arc_block" => {
            let row = tx
                .prepare_cached(
                    "SELECT b.story_id, b.lineage_id, b.arc_id, b.arc_lineage_id, b.title,
                            b.summary, b.start_seq, b.end_seq, a.start_date, a.end_date,
                            b.created_rev, b.user_override
                     FROM arc_blocks b
                     JOIN arcs a ON a.id = b.arc_id
                     WHERE b.id = ?1",
                )?
                .query_row([memory_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, i64>(10)?,
                        r.get::<_, i64>(11)?,
                    ))
                })
                .optional()?;
            let Some(v) = row else { return Ok(None) };
            let mut w = witnesses(tx, "arc_block", memory_id)?;
            w.sort();
            Ok(Some(serde_json::json!(["arc_block", v, w])))
        }
        "world_fact" => {
            let row = tx
                .prepare_cached(
                    "SELECT story_id, kind, fact_key, title, detail, status, story_date,
                            origin_seq, created_rev, user_override
                     FROM world_facts WHERE id = ?1",
                )?
                .query_row([memory_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                    ))
                })
                .optional()?;
            let Some(v) = row else { return Ok(None) };
            let mut w = witnesses(tx, "world_fact", memory_id)?;
            w.sort();
            Ok(Some(serde_json::json!(["world_fact", v, w])))
        }
        "short_term_note" => {
            let has_scoped = tx
                .prepare_cached(
                    "SELECT 1 FROM pragma_table_info('short_term_notes') WHERE name='channel'",
                )?
                .exists([])?;
            let sql = if has_scoped {
                "SELECT story_id, kind, note_key, body, status, channel, audience_key,
                        origin_seq, created_rev, user_override
                 FROM short_term_notes WHERE id = ?1"
            } else {
                "SELECT story_id, kind, note_key, body, status, 'scene', '',
                        origin_seq, created_rev, user_override
                 FROM short_term_notes WHERE id = ?1"
            };
            let row = tx
                .prepare_cached(sql)?
                .query_row([memory_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                    ))
                })
                .optional()?;
            let Some(v) = row else { return Ok(None) };
            let mut w = witnesses(tx, "short_term_note", memory_id)?;
            w.sort();
            Ok(Some(serde_json::json!(["short_term_note", v, w])))
        }
        "character_belief" => {
            let row = tx
                .prepare_cached(
                    "SELECT story_id, owner_id, topic_key, value, detail, is_private, status,
                            origin_seq, created_rev, user_override
                     FROM character_beliefs WHERE id = ?1",
                )?
                .query_row([memory_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                    ))
                })
                .optional()?;
            Ok(row.map(|v| serde_json::json!(["character_belief", v])))
        }
        "character_memory" => {
            let row = tx
                .prepare_cached(
                    "SELECT story_id, owner_id, topic_key, summary, story_date, is_private, status,
                            origin_seq, created_rev, user_override
                     FROM character_memories WHERE id = ?1",
                )?
                .query_row([memory_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, i64>(9)?,
                    ))
                })
                .optional()?;
            Ok(row.map(|v| serde_json::json!(["character_memory", v])))
        }
        _ => Ok(None),
    }
}

/// Computes the canonical SHA-256 provenance digest binding:
/// 1. Sorted parent dependency edges,
/// 2. Sorted direct source rows (`source_story_id`, live lineage winner `seq/uid/rev/owner_story_id/kind/actor/audience/date/body_hash`),
/// 3. All exposed, date, identity, and authority fields of the memory row itself.
///
/// Returns `Ok(None)` if the memory row or any direct source event is missing/invalid/out-of-lineage.
pub fn compute_deps_digest(
    tx: &Transaction<'_>,
    story_id: &str,
    memory_kind: &str,
    memory_id: &str,
    deps: &[(String, String)],
) -> Result<Option<(String, usize)>> {
    let Some(row_json) = row_snapshot_json(tx, memory_kind, memory_id)? else {
        return Ok(None);
    };
    let line = lineage_map(tx, story_id)?;
    let source_rows = direct_source_rows(tx, memory_kind, memory_id)?;
    let mut sorted_deps: Vec<(&str, &str)> = deps
        .iter()
        .map(|(k, id)| (k.as_str(), id.as_str()))
        .collect();
    sorted_deps.sort_unstable();
    sorted_deps.dedup();

    let mut source_entries = Vec::with_capacity(source_rows.len());
    for (src_story, seq) in &source_rows {
        let Some(&(upto_seq, _)) = line.get(src_story) else {
            return Ok(None);
        };
        if *seq < 1 || *seq > upto_seq {
            return Ok(None);
        }
        let Ok(e) = s::winner(tx, story_id, *seq) else {
            return Ok(None);
        };
        if !line.contains_key(&e.owner_story_id) {
            return Ok(None);
        }
        let mut aud = e.audience_ids.clone();
        aud.sort();
        aud.dedup();
        let body_hash = hash(&e.body)?;
        let date = s::story_date(e.at_ms);
        source_entries.push(serde_json::json!([
            src_story,
            e.seq,
            e.uid,
            e.rev,
            e.owner_story_id,
            e.channel,
            e.kind,
            e.actor_id,
            aud,
            date,
            body_hash,
            e.deleted,
            e.purged
        ]));
    }
    let digest = hash((&sorted_deps, &source_entries, &row_json))?;
    Ok(Some((digest, source_rows.len())))
}

pub fn stamp_provenance(tx: &Transaction<'_>, input: StampInput<'_>) -> Result<()> {
    if !s::memory_provenance_installed(tx)? {
        return Ok(());
    }
    let mut dedup_deps: BTreeSet<(String, String)> = BTreeSet::new();
    for (pk, pid) in input.deps {
        if !(pk == input.memory_kind && pid == input.memory_id) {
            dedup_deps.insert((pk.clone(), pid.clone()));
        }
    }
    let deps_vec: Vec<(String, String)> = dedup_deps.into_iter().collect();
    for (pk, pid) in &deps_vec {
        tx.execute(
            "INSERT OR IGNORE INTO memory_provenance_deps(child_kind, child_id, parent_kind, parent_id, owner_story_id)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![input.memory_kind, input.memory_id, pk, pid, input.story_id],
        )?;
    }
    let mut deps_clean = true;
    let mut max_source_seq = input.direct_max_seq;
    for (pk, pid) in &deps_vec {
        match load_seal(tx, pk, pid)? {
            Some(seal)
                if seal.source_scope_clean
                    && seal.system_prompt_clean
                    && seal.sanitized_input_clean
                    && seal.channel == "scene"
                    && seal.max_source_seq <= input.direct_max_seq
                    && seal.reasoning_digest == input.reasoning_digest
                    && seal.cards_policy_digest == input.cards_policy_digest =>
            {
                if seal.max_source_seq > max_source_seq {
                    max_source_seq = seal.max_source_seq;
                }
            }
            Some(seal) => {
                deps_clean = false;
                if seal.max_source_seq > max_source_seq {
                    max_source_seq = seal.max_source_seq;
                }
            }
            None => {
                deps_clean = false;
            }
        }
    }
    let (deps_digest, expected_source_count, digest_ok) = match compute_deps_digest(
        tx,
        input.story_id,
        input.memory_kind,
        input.memory_id,
        &deps_vec,
    )? {
        Some((d, cnt)) => (d, cnt as i64, cnt > 0),
        None => (String::new(), 0, false),
    };
    let clean = input.direct_clean
        && input.system_prompt_clean
        && input.sanitized_input_clean
        && deps_clean
        && digest_ok
        && input.channel == "scene"
        && !input.reasoning_digest.is_empty()
        && !input.cards_policy_digest.is_empty();
    tx.execute(
        "INSERT OR REPLACE INTO memory_provenance_seal(
            memory_kind, memory_id, owner_story_id, channel, max_source_seq,
            expected_source_count, expected_dep_count, deps_digest,
            reasoning_digest, cards_policy_digest,
            system_prompt_clean, sanitized_input_clean, source_scope_clean
        ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![
            input.memory_kind,
            input.memory_id,
            input.story_id,
            input.channel,
            max_source_seq,
            expected_source_count,
            deps_vec.len() as i64,
            deps_digest,
            input.reasoning_digest,
            input.cards_policy_digest,
            i64::from(input.system_prompt_clean),
            i64::from(input.sanitized_input_clean),
            i64::from(clean),
        ],
    )?;
    Ok(())
}

/// Authority-preserving recalculation when `ops::propagate` copies a non-edited version.
/// Refuses to issue a seal if a `short_term_note`'s `channel` or `audience_key` changed on copy.
pub(crate) fn propagate_seal(
    tx: &Transaction<'_>,
    story_id: &str,
    memory_kind: &str,
    old_id: &str,
    new_id: &str,
) -> Result<()> {
    if !s::memory_provenance_installed(tx)? {
        return Ok(());
    }
    let Some(old_seal) = load_seal(tx, memory_kind, old_id)? else {
        return Ok(());
    };
    if !old_seal.source_scope_clean
        || !old_seal.system_prompt_clean
        || !old_seal.sanitized_input_clean
        || old_seal.channel != "scene"
    {
        return Ok(());
    }
    let old_deps = load_deps(tx, memory_kind, old_id)?;
    let Some((old_digest, old_src_count)) =
        compute_deps_digest(tx, &old_seal.owner_story_id, memory_kind, old_id, &old_deps)?
    else {
        return Ok(());
    };
    if old_digest != old_seal.deps_digest
        || old_src_count as i64 != old_seal.expected_source_count
        || old_deps.len() as i64 != old_seal.expected_dep_count
    {
        return Ok(());
    }
    if memory_kind == "short_term_note" {
        let has_scoped = tx
            .prepare_cached(
                "SELECT 1 FROM pragma_table_info('short_term_notes') WHERE name='channel'",
            )?
            .exists([])?;
        if has_scoped {
            let old_scope: Option<(String, String)> = tx
                .prepare_cached("SELECT channel, audience_key FROM short_term_notes WHERE id = ?1")?
                .query_row([old_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let new_scope: Option<(String, String)> = tx
                .prepare_cached("SELECT channel, audience_key FROM short_term_notes WHERE id = ?1")?
                .query_row([new_id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            match (old_scope, new_scope) {
                (Some((oc, oa)), Some((nc, na))) if oc == "scene" && oc == nc && oa == na => {}
                _ => return Ok(()),
            }
        }
    }
    for (pk, pid) in &old_deps {
        tx.execute(
            "INSERT OR IGNORE INTO memory_provenance_deps(child_kind, child_id, parent_kind, parent_id, owner_story_id)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![memory_kind, new_id, pk, pid, story_id],
        )?;
    }
    let Some((new_digest, new_src_count)) =
        compute_deps_digest(tx, story_id, memory_kind, new_id, &old_deps)?
    else {
        return Ok(());
    };
    if new_src_count == 0 {
        return Ok(());
    }
    tx.execute(
        "INSERT OR REPLACE INTO memory_provenance_seal(
            memory_kind, memory_id, owner_story_id, channel, max_source_seq,
            expected_source_count, expected_dep_count, deps_digest,
            reasoning_digest, cards_policy_digest,
            system_prompt_clean, sanitized_input_clean, source_scope_clean
        ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1,1,1)",
        params![
            memory_kind,
            new_id,
            story_id,
            old_seal.channel,
            old_seal.max_source_seq,
            new_src_count as i64,
            old_deps.len() as i64,
            new_digest,
            old_seal.reasoning_digest,
            old_seal.cards_policy_digest,
        ],
    )?;
    Ok(())
}
