use crate::{
    add_cast, fork_surfaces, model::*, new_id, now_ms, surfaces_installed, Result,
    StoryCoreError as Error, INVALID,
};
use rusqlite::{params, OptionalExtension, Row, Transaction};

// Both cutoffs are cumulative, including when an intermediate shadow is bypassed.
pub const LINE: &str = "WITH RECURSIVE line(story_id,depth,upto_seq,upto_rev) AS (
 SELECT id,0,9223372036854775807,9223372036854775807 FROM story WHERE id=?1
 UNION ALL SELECT s.parent_id,l.depth+1,min(l.upto_seq,s.fork_seq),min(l.upto_rev,s.fork_revision)
 FROM line l JOIN story s ON s.id=l.story_id WHERE s.parent_id IS NOT NULL
)";
pub type LineageEntry = (String, i64, i64, i64);
pub fn lineage_of(tx: &Transaction<'_>, id: &str) -> Result<Vec<LineageEntry>> {
    let mut stmt = tx.prepare(&format!("{LINE} SELECT * FROM line ORDER BY depth"))?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn bump_revision(tx: &Transaction<'_>) -> Result<i64> {
    Ok(tx.query_row(
        "UPDATE story_meta SET revision=revision+1 WHERE id=1 RETURNING revision",
        [],
        |r| r.get(0),
    )?)
}

const STORY_MISSING: Error = Error::Domain("STORY_NOT_FOUND");
const PERSON_MISSING: Error = Error::Domain("PERSON_NOT_FOUND");
pub fn tip_seq(tx: &Transaction<'_>, id: &str) -> Result<i64> {
    tx.query_row(
        "SELECT max(coalesce(fork_seq, 0), coalesce((SELECT max(seq) FROM event WHERE story_id=?1),
                 0))
             FROM story WHERE id=?1 AND deleted_at IS NULL AND purged=0",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(STORY_MISSING)
}

pub fn tip_seq_including_deleted(tx: &Transaction<'_>, id: &str) -> Result<i64> {
    tx.query_row(
        "SELECT max(coalesce(fork_seq, 0), coalesce((SELECT max(seq) FROM event WHERE story_id=?1),
                 0))
             FROM story WHERE id=?1 AND purged=0",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(STORY_MISSING)
}

fn person_row(r: &Row<'_>) -> rusqlite::Result<PersonRecord> {
    Ok(PersonRecord {
        id: r.get("id")?,
        kind: r.get("kind")?,
        name: r.get("name")?,
        card_json: r.get("card_json")?,
        meta_json: r.get("meta_json")?,
        deleted_at_ms: r.get("deleted_at")?,
        created_at_ms: r.get("created_at")?,
        updated_at_ms: r.get("updated_at")?,
    })
}

