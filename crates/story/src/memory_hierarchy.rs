use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use rusqlite::{params, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::{read::LINE, Error, Result, Store};

pub const TIER2_MIN_EPISODES: usize = 5;
pub const TIER2_MIN_DAYS: i64 = 7;
pub const TIER3_MIN_ARCS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ArcBlock {
    pub id: String,
    pub arc_id: String,
    pub story_id: String,
    pub tier: u8,
    pub start_seq: i64,
    pub end_seq: i64,
    pub start_date: String,
    pub end_date: String,
    pub arc_title: String,
    pub witness_key: String,
    pub witnesses: Vec<String>,
    pub summary: String,
    pub quotes: Vec<String>,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub source_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryArc {
    pub id: String,
    pub story_id: String,
    pub tier: u8,
    pub start_seq: i64,
    pub end_seq: i64,
    pub start_date: String,
    pub end_date: String,
    pub title: String,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub blocks: Vec<ArcBlock>,
}

#[derive(Debug, Clone)]
pub struct NewArcBlock<'a> {
    pub witnesses: &'a [&'a str],
    pub summary: &'a str,
    pub quotes: &'a [String],
    pub source_hash: &'a str,
    /// `(parent_kind, parent_id)` edges where `parent_kind` is `"episode"` (for Tier 2) or `"arc_block"` (for Tier 3).
    pub source_edges: &'a [(&'a str, &'a str)],
    /// Underlying event seqs directly contributing to this block (also indexed in `memory_sources`).
    pub event_seqs: &'a [i64],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub tier: u8,
    pub id: String,
    pub start_seq: i64,
    pub end_seq: i64,
    pub date_label: String,
    pub title: String,
    pub summary: String,
    pub quotes: Vec<String>,
}

pub fn witness_key_of(witnesses: &[&str]) -> String {
    let mut sorted: Vec<&str> = witnesses.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.join(",")
}

