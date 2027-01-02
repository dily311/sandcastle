use super::*;
use std::collections::BTreeSet;
use story_core::{bump_revision, event_audience, new_id, now_ms, tip_seq, StoryCoreError, INVALID};

fn origin(tx: &Transaction<'_>, story: &str, seq: Option<i64>) -> Result<i64> {
    let seq = seq.unwrap_or(tip_seq(tx, story)?);
    if seq < 0 {
        return Err(INVALID);
    }
    Ok(seq)
}

fn scope(
    tx: &Transaction<'_>,
    story: &str,
    seqs: &[i64],
    provided: Option<Vec<String>>,
) -> Result<BTreeSet<String>> {
    let mut ids = provided.map(BTreeSet::from_iter);
    for &seq in seqs {
        let audience = event_audience(tx, story, seq)?;
        if let Some(set) = &mut ids {
            set.retain(|p| audience.contains(p))
        } else {
            ids = Some(audience.into_iter().collect())
        }
    }
    Ok(ids.unwrap_or_default())
}

pub(crate) fn track(
    tx: &Transaction<'_>,
    story: &str,
    kind: &str,
    id: &str,
    seqs: &[i64],
    ids: impl IntoIterator<Item = String>,
) -> Result<()> {
    if let Some((table, _)) = witness_table(kind) {
        let mut stmt = tx.prepare(&format!("INSERT INTO {table} VALUES(?,?)"))?;
        for person in ids {
            stmt.execute(params![id, person])?;
        }
    }
    if kind != "short_term_note" {
        for &seq in seqs {
            tx.execute(
                "INSERT INTO memory_sources VALUES(?,?,?,?)",
                params![kind, id, story, seq],
            )?;
        }
    }
    Ok(())
}

fn single_source(seq: i64) -> Vec<i64> {
    if seq > 0 {
        vec![seq]
    } else {
        vec![]
    }
}

/// The room of the event a note came from. A note of no event belongs to the scene.
pub(crate) fn note_channel(tx: &Transaction<'_>, story: &str, seq: i64) -> Result<String> {
    if seq <= 0 {
        return Ok("scene".into());
    }
    Ok(story_core::winner(tx, story, seq)?.channel)
}

pub fn upsert_short_term(
    tx: &Transaction<'_>,
    x: UpsertShortTermNoteInput,
) -> Result<ShortTermNote> {
    let seq = origin(tx, &x.story_id, x.origin_seq)?;
    let ids = scope(tx, &x.story_id, &single_source(seq), x.witness_ids)?;
    let id = new_id();
    let rev = bump_revision(tx)?;
    tx.execute(
        "INSERT INTO short_term_notes(id, story_id, kind, note_key, body, origin_seq, pinned,
                 created_rev, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",
        params![
            id,
            x.story_id,
            x.kind,
            x.note_key,
            x.body,
            seq,
            x.pinned.unwrap_or_default(),
            rev,
            now_ms(),
        ],
    )?;
    if crate::read::scoped_notes(tx)? {
        let channel = note_channel(tx, &x.story_id, seq)?;
        let people: Vec<String> = ids.iter().cloned().collect();
        tx.execute(
            "UPDATE short_term_notes SET channel=?2,audience_key=?3 WHERE id=?1",
            params![id, channel, story_core::audience_key(&channel, &people)],
        )?;
    }
    track(tx, &x.story_id, "short_term_note", &id, &[], ids)?;
    short_term_note(tx, &id)
}

pub fn upsert_world_fact(tx: &Transaction<'_>, x: UpsertWorldFactInput) -> Result<WorldFact> {
    let seq = origin(tx, &x.story_id, x.origin_seq)?;
    let seqs = single_source(seq);
    let ids = scope(tx, &x.story_id, &seqs, x.witness_ids)?;
    let id = new_id();
    let rev = bump_revision(tx)?;
    tx.execute(
        "INSERT INTO world_facts(id, story_id, kind, fact_key, title, detail, status, origin_seq,
                 created_rev, story_date, volatile, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6, coalesce(?7, 'ongoing'),?8,?9,?10,?11,?12,?12)",
        params![
            id,
            x.story_id,
            x.kind,
            x.fact_key,
            x.title,
            x.detail,
            x.status,
            seq,
            rev,
            x.story_date.unwrap_or_default(),
            x.volatile.unwrap_or_default(),
            now_ms(),
        ],
    )?;
    track(tx, &x.story_id, "world_fact", &id, &seqs, ids)?;
    world_fact(tx, &id)
}

fn owner_origin(tx: &Transaction<'_>, story: &str, seq: Option<i64>, owner: &str) -> Result<i64> {
    let seq = origin(tx, story, seq)?;
    if seq > 0 && !event_audience(tx, story, seq)?.iter().any(|p| p == owner) {
        return Err(INVALID);
    }
    Ok(seq)
}

