use super::*;
use rusqlite::{OptionalExtension, Statement};
use std::collections::{BTreeMap, HashMap, HashSet};
use story_core::{lineage_of, story_date, tip_seq, LineageEntry, INVALID};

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
    /// The room a note was written in and who was there. Notes of other rooms never meet it.
    pub scope: Option<(String, String)>,
}
impl Version {
    /// The second key as `memory_versions` spells it, room included.
    pub fn logical_key2(&self) -> Option<String> {
        match (&self.key2, &self.scope) {
            (Some(key), Some((channel, audience)))
                if channel != "scene" || !audience.is_empty() =>
            {
                Some(format!("{key}\u{1f}{channel}\u{1f}{audience}"))
            }
            (key, _) => key.clone(),
        }
    }
    pub fn in_scope(&self, scope: &Option<(String, String)>) -> bool {
        self.scope.as_ref().unwrap_or(&SCENE) == scope.as_ref().unwrap_or(&SCENE)
    }
}
static SCENE: (String, String) = (String::new(), String::new());
/// What a note's room is, for comparing: the scene counts as no room.
pub(crate) fn note_scope(channel: &str, audience_key: String) -> Option<(String, String)> {
    (channel != "scene" || !audience_key.is_empty()).then(|| (channel.to_owned(), audience_key))
}
/// Notes are kept apart by room once the schema knows rooms.
pub(crate) fn scoped_notes(tx: &Transaction<'_>) -> Result<bool> {
    story_core::user_scripts_installed(tx)
}

const ALL_MEMORY_KINDS: [&str; 7] = [
    "short_term_note",
    "world_fact",
    "character_belief",
    "character_memory",
    "episode",
    "arc_block",
    "arc",
];

#[derive(Default)]
struct InvalidatedByKind {
    short_term_note: HashSet<String>,
    world_fact: HashSet<String>,
    character_belief: HashSet<String>,
    character_memory: HashSet<String>,
    episode: HashSet<String>,
    arc_block: HashSet<String>,
    arc: HashSet<String>,
}

impl InvalidatedByKind {
    fn load(tx: &Transaction<'_>, story: &str) -> Result<Self> {
        let sql = format!(
            "{LINE}
            SELECT DISTINCT i.memory_kind, i.memory_id
            FROM line l
            JOIN memory_invalidations i ON i.story_id = l.story_id
            WHERE i.created_rev <= l.upto_rev AND i.source_event_seq <= l.upto_seq"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let rows = stmt.query_map([story], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Self::default();
        for row in rows {
            let (kind, id) = row?;
            match kind.as_str() {
                "short_term_note" => {
                    out.short_term_note.insert(id);
                }
                "world_fact" => {
                    out.world_fact.insert(id);
                }
                "character_belief" => {
                    out.character_belief.insert(id);
                }
                "character_memory" => {
                    out.character_memory.insert(id);
                }
                "episode" => {
                    out.episode.insert(id);
                }
                "arc_block" => {
                    out.arc_block.insert(id);
                }
                "arc" => {
                    out.arc.insert(id);
                }
                _ => (),
            }
        }
        Ok(out)
    }

    fn contains(&self, kind: &str, id: &str) -> bool {
        match kind {
            "short_term_note" => self.short_term_note.contains(id),
            "world_fact" => self.world_fact.contains(id),
            "character_belief" => self.character_belief.contains(id),
            "character_memory" => self.character_memory.contains(id),
            "episode" => self.episode.contains(id),
            "arc_block" => self.arc_block.contains(id),
            "arc" => self.arc.contains(id),
            _ => false,
        }
    }

    fn effective_status(
        &self,
        kind: &str,
        id: &str,
        user_override: bool,
        raw_status: String,
    ) -> String {
        if !user_override && self.contains(kind, id) {
            if kind == "short_term_note" {
                "expired".into()
            } else {
                "stale".into()
            }
        } else {
            raw_status
        }
    }
}

fn kind_version_spec(
    kind: &str,
) -> Option<(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)> {
    match kind {
        "short_term_note" => Some((
            "short_term_notes",
            "origin_seq",
            "t.kind",
            "t.note_key",
            "t.kind, t.note_key, t.channel, t.audience_key",
        )),
        "world_fact" => Some((
            "world_facts",
            "origin_seq",
            "t.kind",
            "t.fact_key",
            "t.kind, t.fact_key",
        )),
        "character_belief" => Some((
            "character_beliefs",
            "origin_seq",
            "t.owner_id",
            "t.topic_key",
            "t.owner_id, t.topic_key",
        )),
        "character_memory" => Some((
            "character_memories",
            "origin_seq",
            "t.owner_id",
            "t.topic_key",
            "t.owner_id, t.topic_key",
        )),
        "episode" => Some((
            "episodes",
            "end_seq",
            "t.lineage_id",
            "NULL",
            "t.lineage_id",
        )),
        "arc_block" => Some((
            "arc_blocks",
            "end_seq",
            "t.lineage_id",
            "NULL",
            "t.lineage_id",
        )),
        "arc" => Some(("arcs", "end_seq", "t.lineage_id", "NULL", "t.lineage_id")),
        _ => None,
    }
}

fn collect_kind_versions(
    tx: &Transaction<'_>,
    story: &str,
    kind: &str,
    inv: &InvalidatedByKind,
    out: &mut Vec<(i64, Version)>,
) -> Result<()> {
    let Some((table, anchor_col, k1, k2, mut part_cols)) = kind_version_spec(kind) else {
        return Ok(());
    };
    let note = kind == "short_term_note";
    let scoped = note && scoped_notes(tx)?;
    if note && !scoped {
        part_cols = "t.kind, t.note_key";
    }
    let room = if scoped {
        "t.channel AS room_channel, t.audience_key AS room_audience"
    } else {
        "'scene' AS room_channel, '' AS room_audience"
    };
    let sql = format!(
        "{LINE}, ranked AS (
            SELECT t.id, t.pinned, t.suppressed, t.user_override, t.status,
                   {k1} AS key1, {k2} AS key2, t.{anchor_col} AS anchor, t.created_rev,
                   {room},
                   row_number() OVER (
                       PARTITION BY {part_cols}
                       ORDER BY l.depth ASC, t.created_rev DESC
                   ) AS rn
            FROM line l
            JOIN {table} t ON t.story_id = l.story_id
            WHERE t.{anchor_col} <= l.upto_seq AND t.created_rev <= l.upto_rev
        )
        SELECT id, pinned, suppressed, user_override, status, key1, key2, anchor, created_rev,
               room_channel, room_audience
        FROM ranked
        WHERE rn = 1
        ORDER BY created_rev, id"
    );
    let mut stmt = tx.prepare_cached(&sql)?;
    let mut rows = stmt.query([story])?;
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let pinned: bool = r.get(1)?;
        let suppressed: bool = r.get(2)?;
        let user_override: bool = r.get(3)?;
        let raw_status: String = r.get(4)?;
        let key1: String = r.get(5)?;
        let key2: Option<String> = r.get(6)?;
        let anchor: i64 = r.get(7)?;
        let created_rev: i64 = r.get(8)?;
        let channel: String = r.get(9)?;
        let scope = note_scope(&channel, r.get(10)?);
        let status = inv.effective_status(kind, &id, user_override, raw_status);
        out.push((
            created_rev,
            Version {
                key1,
                key2,
                anchor,
                kind: kind.to_owned(),
                id,
                status,
                pinned,
                suppressed,
                user_override,
                scope,
            },
        ));
    }
    Ok(())
}

