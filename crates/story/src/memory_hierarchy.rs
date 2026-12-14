use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::{
    memory_v2::{cow_prepare_local, lineage_ids, resolve_winner_by_id},
    Error, Result, Store,
};

pub const TIER2_MIN_EPISODES: usize = 5;
pub const TIER2_MIN_DAYS: i64 = 7;
pub const TIER3_MIN_ARCS: usize = 4;

/// `(id, story_id, arc_lineage_id, end_seq, status, suppressed, user_override)` of a winning arc block.
type WinBlock = (String, String, String, i64, String, bool, bool);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ArcBlock {
    pub id: String,
    pub lineage_id: String,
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
    pub lineage_id: String,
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

fn episode_lineage_id(conn: &Connection, ep_id: &str) -> Result<String> {
    Ok(conn
        .query_row("SELECT lineage_id FROM episodes WHERE id = ?1", [ep_id], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| ep_id.to_owned()))
}

fn arc_block_lineage_id(conn: &Connection, block_id: &str) -> Result<String> {
    Ok(conn
        .query_row("SELECT lineage_id FROM arc_blocks WHERE id = ?1", [block_id], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| block_id.to_owned()))
}

pub(crate) fn clone_arc_to(tx: &Transaction<'_>, src_arc_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM arcs d
             JOIN arcs s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.lineage_id = s.lineage_id",
            params![src_arc_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let new_id: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO arcs(id, lineage_id, story_id, tier, start_seq, end_seq, start_date, end_date, title, status, pinned, user_override, suppressed, created_at, updated_at)
         SELECT ?1, lineage_id, ?2, tier, start_seq, end_seq, start_date, end_date, title, status, pinned, user_override, suppressed, created_at, updated_at
         FROM arcs WHERE id = ?3",
        params![new_id, dst_story, src_arc_id],
    )?;
    Ok(new_id)
}

pub(crate) fn clone_arc_block_to(tx: &Transaction<'_>, src_block_id: &str, dst_story: &str) -> Result<String> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT d.id FROM arc_blocks d
             JOIN arc_blocks s ON s.id = ?1
             WHERE d.story_id = ?2 AND d.lineage_id = s.lineage_id",
            params![src_block_id, dst_story],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }

    let (src_arc_id, arc_lineage_id): (String, String) = tx.query_row(
        "SELECT b.arc_id, a.lineage_id FROM arc_blocks b JOIN arcs a ON a.id = b.arc_id WHERE b.id = ?1",
        [src_block_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    // Resolve the parent arc container in `dst_story` (preferring `dst_story`'s current effective winning arc).
    let dst_arc_id: String = if let Some(existing_arc) = tx
        .query_row(
            "SELECT id FROM arcs WHERE story_id = ?1 AND lineage_id = ?2",
            params![dst_story, arc_lineage_id],
            |r| r.get(0),
        )
        .optional()?
    {
        existing_arc
    } else {
        let mut winning_arc_id = src_arc_id;
        for (anc_id, upto) in lineage_ids(tx, dst_story)? {
            if let Some(found) = tx
                .query_row(
                    "SELECT id FROM arcs WHERE story_id = ?1 AND lineage_id = ?2 AND end_seq <= ?3",
                    params![anc_id, arc_lineage_id, upto],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                winning_arc_id = found;
                break;
            }
        }
        clone_arc_to(tx, &winning_arc_id, dst_story)?
    };

    let new_bid: String = tx.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO arc_blocks(id, lineage_id, arc_id, story_id, witness_key, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at)
         SELECT ?1, lineage_id, ?2, ?3, witness_key, summary, quotes_json, status, pinned, user_override, suppressed, source_hash, created_at, updated_at
         FROM arc_blocks WHERE id = ?4",
        params![new_bid, dst_arc_id, dst_story, src_block_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO arc_block_witnesses(block_id, person_id)
         SELECT ?1, person_id FROM arc_block_witnesses WHERE block_id = ?2",
        params![new_bid, src_block_id],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO memory_sources(memory_kind, memory_id, story_id, event_seq)
         SELECT 'arc_block', ?1, ?2, event_seq FROM memory_sources WHERE memory_kind = 'arc_block' AND memory_id = ?3",
        params![new_bid, dst_story, src_block_id],
    )?;

    let edges: Vec<(String, String)> = {
        let mut stmt = tx.prepare("SELECT parent_kind, parent_id FROM memory_edges WHERE child_kind = 'arc_block' AND child_id = ?1")?;
        let rows = stmt
            .query_map([src_block_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows
    };
    for (p_kind, p_id) in edges {
        let mapped_parent = if p_kind == "episode" {
            let p_lin = episode_lineage_id(tx, &p_id)?;
            tx.query_row(
                "SELECT id FROM episodes WHERE story_id = ?1 AND lineage_id = ?2",
                params![dst_story, p_lin],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or(p_id)
        } else if p_kind == "arc_block" {
            let p_lin = arc_block_lineage_id(tx, &p_id)?;
            tx.query_row(
                "SELECT id FROM arc_blocks WHERE story_id = ?1 AND lineage_id = ?2",
                params![dst_story, p_lin],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .unwrap_or(p_id)
        } else {
            p_id
        };
        tx.execute(
            "INSERT OR IGNORE INTO memory_edges(parent_kind, parent_id, child_kind, child_id, story_id)
             VALUES (?1, ?2, 'arc_block', ?3, ?4)",
            params![p_kind, mapped_parent, new_bid, dst_story],
        )?;
    }
    Ok(new_bid)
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
                lineage_id: block_id.clone(),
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
            lineage_id: arc_id.clone(),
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

    /// Lists arcs (Tier 2 and/or Tier 3) across the branch lineage using min-depth winner resolution
    /// by `lineage_id` BEFORE applying `suppressed` / `status` filters.
    /// When `viewers` is `Some(vs)`, only includes blocks where EVERY viewer in `vs` is a witness.
    pub fn list_arcs(&self, story_id: &str, tier: Option<u8>, viewers: Option<&[&str]>, include_stale: bool) -> Result<Vec<MemoryArc>> {
        let lineage = lineage_ids(&self.0, story_id)?;
        let mut winning_arcs: BTreeMap<String, MemoryArc> = BTreeMap::new();
        let mut winning_blocks: BTreeMap<String, (String, ArcBlock)> = BTreeMap::new();

        for (anc_id, upto) in lineage {
            let mut stmt = self.0.prepare(
                "SELECT id, lineage_id, story_id, tier, start_seq, end_seq, start_date, end_date, title, status, pinned, user_override, suppressed
                 FROM arcs
                 WHERE story_id = ?1 AND end_seq <= ?2
                   AND (?3 IS NULL OR tier = ?3)
                 ORDER BY tier DESC, start_seq ASC",
            )?;
            let rows = stmt
                .query_map(params![anc_id, upto, tier.map(i64::from)], |r| {
                    Ok(MemoryArc {
                        id: r.get(0)?,
                        lineage_id: r.get(1)?,
                        story_id: r.get(2)?,
                        tier: r.get::<_, i64>(3)? as u8,
                        start_seq: r.get(4)?,
                        end_seq: r.get(5)?,
                        start_date: r.get(6)?,
                        end_date: r.get(7)?,
                        title: r.get(8)?,
                        status: r.get(9)?,
                        pinned: r.get::<_, i64>(10)? != 0,
                        user_override: r.get::<_, i64>(11)? != 0,
                        suppressed: r.get::<_, i64>(12)? != 0,
                        blocks: Vec::new(),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for arc in rows {
                winning_arcs.entry(arc.lineage_id.clone()).or_insert(arc);
            }

            let mut b_stmt = self.0.prepare(
                "SELECT b.id, b.lineage_id, b.arc_id, b.story_id, a.lineage_id, a.tier, a.start_seq, a.end_seq,
                        a.start_date, a.end_date, a.title, b.witness_key, b.summary, b.quotes_json,
                        b.status, b.pinned, b.user_override, b.suppressed, b.source_hash
                 FROM arc_blocks b
                 JOIN arcs a ON a.id = b.arc_id
                 WHERE b.story_id = ?1 AND a.end_seq <= ?2
                   AND (?3 IS NULL OR a.tier = ?3)
                 ORDER BY b.witness_key ASC",
            )?;
            let raw_blocks = b_stmt
                .query_map(params![anc_id, upto, tier.map(i64::from)], |r| {
                    let q_raw: String = r.get(13)?;
                    let quotes: Vec<String> = serde_json::from_str(&q_raw).unwrap_or_default();
                    let arc_lin: String = r.get(4)?;
                    Ok((
                        arc_lin,
                        ArcBlock {
                            id: r.get(0)?,
                            lineage_id: r.get(1)?,
                            arc_id: r.get(2)?,
                            story_id: r.get(3)?,
                            tier: r.get::<_, i64>(5)? as u8,
                            start_seq: r.get(6)?,
                            end_seq: r.get(7)?,
                            start_date: r.get(8)?,
                            end_date: r.get(9)?,
                            arc_title: r.get(10)?,
                            witness_key: r.get(11)?,
                            witnesses: Vec::new(),
                            summary: r.get(12)?,
                            quotes,
                            status: r.get(14)?,
                            pinned: r.get::<_, i64>(15)? != 0,
                            user_override: r.get::<_, i64>(16)? != 0,
                            suppressed: r.get::<_, i64>(17)? != 0,
                            source_hash: r.get(18)?,
                        },
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (arc_lin, blk) in raw_blocks {
                winning_blocks.entry(blk.lineage_id.clone()).or_insert((arc_lin, blk));
            }
        }

        // Attach surviving winning blocks to their winning parent arc by `arc.lineage_id`.
        let mut blocks_by_arc: HashMap<String, Vec<ArcBlock>> = HashMap::new();
        for (arc_lin, mut blk) in winning_blocks.into_values() {
            if blk.suppressed || (!include_stale && blk.status != "active") {
                continue;
            }
            let mut w_stmt = self
                .0
                .prepare("SELECT person_id FROM arc_block_witnesses WHERE block_id = ?1 ORDER BY person_id")?;
            blk.witnesses = w_stmt.query_map([&blk.id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            if let Some(req_viewers) = viewers {
                if req_viewers.is_empty() || !req_viewers.iter().all(|v| blk.witnesses.iter().any(|w| w == v)) {
                    continue;
                }
            }
            blocks_by_arc.entry(arc_lin).or_default().push(blk);
        }

        let mut arcs_out = Vec::new();
        for mut arc in winning_arcs.into_values() {
            if arc.suppressed || (!include_stale && arc.status != "active") {
                continue;
            }
            if let Some(mut blks) = blocks_by_arc.remove(&arc.lineage_id) {
                for blk in &mut blks {
                    blk.tier = arc.tier;
                    blk.start_seq = arc.start_seq;
                    blk.end_seq = arc.end_seq;
                    blk.start_date.clone_from(&arc.start_date);
                    blk.end_date.clone_from(&arc.end_date);
                    blk.arc_title.clone_from(&arc.title);
                }
                blks.sort_by(|a, b| a.witness_key.cmp(&b.witness_key));
                arc.blocks = blks;
            }
            if viewers.is_none() || !arc.blocks.is_empty() {
                arcs_out.push(arc);
            }
        }
        arcs_out.sort_by_key(|a| (std::cmp::Reverse(a.tier), a.start_seq, a.end_seq));
        Ok(arcs_out)
    }

    /// Updates a user-edited arc block summary in `story_id` using CoW isolation and sets `user_override = 1`
    /// (protecting it from stale cascade). Also re-activates the parent `arcs` container in `story_id` if stale.
    pub fn edit_arc_block(&mut self, story_id: &str, block_id: &str, summary: &str) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (w_id, w_story, eff_seq) = resolve_winner_by_id(&tx, story_id, "arc_blocks", block_id)?;
        let local_block_id = cow_prepare_local(&tx, story_id, "arc_blocks", &w_id, &w_story, eff_seq)?;
        let changed = tx.execute(
            "UPDATE arc_blocks SET summary = ?1, status = 'active', user_override = 1, updated_at = unixepoch() WHERE id = ?2",
            params![summary, local_block_id],
        )?;
        if changed == 0 {
            return Err(Error::MissingEvent);
        }
        let local_arc_id: String = tx.query_row("SELECT arc_id FROM arc_blocks WHERE id = ?1", [&local_block_id], |r| r.get(0))?;
        let (arc_w_id, arc_w_story, arc_eff_seq) = resolve_winner_by_id(&tx, story_id, "arcs", &local_arc_id)?;
        let arc_status: String = tx.query_row("SELECT status FROM arcs WHERE id = ?1", [&arc_w_id], |r| r.get(0))?;
        if arc_status != "active" {
            let local_arc = cow_prepare_local(&tx, story_id, "arcs", &arc_w_id, &arc_w_story, arc_eff_seq)?;
            tx.execute("UPDATE arcs SET status = 'active', updated_at = unixepoch() WHERE id = ?1", [&local_arc])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// S7-B + S10-A4: CoW cascade-invalidates Tier 1 -> Tier 2 -> Tier 3 blocks across `lineage_ids(branch)`
    /// derived from `seq` inside the same write transaction. Protects direct child branches BEFORE shadowing/mutating
    /// `branch`. Never touches `user_override = 1` blocks and never triggers AI calls.
    pub(crate) fn cascade_invalidate_hierarchy(tx: &Transaction<'_>, branch: &str, seq: i64, stale_episode_lineages: &[String]) -> Result<()> {
        let lineage = lineage_ids(tx, branch)?;

        // 1. Collect all effective winning arcs and arc_blocks across `lineage_ids(branch)`.
        // Arc info: (id, story_id, end_seq, status, suppressed, user_override)
        let mut winning_arcs: BTreeMap<String, (String, String, i64, String, bool, bool)> = BTreeMap::new();
        // Block info: (id, story_id, arc_lineage_id, end_seq, status, suppressed, user_override)
        let mut winning_blocks: BTreeMap<String, WinBlock> = BTreeMap::new();

        for (anc_id, upto) in &lineage {
            let mut a_stmt = tx.prepare(
                "SELECT id, lineage_id, story_id, end_seq, status, suppressed, user_override
                 FROM arcs WHERE story_id = ?1 AND end_seq <= ?2",
            )?;
            let a_rows = a_stmt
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
            for (id, lin, st, end_seq, status, suppressed, user_override) in a_rows {
                winning_arcs.entry(lin).or_insert((id, st, end_seq, status, suppressed, user_override));
            }

            let mut b_stmt = tx.prepare(
                "SELECT b.id, b.lineage_id, b.story_id, a.lineage_id, a.end_seq, b.status, b.suppressed, b.user_override
                 FROM arc_blocks b
                 JOIN arcs a ON a.id = b.arc_id
                 WHERE b.story_id = ?1 AND a.end_seq <= ?2",
            )?;
            let b_rows = b_stmt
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
            for (id, lin, st, arc_lin, end_seq, status, suppressed, user_override) in b_rows {
                winning_blocks
                    .entry(lin)
                    .or_insert((id, st, arc_lin, end_seq, status, suppressed, user_override));
            }
        }

        // 2. Build lineage-indexed dependency graph: (parent_kind, parent_lineage_id) -> [child_block_lineage_id].
        let mut dependents: HashMap<(String, String), Vec<String>> = HashMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();

        for (blk_lin, (blk_id, _, _, _, _, _, _)) in &winning_blocks {
            let direct_source: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM memory_sources WHERE memory_kind = 'arc_block' AND memory_id = ?1 AND event_seq = ?2)",
                params![blk_id, seq],
                |r| r.get(0),
            )?;
            if direct_source {
                queue.push_back(blk_lin.clone());
            }

            let edges: Vec<(String, String)> = {
                let mut e_stmt = tx.prepare("SELECT parent_kind, parent_id FROM memory_edges WHERE child_kind = 'arc_block' AND child_id = ?1")?;
                let rows = e_stmt
                    .query_map([blk_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                rows
            };
            for (p_kind, p_id) in edges {
                let p_lin = if p_kind == "episode" {
                    episode_lineage_id(tx, &p_id)?
                } else if p_kind == "arc_block" {
                    arc_block_lineage_id(tx, &p_id)?
                } else {
                    p_id
                };
                dependents.entry((p_kind, p_lin)).or_default().push(blk_lin.clone());
            }
        }

        for ep_lin in stale_episode_lineages {
            if let Some(children) = dependents.get(&("episode".into(), ep_lin.clone())) {
                for c in children {
                    queue.push_back(c.clone());
                }
            }
        }

        // 3. BFS walk (Tier 2 -> Tier 3) with CoW child protection and branch shadowing.
        let mut visited: BTreeSet<String> = BTreeSet::new();
        let mut affected_arcs: BTreeSet<String> = BTreeSet::new();
        let mut newly_stale_blocks: BTreeSet<String> = BTreeSet::new();

        while let Some(blk_lin) = queue.pop_front() {
            if !visited.insert(blk_lin.clone()) {
                continue;
            }
            if let Some((blk_id, blk_story, arc_lin, end_seq, status, suppressed, user_override)) = winning_blocks.get(&blk_lin) {
                if status == "active" && !*suppressed && !*user_override {
                    let local_bid = cow_prepare_local(tx, branch, "arc_blocks", blk_id, blk_story, *end_seq)?;
                    tx.execute(
                        "UPDATE arc_blocks SET status = 'stale', updated_at = unixepoch()
                         WHERE id = ?1 AND user_override = 0",
                        [&local_bid],
                    )?;
                    newly_stale_blocks.insert(blk_lin.clone());
                    affected_arcs.insert(arc_lin.clone());
                }
            }
            if let Some(next_children) = dependents.get(&("arc_block".into(), blk_lin)) {
                for c in next_children {
                    queue.push_back(c.clone());
                }
            }
        }

        // 4. If every remaining non-suppressed winning block inside an affected arc is now stale, shadow/mark the arc stale too.
        for arc_lin in affected_arcs {
            let active_remaining = winning_blocks
                .iter()
                .filter(|(blk_lin, (_, _, b_arc_lin, _, status, suppressed, _))| {
                    b_arc_lin == &arc_lin && !*suppressed && status == "active" && !newly_stale_blocks.contains(*blk_lin)
                })
                .count();
            if active_remaining == 0 {
                if let Some((arc_id, arc_story, end_seq, status, suppressed, user_override)) = winning_arcs.get(&arc_lin) {
                    if status == "active" && !*suppressed && !*user_override {
                        let local_aid = cow_prepare_local(tx, branch, "arcs", arc_id, arc_story, *end_seq)?;
                        tx.execute(
                            "UPDATE arcs SET status = 'stale', updated_at = unixepoch()
                             WHERE id = ?1 AND user_override = 0",
                            [&local_aid],
                        )?;
                    }
                }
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
                // Mark every Tier 2 block (and transitively its Tier 1 episodes) covered by this active Tier 3 block using `lineage_id`.
                let t2_parents = self.edge_parents("arc_block", &blk.id)?;
                for (p_kind, p_id) in t2_parents {
                    if p_kind == "arc_block" {
                        covered_tier2_blocks.insert(arc_block_lineage_id(&self.0, &p_id)?);
                        for (ep_kind, ep_id) in self.edge_parents("arc_block", &p_id)? {
                            if ep_kind == "episode" {
                                covered_episodes.insert(episode_lineage_id(&self.0, &ep_id)?);
                            }
                        }
                    } else if p_kind == "episode" {
                        covered_episodes.insert(episode_lineage_id(&self.0, &p_id)?);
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

        // 2. Active Tier 2 Arc blocks not already covered by an active Tier 3 block (matched by `lineage_id`).
        let tier2_arcs = self.list_arcs(story_id, Some(2), Some(viewers), false)?;
        for arc in tier2_arcs {
            if exclude_from_seq.is_some_and(|cut| arc.start_seq >= cut) {
                continue;
            }
            for blk in arc.blocks {
                if covered_tier2_blocks.contains(&blk.lineage_id) {
                    continue;
                }
                let date_label = if blk.start_date == blk.end_date {
                    blk.start_date.clone()
                } else {
                    format!("{}~{}", blk.start_date, blk.end_date)
                };
                for (ep_kind, ep_id) in self.edge_parents("arc_block", &blk.id)? {
                    if ep_kind == "episode" {
                        covered_episodes.insert(episode_lineage_id(&self.0, &ep_id)?);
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

        // 3. Active Tier 1 Episodes not covered by any active Tier 2 or Tier 3 block (matched by `lineage_id`).
        let episodes = self.list_episodes(story_id, Some(viewers))?;
        for ep in episodes {
            if exclude_from_seq.is_some_and(|cut| ep.start_seq >= cut) {
                continue;
            }
            if covered_episodes.contains(&ep.lineage_id) {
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
        db.edit_arc_block("root", &arc2.blocks[0].id, "User pinned park memory")?;
        db.edit("root", s3, "Edited day 3")?;
        let a2_after: String =
            db.0.query_row("SELECT status FROM arc_blocks WHERE id = ?1", [&arc2.blocks[0].id], |r| r.get(0))?;
        assert_eq!(a2_after, "active", "user_override block must NOT be marked stale");

        // Editing a previously-stale block reactivates both the block and its parent arc container.
        db.edit_arc_block("root", &arc1.blocks[0].id, "User restored Arc1 summary")?;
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
