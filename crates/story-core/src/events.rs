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
    if sync_v8_installed(tx)? {
        tx.execute("UPDATE event SET origin_device_id=(SELECT device_id FROM sync_device_config WHERE id=1) WHERE story_id=? AND seq=?",(id,seq))?;
        seed_event_hash(tx, id, seq, None)?;
    }
    winner(tx, id, seq)
}

pub fn snapshot(tx: &Transaction<'_>, target: &str, e: &EventRecord) -> Result<()> {
    tx.execute(
        "INSERT INTO event(story_id, seq, uid, origin_uid, at_ms, real_at_ms, channel, kind,
                 actor_id, actor_name, place, body, meta_json, deleted, purged, rev, base_rev,
                 origin_device_id)
             SELECT ?1, seq,?2, coalesce(origin_uid, uid), at_ms, real_at_ms, channel, kind, actor_id,
                 actor_name, place, body, meta_json, deleted, purged, rev, rev, origin_device_id
             FROM event WHERE story_id=?3 AND seq=?4",
        params![target, det_shadow_uid(target,e.seq,e.origin_uid.as_deref().unwrap_or(&e.uid)), e.owner_story_id, e.seq],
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
        let mut stmt =
            tx.prepare("SELECT id,swipe_index FROM event_swipes WHERE story_id=? AND seq=?")?;
        let ids = stmt
            .query_map(params![e.owner_story_id, e.seq], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, index) in ids {
            tx.execute("INSERT INTO event_swipes SELECT ?,?,seq,swipe_index,body,is_active,created_at FROM event_swipes WHERE id=?",params![det_swipe_id(target,e.seq,index),target,id])?;
        }
    }
    if surfaces_installed(tx)? {
        for person in e.actor_id.iter().chain(&e.audience_ids) {
            tx.execute(
                "INSERT OR IGNORE INTO story_cast VALUES(?,?,?)",
                (target, person, now_ms()),
            )?;
        }
    }
    if sync_v8_installed(tx)? {
        current_event_hash(tx, &e.owner_story_id, e.seq)?;
        tx.execute("INSERT INTO event_version_ancestry SELECT ?,seq,version_hash,parent_hash,rev,device_id,created_at FROM event_version_ancestry WHERE story_id=? AND seq=?",(target,&e.owner_story_id,e.seq))?;
    }
    Ok(())
}
const NO_SWIPE: StoryCoreError = StoryCoreError::Domain("SWIPE_NOT_FOUND");
pub enum EventMutation {
    EditBody(String),
    EditMeta(String),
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
    let purge = matches!(op, EventMutation::Purge);
    let e = mutate_one(tx, hook, id, seq, op)?;
    if purge && sync_v8_installed(tx)? {
        purge_family(
            tx,
            hook,
            id,
            sync_logical_identity(&e.uid, e.origin_uid.as_deref()),
        )?;
    }
    Ok(e)
}