fn winners_inner(tx: &Transaction<'_>, story: &str, kind: Option<&str>) -> Result<Vec<Version>> {
    let inv = InvalidatedByKind::load(tx, story)?;
    let mut items = Vec::new();
    if let Some(k) = kind {
        collect_kind_versions(tx, story, k, &inv, &mut items)?;
        return Ok(items.into_iter().map(|(_, v)| v).collect());
    }
    for k in ALL_MEMORY_KINDS {
        collect_kind_versions(tx, story, k, &inv, &mut items)?;
    }
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
    Ok(items.into_iter().map(|(_, v)| v).collect())
}

pub(crate) fn winners(
    tx: &Transaction<'_>,
    story: &str,
    kind: Option<&str>,
) -> Result<Vec<Version>> {
    tip_seq(tx, story)?;
    winners_inner(tx, story, kind)
}

pub fn winners_including_deleted(
    tx: &Transaction<'_>,
    story: &str,
    kind: Option<&str>,
) -> Result<Vec<Version>> {
    story_core::tip_seq_including_deleted(tx, story)?;
    winners_inner(tx, story, kind)
}

pub(crate) fn short_term_note(tx: &Transaction<'_>, id: &str) -> Result<ShortTermNote> {
    let ids = witnesses(tx, "short_term_note", id)?;
    let mut stmt = tx.prepare_cached(
        "SELECT id, story_id, kind, note_key, body, status, pinned, user_override, suppressed,
                origin_seq, created_rev
         FROM short_term_notes WHERE id = ?1",
    )?;
    Ok(stmt.query_row([id], |r| {
        Ok(ShortTermNote {
            id: r.get(0)?,
            story_id: r.get(1)?,
            kind: r.get(2)?,
            note_key: r.get(3)?,
            body: r.get(4)?,
            status: r.get(5)?,
            pinned: r.get(6)?,
            user_override: r.get(7)?,
            suppressed: r.get(8)?,
            origin_seq: r.get(9)?,
            created_rev: r.get(10)?,
            witness_ids: ids,
        })
    })?)
}

pub(crate) fn world_fact(tx: &Transaction<'_>, id: &str) -> Result<WorldFact> {
    let ids = witnesses(tx, "world_fact", id)?;
    let mut stmt = tx.prepare_cached(
        "SELECT id, story_id, kind, fact_key, title, status, detail, origin_seq, created_rev,
                story_date, volatile, pinned, user_override, suppressed
         FROM world_facts WHERE id = ?1",
    )?;
    Ok(stmt.query_row([id], |r| {
        Ok(WorldFact {
            id: r.get(0)?,
            story_id: r.get(1)?,
            kind: r.get(2)?,
            fact_key: r.get(3)?,
            title: r.get(4)?,
            status: r.get(5)?,
            detail: r.get(6)?,
            origin_seq: r.get(7)?,
            created_rev: r.get(8)?,
            story_date: r.get(9)?,
            volatile: r.get(10)?,
            pinned: r.get(11)?,
            user_override: r.get(12)?,
            suppressed: r.get(13)?,
            witness_ids: ids,
        })
    })?)
}

pub(crate) fn character_belief(tx: &Transaction<'_>, id: &str) -> Result<CharacterBelief> {
    let mut stmt = tx.prepare_cached(
        "SELECT id, story_id, owner_id, topic_key, value, detail, source_kind, origin_fact_id,
                origin_seq, created_rev, is_private, status, pinned, user_override, suppressed
         FROM character_beliefs WHERE id = ?1",
    )?;
    Ok(stmt.query_row([id], |r| {
        Ok(CharacterBelief {
            id: r.get(0)?,
            story_id: r.get(1)?,
            owner_id: r.get(2)?,
            topic_key: r.get(3)?,
            value: r.get(4)?,
            detail: r.get(5)?,
            source_kind: r.get(6)?,
            origin_fact_id: r.get(7)?,
            origin_seq: r.get(8)?,
            created_rev: r.get(9)?,
            is_private: r.get(10)?,
            status: r.get(11)?,
            pinned: r.get(12)?,
            user_override: r.get(13)?,
            suppressed: r.get(14)?,
        })
    })?)
}