pub fn upsert_belief(tx: &Transaction<'_>, x: UpsertBeliefInput) -> Result<CharacterBelief> {
    let seq = owner_origin(tx, &x.story_id, x.origin_seq, &x.owner_id)?;
    let rev = bump_revision(tx)?;
    let id = new_id();
    tx.execute(
        "INSERT INTO character_beliefs(id, story_id, owner_id, topic_key, value, detail,
                 source_kind, origin_fact_id, origin_seq, created_rev, is_private, updated_at)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            id,
            x.story_id,
            x.owner_id,
            x.topic_key,
            x.value,
            x.detail,
            x.source_kind,
            x.origin_fact_id,
            seq,
            rev,
            x.is_private,
            now_ms(),
        ],
    )?;
    track(
        tx,
        &x.story_id,
        "character_belief",
        &id,
        &single_source(seq),
        [],
    )?;
    character_belief(tx, &id)
}

#[derive(Default)]
pub struct CharacterMemoryInput {
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub story_date: String,
    pub origin_seq: Option<i64>,
    pub is_private: bool,
}

pub fn upsert_character_memory(
    tx: &Transaction<'_>,
    x: CharacterMemoryInput,
) -> Result<CharacterMemory> {
    let seq = owner_origin(tx, &x.story_id, x.origin_seq, &x.owner_id)?;
    let id = new_id();
    let rev = bump_revision(tx)?;
    tx.execute(
        "INSERT INTO character_memories(id, story_id, owner_id, topic_key, summary, emotion,
                 tension, story_date, origin_seq, created_rev, is_private, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12)",
        params![
            id,
            x.story_id,
            x.owner_id,
            x.topic_key,
            x.summary,
            x.emotion,
            x.tension,
            x.story_date,
            seq,
            rev,
            x.is_private,
            now_ms(),
        ],
    )?;
    track(
        tx,
        &x.story_id,
        "character_memory",
        &id,
        &single_source(seq),
        [],
    )?;
    character_memory(tx, &id)
}

pub struct SummaryInput {
    pub story_id: String,
    pub lineage_id: String,
    pub start_seq: i64,
    pub end_seq: i64,
    pub summary: String,
    pub source_seqs: Vec<i64>,
    pub witness_ids: Option<Vec<String>>,
}

pub struct ArcBlockInput {
    pub arc_lineage_id: String,
    pub witness_key: String,
    pub tier: u8,
    pub title: String,
    pub parents: Vec<(String, String)>,
}

pub fn append_episode(
    tx: &Transaction<'_>,
    input: SummaryInput,
    title: &str,
    date: &str,
) -> Result<String> {
    append_summary(tx, input, None, title, date)
}

pub fn append_arc_block(
    tx: &Transaction<'_>,
    input: SummaryInput,
    block: ArcBlockInput,
) -> Result<String> {
    append_summary(tx, input, Some(block), "", "")
}

fn append_summary(
    tx: &Transaction<'_>,
    mut x: SummaryInput,
    block: Option<ArcBlockInput>,
    title: &str,
    date: &str,
) -> Result<String> {
    let story = &x.story_id;
    tip_seq(tx, story)?;
    x.source_seqs.sort_unstable();
    x.source_seqs.dedup();
    if x.start_seq < 1
        || x.source_seqs.is_empty()
        || x.source_seqs
            .iter()
            .any(|s| !(x.start_seq..=x.end_seq).contains(s))
    {
        return Err(INVALID);
    }
    let ids = scope(tx, story, &x.source_seqs, x.witness_ids)?;
    let id = new_id();
    let now = now_ms();
    let rev = bump_revision(tx)?;
    let ops = story_core::memory_ops_installed(tx)?;
    let prior = if ops {
        winners(tx, story, None)?
    } else {
        vec![]
    };
    let kind = if let Some(b) = block {
        let arc_id = new_id();
        tx.execute(
            "INSERT INTO arcs(id, lineage_id, story_id, tier, start_seq, end_seq, created_rev,
                 start_date, end_date, title, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7, '', '',?8,?9,?9)",
            params![
                arc_id,
                b.arc_lineage_id,
                story,
                b.tier,
                x.start_seq,
                x.end_seq,
                rev,
                b.title,
                now,
            ],
        )?;
        tx.execute(
            "INSERT INTO arc_blocks(id, lineage_id, arc_id, arc_lineage_id, story_id, start_seq,
                 end_seq, witness_key, created_rev, summary, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
            params![
                id,
                x.lineage_id,
                arc_id,
                b.arc_lineage_id,
                story,
                x.start_seq,
                x.end_seq,
                b.witness_key,
                rev,
                x.summary,
                now,
            ],
        )?;
        if ops {
            tx.execute(
                "INSERT INTO arc_block_memberships VALUES(?,?)",
                params![arc_id, id],
            )?;
            tx.execute(
                "UPDATE arc_blocks SET title=? WHERE id=?",
                params![b.title, id],
            )?;
        }
        for (kind, lineage) in b.parents {
            if ops {
                let parent = prior
                    .iter()
                    .find(|v| v.kind == kind && v.key1 == lineage)
                    .ok_or(INVALID)?;
                tx.execute(
                    "INSERT OR IGNORE INTO memory_version_edges VALUES(?,?,'arc_block',?,?,?)",
                    params![kind, parent.id, id, story, rev],
                )?;
                continue;
            }
            tx.execute(
                "INSERT INTO memory_edges VALUES(?,?,'arc_block',?,?) ON CONFLICT DO NOTHING",
                params![kind, lineage, x.lineage_id, story],
            )?;
        }
        "arc_block"
    } else {
        tx.execute(
            "INSERT INTO episodes(id, lineage_id, story_id, start_seq, end_seq, created_rev, story_date,
                 title, summary, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)",
            params![
                id,
                x.lineage_id,
                story,
                x.start_seq,
                x.end_seq,
                rev,
                date,
                title,
                x.summary,
                now,
            ],
        )?;
        "episode"
    };
    track(tx, story, kind, &id, &x.source_seqs, ids)?;
    if ops {
        if let Some(old) = prior
            .iter()
            .find(|v| v.kind == kind && v.key1 == x.lineage_id && v.status == "active")
        {
            invalidate_downstream_from_versions(tx, story, &[&old.id], rev, x.end_seq)?;
        }
        story_core::recompute_all_watermarks(tx, story)?;
    }
    Ok(id)
}

