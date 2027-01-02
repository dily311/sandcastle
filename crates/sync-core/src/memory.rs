//! Takes over what another device, or a backup, remembers. Versions are merged in key groups.
//! Selection is made before inserting a precursor, so an inadmissible winner can never expose one.
use crate::{backup, invalid, merge as sync, sha, Result};
use rusqlite::{
    params, params_from_iter,
    types::{Value as SqlValue, ValueRef},
    Connection, OptionalExtension, Row, Transaction,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use story_core::{bump_revision, now_ms, StoryCoreError};

const BAD: StoryCoreError = StoryCoreError::Domain("BACKUP_INVALID");
/// Everything remembered, parents first.
/// `memory_provenance_seal` and `memory_provenance_deps` are intentionally omitted here
/// (safe-discard policy): synced or merged peer memories without a locally verified
/// provenance chain remain excluded fail-closed by Story Assistant.
pub(crate) const TABLES: &[&str] = &[
    "short_term_notes",
    "episodes",
    "world_facts",
    "character_beliefs",
    "character_memories",
    "arcs",
    "arc_blocks",
    "arc_version_sources",
    "arc_block_memberships",
    "short_term_note_witnesses",
    "episode_witnesses",
    "world_fact_witnesses",
    "arc_block_witnesses",
    "short_term_note_sources",
    "memory_sources",
    "memory_edges",
    "memory_version_edges",
    "memory_auto_origins",
    "memory_invalidations",
    "memory_generation_usages",
    "memory_extraction_spans",
    "memory_extraction_span_events",
    "memory_extraction_span_invalidations",
];

/// Whose memories they are, and what that device calls its revisions.
pub(crate) struct Peer<'a> {
    pub database_id: &'a str,
    pub generation: i64,
    pub device_id: &'a str,
    pub rows: &'a Connection,
    pub domain: &'a sync::Domain,
}

/// The memories of another device, in a database of their own.
pub(crate) struct Memories {
    db: Connection,
    schemas: backup::TableSchemas,
}
impl Memories {
    pub fn new() -> Result<Self> {
        let db = backup::scratch()?;
        // People and entries are not in here.
        db.execute_batch("PRAGMA foreign_keys=OFF; BEGIN")?;
        let schemas = backup::load_schemas(&db)?;
        Ok(Self { db, schemas })
    }
    pub fn add(&self, table: &str, fields: Vec<Value>) -> Result<()> {
        if !TABLES.contains(&table) {
            return Err(invalid());
        }
        backup::insert_row(&self.db, &self.schemas, table, fields).map_err(|_| invalid())
    }
    pub fn story(&self, id: &str, fork: Option<(&str, i64)>, rev: Option<i64>) -> Result<()> {
        if fork.is_some() != rev.is_some() {
            return Err(invalid());
        }
        self.db.prepare_cached("INSERT INTO story(id,title,clock_at,created_at,updated_at,parent_id,fork_seq,fork_revision) VALUES(?,'-',0,0,0,?,?,?)")?
            .execute(params![id, fork.map(|f| f.0), fork.map(|f| f.1), rev])?;
        Ok(())
    }
    pub fn finish(self) -> Result<Connection> {
        self.db.execute_batch("COMMIT")?;
        Ok(self.db)
    }
}

pub(crate) fn fields(row: &Row<'_>) -> Result<Vec<Value>> {
    (0..row.as_ref().column_count())
        .map(|col| {
            Ok(match row.get_ref(col)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(i) => Value::from(i),
                ValueRef::Text(s) => Value::from(std::str::from_utf8(s).map_err(|_| BAD)?),
                _ => return Err(BAD),
            })
        })
        .collect()
}