pub(crate) fn character_memory(tx: &Transaction<'_>, id: &str) -> Result<CharacterMemory> {
    let mut stmt = tx.prepare_cached(
        "SELECT id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq,
                created_rev, story_date, is_private, status, pinned, user_override, suppressed
         FROM character_memories WHERE id = ?1",
    )?;
    Ok(stmt.query_row([id], |r| {
        Ok(CharacterMemory {
            id: r.get(0)?,
            story_id: r.get(1)?,
            owner_id: r.get(2)?,
            topic_key: r.get(3)?,
            summary: r.get(4)?,
            emotion: r.get(5)?,
            tension: r.get(6)?,
            origin_seq: r.get(7)?,
            created_rev: r.get(8)?,
            story_date: r.get(9)?,
            is_private: r.get(10)?,
            status: r.get(11)?,
            pinned: r.get(12)?,
            user_override: r.get(13)?,
            suppressed: r.get(14)?,
        })
    })?)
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

impl MemorySnapshot {
    /// Leaves out what anyone outside of `people` had a part in.
    pub fn keep_among(&mut self, people: &[String]) {
        let known = |id: &String| people.contains(id);
        let all = |ids: &[String]| ids.iter().all(known);
        self.short_term_notes.retain(|m| all(&m.witness_ids));
        self.world_facts.retain(|m| all(&m.witness_ids));
        self.beliefs.retain(|m| known(&m.owner_id));
        self.character_memories.retain(|m| known(&m.owner_id));
        self.episodes.retain(|m| all(&m.witness_ids));
        self.arc_blocks.retain(|m| all(&m.witness_ids));
    }
    /// What several people hold to be true is told once, in the version someone cared for most.
    pub fn merge_same_beliefs(&mut self) {
        let care = |b: &CharacterBelief| (b.pinned, b.user_override);
        let mut kept: Vec<CharacterBelief> = vec![];
        for belief in std::mem::take(&mut self.beliefs) {
            let same = |b: &&mut CharacterBelief| {
                b.topic_key == belief.topic_key && b.value == belief.value
            };
            match kept.iter_mut().find(same) {
                Some(other) if care(&belief) > care(other) => *other = belief,
                Some(_) => {}
                None => kept.push(belief),
            }
        }
        self.beliefs = kept;
    }
    /// The model knows people by name, not by id.
    pub fn name_owners(&mut self, names: &HashMap<String, String>) {
        let beliefs = self.beliefs.iter_mut().map(|m| &mut m.owner_id);
        let memories = self.character_memories.iter_mut().map(|m| &mut m.owner_id);
        for owner in beliefs.chain(memories) {
            if let Some(name) = names.get(owner) {
                owner.clone_from(name);
            }
        }
    }
}

fn all_present(viewers: &[String], ids: &[String]) -> bool {
    viewers.iter().all(|v| ids.contains(v))
}

struct ResolvedEvent {
    owner_story_id: String,
    at_ms: i64,
    channel: String,
    deleted: bool,
    purged: bool,
    audience_ids: Option<Vec<String>>,
}

/// Resolves CoW winning events across an arbitrary-depth fork lineage in batch using
/// Leapfrog B-tree seeks on `PRIMARY KEY (story_id, seq)` (1 seek per untouched CoW fork
/// level, direct PK lookups on the owning ancestor, and lazy `event_audience` loading).
struct BranchEventResolver<'a, 'db> {
    tx: &'a Transaction<'db>,
    story: &'a str,
    lineage: Option<Vec<LineageEntry>>,
    events: HashMap<i64, ResolvedEvent>,
}

impl<'a, 'db> BranchEventResolver<'a, 'db> {
    fn new(tx: &'a Transaction<'db>, story: &'a str) -> Self {
        Self {
            tx,
            story,
            lineage: None,
            events: HashMap::new(),
        }
    }

    fn resolve_seqs(&mut self, seqs: impl IntoIterator<Item = i64>) -> Result<()> {
        let mut pending: Vec<i64> = seqs
            .into_iter()
            .filter(|&s| s > 0 && !self.events.contains_key(&s))
            .collect();
        if pending.is_empty() {
            return Ok(());
        }
        pending.sort_unstable();
        pending.dedup();

        if self.lineage.is_none() {
            self.lineage = Some(lineage_of(self.tx, self.story)?);
        }
        let Some(lineage) = self.lineage.as_ref() else {
            return Ok(());
        };
        let last_anc = lineage.len().saturating_sub(1);
        let mut seek_stmt = self.tx.prepare_cached(
            "SELECT seq, at_ms, channel, deleted, purged
             FROM event
             WHERE story_id = ?1 AND seq >= ?2 AND seq <= ?3
             ORDER BY seq ASC
             LIMIT 1",
        )?;
        let mut point_stmt = self.tx.prepare_cached(
            "SELECT at_ms, channel, deleted, purged
             FROM event
             WHERE story_id = ?1 AND seq = ?2",
        )?;

        for (anc_idx, (branch_id, _depth, upto_seq, _upto_rev)) in lineage.iter().enumerate() {
            if pending.is_empty() {
                break;
            }
            let end_idx = pending.partition_point(|&s| s <= *upto_seq);
            if end_idx == 0 {
                break;
            }
            if anc_idx == last_anc || end_idx <= 4 {
                let mut next_pending = Vec::new();
                for &target in &pending[..end_idx] {
                    let found: Option<(i64, String, bool, bool)> = point_stmt
                        .query_row(params![branch_id, target], |r| {
                            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                        })
                        .optional()?;
                    if let Some((at_ms, channel, deleted, purged)) = found {
                        self.events.insert(
                            target,
                            ResolvedEvent {
                                owner_story_id: branch_id.clone(),
                                at_ms,
                                channel,
                                deleted,
                                purged,
                                audience_ids: None,
                            },
                        );
                    } else if anc_idx < last_anc {
                        next_pending.push(target);
                    }
                }
                pending = next_pending;
                continue;
            }

            let mut next_pending = Vec::with_capacity(end_idx);
            let hi = pending[end_idx - 1];
            let mut idx = 0;
            while idx < end_idx {
                let target = pending[idx];
                let found: Option<(i64, i64, String, bool, bool)> = seek_stmt
                    .query_row(params![branch_id, target, hi], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .optional()?;
                let Some((found_seq, at_ms, channel, deleted, purged)) = found else {
                    next_pending.extend_from_slice(&pending[idx..end_idx]);
                    break;
                };
                if found_seq == target {
                    self.events.insert(
                        found_seq,
                        ResolvedEvent {
                            owner_story_id: branch_id.clone(),
                            at_ms,
                            channel,
                            deleted,
                            purged,
                            audience_ids: None,
                        },
                    );
                    idx += 1;
                } else {
                    let jump = idx + pending[idx..end_idx].partition_point(|&s| s < found_seq);
                    next_pending.extend_from_slice(&pending[idx..jump]);
                    if jump < end_idx && pending[jump] == found_seq {
                        self.events.insert(
                            found_seq,
                            ResolvedEvent {
                                owner_story_id: branch_id.clone(),
                                at_ms,
                                channel,
                                deleted,
                                purged,
                                audience_ids: None,
                            },
                        );
                        idx = jump + 1;
                    } else {
                        idx = jump;
                    }
                }
            }
            pending = next_pending;
        }
        Ok(())
    }

    fn audience_of(&mut self, seq: i64) -> Result<Option<&[String]>> {
        let Some(ev) = self.events.get_mut(&seq) else {
            return Ok(None);
        };
        if ev.audience_ids.is_none() {
            let mut stmt = self.tx.prepare_cached(
                "SELECT person_id FROM event_audience WHERE story_id = ?1 AND seq = ?2 ORDER BY person_id",
            )?;
            let ids = stmt
                .query_map(params![&ev.owner_story_id, seq], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            ev.audience_ids = Some(ids);
        }
        Ok(ev.audience_ids.as_deref())
    }

    fn is_hidden_private_source(&mut self, seqs: &[i64], destination: &[String]) -> Result<bool> {
        for &seq in seqs {
            let (is_private_channel, deleted_or_purged) = {
                let e = self.events.get(&seq).ok_or(story_core::EVENT_NOT_FOUND)?;
                (e.channel != "scene", e.deleted || e.purged)
            };
            if is_private_channel {
                if deleted_or_purged {
                    return Ok(true);
                }
                let aud = self.audience_of(seq)?.unwrap_or(&[]);
                if aud.is_empty() || !all_present(destination, aud) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn is_safe_for_group(
        &mut self,
        seqs: &[i64],
        viewers: &[String],
        caught: &story_core::CaughtUp,
    ) -> Result<bool> {
        for &seq in seqs {
            let (deleted_or_purged, scene) = match self.events.get(&seq) {
                Some(e) => (e.deleted || e.purged, e.channel == "scene"),
                None => return Ok(false),
            };
            if deleted_or_purged {
                return Ok(false);
            }
            let aud = self.audience_of(seq)?.unwrap_or(&[]);
            if !(all_present(viewers, aud) || scene && caught.all_know(viewers, seq, aud)) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Whether what a memory came from was said in the scene. Nothing to go by counts as the scene.
fn origin_in_scene(tx: &Transaction<'_>, story: &str, seq: i64) -> Result<bool> {
    if seq <= 0 {
        return Ok(true);
    }
    match story_core::winner(tx, story, seq) {
        Ok(e) => Ok(e.channel == "scene"),
        Err(story_core::StoryCoreError::Domain("EVENT_NOT_FOUND")) => Ok(true),
        Err(e) => Err(e),
    }
}

fn fetch_witnesses(stmt: &mut Statement<'_>, id: &str) -> Result<Vec<String>> {
    let mut rows = stmt.query([id])?;
    let mut ids = Vec::new();
    while let Some(r) = rows.next()? {
        ids.push(r.get(0)?);
    }
    Ok(ids)
}

fn fetch_sources_with_anchor(
    stmt: &mut Statement<'_>,
    kind: &str,
    id: &str,
    anchor: i64,
) -> Result<Vec<i64>> {
    let mut rows = stmt.query(params![kind, id])?;
    let mut seqs = Vec::new();
    while let Some(r) = rows.next()? {
        seqs.push(r.get(0)?);
    }
    if anchor > 0 && !seqs.contains(&anchor) {
        seqs.push(anchor);
    }
    Ok(seqs)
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

/// Query parameters for `list_authorized_memories_with_query`.
pub struct AuthorizedMemoryQuery<'a> {
    pub story: &'a str,
    pub viewers: &'a [String],
    pub group: bool,
    pub include_inactive: bool,
    pub destination: &'a [String],
    pub check_private_sources: bool,
    pub cutoff_seq: Option<i64>,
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
    list_authorized_memories_with_query(
        tx,
        AuthorizedMemoryQuery {
            story,
            viewers,
            group,
            include_inactive,
            destination,
            check_private_sources,
            cutoff_seq: None,
        },
    )
}

/// Apply the destination audience and optional `cutoff_seq`-bounded `CaughtUp` projection.
pub fn list_authorized_memories_with_query(
    tx: &Transaction<'_>,
    q: AuthorizedMemoryQuery<'_>,
) -> Result<MemorySnapshot> {
    let AuthorizedMemoryQuery {
        story,
        viewers,
        group,
        include_inactive,
        destination,
        check_private_sources,
        cutoff_seq,
    } = q;
    // Scene catch-up never grants access to a different room, even for a solo viewer.
    let check_private_sources = check_private_sources || !destination.is_empty();
    let unique = viewers.iter().collect::<HashSet<_>>().len();
    if group && unique == 0 {
        return Err(INVALID);
    }
    let revision: i64 = tx
        .prepare_cached("SELECT revision FROM story_meta")?
        .query_row([], |r| r.get(0))?;
    tip_seq(tx, story)?;

    let ops_installed = story_core::memory_ops_installed(tx)?;
    let inv = InvalidatedByKind::load(tx, story)?;
    let mut out = MemorySnapshot {
        revision,
        ..Default::default()
    };

    let caught = match cutoff_seq {
        Some(c) => story_core::CaughtUp::load_upto(tx, story, c)?,
        None => story_core::CaughtUp::load(tx, story)?,
    };

    // 1. short_term_notes
    {
        let (room, partition) = if scoped_notes(tx)? {
            ("t.channel", ", t.channel, t.audience_key")
        } else {
            ("'scene'", "")
        };
        let sql = format!(
            "{LINE}, ranked AS (
                SELECT t.id, t.story_id, t.kind, t.note_key, t.body, t.status,
                       t.pinned, t.user_override, t.suppressed, t.origin_seq, t.created_rev,
                       {room} AS room,
                       row_number() OVER (
                           PARTITION BY t.kind, t.note_key{partition}
                           ORDER BY l.depth ASC, t.created_rev DESC
                       ) AS rn
                FROM line l
                JOIN short_term_notes t ON t.story_id = l.story_id
                WHERE t.origin_seq <= l.upto_seq AND t.created_rev <= l.upto_rev
            )
            SELECT id, story_id, kind, note_key, body, status,
                   pinned, user_override, suppressed, origin_seq, created_rev, room
            FROM ranked
            WHERE rn = 1 AND (?2 OR (NOT suppressed AND status = 'active'))
            ORDER BY created_rev, id"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut w_stmt = tx.prepare_cached(
            "SELECT person_id FROM short_term_note_witnesses WHERE note_id = ?1 ORDER BY person_id",
        )?;
        let mut rows = stmt.query(params![story, include_inactive])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let pinned: bool = r.get(6)?;
            let user_override: bool = r.get(7)?;
            let suppressed: bool = r.get(8)?;
            let status = inv.effective_status("short_term_note", &id, user_override, r.get(5)?);
            let active = !suppressed && status == "active";
            if !active && !include_inactive {
                continue;
            }
            let witness_ids = fetch_witnesses(&mut w_stmt, &id)?;
            // Being told about a room later does not open what was said in it.
            let known = if r.get::<_, String>(11)? == "scene" {
                caught.all_know(destination, r.get(9)?, &witness_ids)
            } else {
                !witness_ids.is_empty() && all_present(destination, &witness_ids)
            };
            if known {
                out.short_term_notes.push(ShortTermNote {
                    id,
                    story_id: r.get(1)?,
                    kind: r.get(2)?,
                    note_key: r.get(3)?,
                    body: r.get(4)?,
                    status,
                    pinned,
                    user_override,
                    suppressed,
                    origin_seq: r.get(9)?,
                    created_rev: r.get(10)?,
                    witness_ids,
                });
            }
        }
    }

    // 2. world_facts
    {
        let sql = format!(
            "{LINE}, ranked AS (
                SELECT t.id, t.story_id, t.kind, t.fact_key, t.title, t.status, t.detail,
                       t.origin_seq, t.created_rev, t.story_date, t.volatile,
                       t.pinned, t.user_override, t.suppressed,
                       row_number() OVER (
                           PARTITION BY t.kind, t.fact_key
                           ORDER BY l.depth ASC, t.created_rev DESC
                       ) AS rn
                FROM line l
                JOIN world_facts t ON t.story_id = l.story_id
                WHERE t.origin_seq <= l.upto_seq AND t.created_rev <= l.upto_rev
            )
            SELECT id, story_id, kind, fact_key, title, status, detail,
                   origin_seq, created_rev, story_date, volatile,
                   pinned, user_override, suppressed
            FROM ranked
            WHERE rn = 1 AND (?2 OR (NOT suppressed AND status = 'ongoing'))
            ORDER BY created_rev, id"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut w_stmt = tx.prepare_cached(
            "SELECT person_id FROM world_fact_witnesses WHERE fact_id = ?1 ORDER BY person_id",
        )?;
        let mut rows = stmt.query(params![story, include_inactive])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let pinned: bool = r.get(11)?;
            let user_override: bool = r.get(12)?;
            let suppressed: bool = r.get(13)?;
            let status = inv.effective_status("world_fact", &id, user_override, r.get(5)?);
            let active = !suppressed && status == "ongoing";
            if !active && !include_inactive {
                continue;
            }
            let witness_ids = fetch_witnesses(&mut w_stmt, &id)?;
            let origin: i64 = r.get(7)?;
            // Being told about a room later does not open what was learned in it.
            let known = if origin_in_scene(tx, story, origin)? {
                caught.all_know(destination, origin, &witness_ids)
            } else {
                !witness_ids.is_empty() && all_present(destination, &witness_ids)
            };
            if known {
                out.world_facts.push(WorldFact {
                    id,
                    story_id: r.get(1)?,
                    kind: r.get(2)?,
                    fact_key: r.get(3)?,
                    title: r.get(4)?,
                    status,
                    detail: r.get(6)?,
                    origin_seq: r.get(7)?,
                    created_rev: r.get(8)?,
                    story_date: r.get(9)?,
                    volatile: r.get(10)?,
                    pinned,
                    user_override,
                    suppressed,
                    witness_ids,
                });
            }
        }
    }

    // 3 & 4. character_beliefs and character_memories (+ batched CoW event resolution)
    let mut resolver = BranchEventResolver::new(tx, story);
    let viewers_empty = viewers.is_empty();
    let viewers_json = serde_json::json!(viewers);
    let mut agreement = BTreeMap::<(String, String), HashSet<String>>::new();
    let mut belief_candidates: Vec<(CharacterBelief, Vec<i64>)> = Vec::new();
    let mut cmem_candidates: Vec<(CharacterMemory, Vec<i64>)> = Vec::new();
    let mut needed_event_seqs: Vec<i64> = Vec::new();

    if !group || unique >= 2 {
        let keep_inactive = include_inactive && !group;
        let sql = format!(
            "{LINE},
            viewer_filter(id) AS MATERIALIZED (SELECT value FROM json_each(?3)),
            ranked AS (
                SELECT t.id, t.story_id, t.owner_id, t.topic_key, t.value, t.detail,
                       t.source_kind, t.origin_fact_id, t.origin_seq, t.created_rev,
                       t.is_private, t.status, t.pinned, t.user_override, t.suppressed,
                       row_number() OVER (
                           PARTITION BY t.owner_id, t.topic_key
                           ORDER BY l.depth ASC, t.created_rev DESC
                       ) AS rn
                FROM line l
                JOIN character_beliefs t ON t.story_id = l.story_id
                WHERE t.origin_seq <= l.upto_seq AND t.created_rev <= l.upto_rev
                  AND (?2 OR t.owner_id IN viewer_filter)
            )
            SELECT id, story_id, owner_id, topic_key, value, detail, source_kind,
                   origin_fact_id, origin_seq, created_rev, is_private, status,
                   pinned, user_override, suppressed
            FROM ranked
            WHERE rn = 1 AND (?4 OR (NOT suppressed AND status = 'active'))
            ORDER BY created_rev, id"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut src_stmt = tx.prepare_cached(
            "SELECT event_seq FROM memory_sources
             WHERE memory_kind = ?1 AND memory_id = ?2 ORDER BY event_seq",
        )?;
        let mut rows = stmt.query(params![story, viewers_empty, &viewers_json, keep_inactive])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let is_private: bool = r.get(10)?;
            let pinned: bool = r.get(12)?;
            let user_override: bool = r.get(13)?;
            let suppressed: bool = r.get(14)?;
            let status = inv.effective_status("character_belief", &id, user_override, r.get(11)?);
            let active = !suppressed && status == "active";
            if !active && !keep_inactive {
                continue;
            }
            if group && is_private {
                continue;
            }
            let b = CharacterBelief {
                id,
                story_id: r.get(1)?,
                owner_id: r.get(2)?,
                topic_key: r.get(3)?,
                value: r.get(4)?,
                detail: r.get(5)?,
                source_kind: r.get(6)?,
                origin_fact_id: r.get(7)?,
                origin_seq: r.get(8)?,
                created_rev: r.get(9)?,
                is_private,
                status,
                pinned,
                user_override,
                suppressed,
            };
            if check_private_sources {
                let seqs = fetch_sources_with_anchor(
                    &mut src_stmt,
                    "character_belief",
                    &b.id,
                    b.origin_seq,
                )?;
                needed_event_seqs.extend_from_slice(&seqs);
                belief_candidates.push((b, seqs));
            } else if group {
                agreement
                    .entry((b.topic_key, b.value.trim().to_lowercase()))
                    .or_default()
                    .insert(b.owner_id);
            } else {
                out.beliefs.push(b);
            }
        }
    }

    {
        let sql = format!(
            "{LINE},
            viewer_filter(id) AS MATERIALIZED (SELECT value FROM json_each(?3)),
            ranked AS (
                SELECT t.id, t.story_id, t.owner_id, t.topic_key, t.summary, t.emotion,
                       t.tension, t.origin_seq, t.created_rev, t.story_date, t.is_private,
                       t.status, t.pinned, t.user_override, t.suppressed,
                       row_number() OVER (
                           PARTITION BY t.owner_id, t.topic_key
                           ORDER BY l.depth ASC, t.created_rev DESC
                       ) AS rn
                FROM line l
                JOIN character_memories t ON t.story_id = l.story_id
                WHERE t.origin_seq <= l.upto_seq AND t.created_rev <= l.upto_rev
                  AND (?2 OR t.owner_id IN viewer_filter)
            )
            SELECT id, story_id, owner_id, topic_key, summary, emotion, tension, origin_seq,
                   created_rev, story_date, is_private, status, pinned, user_override, suppressed
            FROM ranked
            WHERE rn = 1 AND (?4 OR (NOT suppressed AND status = 'active'))
            ORDER BY created_rev, id"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut src_stmt = tx.prepare_cached(
            "SELECT event_seq FROM memory_sources
             WHERE memory_kind = ?1 AND memory_id = ?2 ORDER BY event_seq",
        )?;
        let mut rows = stmt.query(params![
            story,
            viewers_empty,
            &viewers_json,
            include_inactive
        ])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let origin_seq: i64 = r.get(7)?;
            let is_private: bool = r.get(10)?;
            let pinned: bool = r.get(12)?;
            let user_override: bool = r.get(13)?;
            let suppressed: bool = r.get(14)?;
            let status = inv.effective_status("character_memory", &id, user_override, r.get(11)?);
            let active = !suppressed && status == "active";
            if !active && !include_inactive {
                continue;
            }
            if group && !check_private_sources && (is_private || origin_seq == 0) {
                continue;
            }
            let m = CharacterMemory {
                id,
                story_id: r.get(1)?,
                owner_id: r.get(2)?,
                topic_key: r.get(3)?,
                summary: r.get(4)?,
                emotion: r.get(5)?,
                tension: r.get(6)?,
                origin_seq,
                created_rev: r.get(8)?,
                story_date: r.get(9)?,
                is_private,
                status,
                pinned,
                user_override,
                suppressed,
            };
            if check_private_sources || group {
                let seqs = fetch_sources_with_anchor(
                    &mut src_stmt,
                    "character_memory",
                    &m.id,
                    m.origin_seq,
                )?;
                needed_event_seqs.extend_from_slice(&seqs);
                cmem_candidates.push((m, seqs));
            } else {
                out.character_memories.push(m);
            }
        }
    }

    if !needed_event_seqs.is_empty() {
        resolver.resolve_seqs(needed_event_seqs)?;
    }

    for (b, seqs) in belief_candidates {
        if resolver.is_hidden_private_source(&seqs, destination)? {
            continue;
        }
        if group {
            agreement
                .entry((b.topic_key, b.value.trim().to_lowercase()))
                .or_default()
                .insert(b.owner_id);
        } else {
            out.beliefs.push(b);
        }
    }

    for (m, seqs) in cmem_candidates {
        if check_private_sources && resolver.is_hidden_private_source(&seqs, destination)? {
            continue;
        }
        if group
            && (m.is_private
                || m.origin_seq == 0
                || !resolver.is_safe_for_group(&seqs, viewers, &caught)?)
        {
            continue;
        }
        out.character_memories.push(m);
    }

    // 5. episodes
    {
        let sql = format!(
            "{LINE}, ranked AS (
                SELECT t.id, t.lineage_id, t.start_seq, t.end_seq, t.summary, t.title,
                       t.story_date, t.status, t.pinned, t.suppressed, t.user_override, t.created_rev,
                       row_number() OVER (
                           PARTITION BY t.lineage_id
                           ORDER BY l.depth ASC, t.created_rev DESC
                       ) AS rn
                FROM line l
                JOIN episodes t ON t.story_id = l.story_id
                WHERE t.end_seq <= l.upto_seq AND t.created_rev <= l.upto_rev
            )
            SELECT id, lineage_id, start_seq, end_seq, summary, title, story_date,
                   status, pinned, suppressed, user_override
            FROM ranked
            WHERE rn = 1 AND (?2 OR (NOT suppressed AND status = 'active'))
            ORDER BY created_rev, id"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut w_stmt = tx.prepare_cached(
            "SELECT person_id FROM episode_witnesses WHERE episode_id = ?1 ORDER BY person_id",
        )?;
        let mut src_stmt = tx.prepare_cached(
            "SELECT event_seq FROM memory_sources WHERE memory_kind=?1 AND memory_id=?2",
        )?;
        let mut rows = stmt.query(params![story, include_inactive])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let lineage_id: String = r.get(1)?;
            let end_seq: i64 = r.get(3)?;
            let pinned: bool = r.get(8)?;
            let suppressed: bool = r.get(9)?;
            let user_override: bool = r.get(10)?;
            let status = inv.effective_status("episode", &id, user_override, r.get(7)?);
            let active = !suppressed && status == "active";
            if !active && !include_inactive {
                continue;
            }
            let witness_ids = fetch_witnesses(&mut w_stmt, &id)?;
            if !caught.all_know(destination, end_seq, &witness_ids) {
                continue;
            }
            // A summary may span several source events. Only expand scene-only
            // episodes, even when the last event happens to be in the scene.
            if !all_present(destination, &witness_ids) {
                let seqs = fetch_sources_with_anchor(&mut src_stmt, "episode", &id, end_seq)?;
                resolver.resolve_seqs(seqs.iter().copied())?;
                if seqs.iter().any(|seq| {
                    resolver
                        .events
                        .get(seq)
                        .is_none_or(|e| e.channel != "scene")
                }) {
                    continue;
                }
            }
            out.episodes.push(Summary {
                title: r.get(5)?,
                story_date: r.get(6)?,
                version: Version {
                    key1: lineage_id.clone(),
                    key2: None,
                    anchor: end_seq,
                    kind: "episode".into(),
                    id,
                    status,
                    pinned,
                    suppressed,
                    user_override,
                    scope: None,
                },
                lineage_id,
                start_seq: r.get(2)?,
                end_seq,
                summary: r.get(4)?,
                witness_ids,
            });
        }
    }

    // 6. arc_blocks
    {
        let sql = if ops_installed {
            format!(
                "{LINE}, ranked AS (
                    SELECT b.id, b.lineage_id, b.arc_id, b.start_seq, b.end_seq, b.summary, b.title,
                           b.status, b.pinned, b.suppressed, b.user_override, b.created_rev,
                           row_number() OVER (
                               PARTITION BY b.lineage_id
                               ORDER BY l.depth ASC, b.created_rev DESC
                           ) AS rn
                    FROM line l
                    JOIN arc_blocks b ON b.story_id = l.story_id
                    WHERE b.end_seq <= l.upto_seq AND b.created_rev <= l.upto_rev
                )
                SELECT r.id, r.lineage_id, r.start_seq, r.end_seq, r.summary, r.title, a.end_date,
                       r.status, r.pinned, r.suppressed, r.user_override
                FROM ranked r
                JOIN arcs a ON a.id = r.arc_id
                WHERE r.rn = 1 AND (?2 OR (NOT r.suppressed AND r.status = 'active'))
                ORDER BY r.created_rev, r.id"
            )
        } else {
            format!(
                "{LINE}, ranked AS (
                    SELECT b.id, b.lineage_id, b.start_seq, b.end_seq, b.summary,
                           b.status, b.pinned, b.suppressed, b.user_override, b.created_rev,
                           row_number() OVER (
                               PARTITION BY b.lineage_id
                               ORDER BY l.depth ASC, b.created_rev DESC
                           ) AS rn
                    FROM line l
                    JOIN arc_blocks b ON b.story_id = l.story_id
                    WHERE b.end_seq <= l.upto_seq AND b.created_rev <= l.upto_rev
                )
                SELECT id, lineage_id, start_seq, end_seq, summary, '', '',
                       status, pinned, suppressed, user_override
                FROM ranked
                WHERE rn = 1 AND (?2 OR (NOT suppressed AND status = 'active'))
                ORDER BY created_rev, id"
            )
        };
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut w_stmt = tx.prepare_cached(
            "SELECT person_id FROM arc_block_witnesses WHERE block_id = ?1 ORDER BY person_id",
        )?;
        let mut rows = stmt.query(params![story, include_inactive])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let lineage_id: String = r.get(1)?;
            let end_seq: i64 = r.get(3)?;
            let pinned: bool = r.get(8)?;
            let suppressed: bool = r.get(9)?;
            let user_override: bool = r.get(10)?;
            let status = inv.effective_status("arc_block", &id, user_override, r.get(7)?);
            let active = !suppressed && status == "active";
            if !active && !include_inactive {
                continue;
            }
            let witness_ids = fetch_witnesses(&mut w_stmt, &id)?;
            if !caught.all_know(destination, end_seq, &witness_ids) {
                continue;
            }
            out.arc_blocks.push(Summary {
                title: r.get(5)?,
                story_date: r.get(6)?,
                version: Version {
                    key1: lineage_id.clone(),
                    key2: None,
                    anchor: end_seq,
                    kind: "arc_block".into(),
                    id,
                    status,
                    pinned,
                    suppressed,
                    user_override,
                    scope: None,
                },
                lineage_id,
                start_seq: r.get(2)?,
                end_seq,
                summary: r.get(4)?,
                witness_ids,
            });
        }
    }

    // 7. arcs (only included when viewers is empty)
    if viewers_empty {
        let mut arc_items = Vec::new();
        collect_kind_versions(tx, story, "arc", &inv, &mut arc_items)?;
        for (_, v) in arc_items {
            let active = !v.suppressed && v.status == "active";
            if active || include_inactive {
                out.arcs.push(v);
            }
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
    if !viewers_empty && ops_installed {
        let mut anchor_seqs: Vec<i64> = out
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
            )
            .filter(|&n| n > 0)
            .collect();
        anchor_seqs.sort_unstable();
        anchor_seqs.dedup();
        resolver.resolve_seqs(anchor_seqs.iter().copied())?;
        for seq in anchor_seqs {
            let e = resolver
                .events
                .get(&seq)
                .ok_or(story_core::EVENT_NOT_FOUND)?;
            out.origin_dates.insert(seq, story_date(e.at_ms));
        }
    }
    Ok(out)
}