fn lineage_ids(conn: &rusqlite::Connection, story: &str) -> Result<Vec<(String, i64)>> {
    let sql = format!("{LINE} SELECT id, upto FROM line ORDER BY depth ASC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([story], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

impl Store {
    /// Creates a Tier 2 Arc (`tier = 2`) or Tier 3 Chronicle (`tier = 3`) container with
    /// witness-isolated `arc_blocks` and dependency edges (`memory_edges` + `memory_sources`).
    #[allow(clippy::too_many_arguments)]
    pub fn record_arc(
        &mut self,
        story_id: &str,
        tier: u8,
        start_seq: i64,
        end_seq: i64,
        start_date: &str,
        end_date: &str,
        title: &str,
        blocks: &[NewArcBlock<'_>],
        by_user: bool,
    ) -> Result<MemoryArc> {
        if tier != 2 && tier != 3 {
            return Err(Error::InvalidSetting("arc.tier"));
        }
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let arc_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
        let user_flag = i64::from(by_user);
        tx.execute(
            "INSERT INTO arcs(id, lineage_id, story_id, tier, start_seq, end_seq, start_date, end_date, title, user_override)
             VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![arc_id, story_id, i64::from(tier), start_seq, end_seq, start_date, end_date, title, user_flag],
        )?;

        let mut saved_blocks = Vec::with_capacity(blocks.len());
        for blk in blocks {
            let mut uniq_w: Vec<&str> = blk.witnesses.to_vec();
            uniq_w.sort_unstable();
            uniq_w.dedup();
            if uniq_w.is_empty() {
                continue;
            }
            let wkey = uniq_w.join(",");
            let block_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
            let quotes_json = serde_json::to_string(blk.quotes).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "INSERT INTO arc_blocks(id, lineage_id, arc_id, story_id, witness_key, summary, quotes_json, user_override, source_hash)
                 VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![block_id, arc_id, story_id, wkey, blk.summary, quotes_json, user_flag, blk.source_hash],
            )?;
            for &w in &uniq_w {
                tx.execute(
                    "INSERT OR IGNORE INTO arc_block_witnesses(block_id, person_id) VALUES (?1, ?2)",
                    params![block_id, w],
                )?;
            }
            for &(p_kind, p_id) in blk.source_edges {
                tx.execute(
                    "INSERT OR IGNORE INTO memory_edges(parent_kind, parent_id, child_kind, child_id, story_id)
                     VALUES (?1, ?2, 'arc_block', ?3, ?4)",
                    params![p_kind, p_id, block_id, story_id],
                )?;
            }
            for &seq in blk.event_seqs {
                tx.execute(
                    "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
                     VALUES ('arc_block', ?1, ?2, ?3)",
                    params![block_id, story_id, seq],
                )?;
            }
            saved_blocks.push(ArcBlock {
                id: block_id,
                arc_id: arc_id.clone(),
                story_id: story_id.to_owned(),
                tier,
                start_seq,
                end_seq,
                start_date: start_date.to_owned(),
                end_date: end_date.to_owned(),
                arc_title: title.to_owned(),
                witness_key: wkey,
                witnesses: uniq_w.into_iter().map(str::to_owned).collect(),
                summary: blk.summary.to_owned(),
                quotes: blk.quotes.to_vec(),
                status: "active".into(),
                pinned: false,
                user_override: by_user,
                suppressed: false,
                source_hash: blk.source_hash.to_owned(),
            });
        }
        tx.commit()?;
        Ok(MemoryArc {
            id: arc_id,
            story_id: story_id.to_owned(),
            tier,
            start_seq,
            end_seq,
            start_date: start_date.to_owned(),
            end_date: end_date.to_owned(),
            title: title.to_owned(),
            status: "active".into(),
            pinned: false,
            user_override: by_user,
            suppressed: false,
            blocks: saved_blocks,
        })
    }

    /// Lists arcs (Tier 2 and/or Tier 3) across the branch lineage.
    /// When `viewers` is `Some(vs)`, only includes blocks where EVERY viewer in `vs` is a witness.
    pub fn list_arcs(&self, story_id: &str, tier: Option<u8>, viewers: Option<&[&str]>, include_stale: bool) -> Result<Vec<MemoryArc>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut arcs_out = Vec::new();
        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, story_id, tier, start_seq, end_seq, start_date, end_date, title, status, pinned, user_override, suppressed
                 FROM arcs
                 WHERE story_id = ?1 AND end_seq <= ?2 AND suppressed = 0
                   AND (?3 IS NULL OR tier = ?3)
                   AND (?4 = 1 OR status = 'active')
                 ORDER BY tier DESC, start_seq ASC",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto, tier.map(i64::from), i64::from(include_stale)], |r| {
                    Ok(MemoryArc {
                        id: r.get(0)?,
                        story_id: r.get(1)?,
                        tier: r.get::<_, i64>(2)? as u8,
                        start_seq: r.get(3)?,
                        end_seq: r.get(4)?,
                        start_date: r.get(5)?,
                        end_date: r.get(6)?,
                        title: r.get(7)?,
                        status: r.get(8)?,
                        pinned: r.get::<_, i64>(9)? != 0,
                        user_override: r.get::<_, i64>(10)? != 0,
                        suppressed: r.get::<_, i64>(11)? != 0,
                        blocks: Vec::new(),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;

            for mut arc in rows {
                let mut b_stmt = self.0.prepare(
                    "SELECT id, arc_id, story_id, witness_key, summary, quotes_json, status, pinned, user_override, suppressed, source_hash
                     FROM arc_blocks
                     WHERE arc_id = ?1 AND suppressed = 0 AND (?2 = 1 OR status = 'active')
                     ORDER BY witness_key ASC",
                )?;
                let raw_blocks = b_stmt
                    .query_map(params![arc.id, i64::from(include_stale)], |r| {
                        let q_raw: String = r.get(5)?;
                        let quotes: Vec<String> = serde_json::from_str(&q_raw).unwrap_or_default();
                        Ok(ArcBlock {
                            id: r.get(0)?,
                            arc_id: r.get(1)?,
                            story_id: r.get(2)?,
                            tier: arc.tier,
                            start_seq: arc.start_seq,
                            end_seq: arc.end_seq,
                            start_date: arc.start_date.clone(),
                            end_date: arc.end_date.clone(),
                            arc_title: arc.title.clone(),
                            witness_key: r.get(3)?,
                            witnesses: Vec::new(),
                            summary: r.get(4)?,
                            quotes,
                            status: r.get(6)?,
                            pinned: r.get::<_, i64>(7)? != 0,
                            user_override: r.get::<_, i64>(8)? != 0,
                            suppressed: r.get::<_, i64>(9)? != 0,
                            source_hash: r.get(10)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;

                for mut blk in raw_blocks {
                    let mut w_stmt = self
                        .0
                        .prepare("SELECT person_id FROM arc_block_witnesses WHERE block_id = ?1 ORDER BY person_id")?;
                    blk.witnesses = w_stmt.query_map([&blk.id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
                    if let Some(req_viewers) = viewers {
                        if req_viewers.is_empty() || !req_viewers.iter().all(|v| blk.witnesses.iter().any(|w| w == v)) {
                            continue;
                        }
                    }
                    arc.blocks.push(blk);
                }

                if viewers.is_none() || !arc.blocks.is_empty() {
                    arcs_out.push(arc);
                }
            }
        }
        arcs_out.sort_by_key(|a| (std::cmp::Reverse(a.tier), a.start_seq, a.end_seq));
        Ok(arcs_out)
    }

    /// Updates a user-edited arc block summary and sets `user_override = 1` (protecting it from stale cascade).
    /// Also re-activates the parent `arcs` container if it had been marked `stale`.
    pub fn edit_arc_block(&mut self, block_id: &str, summary: &str) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute(
            "UPDATE arc_blocks SET summary = ?1, status = 'active', user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            params![summary, block_id],
        )?;
        if changed == 0 {
            return Err(Error::MissingEvent);
        }
        tx.execute(
            "UPDATE arcs SET status = 'active', updated_at = unixepoch()
             WHERE id = (SELECT arc_id FROM arc_blocks WHERE id = ?1)",
            [block_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// S7-B: Cascade-invalidates Tier 1 -> Tier 2 -> Tier 3 blocks derived from `(branch, seq)`
    /// inside the same write transaction. Never touches `user_override = 1` blocks and never triggers AI calls.
    pub(crate) fn cascade_invalidate_hierarchy(tx: &rusqlite::Transaction<'_>, branch: &str, seq: i64) -> Result<()> {
        // 1. Collect all Tier 1 episodes that depend on `(branch, seq)` via `memory_sources`.
        let stale_episodes: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT memory_id FROM memory_sources
                 WHERE memory_kind = 'episode' AND story_id = ?1 AND event_seq = ?2",
            )?;
            let rows = stmt.query_map(params![branch, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };

        // 2. Collect direct `arc_block` dependents via `memory_sources` or `memory_edges` from stale episodes.
        let mut queue: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT memory_id FROM memory_sources
                 WHERE memory_kind = 'arc_block' AND story_id = ?1 AND event_seq = ?2",
            )?;
            let rows = stmt.query_map(params![branch, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for ep_id in &stale_episodes {
            let mut stmt = tx.prepare(
                "SELECT child_id FROM memory_edges
                 WHERE parent_kind = 'episode' AND parent_id = ?1 AND child_kind = 'arc_block'",
            )?;
            let children = stmt.query_map([ep_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            queue.extend(children);
        }

        // 3. BFS walk across `arc_block -> arc_block` edges (Tier 2 -> Tier 3 and beyond).
        let mut visited: BTreeSet<String> = BTreeSet::new();
        let mut affected_arcs: BTreeSet<String> = BTreeSet::new();
        while let Some(block_id) = queue.pop() {
            if !visited.insert(block_id.clone()) {
                continue;
            }
            tx.execute(
                "UPDATE arc_blocks SET status = 'stale', updated_at = unixepoch()
                 WHERE id = ?1 AND user_override = 0",
                [&block_id],
            )?;
            if let Ok(arc_id) = tx.query_row("SELECT arc_id FROM arc_blocks WHERE id = ?1", [&block_id], |r| r.get::<_, String>(0)) {
                affected_arcs.insert(arc_id);
            }
            let mut stmt = tx.prepare(
                "SELECT child_id FROM memory_edges
                 WHERE parent_kind = 'arc_block' AND parent_id = ?1 AND child_kind = 'arc_block'",
            )?;
            let next_children = stmt.query_map([&block_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            queue.extend(next_children);
        }

        // 4. If every non-suppressed block inside an affected arc is now stale, mark the arc container stale too.
        for arc_id in affected_arcs {
            let active_remaining: i64 = tx.query_row(
                "SELECT count(*) FROM arc_blocks WHERE arc_id = ?1 AND suppressed = 0 AND status = 'active'",
                [&arc_id],
                |r| r.get(0),
            )?;
            if active_remaining == 0 {
                tx.execute(
                    "UPDATE arcs SET status = 'stale', updated_at = unixepoch()
                     WHERE id = ?1 AND user_override = 0",
                    [&arc_id],
                )?;
            }
        }
        Ok(())
    }

    /// Returns witness-filtered, chronologically ordered historical summaries using the highest
    /// non-stale tier per `(witness_key, covered_source)` and falling back automatically to valid
    /// lower-tier blocks/episodes when a higher tier was invalidated (S7-A + S7-B).
    /// Always uses fixed absolute dates (`[YYYY-MM-DD]`) for Zone 1 cache safety.
    pub fn effective_story_history(&self, story_id: &str, viewers: &[&str], exclude_from_seq: Option<i64>) -> Result<Vec<HistoryEntry>> {
        if viewers.is_empty() {
            return Ok(Vec::new());
        }

        let mut covered_tier2_blocks: BTreeSet<String> = BTreeSet::new();
        let mut covered_episodes: BTreeSet<String> = BTreeSet::new();
        let mut entries: Vec<HistoryEntry> = Vec::new();

        // 1. Active Tier 3 Chronicle blocks visible to `viewers` (strictly below `exclude_from_seq`).
        let tier3_arcs = self.list_arcs(story_id, Some(3), Some(viewers), false)?;
        for arc in tier3_arcs {
            if exclude_from_seq.is_some_and(|cut| arc.start_seq >= cut) {
                continue;
            }
            for blk in arc.blocks {
                let date_label = if blk.start_date == blk.end_date {
                    blk.start_date.clone()
                } else {
                    format!("{}~{}", blk.start_date, blk.end_date)
                };
                // Mark every Tier 2 block (and transitively its Tier 1 episodes) covered by this active Tier 3 block.
                let t2_parents = self.edge_parents("arc_block", &blk.id)?;
                for (p_kind, p_id) in t2_parents {
                    if p_kind == "arc_block" {
                        covered_tier2_blocks.insert(p_id.clone());
                        for (ep_kind, ep_id) in self.edge_parents("arc_block", &p_id)? {
                            if ep_kind == "episode" {
                                covered_episodes.insert(ep_id);
                            }
                        }
                    } else if p_kind == "episode" {
                        covered_episodes.insert(p_id);
                    }
                }
                entries.push(HistoryEntry {
                    tier: 3,
                    id: blk.id,
                    start_seq: blk.start_seq,
                    end_seq: blk.end_seq,
                    date_label,
                    title: blk.arc_title,
                    summary: blk.summary,
                    quotes: blk.quotes,
                });
            }
        }

        // 2. Active Tier 2 Arc blocks not already covered by an active Tier 3 block.
        let tier2_arcs = self.list_arcs(story_id, Some(2), Some(viewers), false)?;
        for arc in tier2_arcs {
            if exclude_from_seq.is_some_and(|cut| arc.start_seq >= cut) {
                continue;
            }
            for blk in arc.blocks {
                if covered_tier2_blocks.contains(&blk.id) {
                    continue;
                }
                let date_label = if blk.start_date == blk.end_date {
                    blk.start_date.clone()
                } else {
                    format!("{}~{}", blk.start_date, blk.end_date)
                };
                for (ep_kind, ep_id) in self.edge_parents("arc_block", &blk.id)? {
                    if ep_kind == "episode" {
                        covered_episodes.insert(ep_id);
                    }
                }
                entries.push(HistoryEntry {
                    tier: 2,
                    id: blk.id,
                    start_seq: blk.start_seq,
                    end_seq: blk.end_seq,
                    date_label,
                    title: blk.arc_title,
                    summary: blk.summary,
                    quotes: blk.quotes,
                });
            }
        }

        // 3. Active Tier 1 Episodes not covered by any active Tier 2 or Tier 3 block.
        let episodes = self.list_episodes(story_id, Some(viewers))?;
        for ep in episodes {
            if exclude_from_seq.is_some_and(|cut| ep.start_seq >= cut) {
                continue;
            }
            if covered_episodes.contains(&ep.id) {
                continue;
            }
            entries.push(HistoryEntry {
                tier: 1,
                id: ep.id,
                start_seq: ep.start_seq,
                end_seq: ep.end_seq,
                date_label: ep.story_date,
                title: ep.title,
                summary: ep.summary,
                quotes: ep.quotes,
            });
        }

        entries.sort_by_key(|e| (e.start_seq, e.end_seq, e.tier));
        Ok(entries)
    }

    fn edge_parents(&self, child_kind: &str, child_id: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .0
            .prepare("SELECT parent_kind, parent_id FROM memory_edges WHERE child_kind = ?1 AND child_id = ?2")?;
        let rows = stmt
            .query_map(params![child_kind, child_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Groups active Tier 1 episodes in `start_seq..=end_seq` strictly by `witness_key` so
    /// compression never mixes different visibility scopes (S7-A).
    pub fn episodes_grouped_by_witness(&self, story_id: &str, start_seq: i64, end_seq: i64) -> Result<BTreeMap<String, Vec<crate::Episode>>> {
        let all = self.list_episodes(story_id, None)?;
        let mut groups: BTreeMap<String, Vec<crate::Episode>> = BTreeMap::new();
        for ep in all {
            if ep.start_seq >= start_seq && ep.end_seq <= end_seq && !ep.witnesses.is_empty() {
                let refs: Vec<&str> = ep.witnesses.iter().map(String::as_str).collect();
                let key = witness_key_of(&refs);
                groups.entry(key).or_default().push(ep);
            }
        }
        Ok(groups)
    }

    /// Groups active Tier 2 arc blocks in `start_seq..=end_seq` strictly by `witness_key` for Tier 3 compression.
    pub fn tier2_blocks_grouped_by_witness(&self, story_id: &str, start_seq: i64, end_seq: i64) -> Result<BTreeMap<String, Vec<ArcBlock>>> {
        let arcs = self.list_arcs(story_id, Some(2), None, false)?;
        let mut groups: BTreeMap<String, Vec<ArcBlock>> = BTreeMap::new();
        for arc in arcs {
            if arc.start_seq >= start_seq && arc.end_seq <= end_seq {
                for blk in arc.blocks {
                    groups.entry(blk.witness_key.clone()).or_default().push(blk);
                }
            }
        }
        Ok(groups)
    }

    /// Automatic Tier 2 compression gate: requires >= 5 episodes OR >= 7 story-day span in the same witness scope.
    pub fn tier2_scope_eligible(episodes: &[crate::Episode]) -> bool {
        if episodes.len() >= TIER2_MIN_EPISODES {
            return true;
        }
        let dates: Vec<NaiveDate> = episodes
            .iter()
            .filter_map(|e| NaiveDate::parse_from_str(&e.story_date, "%Y-%m-%d").ok())
            .collect();
        if let (Some(min_d), Some(max_d)) = (dates.iter().min(), dates.iter().max()) {
            return (*max_d - *min_d).num_days() >= TIER2_MIN_DAYS;
        }
        false
    }

    /// Automatic Tier 3 compression gate: requires >= 4 Tier 2 arc blocks in the same witness scope.
    pub fn tier3_scope_eligible(blocks: &[ArcBlock]) -> bool {
        blocks.len() >= TIER3_MIN_ARCS
    }

    /// CoW-snapshots active memories (episodes, world facts, character memories, Tier 2/3 arcs & blocks)
    /// owned by `branch` that depend on `(branch, seq)` into each direct child branch BEFORE `branch`
    /// invalidates its own rows. Guarantees parent edits never mark a forked child's arcs/episodes stale.
    pub(crate) fn cow_snapshot_memories_for_children(tx: &rusqlite::Transaction<'_>, branch: &str, seq: i64, children: &[String]) -> Result<()> {
        if children.is_empty() {
            return Ok(());
        }

        // Collect active AI-derived episodes on `branch` touching `seq` (the ones about to become stale).
        let ep_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT e.id FROM episodes e
                 WHERE e.story_id = ?1 AND e.status = 'active' AND e.suppressed = 0 AND e.user_override = 0
                   AND e.id IN (SELECT memory_id FROM memory_sources WHERE memory_kind = 'episode' AND story_id = ?1 AND event_seq = ?2)",
            )?;
            let rows = stmt.query_map(params![branch, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };

        // Collect all active AI-derived arc_blocks on `branch` reachable from `(branch, seq)` via `memory_sources` or `memory_edges` (Tier 2 -> Tier 3).
        let mut block_queue: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT b.id FROM arc_blocks b
                 WHERE b.story_id = ?1 AND b.status = 'active' AND b.suppressed = 0 AND b.user_override = 0
                   AND b.id IN (SELECT memory_id FROM memory_sources WHERE memory_kind = 'arc_block' AND story_id = ?1 AND event_seq = ?2)",
            )?;
            let rows = stmt.query_map(params![branch, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for ep_id in &ep_ids {
            let mut stmt = tx.prepare(
                "SELECT child_id FROM memory_edges
                 WHERE parent_kind = 'episode' AND parent_id = ?1 AND child_kind = 'arc_block' AND story_id = ?2",
            )?;
            let rows = stmt
                .query_map(params![ep_id, branch], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            block_queue.extend(rows);
        }
        let mut affected_block_ids: BTreeSet<String> = BTreeSet::new();
        while let Some(bid) = block_queue.pop() {
            if !affected_block_ids.insert(bid.clone()) {
                continue;
            }
            let mut stmt = tx.prepare(
                "SELECT child_id FROM memory_edges
                 WHERE parent_kind = 'arc_block' AND parent_id = ?1 AND child_kind = 'arc_block' AND story_id = ?2",
            )?;
            let next = stmt
                .query_map(params![&bid, branch], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            block_queue.extend(next);
        }

        // Collect active AI-derived world_facts and character_memories on `branch` touching `seq`.
        let fact_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT f.id FROM world_facts f
                 WHERE f.story_id = ?1 AND f.status <> 'stale' AND f.suppressed = 0 AND f.user_override = 0
                   AND f.id IN (SELECT memory_id FROM memory_sources WHERE memory_kind = 'world_fact' AND story_id = ?1 AND event_seq = ?2)",
            )?;
            let rows = stmt.query_map(params![branch, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let char_mem_ids: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT m.id FROM character_memories m
                 WHERE m.story_id = ?1 AND m.status <> 'stale' AND m.suppressed = 0 AND m.user_override = 0
                   AND m.id IN (SELECT memory_id FROM memory_sources WHERE memory_kind = 'character_memory' AND story_id = ?1 AND event_seq = ?2)",
            )?;
            let rows = stmt.query_map(params![branch, seq], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };

        if ep_ids.is_empty() && affected_block_ids.is_empty() && fact_ids.is_empty() && char_mem_ids.is_empty() {
            return Ok(());
        }

        for child in children {
            // 1. Clone episodes
            let mut ep_map: HashMap<String, String> = HashMap::new();
            for old_ep in &ep_ids {
                let new_ep: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                tx.execute(
                    "INSERT INTO episodes(id, lineage_id, story_id, start_seq, end_seq, story_date, title, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at)
                     SELECT ?1, lineage_id, ?2, start_seq, end_seq, story_date, title, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at
                     FROM episodes WHERE id = ?3",
                    params![new_ep, child, old_ep],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO episode_witnesses(episode_id, person_id)
                     SELECT ?1, person_id FROM episode_witnesses WHERE episode_id = ?2",
                    params![new_ep, old_ep],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
                     SELECT 'episode', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'episode' AND memory_id = ?3",
                    params![new_ep, child, old_ep],
                )?;
                ep_map.insert(old_ep.clone(), new_ep);
            }

            // 2. Clone parent arcs containers & arc_blocks
            let mut arc_map: HashMap<String, String> = HashMap::new();
            let mut block_map: HashMap<String, String> = HashMap::new();
            for old_bid in &affected_block_ids {
                let old_arc_id: String = match tx.query_row(
                    "SELECT arc_id FROM arc_blocks WHERE id = ?1 AND status = 'active' AND suppressed = 0 AND user_override = 0",
                    [old_bid],
                    |r| r.get(0),
                ) {
                    Ok(a) => a,
                    Err(_) => continue,
                };
                let new_arc_id = if let Some(existing) = arc_map.get(&old_arc_id) {
                    existing.clone()
                } else {
                    let nid: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                    tx.execute(
                        "INSERT INTO arcs(id, lineage_id, story_id, tier, start_seq, end_seq, start_date, end_date, title, status, pinned, user_override, suppressed, created_at, updated_at)
                         SELECT ?1, lineage_id, ?2, tier, start_seq, end_seq, start_date, end_date, title, status, pinned, user_override, suppressed, created_at, updated_at
                         FROM arcs WHERE id = ?3",
                        params![nid, child, old_arc_id],
                    )?;
                    arc_map.insert(old_arc_id.clone(), nid.clone());
                    nid
                };

                let new_bid: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                tx.execute(
                    "INSERT INTO arc_blocks(id, lineage_id, arc_id, story_id, witness_key, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at)
                     SELECT ?1, lineage_id, ?2, ?3, witness_key, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at
                     FROM arc_blocks WHERE id = ?4",
                    params![new_bid, new_arc_id, child, old_bid],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO arc_block_witnesses(block_id, person_id)
                     SELECT ?1, person_id FROM arc_block_witnesses WHERE block_id = ?2",
                    params![new_bid, old_bid],
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
                     SELECT 'arc_block', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'arc_block' AND memory_id = ?3",
                    params![new_bid, child, old_bid],
                )?;
                block_map.insert(old_bid.clone(), new_bid);
            }

            // Remap memory_edges for every cloned arc_block so child's hierarchy graph stays completely self-consistent.
            for (old_bid, new_bid) in &block_map {
                let edges: Vec<(String, String)> = {
                    let mut stmt = tx.prepare("SELECT parent_kind, parent_id FROM memory_edges WHERE child_kind = 'arc_block' AND child_id = ?1")?;
                    let rows = stmt
                        .query_map([old_bid], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    rows
                };
                for (p_kind, p_id) in edges {
                    let mapped_parent = if p_kind == "episode" {
                        ep_map.get(&p_id).cloned().unwrap_or(p_id)
                    } else if p_kind == "arc_block" {
                        block_map.get(&p_id).cloned().unwrap_or(p_id)
                    } else {
                        p_id
                    };
                    tx.execute(
                        "INSERT OR IGNORE INTO memory_edges(parent_kind, parent_id, child_kind, child_id, story_id)
                         VALUES (?1, ?2, 'arc_block', ?3, ?4)",
                        params![p_kind, mapped_parent, new_bid, child],
                    )?;
                }
            }

            // 3. Clone world_facts (INSERT OR IGNORE preserves any child-local override on the same (kind, fact_key))
            for old_fid in &fact_ids {
                let new_fid: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO world_facts(id, story_id, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed, created_at, updated_at)
                     SELECT ?1, ?2, kind, fact_key, title, status, detail, origin_seq, story_date, volatile, pinned, user_override, suppressed, created_at, updated_at
                     FROM world_facts WHERE id = ?3",
                    params![new_fid, child, old_fid],
                )?;
                if inserted > 0 {
                    tx.execute(
                        "INSERT OR IGNORE INTO world_fact_witnesses(fact_id, person_id)
                         SELECT ?1, person_id FROM world_fact_witnesses WHERE fact_id = ?2",
                        params![new_fid, old_fid],
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
                         SELECT 'world_fact', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'world_fact' AND memory_id = ?3",
                        params![new_fid, child, old_fid],
                    )?;
                }
            }

            // 4. Clone character_memories (INSERT OR IGNORE preserves any child-local override on the same (owner_id, topic_key))
            for old_mid in &char_mem_ids {
                let new_mid: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO character_memories(id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed, created_at, updated_at)
                     SELECT ?1, ?2, owner_id, topic_key, summary, emotion, tension, origin_seq, story_date, is_private, status, pinned, user_override, suppressed, created_at, updated_at
                     FROM character_memories WHERE id = ?3",
                    params![new_mid, child, old_mid],
                )?;
                if inserted > 0 {
                    tx.execute(
                        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
                         SELECT 'character_memory', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'character_memory' AND memory_id = ?3",
                        params![new_mid, child, old_mid],
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{message, store};

    #[test]
    fn s7a_tier2_and_tier3_compression_preserves_strict_witness_isolation() -> Result<()> {
        let mut db = store()?;
        db.add_person("yuna", "character", "Yuna")?;
        db.add_person("minji", "character", "Minji")?;

        let s1 = db.append("root", message("Secret Busan trip plan with Yuna", &["a", "yuna"]))?;
        let s2 = db.append("root", message("Quiet cafe visit with Minji", &["a", "minji"]))?;
        let s3 = db.append("root", message("Dinner all together", &["a", "yuna", "minji"]))?;

        let ep_yuna = db.record_episode(
            "root",
            s1,
            s1,
            "2026-12-01",
            "Secret Busan Trip",
            "User and Yuna planned a secret Busan trip.",
            &[],
            &["a", "yuna"],
            "h1",
            false,
        )?;
        let ep_minji = db.record_episode(
            "root",
            s2,
            s2,
            "2026-12-02",
            "Cafe Visit",
            "User and Minji visited a cozy cafe.",
            &[],
            &["a", "minji"],
            "h2",
            false,
        )?;
        let ep_all = db.record_episode(
            "root",
            s3,
            s3,
            "2026-12-03",
            "Group Dinner",
            "User, Yuna, and Minji had dinner together.",
            &[],
            &["a", "yuna", "minji"],
            "h3",
            false,
        )?;

        // Grouping never mixes different witness sets.
        let groups = db.episodes_grouped_by_witness("root", s1, s3)?;
        assert_eq!(groups.len(), 3);

        // Record ONE Tier 2 Arc containing 3 witness-isolated blocks.
        let arc = db.record_arc(
            "root",
            2,
            s1,
            s3,
            "2026-12-01",
            "2026-12-03",
            "December Week 1",
            &[
                NewArcBlock {
                    witnesses: &["a", "yuna"],
                    summary: "Arc(Yuna): Secret Busan trip planned.",
                    quotes: &[],
                    source_hash: "a1",
                    source_edges: &[("episode", &ep_yuna.id)],
                    event_seqs: &[s1],
                },
                NewArcBlock {
                    witnesses: &["a", "minji"],
                    summary: "Arc(Minji): Cozy cafe visit.",
                    quotes: &[],
                    source_hash: "a2",
                    source_edges: &[("episode", &ep_minji.id)],
                    event_seqs: &[s2],
                },
                NewArcBlock {
                    witnesses: &["a", "yuna", "minji"],
                    summary: "Arc(All): Dinner together.",
                    quotes: &[],
                    source_hash: "a3",
                    source_edges: &[("episode", &ep_all.id)],
                    event_seqs: &[s3],
                },
            ],
            false,
        )?;

        // Record ONE Tier 3 Chronicle referencing each Tier 2 block separately by witness scope.
        let b_yuna = arc.blocks.iter().find(|b| b.witness_key == "a,yuna").unwrap();
        let b_minji = arc.blocks.iter().find(|b| b.witness_key == "a,minji").unwrap();
        let b_all = arc.blocks.iter().find(|b| b.witness_key == "a,minji,yuna").unwrap();
        db.record_arc(
            "root",
            3,
            s1,
            s3,
            "2026-12-01",
            "2026-12-03",
            "December Chronicle",
            &[
                NewArcBlock {
                    witnesses: &["a", "yuna"],
                    summary: "Chronicle(Yuna): Secret Busan trip chronicle.",
                    quotes: &[],
                    source_hash: "c1",
                    source_edges: &[("arc_block", &b_yuna.id)],
                    event_seqs: &[s1],
                },
                NewArcBlock {
                    witnesses: &["a", "minji"],
                    summary: "Chronicle(Minji): Cafe chronicle.",
                    quotes: &[],
                    source_hash: "c2",
                    source_edges: &[("arc_block", &b_minji.id)],
                    event_seqs: &[s2],
                },
                NewArcBlock {
                    witnesses: &["a", "yuna", "minji"],
                    summary: "Chronicle(All): Dinner chronicle.",
                    quotes: &[],
                    source_hash: "c3",
                    source_edges: &[("arc_block", &b_all.id)],
                    event_seqs: &[s3],
                },
            ],
            false,
        )?;

        // Minji's effective history uses Tier 3 Chronicle blocks ONLY for Minji's scopes — ZERO leak of Busan trip!
        let minji_hist = db.effective_story_history("root", &["a", "minji"], None)?;
        assert_eq!(minji_hist.len(), 2);
        assert!(minji_hist.iter().all(|h| h.tier == 3));
        assert!(minji_hist.iter().any(|h| h.summary.contains("Cafe chronicle")));
        assert!(minji_hist.iter().any(|h| h.summary.contains("Dinner chronicle")));
        assert!(minji_hist.iter().all(|h| !h.summary.contains("Busan")));

        // Yuna's effective history sees Busan + Dinner, ZERO leak of Minji's cafe!
        let yuna_hist = db.effective_story_history("root", &["a", "yuna"], None)?;
        assert_eq!(yuna_hist.len(), 2);
        assert!(yuna_hist.iter().any(|h| h.summary.contains("Busan")));
        assert!(yuna_hist.iter().all(|h| !h.summary.contains("Cafe")));

        // Group view [a, yuna, minji] sees ONLY Dinner chronicle — neither private secret leaks!
        let group_hist = db.effective_story_history("root", &["a", "yuna", "minji"], None)?;
        assert_eq!(group_hist.len(), 1);
        assert!(group_hist[0].summary.contains("Dinner chronicle"));
        assert!(!group_hist[0].summary.contains("Busan") && !group_hist[0].summary.contains("Cafe"));
        Ok(())
    }

    #[test]
    fn s7b_editing_original_event_cascades_stale_tier1_to_tier3_and_falls_back_to_valid_lower_tiers() -> Result<()> {
        let mut db = store()?;
        let s1 = db.append("root", message("Day 1 bookstore meeting", &["a", "b"]))?;
        let s2 = db.append("root", message("Day 2 coffee chat", &["a", "b"]))?;
        let s3 = db.append("root", message("Day 3 park walk", &["a", "b"]))?;

        let ep1 = db.record_episode("root", s1, s1, "2026-12-01", "Ep1", "Bookstore meeting.", &[], &["a", "b"], "e1", false)?;
        let ep2 = db.record_episode("root", s2, s2, "2026-12-02", "Ep2", "Coffee chat.", &[], &["a", "b"], "e2", false)?;
        let ep3 = db.record_episode("root", s3, s3, "2026-12-03", "Ep3", "Park walk.", &[], &["a", "b"], "e3", false)?;

        // Arc 1 covers Ep1 + Ep2; Arc 2 covers Ep3.
        let arc1 = db.record_arc(
            "root",
            2,
            s1,
            s2,
            "2026-12-01",
            "2026-12-02",
            "Arc 1",
            &[NewArcBlock {
                witnesses: &["a", "b"],
                summary: "Arc1: Bookstore & coffee.",
                quotes: &[],
                source_hash: "a1",
                source_edges: &[("episode", &ep1.id), ("episode", &ep2.id)],
                event_seqs: &[s1, s2],
            }],
            false,
        )?;
        let arc2 = db.record_arc(
            "root",
            2,
            s3,
            s3,
            "2026-12-03",
            "2026-12-03",
            "Arc 2",
            &[NewArcBlock {
                witnesses: &["a", "b"],
                summary: "Arc2: Park walk.",
                quotes: &[],
                source_hash: "a2",
                source_edges: &[("episode", &ep3.id)],
                event_seqs: &[s3],
            }],
            false,
        )?;

        // Chronicle covers Arc1 + Arc2.
        let chron = db.record_arc(
            "root",
            3,
            s1,
            s3,
            "2026-12-01",
            "2026-12-03",
            "Full Chronicle",
            &[NewArcBlock {
                witnesses: &["a", "b"],
                summary: "Chronicle: Bookstore, coffee, park.",
                quotes: &[],
                source_hash: "c1",
                source_edges: &[("arc_block", &arc1.blocks[0].id), ("arc_block", &arc2.blocks[0].id)],
                event_seqs: &[],
            }],
            false,
        )?;

        // Before edit: effective history is simply the 1 active Tier 3 Chronicle block.
        let before = db.effective_story_history("root", &["a", "b"], None)?;
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].tier, 3);

        // Edit seq #1: cascades stale to Ep1 -> Arc1 -> Chronicle! Ep2 and Arc2 remain ACTIVE!
        db.edit("root", s1, "Day 1 library meeting instead")?;

        let ep1_status: String = db.0.query_row("SELECT status FROM episodes WHERE id = ?1", [&ep1.id], |r| r.get(0))?;
        let ep2_status: String = db.0.query_row("SELECT status FROM episodes WHERE id = ?1", [&ep2.id], |r| r.get(0))?;
        let a1_status: String =
            db.0.query_row("SELECT status FROM arc_blocks WHERE id = ?1", [&arc1.blocks[0].id], |r| r.get(0))?;
        let a2_status: String =
            db.0.query_row("SELECT status FROM arc_blocks WHERE id = ?1", [&arc2.blocks[0].id], |r| r.get(0))?;
        let ch_status: String =
            db.0.query_row("SELECT status FROM arc_blocks WHERE id = ?1", [&chron.blocks[0].id], |r| r.get(0))?;
        assert_eq!(ep1_status, "stale");
        assert_eq!(a1_status, "stale");
        assert_eq!(ch_status, "stale");
        assert_eq!(ep2_status, "active");
        assert_eq!(a2_status, "active");

        // Automatic fallback without any AI call: Chronicle is skipped, Arc2 (Tier 2) + Ep2 (Tier 1) are returned!
        let after = db.effective_story_history("root", &["a", "b"], None)?;
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].tier, 1);
        assert_eq!(after[0].summary, "Coffee chat.");
        assert_eq!(after[1].tier, 2);
        assert_eq!(after[1].summary, "Arc2: Park walk.");

        // User-overridden block is protected from cascade invalidation!
        db.edit_arc_block(&arc2.blocks[0].id, "User pinned park memory")?;
        db.edit("root", s3, "Edited day 3")?;
        let a2_after: String =
            db.0.query_row("SELECT status FROM arc_blocks WHERE id = ?1", [&arc2.blocks[0].id], |r| r.get(0))?;
        assert_eq!(a2_after, "active", "user_override block must NOT be marked stale");

        // Editing a previously-stale block reactivates both the block and its parent arc container.
        db.edit_arc_block(&arc1.blocks[0].id, "User restored Arc1 summary")?;
        let active_t2 = db.list_arcs("root", Some(2), Some(&["a", "b"]), false)?;
        assert!(active_t2.iter().any(|a| a.id == arc1.id), "reactivated arc1 must be visible");

        // Purging a story with arcs/arc_blocks/memory_edges leaves zero FK violations.
        let trash = db.trash_story("root")?;
        db.purge(&trash.id)?;
        let fk_issues: i64 = db.0.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))?;
        assert_eq!(fk_issues, 0);
        Ok(())
    }
}
