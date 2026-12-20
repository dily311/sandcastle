use crate::*;
use rusqlite::{params, OptionalExtension, Row};

pub(crate) const WINS: &str = ", ranked AS (
 SELECT e.*,row_number() OVER (PARTITION BY e.seq ORDER BY l.depth) AS rank
 FROM line l JOIN event e USING(story_id) WHERE e.seq<=l.upto_seq AND (?2 IS NULL OR e.seq=?2)
), wins AS (
 SELECT *, (SELECT json_group_array(person_id ORDER BY person_id) FROM event_audience a
 WHERE a.story_id=r.story_id AND a.seq=r.seq) audience FROM ranked r WHERE rank=1
)";
fn event_row(id: &str, r: &Row<'_>) -> rusqlite::Result<EventRecord> {
    let json: serde_json::Value = r.get("audience")?;
    let audience_ids = serde_json::from_value(json).map_err(|_| rusqlite::Error::InvalidQuery)?;
    Ok(EventRecord {
        story_id: id.to_owned(),
        owner_story_id: r.get("story_id")?,
        seq: r.get("seq")?,
        uid: r.get("uid")?,
        origin_uid: r.get("origin_uid")?,
        at_ms: r.get("at_ms")?,
        real_at_ms: r.get("real_at_ms")?,
        channel: r.get("channel")?,
        kind: r.get("kind")?,
        actor_id: r.get("actor_id")?,
        actor_name: r.get("actor_name")?,
        place: r.get("place")?,
        body: r.get("body")?,
        audience_ids,
        meta_json: r.get("meta_json")?,
        deleted: r.get("deleted")?,
        purged: r.get("purged")?,
        rev: r.get("rev")?,
    })
}