pub fn validate_viewers(tx: &Transaction<'_>, ids: &[String]) -> Result<()> {
    if ids.is_empty() || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(INVALID);
    }
    let mut stmt = tx.prepare_cached("SELECT 1 FROM person WHERE id=? AND deleted_at IS NULL")?;
    for id in ids {
        if id.trim().is_empty() || !stmt.exists([id])? {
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
    let arcs = winners(tx, story, Some("arc"))?;
    if blocks.is_empty() {
        return Ok(vec![]);
    }
    let mut result = vec![];
    let mut stmt = tx.prepare_cached(
        "SELECT 1 FROM arc_block_memberships WHERE block_id=?1
         AND (arc_id=?2 OR arc_id=(SELECT source_arc_id FROM arc_version_sources WHERE arc_id=?2))",
    )?;
    for v in arcs {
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
    let stale_anchors: Vec<i64> = winners(tx, story, None)?
        .into_iter()
        .filter(|v| matches!(v.status.as_str(), "stale" | "expired") && v.anchor > 0)
        .map(|v| v.anchor)
        .collect();
    let mut stale = 0;
    if !stale_anchors.is_empty() {
        let mut resolver = BranchEventResolver::new(tx, story);
        resolver.resolve_seqs(stale_anchors.iter().copied())?;
        for seq in stale_anchors {
            let e = resolver
                .events
                .get(&seq)
                .ok_or(story_core::EVENT_NOT_FOUND)?;
            if e.channel == channel {
                stale += 1;
            }
        }
    }
    Ok(tx
        .prepare_cached(
            "SELECT coalesce(max(last_extracted_seq),0),coalesce(max(last_compressed_seq),0)
             FROM memory_extraction_watermarks WHERE story_id=? AND channel=?",
        )?
        .query_row([story, channel], |r| Ok((r.get(0)?, r.get(1)?, stale)))?)
}