pub fn purge_family(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
    logical: &str,
) -> Result<()> {
    for member in conflict_family_stories(tx, id)? {
        let mut stmt=tx.prepare("SELECT seq,uid,origin_uid FROM event WHERE story_id=?1 AND purged=0 AND (uid=?2 OR origin_uid=?2)")?;
        let rows = stmt
            .query_map((&member, logical), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (seq, uid, origin) in rows {
            if sync_logical_identity(&uid, origin.as_deref()) == logical {
                mutate_one(tx, hook, &member, seq, EventMutation::Purge)?;
            }
        }
    }
    Ok(())
}
fn mutate_one(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
    seq: i64,
    op: EventMutation,
) -> Result<EventRecord> {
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
    let parent = if sync_v8_installed(tx)? {
        Some(current_event_hash(tx, id, seq)?)
    } else {
        None
    };
    let mut next_meta: Option<String> = None;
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
        EventMutation::EditMeta(m) => {
            next_meta = Some(m);
            e.body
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
    if let Some(meta) = next_meta {
        tx.execute(
            "UPDATE event SET body=?,meta_json=?,deleted=?,purged=?,rev=rev+1 WHERE story_id=? AND seq=?",
            params![body, meta, is_delete, purge, id, seq],
        )?;
    } else {
        tx.execute(
            "UPDATE event SET body=?,deleted=?,purged=?,rev=rev+1 WHERE story_id=? AND seq=?",
            params![body, is_delete, purge, id, seq],
        )?;
    }
    if purge {
        tx.execute(
            "UPDATE event SET meta_json='{}',actor_name=NULL,place=NULL WHERE story_id=? AND seq=?",
            (id, seq),
        )?;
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
    if let Some(parent) = parent {
        tx.execute("UPDATE event SET base_rev=rev-1,origin_device_id=(SELECT device_id FROM sync_device_config WHERE id=1) WHERE story_id=? AND seq=?",(id,seq))?;
        seed_event_hash(tx, id, seq, Some(&parent))?;
    }
    hook.after_event_mutated(tx, &ctx)?;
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

pub struct TimelinePage {
    pub story: StoryRecord,
    pub database_id: String,
    pub revision: i64,
    pub events: Vec<EventRecord>,
    pub has_more: bool,
    pub next_before_seq: Option<i64>,
    pub next_after_seq: Option<i64>,
}

pub fn timeline_page(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    viewers: &[String],
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    limit: u32,
) -> Result<TimelinePage> {
    if before_seq.is_some() && after_seq.is_some() {
        return Err(INVALID);
    }
    let story = story(tx, id)?;
    let (database_id, revision) =
        tx.query_row("SELECT database_id,revision FROM story_meta", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let capped = limit.clamp(1, 500);
    let fetch_limit = capped.saturating_add(1);
    let (order_sql, cursor_sql, cursor_val, reverse_after) = match (before_seq, after_seq) {
        (Some(before), None) => ("DESC", "AND w.seq < ?5", Some(before), true),
        (None, Some(after)) => ("ASC", "AND w.seq > ?5", Some(after), false),
        (None, None) => ("DESC", "AND (?5 IS NULL)", None, true),
        (Some(_), Some(_)) => return Err(INVALID),
    };
    let sql = format!(
        "{LINE}{WINS} SELECT * FROM wins w WHERE deleted=0 AND purged=0
         AND (?3 IS NULL OR channel=?3)
         AND NOT EXISTS(SELECT value FROM json_each(?4) EXCEPT SELECT value FROM json_each(w.audience))
         {cursor_sql}
         ORDER BY w.seq {order_sql} LIMIT ?6"
    );
    let mut stmt = tx.prepare(&sql)?;
    let rows = stmt.query_map(
        params![
            id,
            None::<i64>,
            channel,
            serde_json::json!(viewers),
            cursor_val,
            fetch_limit
        ],
        |r| event_row(id, r),
    )?;
    let mut events: Vec<EventRecord> = rows.collect::<rusqlite::Result<_>>()?;
    let has_more = events.len() > capped as usize;
    if has_more {
        events.truncate(capped as usize);
    }
    if reverse_after {
        events.reverse();
    }
    let next_before_seq = events.first().map(|e| e.seq);
    let next_after_seq = events.last().map(|e| e.seq);
    Ok(TimelinePage {
        story,
        database_id,
        revision,
        events,
        has_more,
        next_before_seq,
        next_after_seq,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwipeRecord {
    pub swipe_index: u32,
    pub body: String,
    pub is_active: bool,
    pub created_at_ms: i64,
}

pub fn list_swipes(tx: &Transaction<'_>, story_id: &str, seq: i64) -> Result<Vec<SwipeRecord>> {
    let e = winner(tx, story_id, seq)?;
    if e.deleted || e.purged {
        return Err(EVENT_NOT_FOUND);
    }
    if !library::installed(tx)? {
        return Ok(vec![SwipeRecord {
            swipe_index: 0,
            body: e.body,
            is_active: true,
            created_at_ms: e.real_at_ms,
        }]);
    }
    let mut stmt = tx.prepare(
        "SELECT swipe_index, body, is_active, created_at
         FROM event_swipes
         WHERE story_id = ?1 AND seq = ?2
         ORDER BY swipe_index ASC",
    )?;
    let rows: Vec<SwipeRecord> = stmt
        .query_map(params![e.owner_story_id, seq], |r| {
            Ok(SwipeRecord {
                swipe_index: r.get(0)?,
                body: r.get(1)?,
                is_active: r.get(2)?,
                created_at_ms: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    if rows.is_empty() {
        Ok(vec![SwipeRecord {
            swipe_index: 0,
            body: e.body,
            is_active: true,
            created_at_ms: e.real_at_ms,
        }])
    } else {
        Ok(rows)
    }
}

pub fn append_swipe(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    story_id: &str,
    seq: i64,
    new_body: String,
) -> Result<(EventRecord, u32)> {
    if new_body.trim().is_empty() {
        return Err(INVALID);
    }
    let existing = winner(tx, story_id, seq)?;
    if existing.deleted || existing.purged {
        return Err(EVENT_NOT_FOUND);
    }
    if !library::installed(tx)? {
        let updated = mutate_event(tx, hook, story_id, seq, EventMutation::EditBody(new_body))?;
        return Ok((updated, 0));
    }
    // Materialize CoW snapshot on `story_id` first if inherited, preserving parent's swipes untouched.
    let updated = mutate_event(
        tx,
        hook,
        story_id,
        seq,
        EventMutation::EditBody(existing.body.clone()),
    )?;
    let count: i64 = tx.query_row(
        "SELECT count(*) FROM event_swipes WHERE story_id = ?1 AND seq = ?2",
        params![story_id, seq],
        |r| r.get(0),
    )?;
    let now = now_ms();
    if count == 0 {
        tx.execute(
            "INSERT INTO event_swipes(id, story_id, seq, swipe_index, body, is_active, created_at)
             VALUES(?1, ?2, ?3, 0, ?4, 1, ?5)",
            params![new_id(), story_id, seq, updated.body, updated.real_at_ms],
        )?;
    }
    let next_index: u32 = tx.query_row(
        "SELECT coalesce(max(swipe_index), -1) + 1 FROM event_swipes WHERE story_id = ?1 AND seq = ?2",
        params![story_id, seq],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO event_swipes(id, story_id, seq, swipe_index, body, is_active, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![new_id(), story_id, seq, next_index, new_body, now],
    )?;
    let final_event = mutate_event(
        tx,
        hook,
        story_id,
        seq,
        EventMutation::SelectSwipe(next_index),
    )?;
    Ok((final_event, next_index))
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

pub fn find_user_event_for_request(
    tx: &Transaction<'_>,
    original: &str,
    request: &str,
) -> Result<Option<(String, EventRecord)>> {
    let uid = format!("user:{request}");
    let mut id = original.to_owned();
    let mut routed = None;
    let v8 = sync_v8_installed(tx)?;
    for _ in 0..=MAX_FORK_CHAIN_DEPTH {
        if v8 {
            if let Some((next,k))=tx.query_row("SELECT current_story_id,current_seq FROM sync_request_routes WHERE original_story_id=? AND request_uid=?",(&id,&uid),|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?))).optional()?{
 routed=Some(k);
 if id!=next{id=next;continue}
 }
        }
        let k = match routed {
            Some(k) => k,
            None => {
                let Some(k)=tx.query_row("SELECT seq FROM event WHERE story_id=?1 AND (uid=?2 OR origin_uid=?2) ORDER BY uid=?2 DESC LIMIT 1",(&id,&uid),|r|r.get(0)).optional()? else{return Ok(None)};
                k
            }
        };
        let e = winner(tx, &id, k)?;
        if e.owner_story_id != id
            || (e.uid != uid && e.origin_uid.as_deref() != Some(&uid))
            || e.deleted
            || e.purged
        {
            return Err(INVALID);
        }
        return Ok(Some((id, e)));
    }
    Err(INVALID)
}
pub fn ensure_user_event(
    tx: &Transaction<'_>,
    request: &str,
    mut input: AppendEventInput,
) -> Result<(String, EventRecord)> {
    if let Some((id, e)) = find_user_event_for_request(tx, &input.story_id, request)? {
        if surfaces_installed(tx)? {
            validate_canonical_channel_audience(
                tx,
                &id,
                &input.channel,
                input.actor_id.as_slice(),
                &input.audience_ids,
            )?;
        }
        input.audience_ids.sort();
        input.audience_ids.dedup();
        if e.channel != input.channel
            || e.actor_id != input.actor_id
            || e.body != input.body
            || e.kind != input.kind
            || e.audience_ids != input.audience_ids
        {
            return Err(INVALID);
        }
        return Ok((id, e));
    }
    let uid = format!("user:{request}");
    if tx
        .prepare("SELECT 1 FROM event WHERE uid=?")?
        .exists([&uid])?
    {
        return Err(INVALID);
    }
    input.uid = Some(uid);
    Ok((input.story_id.clone(), append_event(tx, input)?))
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