/// The revision each story branched at.
pub(crate) fn forks(db: &Connection) -> Result<BTreeMap<String, i64>> {
    let mut stmt =
        db.prepare("SELECT id,fork_revision FROM story WHERE fork_revision IS NOT NULL")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// These are story MVCC revisions, distinct from event.rev and event ancestry.
pub(crate) const REVISIONS: &str = "SELECT created_rev AS rev FROM memory_versions
    UNION SELECT fork_revision FROM story WHERE fork_revision IS NOT NULL
    UNION SELECT created_rev FROM memory_version_edges
    UNION SELECT created_rev FROM memory_invalidations
    UNION SELECT created_rev FROM memory_extraction_spans
    UNION SELECT created_rev FROM memory_extraction_span_invalidations
    ORDER BY rev";

/// What each of its revisions is called here. One that is new gets a new revision.
fn revision_map(tx: &Transaction<'_>, peer: &Peer) -> Result<HashMap<i64, i64>> {
    let mut revisions = HashMap::new();
    let mut stmt = peer.rows.prepare(REVISIONS)?;
    let mut find=tx.prepare("SELECT local_rev FROM backup_restore_rev_maps WHERE source_database_id=? AND source_restore_generation=? AND source_rev=?")?;
    for source in stmt.query_map([], |r| r.get::<_, i64>(0))? {
        let source = source?;
        let known = (peer.database_id, peer.generation, source);
        let local = match find.query_row(known, |r| r.get(0)).optional()? {
            Some(local) => local,
            None => {
                let local = bump_revision(tx)?;
                tx.execute(
                    "INSERT INTO backup_restore_rev_maps VALUES(?,?,?,?)",
                    params![peer.database_id, peer.generation, source, local],
                )?;
                local
            }
        };
        revisions.insert(source, local);
    }
    Ok(revisions)
}

const KINDS: [(&str, &str); 7] = [
    ("short_term_note", "short_term_notes"),
    ("episode", "episodes"),
    ("world_fact", "world_facts"),
    ("character_belief", "character_beliefs"),
    ("character_memory", "character_memories"),
    ("arc", "arcs"),
    ("arc_block", "arc_blocks"),
];

type MemoryId = (String, String);
type RouteMap = HashMap<(String, i64), String>;
type LogicalKey = (String, String, Option<String>);

struct Context<'a, 'db> {
    tx: &'a Transaction<'db>,
    peer: &'a Peer<'a>,
    routes: &'a RouteMap,
    /// Made by reading the same entries that were already read here.
    doubled: HashSet<MemoryId>,
    conflicts: Vec<LogicalKey>,
    revisions: &'a HashMap<i64, i64>,
    accepted: HashMap<MemoryId, Accepted>,
    touched: HashSet<String>,
}
struct Accepted {
    id: String,
    story: String,
    source_story: String,
    fresh: bool,
}

fn get(row: &Row<'_>, name: &str) -> Result<String> {
    Ok(row.get(name)?)
}

fn save(
    tx: &Transaction<'_>,
    table: &str,
    row: &Row<'_>,
    changes: &[(&str, SqlValue)],
    ignore: bool,
) -> Result<()> {
    let n = row.as_ref().column_count();
    let mut fields = (0..n)
        .map(|i| row.get::<_, SqlValue>(i))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (column, value) in changes {
        fields[row.as_ref().column_index(column)?] = value.clone();
    }
    let mut sql = backup::insert_sql(table, n);
    if ignore {
        sql.push_str(" ON CONFLICT DO NOTHING");
    }
    tx.prepare_cached(&sql)?.execute(params_from_iter(fields))?;
    Ok(())
}

#[derive(Debug)]
struct Candidate {
    id: String,
    story: String,
    rev: i64,
    rank: Rank,
    valid: bool,
    compatible: bool,
    parent: Option<String>,
}
/// What a person decided comes before what the AI wrote, then what came last.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    by_person: bool,
    updated: i64,
    id: String,
}
impl Rank {
    const COLUMNS: &str = "v.user_override OR v.pinned OR v.suppressed OR NOT EXISTS(SELECT 1 FROM memory_auto_origins o
                 WHERE o.memory_kind=v.memory_kind AND o.memory_id=v.id) AS by_person,m.updated_at";
    fn of(row: &Row<'_>, id: &str) -> Result<Self> {
        Ok(Self {
            by_person: row.get("by_person")?,
            updated: row.get("updated_at")?,
            id: id.to_owned(),
        })
    }
}
/// Left behind where a memory moved to a branch. Nobody decided it.
fn retired(id: &str) -> bool {
    id.starts_with("syncretire-")
}
struct Span {
    id: String,
    created_at: i64,
    end: i64,
    seqs: Vec<i64>,
}
impl Span {
    /// The finished readings of a channel that nothing has undone since.
    fn live(db: &Connection, story: &str, channel: &str) -> Result<Vec<Self>> {
        let mut stmt = db.prepare_cached(
            "SELECT id,created_at,end_seq FROM memory_extraction_spans s WHERE story_id=? AND channel=?
             AND NOT EXISTS(SELECT 1 FROM memory_extraction_span_invalidations i WHERE i.span_id=s.id AND i.story_id=s.story_id)",
        )?;
        let mut read = db.prepare_cached(
            "SELECT event_seq FROM memory_extraction_span_events WHERE span_id=? ORDER BY event_seq",
        )?;
        let spans = stmt.query_map([story, channel], |r| {
            let id: String = r.get(0)?;
            let seqs = read.query_map([&id], |r| r.get(0))?;
            Ok(Self {
                seqs: seqs.collect::<rusqlite::Result<_>>()?,
                created_at: r.get(1)?,
                end: r.get(2)?,
                id,
            })
        })?;
        Ok(spans.collect::<rusqlite::Result<_>>()?)
    }
    fn covers(&self, other: &Self) -> bool {
        self.seqs.len() >= other.seqs.len()
            && other
                .seqs
                .iter()
                .all(|k| self.seqs.binary_search(k).is_ok())
    }
    /// Which of two readings of the same entries stays: the wider, then the earlier one.
    fn beats(&self, other: &Self) -> bool {
        self.covers(other)
            && (!other.covers(self) || (self.created_at, &self.id) < (other.created_at, &other.id))
    }
    /// What the AI wrote from it and no person has touched.
    fn written(&self, db: &Connection, story: &str) -> Result<Vec<MemoryId>> {
        let mut stmt = db.prepare_cached(
            "SELECT v.memory_kind,v.id FROM memory_versions v JOIN memory_auto_origins o ON o.memory_kind=v.memory_kind AND o.memory_id=v.id
             WHERE v.story_id=? AND v.anchor=? AND NOT v.user_override AND NOT v.pinned AND NOT v.suppressed",
        )?;
        let mut sources = db.prepare_cached(SOURCES)?;
        let mut out = vec![];
        for id in stmt.query_map((story, self.end), |r| Ok((r.get(0)?, r.get(1)?)))? {
            let id: MemoryId = id?;
            let seqs = sources.query_map([&id.0, &id.1], |r| r.get::<_, i64>(1))?;
            let mut seqs = seqs.collect::<rusqlite::Result<Vec<_>>>()?;
            seqs.sort_unstable();
            if seqs == self.seqs {
                out.push(id);
            }
        }
        Ok(out)
    }
}
const SOURCES: &str = "SELECT story_id,event_seq FROM memory_sources WHERE memory_kind=?1 AND memory_id=?2
            UNION SELECT story_id,event_seq FROM short_term_note_sources WHERE ?1='short_term_note' AND note_id=?2";
