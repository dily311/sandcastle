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
pub type ReadAnnotation = Annotation;

/// Reader marks in story order. Resolve the lineage winner before checking
/// visibility, so a deleted shadow cannot uncover an ancestor's annotation.
pub fn list_annotations(
    tx: &Transaction<'_>,
    story_id: &str,
    viewer_id: &str,
    kind: Option<&str>,
) -> Result<Vec<ReadAnnotation>> {
    if !matches!(kind, None | Some("highlight" | "bookmark" | "note")) {
        return Err(INVALID);
    }
    let story = validate(tx, story_id, viewer_id)?;
    let cast = if came_from_phone(&story) {
        Some(
            list_cast(tx, story_id)?
                .into_iter()
                .map(|m| m.person_id)
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let mut stmt = tx.prepare_cached(&format!(
        "{LINE}
         SELECT a.*, e.channel, e.kind AS event_kind,
                (SELECT json_group_array(person_id) FROM event_audience
                 WHERE story_id=e.story_id AND seq=e.seq) AS audience
         FROM read_annotations a JOIN event e ON e.seq=a.event_seq AND e.story_id=(
             SELECT l.story_id FROM line l JOIN event w ON w.story_id=l.story_id
             WHERE w.seq=a.event_seq AND w.seq<=l.upto_seq ORDER BY l.depth LIMIT 1)
         WHERE a.story_id=?1 AND a.viewer_id=?2 AND a.deleted_at IS NULL
           AND (?3 IS NULL OR a.kind=?3) AND e.deleted=0 AND e.purged=0
           AND (a.kind<>'highlight' OR a.event_rev=e.rev)
         ORDER BY a.event_seq,a.id"
    ))?;
    let mut rows = stmt.query(params![story_id, viewer_id, kind])?;
    let mut marks = Vec::new();
    while let Some(row) = rows.next()? {
        let kind: String = row.get("event_kind")?;
        let channel: String = row.get("channel")?;
        let audience: Vec<String> =
            serde_json::from_value(row.get("audience")?).map_err(|_| INVALID)?;
        if !BOOKKEEPING.contains(&kind.as_str())
            && reader_sees_event_fields(Some(viewer_id), cast.as_deref(), &channel, &audience)
        {
            marks.push(annotation(row)?);
        }
    }
    Ok(marks)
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
fn validate(tx: &Transaction<'_>, id: &str, viewer: &str) -> Result<StoryRecord> {
    let record = story(tx, id)?;
    if viewer.trim().is_empty()
        || !tx
            .prepare("SELECT 1 FROM person WHERE id=? AND deleted_at IS NULL")?
            .exists([viewer])?
    {
        return Err(INVALID);
    }
    Ok(record)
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

#[test]
fn annotations_follow_viewer_kind_lineage_and_revision() -> Result<()> {
    let mut conn = rusqlite::Connection::open_in_memory()?;
    conn.execute_batch(SCHEMA_V1_SQL)?;
    conn.execute_batch(GENERATION_MIGRATION.sql)?;
    conn.execute_batch(SURFACES_MIGRATION.sql)?;
    let tx = conn.transaction()?;
    tx.execute_batch("
        INSERT INTO person(id,kind,name,created_at,updated_at) VALUES
            ('a','persona','a',0,0),('b','persona','b',0,0);
        INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at) VALUES('s','s','a',0,0,0);
        INSERT INTO story(id,title,persona_id,clock_at,created_at,updated_at,parent_id,fork_seq,fork_revision)
            VALUES('branch','b','a',0,0,0,'s',3,1);
        INSERT INTO event(story_id,seq,uid,at_ms,real_at_ms,channel,kind,body,rev,deleted) VALUES
            ('s',1,'1',0,0,'scene','user','',2,0),('s',2,'2',0,0,'dm:b','user','',1,0),
            ('s',3,'3',0,0,'scene','user','',1,0),('branch',3,'4',0,0,'scene','user','',1,1);
        INSERT INTO read_annotations(id,story_id,viewer_id,event_seq,event_rev,kind,color,note,created_at,updated_at,deleted_at) VALUES
            ('z','branch','a',1,1,'bookmark','','',0,0,NULL),('a','branch','a',1,2,'note','','',0,0,NULL),
            ('other','branch','b',1,1,'note','','',0,0,NULL),('parent','s','a',1,1,'note','','',0,0,NULL),
            ('stale','branch','a',1,1,'highlight','','',0,0,NULL),('gone','branch','a',1,2,'note','','',0,0,1),
            ('hidden','branch','a',2,1,'bookmark','','',0,0,NULL),('shadow','branch','a',3,1,'bookmark','','',0,0,NULL);")?;
    let ids = |kind| -> Result<Vec<String>> {
        Ok(list_annotations(&tx, "branch", "a", kind)?
            .into_iter()
            .map(|m| m.id)
            .collect())
    };
    assert_eq!(ids(None)?, ["a", "z"]);
    assert_eq!(ids(Some("bookmark"))?, ["z"]);
    assert!(ids(Some("invalid")).is_err());
    tx.execute_batch(
        "INSERT INTO event_audience(story_id,seq,person_id) VALUES ('s',2,'a'),('s',2,'b');
        UPDATE story SET meta_json='{\"fromDaily\":true}' WHERE id='branch';",
    )?;
    assert_eq!(ids(Some("bookmark"))?, ["z"]);
    tx.execute("INSERT INTO story_cast VALUES('branch','b',0)", [])?;
    assert_eq!(ids(Some("bookmark"))?, ["z", "hidden"]);
    let mut record = story(&tx, "s")?;
    for (meta, expected) in [
        (r#"{"fromDaily":true}"#, true),
        (r#"{"fromDaily":"true"}"#, false),
        ("bad", false),
    ] {
        record.meta_json = meta.into();
        assert_eq!(came_from_phone(&record), expected);
    }
    Ok(())
}