pub fn person_name(tx: &Transaction<'_>, id: &str) -> Result<String> {
    tx.query_row(
        "SELECT name FROM person WHERE id=? AND deleted_at IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(PERSON_MISSING)
}

pub fn create_person(tx: &Transaction<'_>, x: CreatePersonInput) -> Result<PersonRecord> {
    bump_revision(tx)?;
    Ok(tx.query_row(
        "INSERT INTO person(id,kind,name,card_json,meta_json,created_at,updated_at)
 VALUES(?1,?2,?3,coalesce(?4,'{}'),coalesce(?5,'{}'),?6,?6) RETURNING *",
        params![
            x.id.unwrap_or_else(new_id),
            x.kind,
            x.name,
            x.card_json,
            x.meta_json,
            now_ms()
        ],
        person_row,
    )?)
}

pub fn list_people(tx: &Transaction<'_>, deleted: bool) -> Result<Vec<PersonRecord>> {
    let mut stmt =
        tx.prepare("SELECT * FROM person WHERE ? OR deleted_at IS NULL ORDER BY created_at,id")?;
    let rows = stmt.query_map([deleted], person_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub const GLOBAL_CAP_HOURS: u32 = 24;
pub fn effective_clock(
    clock: &StoryClockSnapshot,
    now_real_ms: i64,
    global_cap_hours: u32,
) -> (i64, bool) {
    let stored = clock.stored_clock_at_ms;
    if clock.driver != "realtime" || clock.paused {
        return (stored, false);
    }
    let delta = now_real_ms
        .saturating_sub(clock.anchor_real_at_ms.unwrap_or(now_real_ms))
        .max(0);
    let cap = i64::from(clock.story_cap_hours.unwrap_or(global_cap_hours)) * 3_600_000;
    let exceeded = cap > 0 && delta > cap;
    (
        stored.saturating_add(if exceeded { cap } else { delta }),
        exceeded,
    )
}

fn story_row(r: &Row<'_>) -> rusqlite::Result<StoryRecord> {
    let mut clock = StoryClockSnapshot {
        story_id: r.get("id")?,
        driver: r.get("clock_driver")?,
        stored_clock_at_ms: r.get("clock_at")?,
        anchor_real_at_ms: r.get("clock_anchor_real_at")?,
        paused: r.get("clock_paused")?,
        story_cap_hours: r.get("clock_cap_hours")?,
        effective_clock_at_ms: 0,
        cap_exceeded: false,
    };
    (clock.effective_clock_at_ms, clock.cap_exceeded) =
        effective_clock(&clock, now_ms(), GLOBAL_CAP_HOURS);
    Ok(StoryRecord {
        id: r.get("id")?,
        title: r.get("title")?,
        parent_id: r.get("parent_id")?,
        fork_seq: r.get("fork_seq")?,
        fork_revision: r.get("fork_revision")?,
        persona_id: r.get("persona_id")?,
        clock,
        cache_epoch: r.get("cache_epoch")?,
        meta_json: r.get("meta_json")?,
        deleted_at_ms: r.get("deleted_at")?,
        purged: r.get("purged")?,
        created_at_ms: r.get("created_at")?,
        updated_at_ms: r.get("updated_at")?,
    })
}

pub fn story(tx: &Transaction<'_>, id: &str) -> Result<StoryRecord> {
    tx.query_row(
        "SELECT * FROM story WHERE id=? AND deleted_at IS NULL AND purged=0",
        [id],
        story_row,
    )
    .optional()?
    .ok_or(STORY_MISSING)
}

pub fn create_story(tx: &Transaction<'_>, x: CreateStoryInput) -> Result<StoryRecord> {
    if let Some(id) = &x.persona_id {
        person_name(tx, id)?;
    }
    bump_revision(tx)?;
    let record = tx.query_row(
        "INSERT INTO story(id, title, persona_id, clock_driver, clock_at, clock_cap_hours,
                 meta_json, created_at, updated_at, clock_anchor_real_at)
             VALUES(?1,?2,?3,?4,?5,?6, coalesce(?7, '{}'),?8,?8,
                 CASE WHEN ?4='realtime' THEN ?8 END) RETURNING *",
        params![
            x.id.unwrap_or_else(new_id),
            x.title,
            x.persona_id,
            x.clock_driver,
            x.initial_clock_at_ms,
            x.clock_cap_hours,
            x.meta_json,
            now_ms(),
        ],
        story_row,
    )?;
    if surfaces_installed(tx)? {
        add_cast(tx, &record.id, record.persona_id.iter())?;
    }
    Ok(record)
}

pub fn list_stories(tx: &Transaction<'_>, deleted: bool) -> Result<Vec<StoryRecord>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM story WHERE purged=0 AND (? OR deleted_at IS NULL) ORDER BY created_at,id",
    )?;
    let rows = stmt.query_map([deleted], story_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn set_clock(tx: &Transaction<'_>, x: SetClockInput) -> Result<StoryClockSnapshot> {
    let c = story(tx, &x.story_id)?.clock;
    let cap = if x.clear_story_cap == Some(true) {
        None
    } else {
        x.story_cap_hours.or(c.story_cap_hours)
    };
    bump_revision(tx)?;
    Ok(tx
        .query_row(
            "UPDATE story SET clock_driver=?2,clock_at=?3,clock_paused=?4,clock_cap_hours=?5,
 clock_anchor_real_at=CASE WHEN ?2='realtime' THEN ?6 END,updated_at=?6 WHERE id=?1 RETURNING *",
            params![
                x.story_id,
                x.driver.unwrap_or(c.driver),
                x.clock_at_ms.unwrap_or(c.effective_clock_at_ms),
                x.paused.unwrap_or(c.paused),
                cap,
                now_ms()
            ],
            story_row,
        )?
        .clock)
}

pub fn fork_story(
    tx: &Transaction<'_>,
    parent: &str,
    seq: i64,
    title: &str,
) -> Result<StoryRecord> {
    if !(1..=tip_seq(tx, parent)?).contains(&seq) {
        return Err(Error::Domain("FORK_SEQ_OUT_OF_RANGE"));
    }
    let rev = bump_revision(tx)?;
    let child=tx.query_row(
        "INSERT INTO story(id, title, parent_id, fork_seq, fork_revision, persona_id, clock_driver,
                 clock_at, clock_anchor_real_at, clock_paused, clock_cap_hours, meta_json, created_at,
                 updated_at)
             SELECT ?1,?2, id,?3,?4, persona_id, clock_driver, clock_at, clock_anchor_real_at,
                 clock_paused, clock_cap_hours, meta_json,?5,?5 FROM story WHERE id=?6 RETURNING *",
        params![new_id(), title, seq, rev, now_ms(), parent],
        story_row,
    )?;
    crate::library::fork_library(tx, parent, &child.id, seq)?;
    crate::recompute_all_watermarks(tx, &child.id)?;
    if surfaces_installed(tx)? {
        fork_surfaces(tx, parent, &child.id, seq)?;
    }
    Ok(child)
}

pub fn soft_delete(tx: &Transaction<'_>, kind: &str, id: &str) -> Result<i64> {
    let missing = match kind {
        "person" => PERSON_MISSING,
        "story" => STORY_MISSING,
        _ => return Err(INVALID),
    };
    let at = now_ms();
    if tx.execute(
        &format!(
            "UPDATE {kind} SET deleted_at=?1,updated_at=?1 WHERE id=?2 AND deleted_at IS NULL"
        ),
        params![at, id],
    )? == 0
    {
        return Err(missing);
    }
    bump_revision(tx)?;
    Ok(at)
}