impl Context<'_, '_> {
    fn rev(&self, source: i64) -> Result<i64> {
        self.revisions.get(&source).copied().ok_or(BAD)
    }

    fn exists(&self, table: &str, id: &str) -> Result<bool> {
        Ok(self
            .tx
            .prepare_cached(&format!("SELECT 1 FROM {table} WHERE id=?"))?
            .exists([id])?)
    }

    // A sparse route describes physical divergence. No entry means that the
    // effective winner (including an inherited parent event) stays on story.
    fn resolve_effective_event_route(&self, story: &str, seq: i64) -> Result<Option<String>> {
        if seq == 0 {
            return Ok(Some(story.into()));
        }
        let Some(hash) = self.peer.domain.hash(story, seq) else {
            return Ok(None);
        };
        let target = self
            .routes
            .get(&(story.into(), seq))
            .map_or(story, String::as_str);
        Ok(sync::compatible(self.tx, target, seq, hash)?.then(|| target.to_owned()))
    }

    fn timeline(&self, story: &str, seqs: impl IntoIterator<Item = i64>) -> Result<(String, bool)> {
        let mut target = None;
        let mut compatible = true;
        for seq in seqs.into_iter().filter(|seq| *seq != 0) {
            let routed = self
                .routes
                .get(&(story.into(), seq))
                .map_or(story, String::as_str);
            let chosen = target.get_or_insert_with(|| routed.to_owned());
            if routed != chosen || self.resolve_effective_event_route(story, seq)?.is_none() {
                compatible = false;
            }
        }
        Ok((target.unwrap_or_else(|| story.into()), compatible))
    }