pub fn winner(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<EventRecord> {
    tx.query_row(
        &format!("{LINE}{WINS} SELECT * FROM wins"),
        params![id, seq],
        |r| event_row(id, r),
    )
    .optional()?
    .ok_or(EVENT_NOT_FOUND)
}

pub fn event_audience(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<Vec<String>> {
    let e = winner(tx, id, seq)?;
    if e.deleted || e.purged {
        return Err(EVENT_NOT_FOUND);
    }
    Ok(e.audience_ids)
}

pub fn next_seq(tx: &Transaction<'_>, id: &str) -> Result<i64> {
    tip_seq(tx, id)?.checked_add(1).ok_or(INVALID)
}

pub fn append_event(tx: &Transaction<'_>, x: AppendEventInput) -> Result<EventRecord> {
    let id = &x.story_id;
    let clock = story(tx, id)?.clock;
    if surfaces_installed(tx)? {
        validate_canonical_channel_audience(
            tx,
            id,
            &x.channel,
            x.actor_id.as_slice(),
            &x.audience_ids,
        )?;
        add_cast(tx, id, x.actor_id.iter().chain(&x.audience_ids))?;
    }
    let seq = next_seq(tx, id)?;
    let name = x
        .actor_id
        .as_deref()
        .map(|p| person_name(tx, p))
        .transpose()?;
    let now = now_ms();
    bump_revision(tx)?;
    tx.execute(
        "INSERT INTO event(story_id, seq, uid, at_ms, real_at_ms, channel, kind, actor_id,
                 actor_name, place, body, meta_json)
             VALUES(?,?,?,?,?,?,?,?,?,?,?, coalesce(?, '{}'))",
        params![
            id,
            seq,
            x.uid.unwrap_or_else(new_id),
            x.at_ms.unwrap_or(clock.effective_clock_at_ms),
            now,
            x.channel,
            x.kind,
            x.actor_id,
            name,
            x.place,
            x.body,
            x.meta_json,
        ],
    )?;
    for person in x.audience_ids {
        person_name(tx, &person)?;
        tx.execute(
            "INSERT OR IGNORE INTO event_audience VALUES(?,?,?)",
            params![id, seq, person],
        )?;
    }
    tx.execute("UPDATE story SET updated_at=? WHERE id=?", params![now, id])?;
    winner(tx, id, seq)
}

fn snapshot(tx: &Transaction<'_>, target: &str, e: &EventRecord) -> Result<()> {
    tx.execute(
        "INSERT INTO event(story_id, seq, uid, origin_uid, at_ms, real_at_ms, channel, kind,
                 actor_id, actor_name, place, body, meta_json, deleted, purged, rev, base_rev,
                 origin_device_id)
             SELECT ?1, seq,?2, coalesce(origin_uid, uid), at_ms, real_at_ms, channel, kind, actor_id,
                 actor_name, place, body, meta_json, deleted, purged, rev, rev, origin_device_id
             FROM event WHERE story_id=?3 AND seq=?4",
        params![target, new_id(), e.owner_story_id, e.seq],
    )?;
    tx.execute(
        "INSERT INTO event_audience SELECT ?, seq,
                 person_id FROM event_audience WHERE story_id=? AND seq=?",
        params![target, e.owner_story_id, e.seq],
    )?;
    if memory_ops_installed(tx)? {
        tx.execute("INSERT INTO memory_generation_usages SELECT ?,event_seq,position,memory_kind,memory_id,label,story_date
        FROM memory_generation_usages WHERE story_id=? AND event_seq=?",params![target,e.owner_story_id,e.seq])?;
    }
    if library::installed(tx)? {
        let mut stmt = tx.prepare("SELECT id FROM event_swipes WHERE story_id=? AND seq=?")?;
        let ids = stmt
            .query_map(params![e.owner_story_id, e.seq], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for id in ids {
            tx.execute("INSERT INTO event_swipes SELECT ?,?,seq,swipe_index,body,is_active,created_at FROM event_swipes WHERE id=?",params![new_id(),target,id])?;
        }
    }
    Ok(())
}
const NO_SWIPE: StoryCoreError = StoryCoreError::Domain("SWIPE_NOT_FOUND");
pub enum EventMutation {
    EditBody(String),
    SelectSwipe(u32),
    SoftDelete,
    Purge,
}

pub fn mutate_event(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
    seq: i64,
    op: EventMutation,
) -> Result<EventRecord> {
    tip_seq(tx, id)?;
    let e = winner(tx, id, seq)?;
    if e.purged || (e.deleted && !matches!(op, EventMutation::Purge)) {
        return Err(EVENT_NOT_FOUND);
    }
    let swipes = library::installed(tx)?;
    let selected = if let EventMutation::SelectSwipe(index) = op {
        if !swipes {
            return Err(NO_SWIPE);
        }
        Some(
            tx.query_row(
                "SELECT body FROM event_swipes WHERE story_id=? AND seq=? AND swipe_index=?",
                params![e.owner_story_id, seq, index],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or(NO_SWIPE)?,
        )
    } else {
        None
    };
    let new_rev = bump_revision(tx)?;
    let mut children = tx.prepare(
        "SELECT id FROM story s WHERE parent_id=?1 AND fork_seq>=?2 AND purged=0
 AND NOT EXISTS(SELECT 1 FROM event WHERE story_id=s.id AND seq=?2)",
    )?;
    let ids = children
        .query_map(params![id, seq], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for child in ids {
        snapshot(tx, &child, &e)?;
    }
    let is_delete = matches!(op, EventMutation::SoftDelete | EventMutation::Purge);
    let ctx = MutationContext {
        branch_id: id,
        seq,
        new_rev,
        is_delete,
    };
    hook.before_event_mutated(tx, &ctx)?;
    if e.owner_story_id != id {
        snapshot(tx, id, &e)?;
    }
    let purge = matches!(op, EventMutation::Purge);
    let body = match op {
        EventMutation::EditBody(b) => {
            if swipes {
                tx.execute(
                    "UPDATE event_swipes SET body=? WHERE story_id=? AND seq=? AND is_active=1",
                    params![b, id, seq],
                )?;
            }
            b
        }
        EventMutation::SelectSwipe(index) => {
            tx.execute(
                "UPDATE event_swipes SET is_active=0 WHERE story_id=? AND seq=?",
                params![id, seq],
            )?;
            tx.execute(
                "UPDATE event_swipes SET is_active=1 WHERE story_id=? AND seq=? AND swipe_index=?",
                params![id, seq, index],
            )?;
            selected.ok_or(NO_SWIPE)?
        }
        EventMutation::SoftDelete => e.body,
        EventMutation::Purge => String::new(),
    };
    tx.execute(
        "UPDATE event SET body=?,deleted=?,purged=?,rev=rev+1 WHERE story_id=? AND seq=?",
        params![body, is_delete, purge, id, seq],
    )?;
    hook.after_event_mutated(tx, &ctx)?;
    if purge {
        if surfaces_installed(tx)? {
            tx.execute(
                "DELETE FROM read_annotations WHERE story_id=? AND event_seq=?",
                params![id, seq],
            )?;
        }
        if memory_ops_installed(tx)? {
            tx.execute(
                "DELETE FROM memory_generation_usages WHERE story_id=? AND event_seq=?",
                params![id, seq],
            )?;
        }
        if swipes {
            tx.execute(
                "DELETE FROM event_swipes WHERE story_id=? AND seq=?",
                params![id, seq],
            )?;
        }
        tx.execute(
            "DELETE FROM event_audience WHERE story_id=? AND seq=?",
            params![id, seq],
        )?;
    }
    tx.execute(
        "UPDATE story SET updated_at=?,cache_epoch=cache_epoch+1 WHERE id=?",
        params![now_ms(), id],
    )?;
    winner(tx, id, seq)
}

pub fn channel_range(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    start: i64,
    end: i64,
    limit: u32,
) -> Result<Vec<EventRecord>> {
    let mut stmt = tx.prepare(&format!(
        "{LINE}{WINS} SELECT * FROM wins WHERE channel=?3 AND seq BETWEEN ?4 AND ?5
         AND deleted=0 AND purged=0 ORDER BY seq LIMIT ?6"
    ))?;
    let rows = stmt.query_map(
        params![story, None::<i64>, channel, start, end, limit],
        |r| event_row(story, r),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn visible(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    query: Option<&str>,
    viewers: &[String],
    limit: u32,
) -> Result<Vec<EventRecord>> {
    // A trigram index cannot match one or two characters. Use a literal scan for these.
    let (predicate, needle) = match query {
        None => ("?5 IS NULL", None),
        Some(q) if q.chars().count() < 3 => {
            ("instr(lower(w.body),lower(?5))>0", Some(q.to_owned()))
        }
        Some(q) => (
            "(w.story_id,w.seq) IN (
            SELECT m.story_id,m.seq FROM event_body_fts f
            JOIN event_fts_map m ON f.rowid=m.id WHERE event_body_fts MATCH ?5
        )",
            Some(format!("\"{}\"", q.replace('"', "\"\""))),
        ),
    };
    let sql = format!(
        "{LINE}{WINS} SELECT * FROM wins w WHERE deleted=0 AND purged=0
 AND (?3 IS NULL OR channel=?3)
 AND NOT EXISTS(SELECT value FROM json_each(?4) EXCEPT SELECT value FROM json_each(w.audience))
 AND {predicate} ORDER BY seq DESC LIMIT ?6"
    );
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map(
        params![
            id,
            None::<i64>,
            channel,
            serde_json::json!(viewers),
            needle,
            limit
        ],
        |r| event_row(id, r),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn timeline(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    viewers: &[String],
    limit: u32,
) -> Result<StoryTimeline> {
    let story = story(tx, id)?;
    let (database_id, revision) =
        tx.query_row("SELECT database_id,revision FROM story_meta", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let mut events = visible(tx, id, channel, None, viewers, limit)?;
    events.reverse();
    Ok(StoryTimeline {
        story,
        database_id,
        revision,
        events,
    })
}

pub fn search(
    tx: &Transaction<'_>,
    id: &str,
    query: &str,
    viewers: &[String],
    limit: u32,
) -> Result<Vec<EventRecord>> {
    tip_seq(tx, id)?;
    if query.trim().is_empty() {
        return Err(INVALID);
    }
    visible(tx, id, None, Some(query), viewers, limit)
}

pub fn ensure_user_event(
    tx: &Transaction<'_>,
    request: &str,
    mut input: AppendEventInput,
) -> Result<()> {
    if surfaces_installed(tx)? {
        validate_canonical_channel_audience(
            tx,
            &input.story_id,
            &input.channel,
            input.actor_id.as_slice(),
            &input.audience_ids,
        )?;
    }
    let uid = format!("user:{request}");
    let matches: Option<bool> = tx
        .query_row(
            "SELECT story_id=? AND channel=? AND actor_id IS ? AND body=? FROM event WHERE uid=?",
            params![
                input.story_id,
                input.channel,
                input.actor_id,
                input.body,
                uid
            ],
            |r| r.get(0),
        )
        .optional()?;
    match matches {
        Some(true) => Ok(()),
        Some(false) => Err(INVALID),
        None => {
            input.uid = Some(uid);
            append_event(tx, input)?;
            Ok(())
        }
    }
}
pub fn latest_channel_seq(tx: &Transaction<'_>, id: &str, channel: &str) -> Result<i64> {
    Ok(tx.query_row(
        &format!(
            "{LINE}{WINS} SELECT coalesce(max(seq),0) FROM wins
           WHERE deleted=0 AND purged=0 AND channel=?3"
        ),
        params![id, None::<i64>, channel],
        |r| r.get(0),
    )?)
}
pub fn speaker_latest_seqs(
    tx: &Transaction<'_>,
    id: &str,
    speakers: &[String],
) -> Result<Vec<i64>> {
    let mut stmt=tx.prepare(&format!("{LINE}{WINS} SELECT coalesce(max(seq),0) FROM wins
           WHERE deleted=0 AND purged=0 AND (actor_id=?3 OR ?3 IN (SELECT value FROM json_each(audience)))"))?;
    speakers
        .iter()
        .map(|speaker| Ok(stmt.query_row(params![id, None::<i64>, speaker], |r| r.get(0))?))
        .collect()
}
