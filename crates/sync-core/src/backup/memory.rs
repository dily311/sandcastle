//! Merge physical memory versions in key groups. Selection is made before
//! inserting a precursor, so an inadmissible winner can never expose one.
use super::*;
use rusqlite::{OptionalExtension, Row};
use std::collections::HashSet;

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
    archive: &'a Archive,
    routes: &'a RouteMap,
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
    let mut sql = insert_sql(table, n);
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
    updated: i64,
    valid: bool,
    compatible: bool,
    parent: Option<String>,
}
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
        let Some(hash) = self.archive.domain.hash(story, seq) else {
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
        let db = &self.archive.source;
        let mut groups = BTreeMap::<LogicalKey, Vec<Candidate>>::new();
        let mut stmt=db.prepare(&format!(
            "SELECT v.*,m.updated_at,
               EXISTS(SELECT 1 FROM memory_invalidations i WHERE i.memory_kind=v.memory_kind AND i.memory_id=v.id
                    AND i.story_id=v.story_id AND i.created_rev>=v.created_rev) AS invalidated,
               (SELECT source_arc_id FROM arc_version_sources WHERE arc_id=v.id AND v.memory_kind='arc') AS source_arc_id
            FROM memory_versions v JOIN {table} m ON v.id=m.id WHERE v.memory_kind=? ORDER BY v.created_rev,v.id"
        ))?;
        let mut rows = stmt.query([kind])?;
        let mut sources=db.prepare("SELECT story_id,event_seq FROM memory_sources WHERE memory_kind=?1 AND memory_id=?2
            UNION SELECT story_id,event_seq FROM short_term_note_sources WHERE ?1='short_term_note' AND note_id=?2")?;
        while let Some(row) = rows.next()? {
            let story = get(row, "story_id")?;
            let id = get(row, "id")?;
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
            let valid = !row.get::<_, bool>("suppressed")?
                && !matches!(get(row, "status")?.as_str(), "expired" | "stale")
                && (row.get::<_, bool>("user_override")? || !row.get::<_, bool>("invalidated")?);
            let key = (target, get(row, "key1")?, row.get("key2")?);
            groups.entry(key).or_default().push(Candidate {
                id,
                story,
                rev: row.get("created_rev")?,
                updated: row.get("updated_at")?,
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
                _ => {
                    let m = &self.archive.manifest;
                    let bytes = serde_json::to_vec(&(
                        &m.database_id,
                        m.source_restore_generation,
                        kind,
                        &c.id,
                        key,
                    ))
                    .map_err(|_| BAD)?;
                    id = format!("restore-{}", sha(&bytes));
                }
            }
        }
        Err(BAD)
    }

    fn versions(&mut self, kind: &str, table: &str) -> Result<()> {
        let groups = self.groups(kind, table)?;
        let mut local = HashMap::new();
        let mut seen = HashSet::new();
        for (target, _, _) in groups.keys() {
            if !seen.insert(target) {
                continue;
            }
            for w in memory_core::winners_including_deleted(self.tx, target, Some(kind))? {
                if w.suppressed || !matches!(w.status.as_str(), "active" | "ongoing") {
                    continue;
                }
                let updated: i64 = self
                    .tx
                    .prepare_cached(&format!("SELECT updated_at FROM {table} WHERE id=?"))?
                    .query_row([w.id], |r| r.get(0))?;
                local.insert((target.clone(), w.key1, w.key2), updated);
            }
        }
        let mut select = self
            .archive
            .source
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
            if !admit
                || local
                    .get(&key)
                    .is_some_and(|updated| !winner.valid || *updated >= winner.updated)
            {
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
                    .archive
                    .source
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
            let mut stmt = self
                .archive
                .source
                .prepare(&format!("SELECT * FROM {table}"))?;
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
                    let Some(item) = self.accepted.get(&(kind, get(row, col)?)) else {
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
                if table == "memory_invalidations" && owner.is_some_and(|o| !o.fresh) {
                    continue;
                }
                if let Ok(person) = row.get::<_, String>("person_id") {
                    if !self.exists("person", &person)? {
                        continue;
                    }
                }
                if let Ok(mut story) = row.get::<_, String>("story_id") {
                    if table == "memory_generation_usages" {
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
        let source = &self.archive.source;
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
            if !compatible || self.exists("memory_extraction_spans", &id)? {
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
}

pub(super) fn merge(
    tx: &Transaction<'_>,
    archive: &Archive,
    routes: &RouteMap,
    revisions: &HashMap<i64, i64>,
) -> Result<()> {
    let mut ctx = Context {
        tx,
        archive,
        routes,
        revisions,
        accepted: HashMap::new(),
        touched: HashSet::new(),
    };
    for (kind, table) in KINDS {
        ctx.versions(kind, table)?;
    }
    ctx.dependents()?;
    ctx.spans()?;
    let mut stmt = tx.prepare("SELECT id FROM story WHERE NOT purged")?;
    for id in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let id = id?;
        if ctx.touched.contains(&id)
            || archive
                .source
                .prepare_cached("SELECT 1 FROM story WHERE id=?")?
                .exists([&id])?
        {
            story_core::recompute_all_watermarks(tx, &id)?;
        }
    }
    Ok(())
}