    fn groups(&self, kind: &str, table: &str) -> Result<BTreeMap<LogicalKey, Vec<Candidate>>> {
        let db = &self.peer.rows;
        let mut groups = BTreeMap::<LogicalKey, Vec<Candidate>>::new();
        let mut stmt=db.prepare(&format!(
            "SELECT v.*,{},
               EXISTS(SELECT 1 FROM memory_invalidations i WHERE i.memory_kind=v.memory_kind AND i.memory_id=v.id
                    AND i.story_id=v.story_id AND i.created_rev>=v.created_rev) AS invalidated,
               (SELECT source_arc_id FROM arc_version_sources WHERE arc_id=v.id AND v.memory_kind='arc') AS source_arc_id
            FROM memory_versions v JOIN {table} m ON v.id=m.id WHERE v.memory_kind=? ORDER BY v.created_rev,v.id",
            Rank::COLUMNS
        ))?;
        let mut rows = stmt.query([kind])?;
        let mut sources = db.prepare(SOURCES)?;
        while let Some(row) = rows.next()? {
            let story = get(row, "story_id")?;
            let id = get(row, "id")?;
            if self.doubled.contains(&(kind.to_owned(), id.clone())) {
                continue;
            }
            let anchor: i64 = row.get("anchor")?;
            let mut seqs = vec![anchor];
            let mut refs = sources.query([kind, &id])?;
            let mut same = true;
            while let Some(source) = refs.next()? {
                same &= source.get::<_, String>(0)? == story;
                seqs.push(source.get(1)?);
            }
            let (target, compatible) = self.timeline(&story, seqs)?;
            if !self
                .tx
                .prepare_cached("SELECT 1 FROM story WHERE id=? AND NOT purged")?
                .exists([&target])?
            {
                continue;
            }
            let rank = Rank::of(row, &id)?;
            let gone = matches!(get(row, "status")?.as_str(), "expired" | "stale")
                || (row.get("invalidated")? && !row.get::<_, bool>("user_override")?);
            let valid = !retired(&id) && (!gone || row.get("suppressed")?);
            let key = (target, get(row, "key1")?, row.get("key2")?);
            groups.entry(key).or_default().push(Candidate {
                id,
                story,
                rev: row.get("created_rev")?,
                rank,
                compatible: compatible && same,
                valid,
                parent: if kind == "arc" {
                    row.get("source_arc_id")?
                } else {
                    row.get("arc_id")?
                },
            });
        }
        Ok(groups)
    }

