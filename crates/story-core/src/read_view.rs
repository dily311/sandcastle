use crate::*;
use rusqlite::{params, OptionalExtension, Row};
use std::collections::BTreeMap;

pub struct Annotation {
    pub id: String,
    pub story: String,
    pub viewer: String,
    pub seq: i64,
    pub kind: String,
    pub start: Option<u32>,
    pub end: Option<u32>,
    pub color: String,
    pub note: String,
    pub created: i64,
    pub updated: i64,
}
fn annotation(r: &Row<'_>) -> rusqlite::Result<Annotation> {
    Ok(Annotation {
        id: r.get("id")?,
        story: r.get("story_id")?,
        viewer: r.get("viewer_id")?,
        seq: r.get("event_seq")?,
        kind: r.get("kind")?,
        start: r.get("start_offset")?,
        end: r.get("end_offset")?,
        color: r.get("color")?,
        note: r.get("note")?,
        created: r.get("created_at")?,
        updated: r.get("updated_at")?,
    })
}
fn validate(tx: &Transaction<'_>, id: &str, viewer: &str) -> Result<()> {
    story(tx, id)?;
    if viewer.trim().is_empty()
        || !tx
            .prepare("SELECT 1 FROM person WHERE id=? AND deleted_at IS NULL")?
            .exists([viewer])?
    {
        return Err(INVALID);
    }
    Ok(())
}
fn visible(tx: &Transaction<'_>, id: &str, viewer: &str, seq: i64) -> Result<EventRecord> {
    let e = winner(tx, id, seq)?;
    if e.deleted || e.purged || !e.audience_ids.iter().any(|v| v == viewer) {
        return Err(EVENT_NOT_FOUND);
    }
    Ok(e)
}
pub fn annotate(tx: &Transaction<'_>, x: Annotation) -> Result<Annotation> {
    validate(tx, &x.story, &x.viewer)?;
    let e = visible(tx, &x.story, &x.viewer, x.seq)?;
    if x.kind == "highlight"
        && !matches!((x.start,x.end),(Some(a),Some(b)) if a<b && b as usize<=e.body.chars().count())
    {
        return Err(INVALID);
    }
    tx.query_row(
            "INSERT INTO read_annotations VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11,NULL) ON
             CONFLICT(id) DO UPDATE SET
             event_seq=?4,event_rev=?5,kind=?6,start_offset=?7,end_offset=?8,color=?9,note=?10,updated_at=?11,deleted_at=NULL
             WHERE story_id=?2 AND viewer_id=?3 RETURNING *",
        params![
            x.id,x.story,x.viewer,x.seq,e.rev,x.kind,x.start,x.end,x.color,x.note,now_ms()
        ],
        annotation,
    ).optional()?.ok_or(INVALID)
}

pub fn delete_annotation(
    tx: &Transaction<'_>,
    story_id: &str,
    viewer_id: &str,
    annotation_id: &str,
) -> Result<()> {
    validate(tx, story_id, viewer_id)?;
    let n = tx.execute(
        "UPDATE read_annotations SET deleted_at = ?4, updated_at = ?4
         WHERE id = ?1 AND story_id = ?2 AND viewer_id = ?3 AND deleted_at IS NULL",
        params![annotation_id, story_id, viewer_id, now_ms()],
    )?;
    if n == 0 {
        return Err(StoryCoreError::Domain("ANNOTATION_NOT_FOUND"));
    }
    bump_revision(tx)?;
    Ok(())
}