pub enum Mutation {
    Pin,
    Unpin,
    Suppress,
    Unsuppress,
    Edit(String),
}

pub fn mutate_item(
    tx: &Transaction<'_>,
    story: &str,
    kind: &str,
    item_id: &str,
    action: Mutation,
) -> Result<(Version, i64)> {
    let mut v = winners(tx, story, Some(kind))?
        .into_iter()
        .find(|v| v.id == item_id)
        .ok_or(StoryCoreError::Domain("MEMORY_ITEM_NOT_FOUND"))?;
    // Only identifiers from this closed set enter the SQL. Preserve every kind-specific column.
    let (table, content, copy) = match kind {
        "short_term_note" => ("short_term_notes", "body", "kind,note_key,origin_seq,scope_chapter_seq"),
        "world_fact" => (
            "world_facts",
            "title",
            "kind,fact_key,detail,origin_seq,story_date,volatile",
        ),
        "character_belief" => (
            "character_beliefs",
            "value",
            "owner_id,topic_key,detail,source_kind,origin_fact_id,origin_seq,is_private",
        ),
        "character_memory" => (
            "character_memories",
            "summary",
            "owner_id,topic_key,emotion,tension,origin_seq,story_date,is_private",
        ),
        "episode" => (
            "episodes",
            "summary",
            "lineage_id,start_seq,end_seq,story_date,title,quotes_json,source_hash",
        ),
        "arc_block" => (
            "arc_blocks",
            "summary",
            "lineage_id,arc_id,arc_lineage_id,start_seq,end_seq,witness_key,quotes_json,source_hash",
        ),
        "arc" => ("arcs", "title", "lineage_id,tier,start_seq,end_seq,start_date,end_date"),
        _ => return Err(INVALID),
    };
    let ops = story_core::memory_ops_installed(tx)?;
    let copy = if ops && kind == "arc_block" {
        format!("{copy},title")
    } else {
        copy.to_owned()
    };
    let changed = matches!(
        action,
        Mutation::Edit(_) | Mutation::Suppress | Mutation::Unsuppress
    );
    let mut edit = None;
    match action {
        Mutation::Pin => v.pinned = true,
        Mutation::Unpin => v.pinned = false,
        Mutation::Suppress => v.suppressed = true,
        Mutation::Unsuppress => v.suppressed = false,
        Mutation::Edit(text) => {
            v.user_override = true;
            v.status = if kind == "world_fact" {
                "ongoing"
            } else {
                "active"
            }
            .into();
            edit = Some(text);
        }
    }
    let (created, stamp) = if kind == "character_belief" {
        ("", "")
    } else {
        (",created_at", ",?8")
    };
    let sql = format!(
        "INSERT INTO {table}(id,story_id,created_rev,status,pinned,suppressed,
                             user_override,updated_at{created},{content},{copy})
         SELECT ?1,?2,?3,?4,?5,?6,?7,?8{stamp},coalesce(?9,{content}),{copy}
         FROM {table} WHERE id=?10"
    );
    let rev = bump_revision(tx)?;
    v.id = new_id();
    tx.execute(
        &sql,
        params![
            v.id,
            story,
            rev,
            v.status,
            v.pinned,
            v.suppressed,
            v.user_override,
            now_ms(),
            edit,
            item_id
        ],
    )?;
    if kind == "arc" {
        tx.execute(
            "INSERT INTO arc_version_sources(arc_id, source_arc_id)
             VALUES (?1, coalesce((SELECT source_arc_id FROM arc_version_sources WHERE arc_id=?2), ?2))",
            params![v.id, item_id],
        )?;
    }
    track(
        tx,
        story,
        kind,
        &v.id,
        &sources(tx, kind, item_id)?,
        witnesses(tx, kind, item_id)?,
    )?;
    if ops {
        propagate(tx, story, item_id, &v, rev, edit.is_some(), changed)?;
    }
    Ok((v, rev))
}