    fn mapped_id(&self, kind: &str, c: &Candidate, key: &LogicalKey) -> Result<(String, bool)> {
        let mut stmt = self.tx.prepare_cached(
            "SELECT story_id,key1,key2 FROM memory_versions WHERE memory_kind=? AND id=?",
        )?;
        let mut id = c.id.clone();
        for _ in 0..2 {
            let existing = stmt
                .query_row([kind, &id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?;
            match existing {
                None => return Ok((id, false)),
                Some(found) if &found == key => return Ok((id, true)),
                // Every device gives it the same new name.
                _ => {
                    let bytes = serde_json::to_vec(&(kind, &c.id, key)).map_err(|_| BAD)?;
                    id = format!("restore-{}", sha(&bytes));
                }
            }
        }
        Err(BAD)
    }

    fn versions(&mut self, kind: &str, table: &str) -> Result<()> {
        let groups = self.groups(kind, table)?;
        let mut local: HashMap<LogicalKey, Rank> = HashMap::new();
        let mut seen = HashSet::new();
        for (target, _, _) in groups.keys() {
            if !seen.insert(target) {
                continue;
            }
            for w in memory_core::winners_including_deleted(self.tx, target, Some(kind))? {
                if retired(&w.id)
                    || (!w.suppressed && matches!(w.status.as_str(), "stale" | "expired"))
                {
                    continue;
                }
                let sql = format!(
                    "SELECT {} FROM memory_versions v JOIN {table} m ON v.id=m.id WHERE v.memory_kind=? AND v.id=?",
                    Rank::COLUMNS
                );
                let mut find = self.tx.prepare_cached(&sql)?;
                let mut rows = find.query([kind, &w.id])?;
                let rank = Rank::of(rows.next()?.ok_or(BAD)?, &w.id)?;
                let key2 = w.logical_key2();
                local.insert((target.clone(), w.key1, key2), rank);
            }
        }
        let mut select = self
            .peer
            .rows
            .prepare(&format!("SELECT * FROM {table} WHERE id=?"))?;
        // Source arc versions on a parent branch precede their metadata copies.
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by_key(|(_, versions)| versions[0].rev);
        for (key, versions) in groups {
            let target = &key.0;
            let winner = versions.last().ok_or(BAD)?;
            let mut pending = Vec::new();
            let mut available = HashSet::new();
            let mut admit = false;
            let mut seen_ours = false;
            let ours = local.get(&key);
            for c in &versions {
                if !c.compatible {
                    continue;
                }
                if let Some(parent) = &c.parent {
                    if !self.accepted.contains_key(&("arc".into(), parent.clone()))
                        && !available.contains(parent)
                    {
                        continue;
                    }
                }
                let (id, exists) = self.mapped_id(kind, c, &key)?;
                seen_ours |= exists && ours.is_some_and(|ours| ours.id == id);
                if kind == "arc" {
                    available.insert(c.id.clone());
                }
                if exists {
                    self.accepted.insert(
                        (kind.into(), c.id.clone()),
                        Accepted {
                            id,
                            story: target.clone(),
                            source_story: c.story.clone(),
                            fresh: false,
                        },
                    );
                } else {
                    admit = c.id == winner.id;
                    pending.push((c, id));
                }
            }
            if !admit {
                continue;
            }
            // It was written knowing ours, so it is what comes after.
            if let Some(ours) = ours.filter(|_| !seen_ours) {
                if !winner.valid {
                    continue;
                }
                if ours.by_person && winner.rank.by_person {
                    self.conflicts.push(key.clone());
                }
                if *ours >= winner.rank {
                    continue;
                }
            } else if ours.is_some() && !winner.valid {
                continue;
            }
            for (c, id) in pending {
                let mut rows = select.query([&c.id])?;
                let row = rows.next()?.ok_or(BAD)?;
                let mut changes = vec![
                    ("id", id.clone().into()),
                    ("story_id", target.clone().into()),
                    ("created_rev", self.rev(c.rev)?.into()),
                ];
                if kind == "arc_block" {
                    let parent = self
                        .accepted
                        .get(&("arc".into(), get(row, "arc_id")?))
                        .ok_or(BAD)?;
                    changes.push(("arc_id", parent.id.clone().into()));
                }
                if kind == "character_belief" {
                    let fact = row
                        .get::<_, Option<String>>("origin_fact_id")?
                        .and_then(|f| self.accepted.get(&("world_fact".into(), f)));
                    changes.push((
                        "origin_fact_id",
                        fact.map_or(SqlValue::Null, |v| v.id.clone().into()),
                    ));
                }
                save(self.tx, table, row, &changes, false)?;
                self.accepted.insert(
                    (kind.into(), c.id.clone()),
                    Accepted {
                        id,
                        story: target.clone(),
                        source_story: c.story.clone(),
                        fresh: true,
                    },
                );
                self.touched.insert(target.clone());
            }
        }
        Ok(())
    }

    fn dependents(&mut self) -> Result<()> {
        let mut lineages = HashSet::new();
        for (kind, id) in self.accepted.keys() {
            if matches!(kind.as_str(), "episode" | "arc_block") {
                let lineage: String = self
                    .peer
                    .rows
                    .prepare_cached(
                        "SELECT lineage_id FROM memory_versions WHERE memory_kind=? AND id=?",
                    )?
                    .query_row([kind, id], |r| r.get(0))?;
                lineages.insert((kind.clone(), lineage));
            }
        }
        for (table, refs) in [
            (
                "short_term_note_witnesses",
                &[("note_id", "short_term_note")][..],
            ),
            ("short_term_note_sources", &[("note_id", "short_term_note")]),
            ("episode_witnesses", &[("episode_id", "episode")]),
            ("world_fact_witnesses", &[("fact_id", "world_fact")]),
            ("arc_block_witnesses", &[("block_id", "arc_block")]),
            (
                "arc_version_sources",
                &[("arc_id", "arc"), ("source_arc_id", "arc")],
            ),
            (
                "arc_block_memberships",
                &[("arc_id", "arc"), ("block_id", "arc_block")],
            ),
            ("memory_auto_origins", &[("memory_id", "")]),
            ("memory_sources", &[("memory_id", "")]),
            ("memory_invalidations", &[("memory_id", "")]),
            ("memory_edges", &[]),
            (
                "memory_version_edges",
                &[("child_id", "arc_block"), ("parent_id", "")],
            ),
            ("memory_generation_usages", &[("memory_id", "")]),
        ] {
            let mut stmt = self.peer.rows.prepare(&format!("SELECT * FROM {table}"))?;
            let mut rows = stmt.query([])?;
            'row: while let Some(row) = rows.next()? {
                let mut changes = Vec::new();
                let mut owner = None;
                for &(col, fixed) in refs {
                    let kind = match (col, fixed) {
                        ("parent_id", _) => get(row, "parent_kind")?,
                        (_, "") => get(row, "memory_kind")?,
                        _ => fixed.into(),
                    };
                    let kind = match kind.as_str() {
                        "shared_belief" => "character_belief".into(),
                        _ => kind,
                    };
                    let Some(item) = self.accepted.get(&(kind, get(row, col)?)) else {
                        // The label still tells what a reply was written with.
                        if table == "memory_generation_usages" {
                            continue;
                        }
                        continue 'row;
                    };
                    owner.get_or_insert(item);
                    changes.push((col, item.id.clone().into()));
                }
                if table == "memory_edges" {
                    for (kind, lineage) in [
                        ("parent_kind", "parent_lineage_id"),
                        ("child_kind", "child_lineage_id"),
                    ] {
                        if !lineages.contains(&(get(row, kind)?, get(row, lineage)?)) {
                            continue 'row;
                        }
                    }
                }
                if let Ok(person) = row.get::<_, String>("person_id") {
                    if !self.exists("person", &person)? {
                        continue;
                    }
                }
                if let Ok(mut story) = row.get::<_, String>("story_id") {
                    if table == "memory_invalidations" && owner.is_some_and(|o| !o.fresh) {
                        // A later chapter may expire a note both devices already have.
                        // Follow the cause to its branch and deduplicate by cause, since
                        // revision numbers change on every trip between devices.
                        let item = owner.ok_or(BAD)?;
                        let seq: i64 = row.get("source_event_seq")?;
                        let Some(target) = self.resolve_effective_event_route(&story, seq)? else {
                            continue;
                        };
                        if !story_core::lineage_of(self.tx, &target)?
                            .iter()
                            .any(|(id, _, _, _)| id == &item.story)
                        {
                            continue;
                        }
                        if self.tx.prepare_cached(
                            "SELECT 1 FROM memory_invalidations WHERE memory_kind=? AND memory_id=? AND story_id=? AND source_event_seq=?"
                        )?.exists(params![get(row, "memory_kind")?, item.id, target, seq])? {
                            continue;
                        }
                        story = target;
                    } else if table == "memory_generation_usages" {
                        let seq = row.get("event_seq")?;
                        let Some(target) = self.resolve_effective_event_route(&story, seq)? else {
                            continue;
                        };
                        if !self
                            .tx
                            .prepare_cached(
                                "SELECT 1 FROM event WHERE story_id=? AND seq=? AND NOT purged",
                            )?
                            .exists(params![target, seq])?
                        {
                            continue;
                        }
                        story = target;
                    } else if let Some(item) = owner {
                        if story == item.source_story {
                            story = item.story.clone();
                        }
                    }
                    if !self.exists("story", &story)? {
                        continue;
                    }
                    self.touched.insert(story.clone());
                    changes.push(("story_id", story.into()));
                }
                if let Ok(rev) = row.get::<_, i64>("created_rev") {
                    changes.push(("created_rev", self.rev(rev)?.into()));
                }
                save(self.tx, table, row, &changes, true)?;
            }
        }
        Ok(())
    }

    fn spans(&mut self) -> Result<()> {
        let source = self.peer.rows;
        let mut stmt = source.prepare("SELECT * FROM memory_extraction_spans")?;
        let mut rows = stmt.query([])?;
        let mut events = source
            .prepare("SELECT event_seq FROM memory_extraction_span_events WHERE span_id=?")?;
        let mut invalidations =
            source.prepare("SELECT * FROM memory_extraction_span_invalidations WHERE span_id=?")?;
        while let Some(row) = rows.next()? {
            let id = get(row, "id")?;
            let story = get(row, "story_id")?;
            let seqs = events
                .query_map([&id], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if seqs.is_empty() {
                continue;
            }
            let (target, compatible) = self.timeline(&story, seqs.iter().copied())?;
            if !compatible
                || self.doubled.contains(&(SPAN.to_owned(), id.clone()))
                || self.exists("memory_extraction_spans", &id)?
            {
                continue;
            }
            save(
                self.tx,
                "memory_extraction_spans",
                row,
                &[
                    ("story_id", target.clone().into()),
                    ("created_rev", self.rev(row.get("created_rev")?)?.into()),
                ],
                false,
            )?;
            self.touched.insert(target.clone());
            for seq in seqs {
                self.tx
                    .prepare_cached("INSERT INTO memory_extraction_span_events VALUES(?,?)")?
                    .execute(params![id, seq])?;
            }
            let mut inv = invalidations.query([id])?;
            while let Some(i) = inv.next()? {
                let mut branch = get(i, "story_id")?;
                if branch == story {
                    branch = target.clone();
                }
                if !self.exists("story", &branch)? {
                    continue;
                }
                self.touched.insert(branch.clone());
                save(
                    self.tx,
                    "memory_extraction_span_invalidations",
                    i,
                    &[
                        ("story_id", branch.into()),
                        ("created_rev", self.rev(i.get("created_rev")?)?.into()),
                    ],
                    true,
                )?;
            }
        }
        Ok(())
    }

    /// Where both devices read the same entries, keeps what one of them wrote.
    fn doubles(&mut self) -> Result<()> {
        let source = self.peer.rows;
        let mut stmt =
            source.prepare("SELECT DISTINCT story_id,channel FROM memory_extraction_spans")?;
        let places = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        for (story, channel) in places {
            let mut ours = HashMap::<String, Vec<Span>>::new();
            for theirs in Span::live(source, &story, &channel)? {
                let (target, compatible) = self.timeline(&story, theirs.seqs.iter().copied())?;
                if !compatible || self.exists("memory_extraction_spans", &theirs.id)? {
                    continue;
                }
                if !ours.contains_key(&target) {
                    ours.insert(target.clone(), Span::live(self.tx, &target, &channel)?);
                }
                let ours = ours.get_mut(&target).ok_or(BAD)?;
                if ours.iter().any(|span| span.beats(&theirs)) {
                    self.doubled.extend(theirs.written(source, &story)?);
                    self.doubled.insert((SPAN.into(), theirs.id));
                    continue;
                }
                let (lost, kept) = std::mem::take(ours)
                    .into_iter()
                    .partition::<Vec<_>, _>(|span| theirs.beats(span));
                *ours = kept;
                for span in lost {
                    let rev = bump_revision(self.tx)?;
                    memory_core::forget_reading(
                        self.tx,
                        &target,
                        &span.id,
                        &span.written(self.tx, &target)?,
                        rev,
                        span.end,
                    )?;
                    self.touched.insert(target.clone());
                }
            }
        }
        Ok(())
    }
}
const SPAN: &str = "span";

/// `before` holds the branches that were here before the stories were merged. Returns how many
/// memories two people's decisions disagreed on.
pub(crate) fn merge(
    tx: &Transaction<'_>,
    peer: &Peer,
    routes: &RouteMap,
    before: &BTreeMap<String, i64>,
    run: &str,
) -> Result<u32> {
    let revisions = revision_map(tx, peer)?;
    for (id, rev) in forks(peer.rows)? {
        let local = before.get(&id).or_else(|| revisions.get(&rev)).ok_or(BAD)?;
        tx.execute("UPDATE story SET fork_revision=?1 WHERE id=?2 AND fork_revision IS NOT NULL AND fork_revision<>?1",params![local,id])?;
    }
    let mut ctx = Context {
        tx,
        peer,
        routes,
        revisions: &revisions,
        doubled: HashSet::new(),
        conflicts: vec![],
        accepted: HashMap::new(),
        touched: HashSet::new(),
    };
    ctx.doubles()?;
    for (kind, table) in KINDS {
        ctx.versions(kind, table)?;
    }
    ctx.dependents()?;
    ctx.spans()?;
    let mut stmt = tx.prepare("SELECT id FROM story WHERE NOT purged")?;
    for id in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let id = id?;
        if ctx.touched.contains(&id)
            || peer
                .rows
                .prepare_cached("SELECT 1 FROM story WHERE id=?")?
                .exists([&id])?
        {
            story_core::recompute_all_watermarks(tx, &id)?;
        }
    }
    let mut conflicts = 0;
    for (story, key1, key2) in ctx.conflicts {
        let about = format!(
            "memory:{key1}:{}",
            key2.unwrap_or_default().replace('\u{1f}', ":")
        );
        let id = format!(
            "merge-{}",
            &sha(format!("{story}\0{about}").as_bytes())[..32]
        );
        conflicts += tx.execute(
            "INSERT OR IGNORE INTO sync_merge_records(id,sync_run_id,kind,story_id,remote_device_id,event_uid,created_at) VALUES(?,?,'entity_lww_resolved',?,?,?,?)",
            params![id, run, story, peer.device_id, about, now_ms()],
        )?;
    }
    Ok(conflicts as u32)
}