pub struct Progress {
    pub seq: i64,
    pub chapter: u32,
    pub updated: i64,
}
pub fn set_progress(
    tx: &Transaction<'_>,
    id: &str,
    viewer: &str,
    seq: i64,
    chapter: u32,
) -> Result<Progress> {
    validate(tx, id, viewer)?;
    let updated = now_ms();
    if seq != 0 {
        let e = visible(tx, id, viewer, seq)?;
        tx.execute(
            "INSERT INTO thread_read_states SELECT ?1,id,?2,?3,?4 FROM story_threads WHERE story_id=?1
             AND channel=?5 AND deleted_at IS NULL AND ?2 IN (SELECT value FROM
             json_each(participant_ids_json)) ON CONFLICT(story_id,thread_id,viewer_id) DO UPDATE SET
             last_read_seq=max(last_read_seq,?3),updated_at=?4",
        params![id, viewer, seq, updated, e.channel],
    )?;
    }
    tx.execute(
            "INSERT INTO read_progress VALUES(?,?,?,?,?) ON CONFLICT(story_id,viewer_id) DO UPDATE SET
             last_read_seq=excluded.last_read_seq,chapter_index=excluded.chapter_index,updated_at=excluded.updated_at",
        params![id, viewer, seq, chapter, updated],
    )?;
    Ok(Progress {
        seq,
        chapter,
        updated,
    })
}

pub struct Snapshot {
    pub era: String,
    pub chapters: Vec<Vec<EventRecord>>,
    pub annotations: Vec<Annotation>,
    pub progress: Option<Progress>,
}
pub fn snapshot(tx: &Transaction<'_>, id: &str, viewer: &str) -> Result<Snapshot> {
    validate(tx, id, viewer)?;
    let era = tx
        .query_row(
            "SELECT era_skin FROM story_era_settings WHERE story_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "modern".into());
    let mut events = timeline(tx, id, None, &[viewer.to_owned()], u32::MAX)?.events;
    events.retain(|e| {
        !crate::BOOKKEEPING_KINDS.contains(&e.kind.as_str()) && e.kind != crate::CAUGHT_UP
    });
    events.sort_by_key(|e| (e.at_ms, e.seq));
    let mut chapters: Vec<Vec<EventRecord>> = vec![];
    let mut visible = BTreeMap::new();
    let mut prev = None;
    for e in events {
        if e.kind == "transition"
            || e.kind == "chapter"
            || prev.is_none_or(|last: i64| {
                story_date(e.at_ms) != story_date(last)
                    || e.at_ms.saturating_sub(last) >= 14_400_000
            })
        {
            chapters.push(vec![]);
        }
        prev = Some(e.at_ms);
        visible.insert(e.seq, (chapters.len() as u32 - 1, e.rev));
        chapters.last_mut().ok_or(INVALID)?.push(e);
    }
    let mut stmt = tx.prepare(
        "SELECT * FROM read_annotations WHERE story_id=? AND viewer_id=? AND deleted_at IS NULL
             ORDER BY event_seq,id",
    )?;
    let rows = stmt.query_map([id, viewer], |r| {
        Ok((annotation(r)?, r.get::<_, i64>("event_rev")?))
    })?;
    let mut annotations = vec![];
    for row in rows {
        let (a, rev) = row?;
        if visible
            .get(&a.seq)
            .is_some_and(|(_, r)| a.kind != "highlight" || rev == *r)
        {
            annotations.push(a)
        }
    }
    let progress = tx
        .query_row(
            "SELECT last_read_seq,updated_at FROM read_progress WHERE story_id=? AND viewer_id=?",
            [id, viewer],
            |r| {
                let bound: i64 = r.get(0)?;
                let (seq, chapter) = visible
                    .range(..=bound)
                    .next_back()
                    .map_or((0, 0), |(&s, &(c, _))| (s, c));
                Ok(Progress {
                    seq,
                    chapter,
                    updated: r.get(1)?,
                })
            },
        )
        .optional()?;
    Ok(Snapshot {
        era,
        chapters,
        annotations,
        progress,
    })
}
pub fn style(era: &str, channel: &str) -> String {
    match channel.split(':').next().unwrap_or_default() {
        "scene" => "prose".into(),
        kind if era == "modern" => kind.into(),
        kind => format!("{era}_{kind}"),
    }
}
