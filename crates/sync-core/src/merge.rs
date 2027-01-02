//! Wire snapshots and transaction-local conflict resolution. All SQLite access
//! uses the caller's transaction, including ancestry seeding on first export.
use crate::{invalid, sha, Result, TOO_LARGE};
use memory_core::MemoryMutationHook as Hook;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::OnceLock,
};
use story_core::{
    self as sc, bump_revision, now_ms, sync_logical_identity as identity, winner,
    EventMutationHook, EventRecord, MutationContext, MAX_FORK_CHAIN_DEPTH,
};
mod entities;
mod events;
mod history;
#[cfg(test)]
mod limits;
mod memories;
pub mod pieces;
mod relocate;
mod scripts;
use entities::{Entity, Story};
use history::Event;

#[derive(Default, Debug)]
pub struct Stats {
    pub events: u32,
    pub forks: u32,
    pub conflicts: u32,
    pub routes: HashMap<(String, i64), String>,
}
/// Far beyond what a person writes. Keeps a broken device from filling this one.
const MAX_EVENTS: usize = 2_000_000;
const MAX_BYTES: u64 = 4 * 1024 * 1024 * 1024 - 1;
#[derive(Default)]
pub struct Quota {
    events: usize,
    bytes: u64,
}
impl Quota {
    fn charge(&mut self, ev: &Event) -> Result<()> {
        self.events = self
            .events
            .checked_add(1)
            .filter(|v| *v <= MAX_EVENTS)
            .ok_or(TOO_LARGE)?;
        for text in [&ev.row.body, &ev.row.meta_json]
            .into_iter()
            .chain(ev.swipes.iter().map(|x| &x.1))
        {
            self.bytes = self
                .bytes
                .checked_add(text.len() as u64)
                .filter(|v| *v <= MAX_BYTES)
                .ok_or(TOO_LARGE)?;
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Default)]
struct Index {
    positions: HashMap<String, BTreeMap<i64, usize>>,
    stories: HashMap<String, usize>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Domain {
    people: Vec<Entity>,
    library_items: Vec<Entity>,
    stories: Vec<Story>,
    events: Vec<Event>,
    read_annotations: Vec<Entity>,
    #[serde(default)]
    blob_visibility: Vec<scripts::BlobGrant>,
    #[serde(default)]
    branch_clock_baselines: Vec<scripts::Baseline>,
    #[serde(skip)]
    index: OnceLock<Index>,
}
impl Domain {
    fn index(&self) -> &Index {
        self.index.get_or_init(|| {
            let mut index = Index::default();
            for (i, s) in self.stories.iter().enumerate() {
                if let Ok(id) = s.id() {
                    index.stories.insert(id.into(), i);
                }
            }
            for (i, e) in self.events.iter().enumerate() {
                index
                    .positions
                    .entry(e.row.story_id.clone())
                    .or_default()
                    .insert(e.row.seq, i);
            }
            index
        })
    }
    fn physical(&self, id: &str, k: i64) -> Option<&Event> {
        self.events.get(*self.index().positions.get(id)?.get(&k)?)
    }
    fn story(&self, id: &str) -> Option<&Story> {
        self.stories.get(*self.index().stories.get(id)?)
    }
    fn resolve_sparse(&self, story: &str, k: i64) -> Option<&Event> {
        let mut id = story;
        for _ in 0..=MAX_FORK_CHAIN_DEPTH {
            if let Some(e) = self.physical(id, k) {
                return Some(e);
            }
            let s = self.story(id)?;
            if k > s.cutoff() {
                return None;
            }
            id = s.parent()?;
        }
        None
    }
    pub fn hash(&self, story: &str, seq: i64) -> Option<&str> {
        self.resolve_sparse(story, seq)
            .map(|e| e.version_hash.as_str())
    }
    /// Everything but the events.
    fn validate_head(&self) -> Result<()> {
        let mut depths = HashMap::new();
        for s in &self.stories {
            let id = s.id()?;
            let mut depth = 0;
            for p in [s.parent(), s.source()].into_iter().flatten() {
                depth = depth.max(1 + *depths.get(p).ok_or_else(invalid)?);
            }
            if depth > MAX_FORK_CHAIN_DEPTH
                || depths.insert(id, depth).is_some()
                || (s.parent().is_some() && s.source().is_some())
                || s.parent().is_some() != (s.cutoff() > 0)
            {
                return Err(invalid());
            }
            s.validate()?;
        }
        for e in self
            .people
            .iter()
            .chain(&self.library_items)
            .chain(&self.read_annotations)
        {
            e.validate()?;
        }
        scripts::validate(self)
    }
    pub fn validate(&self) -> Result<()> {
        self.validate_head()?;
        for s in &self.stories {
            if let Some(parent) = s.parent() {
                let ev = self
                    .resolve_sparse(parent, s.cutoff())
                    .ok_or_else(invalid)?;
                if s.fork_event_uid.as_deref() != Some(ev.logical()) {
                    return Err(invalid());
                }
            }
        }
        let mut previous = None;
        let mut uids = HashSet::new();
        for e in &self.events {
            let r = &e.row;
            let i = *self.index().stories.get(&r.story_id).ok_or_else(invalid)?;
            if r.seq <= 0
                || previous.is_some_and(|prev| prev >= (i, r.seq))
                || !uids.insert(&r.uid)
                || (r.seq > 1 && self.resolve_sparse(&r.story_id, r.seq - 1).is_none())
            {
                return Err(invalid());
            }
            previous = Some((i, r.seq));
            e.validate()?;
        }
        Ok(())
    }
}

pub fn snapshot(tx: &Transaction<'_>) -> Result<Domain> {
    let mut d = entities::snapshot(tx)?;
    scripts::snapshot(tx, &mut d)?;
    let mut st = tx.prepare("SELECT seq FROM event WHERE story_id=? ORDER BY seq")?;
    for s in &d.stories {
        let id = s.id()?;
        for k in st.query_map([id], |r| r.get::<_, i64>(0))? {
            d.events.push(Event::load(tx, id, k?)?);
        }
    }
    d.validate()?;
    Ok(d)
}
pub fn compatible(tx: &Transaction<'_>, story: &str, seq: i64, hash: &str) -> Result<bool> {
    match winner(tx, story, seq) {
        Ok(e) => Ok(!e.purged && sc::current_event_hash(tx, &e.owner_story_id, seq)? == hash),
        Err(sc::StoryCoreError::Domain("EVENT_NOT_FOUND")) => Ok(false),
        Err(e) => Err(e),
    }
}
fn deterministic(prefix: &str, seed: &str, len: usize) -> String {
    format!("{prefix}-{}", &sha(seed.as_bytes())[..len])
}
struct Merge<'a, 'db> {
    tx: &'a Transaction<'db>,
    domain: &'a Domain,
    remote: &'a str,
    run: &'a str,
    quota: &'a mut Quota,
    stats: Stats,
    touched: HashSet<String>,
    /// Branches this merge made, with the story they split from and where.
    splits: Vec<(String, String, i64)>,
}
pub fn apply(
    tx: &Transaction<'_>,
    domain: &Domain,
    remote: &str,
    run: &str,
    quota: &mut Quota,
) -> Result<Stats> {
    domain.validate()?;
    let mut m = Merge {
        tx,
        domain,
        remote,
        run,
        quota,
        stats: Stats::default(),
        touched: HashSet::new(),
        splits: Vec::new(),
    };
    for e in &domain.people {
        m.entity("person", e)?;
    }
    for e in &domain.library_items {
        m.entity("library_items", e)?;
    }
    for s in &domain.stories {
        let id = s.id()?;
        m.story(s)?;
        m.events(s)?;
        sc::scrub_purged_lineage(tx, &Hook, id)?;
        tx.execute("UPDATE story_library_links SET zone1_cutoff_seq=?1 WHERE story_id=?2 AND zone1_cutoff_seq>?1",(sc::tip_seq_including_deleted(tx,id)?,id))?;
        m.touched.insert(id.to_owned());
    }
    for a in &domain.read_annotations {
        m.annotation(a)?;
    }
    m.grants()?;
    for (target, f, _) in m.splits.clone() {
        sc::copy_blob_grants(tx, &target, &f)?;
    }
    m.settle_purged()?;
    m.settle_clocks()?;
    // Two individually valid graphs can exceed the limit when relocation
    // reparents a deep subtree or adds a sibling conflict at the bottom.
    if tx
        .prepare(
            "WITH RECURSIVE ancestry(id,depth) AS (
        SELECT coalesce(parent_id,conflict_source_story_id),1 FROM story
        WHERE parent_id IS NOT NULL OR conflict_source_story_id IS NOT NULL
        UNION ALL SELECT coalesce(s.parent_id,s.conflict_source_story_id),a.depth+1
        FROM story s JOIN ancestry a ON s.id=a.id WHERE a.depth<=?1 AND
        (s.parent_id IS NOT NULL OR s.conflict_source_story_id IS NOT NULL))
        SELECT 1 FROM ancestry WHERE depth>?1",
        )?
        .exists([MAX_FORK_CHAIN_DEPTH as i64])?
    {
        return Err(invalid());
    }
    sc::settle_hosts(tx)?;
    sc::settle_phones(tx)?;
    // Chosen on another device, or one of the two was deleted: there is nothing left to choose.
    tx.execute(
        "UPDATE sync_merge_records SET resolved=1,resolved_at=? WHERE resolved=0 AND EXISTS(
         SELECT 1 FROM story WHERE id IN (story_id,fork_story_id) AND (deleted_at IS NOT NULL OR purged))",
        [now_ms()],
    )?;
    for id in &m.touched {
        sc::recompute_all_watermarks(tx, id)?;
    }
    bump_revision(tx)?;
    sc::bump_visibility_epoch(tx)?;
    if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(invalid());
    }
    Ok(m.stats)
}
impl Merge<'_, '_> {
    fn record(
        &mut self,
        kind: &str,
        story: &str,
        fork: Option<&str>,
        k: Option<i64>,
        uid: &str,
    ) -> Result<()> {
        let id = deterministic(
            "merge",
            &format!("{kind}\0{story}\0{fork:?}\0{k:?}\0{uid}"),
            32,
        );
        let n=self.tx.execute("INSERT OR IGNORE INTO sync_merge_records(id,sync_run_id,kind,story_id,fork_story_id,fork_seq,remote_device_id,event_uid,created_at) VALUES(?,?,?,?,?,?,?,?,?)",params![id,self.run,kind,story,fork,k,self.remote,uid,now_ms()])?;
        self.stats.conflicts += n as u32;
        Ok(())
    }
}
