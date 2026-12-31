use crate::*;
use rusqlite::{params, OptionalExtension, Row};

/// Lineage winners whose seq lies in `?2..=?3`. The bounds let SQLite seek instead of scan.
pub(crate) const WINS: &str = ", ranked AS (
 SELECT e.*,row_number() OVER (PARTITION BY e.seq ORDER BY l.depth) AS rank
 FROM line l CROSS JOIN event e ON e.story_id=l.story_id AND e.seq BETWEEN ?2 AND min(l.upto_seq,?3)
), wins AS (
 SELECT *, (SELECT json_group_array(person_id ORDER BY person_id) FROM event_audience a
 WHERE a.story_id=r.story_id AND a.seq=r.seq) audience FROM ranked r WHERE rank=1
)";
pub(crate) const FIRST_SEQ: i64 = 1;
pub(crate) const LAST_SEQ: i64 = i64::MAX;

/// Consecutive, growing seq windows covering `lo..=hi` from the newest or the oldest end.
/// Reading a page then costs roughly the page, not the whole story.
fn seq_windows(
    lo: i64,
    hi: i64,
    limit: u32,
    newest_first: bool,
) -> impl Iterator<Item = (i64, i64)> {
    let mut rest = (lo <= hi).then_some((lo, hi));
    let mut size = i64::from(limit).saturating_mul(2).max(256);
    std::iter::from_fn(move || {
        let (lo, hi) = rest?;
        let window = if newest_first {
            (lo.max(hi.saturating_sub(size - 1)), hi)
        } else {
            (lo, hi.min(lo.saturating_add(size - 1)))
        };
        rest = if window == (lo, hi) {
            None
        } else if newest_first {
            Some((lo, window.0 - 1))
        } else {
            Some((window.1 + 1, hi))
        };
        size = size.saturating_mul(4);
        Some(window)
    })
}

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

fn winner_sql() -> String {
    format!(
        "{LINE} SELECT e.*,(SELECT json_group_array(person_id ORDER BY person_id)
             FROM event_audience a WHERE a.story_id=e.story_id AND a.seq=e.seq) audience
         FROM line l CROSS JOIN event e ON e.story_id=l.story_id AND e.seq=?2
         WHERE ?2<=l.upto_seq ORDER BY l.depth LIMIT 1"
    )
}

pub fn winner(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<EventRecord> {
    tx.prepare_cached(&winner_sql())?
        .query_row(params![id, seq], |r| event_row(id, r))
        .optional()?
        .ok_or(EVENT_NOT_FOUND)
}

/// The row stored at this position of the story itself, without looking up its line.
pub(crate) fn physical_event(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<EventRecord> {
    tx.prepare_cached(
        "SELECT e.*,(SELECT json_group_array(person_id ORDER BY person_id) FROM event_audience a
         WHERE a.story_id=e.story_id AND a.seq=e.seq) audience FROM event e WHERE e.story_id=?1 AND e.seq=?2",
    )?
    .query_row(params![id, seq], |r| event_row(id, r))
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
    append_event_at(tx, x, None)
}

/// Only importers of historical messages supply the original occurrence time.
/// Ordinary writes are still stamped with the current real time. Invalid or
/// missing source dates fall back to the current time.
pub fn append_imported_event(
    tx: &Transaction<'_>,
    x: AppendEventInput,
    original_real_at_ms: Option<i64>,
) -> Result<EventRecord> {
    let original = original_real_at_ms
        .filter(|ms| chrono::DateTime::<chrono::Utc>::from_timestamp_millis(*ms).is_some());
    append_event_at(tx, x, original)
}

fn append_event_at(
    tx: &Transaction<'_>,
    x: AppendEventInput,
    original_real_at_ms: Option<i64>,
) -> Result<EventRecord> {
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
            original_real_at_ms.unwrap_or(now),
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
    if sync_v8_installed(tx)? {
        current_event_hash(tx, &e.owner_story_id, e.seq)?;
        tx.execute("INSERT INTO event_version_ancestry SELECT ?,seq,version_hash,parent_hash,rev,device_id,created_at FROM event_version_ancestry WHERE story_id=? AND seq=?",(target,&e.owner_story_id,e.seq))?;
    }
    Ok(())
}
const NO_SWIPE: StoryCoreError = StoryCoreError::Domain("SWIPE_NOT_FOUND");
pub fn literal_draft(meta: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(meta).is_ok_and(|v| v["literalDraft"] == true)
}

fn body_metadata(e: &EventRecord, op: &EventMutation) -> Result<Option<String>> {
    use serde_json::{json, Value};
    let mut meta: Value = serde_json::from_str(&e.meta_json).map_err(|_| INVALID)?;
    match op {
        EventMutation::AppendContinuation {
            combined_body,
            trim_prev_bytes,
        } => {
            let prev = e.body.len().checked_sub(*trim_prev_bytes).ok_or(INVALID)?;
            let prefix = e.body.get(..prev).ok_or(INVALID)?;
            if e.kind != "assistant"
                || meta["literalDraft"] == true
                || !combined_body.starts_with(prefix)
            {
                return Err(INVALID);
            }
            let map = meta.as_object_mut().ok_or(INVALID)?;
            let effects = map.remove("scriptEffects").unwrap_or(json!([]));
            let bridges = map.remove("bridgeEffects").unwrap_or(json!([]));
            let skipped = map.remove("gameVarSkipped").unwrap_or(json!(false));
            let segments = map
                .entry("continuationJournal")
                .or_insert_with(|| {
                    json!([{"bodyEndByte":prev,"scriptEffects":effects,"bridgeEffects":bridges,"gameVarSkipped":skipped}])
                })
                .as_array_mut()
                .ok_or(INVALID)?;
            for seg in segments.iter_mut() {
                let end = seg["bodyEndByte"].as_u64().ok_or(INVALID)?.min(prev as u64);
                if !prefix.is_char_boundary(end as usize) {
                    return Err(INVALID);
                }
                seg["bodyEndByte"] = end.into();
            }
            segments.push(
                json!({"bodyEndByte":combined_body.len(),"scriptEffects":[],"bridgeEffects":[]}),
            );
        }
        EventMutation::EditBody(_) if meta["continuationJournal"].is_array() => {
            let segments = meta
                .as_object_mut()
                .and_then(|m| m.remove("continuationJournal"))
                .ok_or(INVALID)?;
            for key in ["scriptEffects", "bridgeEffects"] {
                let effects = segments
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|seg| seg[key].as_array().into_iter().flatten())
                    .cloned()
                    .collect();
                meta[key] = Value::Array(effects);
            }
            // Words written anew count, unless none of the old ones did.
            let parts = segments.as_array().ok_or(INVALID)?;
            if parts.iter().all(|seg| seg["gameVarSkipped"] == true) {
                meta["gameVarSkipped"] = true.into();
            }
        }
        _ => return Ok(None),
    }
    let encoded = meta.to_string();
    validate_reserved_event_meta(&e.channel, &e.kind, &encoded)?;
    Ok(Some(encoded))
}

pub enum EventMutation {
    AppendContinuation {
        combined_body: String,
        trim_prev_bytes: usize,
    },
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

/// Deletes many entries at once. What is worked out from the whole story is worked out once, at the end.
pub fn delete_events(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
    seqs: &[i64],
) -> Result<()> {
    tip_seq(tx, id)?;
    let mut last = None;
    for &seq in seqs {
        last = change_one(tx, hook, id, seq, EventMutation::SoftDelete)?;
    }
    if let Some(ctx) = last {
        hook.after_event_mutated(tx, &ctx)?;
    }
    Ok(())
}

pub fn purge_family(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &str,
    logical: &str,
) -> Result<()> {
    for member in conflict_family_stories(tx, id)? {
        let mut stmt=tx.prepare("SELECT seq,uid,origin_uid FROM event WHERE uid=?2 AND +story_id=?1 AND purged=0
            UNION SELECT seq,uid,origin_uid FROM event WHERE origin_uid=?2 AND +story_id=?1 AND purged=0")?;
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
    if let Some(ctx) = change_one(tx, hook, id, seq, op)? {
        hook.after_event_mutated(tx, &ctx)?;
    }
    winner(tx, id, seq)
}

const MAX_PLACE_CHARS: usize = 120;
pub fn valid_place(place: &str) -> bool {
    !place.trim().is_empty()
        && place.chars().count() <= MAX_PLACE_CHARS
        && !place.contains(char::is_control)
}
/// Every place the scene was said to be in up to `upto`, by where it was said, oldest first.
pub fn places_upto(tx: &Transaction<'_>, id: &str, upto: i64) -> Result<Vec<(i64, String)>> {
    let mut found = vec![];
    let said = &["e.channel=?2 AND e.place IS NOT NULL"];
    picked(tx, id, said, "scene", |e| {
        if e.seq <= upto && e.channel == "scene" {
            found.extend(e.place.filter(|p| !p.trim().is_empty()).map(|p| (e.seq, p)));
        }
        Ok(true)
    })?;
    found.reverse();
    Ok(found)
}
/// The event of this line that did what a game action was for, if it was done.
pub fn game_action(
    tx: &Transaction<'_>,
    id: &str,
    logical_action: &str,
) -> Result<Option<EventRecord>> {
    let mut found = None;
    let done = "json_extract(e.meta_json,'$.gameAction.logicalActionId')=?2";
    picked(tx, id, &[done], logical_action, |e| {
        let meta: serde_json::Value = serde_json::from_str(&e.meta_json).unwrap_or_default();
        if meta["gameAction"]["logicalActionId"] == logical_action {
            found = Some(e);
        }
        Ok(found.is_none())
    })?;
    Ok(found)
}
/// The readable event of the scene with this uid, wherever it stands now.
pub fn scene_event(tx: &Transaction<'_>, id: &str, uid: &str) -> Result<Option<EventRecord>> {
    let mut found = None;
    picked(tx, id, &["e.uid=?2"], uid, |e| {
        if e.uid == uid && e.channel == "scene" {
            found = Some(e);
        }
        Ok(found.is_none())
    })?;
    Ok(found)
}
/// The last place the scene was said to be in, before `seq`.
pub fn place_before(tx: &Transaction<'_>, id: &str, seq: i64) -> Result<Option<String>> {
    let mut found = None;
    picked(
        tx,
        id,
        &["e.channel=?2 AND e.place IS NOT NULL"],
        "scene",
        |e| {
            if e.seq < seq && e.channel == "scene" {
                found = e.place.filter(|p| !p.trim().is_empty());
            }
            Ok(found.is_none())
        },
    )?;
    Ok(found)
}

/// How a scene is staged. It is drawn on screen and never read as part of the story.
pub const STAGE_META_KEYS: [&str; 2] = ["stage", "otherStages"];

/// What belongs to one try of a reply, and where it waits while another try shows.
pub const TRY_META_KEYS: [(&str, &str); 9] = [
    ("reasoning", "otherReasoning"),
    ("written", "otherWritten"),
    ("recalled", "otherRecalled"),
    ("scriptEffects", "otherScriptEffects"),
    ("bridgeEffects", "otherBridgeEffects"),
    ("continuationJournal", "otherContinuationJournal"),
    ("stage", "otherStages"),
    ("gameVarSkipped", "otherGameVarSkipped"),
    ("tavernExtraRaw", "otherTavernExtraRaw"),
];

/// Metadata without the staging, written the same way whatever the order of its keys.
pub fn semantic_meta(meta_json: &str) -> String {
    let Ok(mut meta) = serde_json::from_str::<serde_json::Value>(meta_json) else {
        return meta_json.to_owned();
    };
    if let Some(map) = meta.as_object_mut() {
        for key in STAGE_META_KEYS {
            map.remove(key);
        }
    }
    meta.sort_all_objects();
    meta.to_string()
}

/// Tells whether an event still says the same to the same people. Revisions made by staging it
/// anew, or by a sync that carried only such a change, do not count.
pub fn semantic_hash(e: &EventRecord, active_swipe: u32) -> String {
    let mut audience = e.audience_ids.clone();
    audience.sort();
    audience.dedup();
    payload_hash(&serde_json::json!([
        sync_logical_identity(&e.uid, e.origin_uid.as_deref()),
        e.seq,
        e.channel,
        e.kind,
        e.actor_id,
        e.place,
        e.at_ms,
        audience,
        active_swipe,
        e.body,
        semantic_meta(&e.meta_json),
        e.deleted,
        e.purged,
    ]))
}

/// Only presentation changes may leave a pending generation's prompt valid.
/// Unknown keys (including new prompt inputs) still advance the cache epoch.
pub fn prompt_meta_changed(old: &str, new: &str) -> bool {
    if old == new {
        return false;
    }
    let inputs = |raw: &str| {
        let mut map =
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(raw).ok()?;
        for key in [
            "stage",
            "otherStages",
            "reactions",
            "reasoning",
            "written",
            "otherWritten",
            "recalled",
            "otherReasoning",
            "otherRecalled",
            "otherMemoryUsages",
        ] {
            map.remove(key);
        }
        Some(map)
    };
    !matches!((inputs(old), inputs(new)), (Some(a), Some(b)) if a == b)
}

fn preserve_children(tx: &Transaction<'_>, id: &str, e: &EventRecord) -> Result<()> {
    let mut children = tx.prepare(
        "SELECT id FROM story s WHERE parent_id=?1 AND fork_seq>=?2 AND purged=0
 AND NOT EXISTS(SELECT 1 FROM event WHERE story_id=s.id AND seq=?2)",
    )?;
    let ids = children
        .query_map(params![id, e.seq], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for child in ids {
        snapshot(tx, &child, e)?;
    }
    Ok(())
}

/// Return the context only when the caller needs to run the after-hook.
fn change_one<'a>(
    tx: &Transaction<'_>,
    hook: &dyn EventMutationHook,
    id: &'a str,
    seq: i64,
    op: EventMutation,
) -> Result<Option<MutationContext<'a>>> {
    let e = winner(tx, id, seq)?;
    if e.purged || (e.deleted && !matches!(op, EventMutation::Purge)) {
        return Err(EVENT_NOT_FOUND);
    }
    let body_meta = if matches!(
        op,
        EventMutation::EditBody(_) | EventMutation::AppendContinuation { .. }
    ) {
        body_metadata(&e, &op)?
    } else {
        None
    };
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
    preserve_children(tx, id, &e)?;
    let is_delete = matches!(op, EventMutation::SoftDelete | EventMutation::Purge);
    let ctx = MutationContext {
        branch_id: id,
        seq,
        new_rev,
        is_delete,
    };
    let (refresh_memory, refresh_prompt) = match &op {
        // Extraction fingerprints cover source scope and story text, not
        // metadata. Keep this in sync with the merge path and select_span.
        EventMutation::EditMeta(meta) => (false, prompt_meta_changed(&e.meta_json, meta)),
        EventMutation::EditBody(body)
        | EventMutation::AppendContinuation {
            combined_body: body,
            ..
        } => (hook.before_body_edit(tx, &ctx, &e, body)?, true),
        EventMutation::SelectSwipe(_) => {
            let body = selected.as_deref().ok_or(NO_SWIPE)?;
            (hook.before_body_edit(tx, &ctx, &e, body)?, true)
        }
        EventMutation::SoftDelete | EventMutation::Purge => {
            hook.before_event_mutated(tx, &ctx)?;
            (true, true)
        }
    };
    if e.owner_story_id != id {
        snapshot(tx, id, &e)?;
    }
    if matches!(op, EventMutation::Purge) {
        erase_events(tx, id, (seq, seq))?;
    } else {
        with_new_version(tx, id, seq, || {
            let mut next_meta = body_meta;
            let body = match op {
                EventMutation::EditBody(b)
                | EventMutation::AppendContinuation {
                    combined_body: b, ..
                } => {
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
                    let now: Option<u32> = tx
                        .query_row(
                            "SELECT swipe_index FROM event_swipes WHERE story_id=? AND seq=? AND is_active=1",
                            params![id, seq],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if let Some(from) = now.filter(|&from| from != index) {
                        next_meta = meta_of_try(tx, id, seq, &e.meta_json, from, index)?;
                    }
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
                EventMutation::SoftDelete | EventMutation::Purge => e.body,
            };
            tx.execute(
                "UPDATE event SET body=?,meta_json=coalesce(?,meta_json),deleted=?,rev=rev+1
                 WHERE story_id=? AND seq=?",
                params![body, next_meta, is_delete, id, seq],
            )?;
            Ok(())
        })?;
    }
    tx.execute(
        "UPDATE story SET updated_at=?,cache_epoch=cache_epoch+? WHERE id=?",
        params![now_ms(), refresh_prompt, id],
    )?;
    Ok(refresh_memory.then_some(ctx))
}

/// Only the active try owns rows in memory_generation_usages. Keep the other
/// tries' ordered references with their event so branches and backups retain them.
fn meta_of_try(
    tx: &Transaction<'_>,
    story: &str,
    seq: i64,
    meta: &str,
    from: u32,
    to: u32,
) -> Result<Option<String>> {
    use serde_json::{Map, Value};
    let mut meta: Map<String, Value> = serde_json::from_str(meta).map_err(|_| INVALID)?;
    let mut changed = false;
    let mut swap = |meta: &mut Map<String, Value>, other: &str, shown: Option<Value>| {
        let mut waiting = match meta.remove(other) {
            Some(Value::Object(waiting)) => waiting,
            None if shown.is_none() => return None,
            _ => Map::new(),
        };
        changed = true;
        if let Some(shown) = shown {
            waiting.insert(from.to_string(), shown);
        }
        let next = waiting.remove(&to.to_string());
        if !waiting.is_empty() {
            meta.insert(other.into(), waiting.into());
        }
        next
    };
    for (current, other) in TRY_META_KEYS {
        let shown = meta.remove(current);
        if let Some(next) = swap(&mut meta, other, shown) {
            meta.insert(current.into(), next);
        }
    }
    if memory_ops_installed(tx)? {
        let shown: Value = tx.query_row(
            "SELECT json_group_array(json_array(position,memory_kind,memory_id,label,story_date) ORDER BY position)
             FROM memory_generation_usages WHERE story_id=? AND event_seq=?",
            params![story, seq], |r| r.get(0),
        )?;
        let has_rows = shown.as_array().is_some_and(|rows| !rows.is_empty());
        if has_rows {
            tx.execute(
                "DELETE FROM memory_generation_usages WHERE story_id=? AND event_seq=?",
                params![story, seq],
            )?;
        }
        if let Some(rows) = swap(&mut meta, "otherMemoryUsages", has_rows.then_some(shown)) {
            tx.execute(
                "INSERT INTO memory_generation_usages
                 SELECT ?1,?2,value->>0,value->>1,value->>2,value->>3,value->>4
                 FROM json_each(?3) WHERE type='array' AND json_array_length(value)=5",
                params![story, seq, rows],
            )?;
        }
    }
    Ok(changed.then(|| serde_json::Value::Object(meta).to_string()))
}

/// Remove setter syntax even when the value is invalid or the stream stopped mid-write.
fn strip_setters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((prefix, tail)) = rest.split_once("{{") {
        out.push_str(prefix);
        let name = tail.trim_start();
        let setter = ["setvar", "addvar", "incvar", "decvar"].iter().any(|op| {
            name.get(..op.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(op))
                && name[op.len()..].trim_start().starts_with("::")
        });
        if setter {
            let Some((_, next)) = tail.split_once("}}") else {
                return out;
            };
            rest = next;
        } else {
            out.push_str("{{");
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// Use the same bounded, finished-message scanner as display and prompt generation.
/// Search also hides malformed and interrupted setters.
pub fn strip_hidden_tags(text: &str) -> String {
    if text.contains('<') {
        strip_setters(&tavern::strip_variables(text))
    } else {
        strip_setters(text)
    }
}

/// Records the change made by `write` as the next link of the event's version chain.
fn with_new_version(
    tx: &Transaction<'_>,
    id: &str,
    seq: i64,
    write: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if !sync_v8_installed(tx)? {
        return write();
    }
    let parent = current_event_hash(tx, id, seq)?;
    write()?;
    tx.execute("UPDATE event SET base_rev=rev-1,origin_device_id=(SELECT device_id FROM sync_device_config WHERE id=1) WHERE story_id=? AND seq=?",(id,seq))?;
    seed_event_hash(tx, id, seq, Some(&parent))?;
    Ok(())
}

/// Leaves only synchronizable tombstones of the story's own events in `range`.
/// Works on the whole range at once because a purged story can hold tens of thousands.
pub(crate) fn erase_events(tx: &Transaction<'_>, id: &str, range: (i64, i64)) -> Result<()> {
    let (lo, hi) = range;
    let versioned = sync_v8_installed(tx)?;
    let mut tombstones = vec![];
    if versioned {
        let mut stmt = tx.prepare(
            "SELECT *,'[]' audience FROM event
             WHERE story_id=? AND seq BETWEEN ? AND ? AND purged=0",
        )?;
        let rows = stmt.query_map(params![id, lo, hi], |r| event_row(id, r))?;
        for row in rows {
            let mut e = row?;
            let parent = current_event_hash(tx, id, e.seq)?;
            e.purged = true;
            let hash = event_version_hash(&e, &[], Some(&parent))?;
            tombstones.push((e.seq, e.rev + 1, hash, parent));
        }
    }
    tx.execute(
        "UPDATE event SET body='',meta_json='{}',actor_name=NULL,place=NULL,
         deleted=1,purged=1,rev=rev+1 WHERE story_id=? AND seq BETWEEN ? AND ? AND purged=0",
        params![id, lo, hi],
    )?;
    let mut dependents = vec![("event_audience", "seq")];
    if library::installed(tx)? {
        dependents.push(("event_swipes", "seq"));
    }
    if memory_ops_installed(tx)? {
        dependents.push(("memory_generation_usages", "event_seq"));
    }
    if surfaces_installed(tx)? {
        dependents.push(("read_annotations", "event_seq"));
    }
    for (table, column) in dependents {
        tx.execute(
            &format!("DELETE FROM {table} WHERE story_id=? AND {column} BETWEEN ? AND ?"),
            params![id, lo, hi],
        )?;
    }
    if versioned {
        let device: String = tx.query_row(
            "SELECT device_id FROM sync_device_config WHERE id=1",
            [],
            |r| r.get(0),
        )?;
        let now = now_ms();
        let mut stamp = tx.prepare(
            "UPDATE event SET base_rev=rev-1,origin_device_id=? WHERE story_id=? AND seq=?",
        )?;
        let mut link = tx.prepare("INSERT INTO event_version_ancestry VALUES(?,?,?,?,?,?,?)")?;
        for (seq, rev, hash, parent) in tombstones {
            stamp.execute(params![device, id, seq])?;
            link.execute(params![id, seq, hash, parent, rev, device, now])?;
        }
    }
    Ok(())
}

pub fn channel_range(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
    start: i64,
    end: i64,
    limit: u32,
) -> Result<Vec<EventRecord>> {
    let end = end.min(tip_seq_including_deleted(tx, story)?);
    visible(tx, story, Some(channel), &[], (start, end), limit, false)
}

/// Readable events in `range`, in ascending seq order. A `limit` keeps the newest or oldest ones.
fn visible(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    viewers: &[String],
    range: (i64, i64),
    limit: u32,
    newest_first: bool,
) -> Result<Vec<EventRecord>> {
    visible_to(tx, id, channel, viewers, None, range, limit, newest_first)
}

#[allow(clippy::too_many_arguments)]
fn visible_to(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    viewers: &[String],
    sight: Option<&Sight>,
    range: (i64, i64),
    limit: u32,
    newest_first: bool,
) -> Result<Vec<EventRecord>> {
    let order = if newest_first { "DESC" } else { "ASC" };
    let mut stmt = tx.prepare(&format!(
        "{LINE}{WINS} SELECT * FROM wins w WHERE deleted=0 AND purged=0 AND kind <> 'clock'
         AND (?4 IS NULL OR channel=?4)
         AND NOT EXISTS(SELECT value FROM json_each(?5) EXCEPT SELECT value FROM json_each(w.audience))
         ORDER BY seq {order} LIMIT ?6"
    ))?;
    let viewers = serde_json::json!(viewers);
    let mut events = vec![];
    for (lo, hi) in seq_windows(range.0, range.1, limit, newest_first) {
        let left = if sight.is_some() {
            -1
        } else {
            i64::from(limit) - events.len() as i64
        };
        let mut rows = stmt.query(params![id, lo, hi, channel, viewers, left])?;
        while let Some(row) = rows.next()? {
            let e = event_row(id, row)?;
            if sight.is_none_or(|s| s.sees(&e)) {
                events.push(e);
                if events.len() as i64 >= i64::from(limit) {
                    break;
                }
            }
        }
        if events.len() as i64 >= i64::from(limit) {
            break;
        }
    }
    if newest_first {
        events.reverse();
    }
    Ok(events)
}

/// Hands over the readable events of `range` one by one, until `take` has enough and says false.
/// Without a channel, those of all of them.
pub fn walk(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    viewers: &[String],
    range: (i64, i64),
    newest_first: bool,
    mut take: impl FnMut(EventRecord) -> Result<bool>,
) -> Result<()> {
    const PAGE: u32 = 512;
    let order = if newest_first { "DESC" } else { "ASC" };
    let mut stmt = tx.prepare_cached(&format!(
        "{LINE}{WINS} SELECT * FROM wins w WHERE deleted=0 AND purged=0 AND (?4 IS NULL OR channel=?4)
         AND NOT EXISTS(SELECT value FROM json_each(?5) EXCEPT SELECT value FROM json_each(w.audience))
         ORDER BY seq {order}"
    ))?;
    let viewers = serde_json::json!(viewers);
    let (lo, hi) = (range.0.max(FIRST_SEQ), range.1.min(tip_seq(tx, id)?));
    for (lo, hi) in seq_windows(lo, hi, PAGE, newest_first) {
        let mut rows = stmt.query(params![id, lo, hi, channel, viewers])?;
        while let Some(row) = rows.next()? {
            if !take(event_row(id, row)?)? {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// An event without its words.
pub struct Skimmed {
    pub seq: i64,
    pub channel: String,
    pub kind: String,
    /// Whether `fits` said so of the column that was looked at.
    pub fits: bool,
    owner: String,
    living: bool,
}
impl Skimmed {
    /// Gallery lookup for this exact lineage winner. Never fetch the illustration prompt.
    pub fn picture_metadata(&self, tx: &Transaction<'_>) -> Result<(i64, String)> {
        Ok(tx
            .prepare_cached("SELECT at_ms,meta_json FROM event WHERE story_id=? AND seq=?")?
            .query_row(params![self.owner, self.seq], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
    }
    pub fn audience(&self, tx: &Transaction<'_>) -> Result<Vec<String>> {
        let mut stmt =
            tx.prepare_cached("SELECT person_id FROM event_audience WHERE story_id=? AND seq=?")?;
        let rows = stmt.query_map(params![self.owner, self.seq], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
/// What `skim` looks at in each event without copying it.
pub enum Look<'a> {
    Nothing,
    Body(&'a dyn Fn(&str) -> bool),
    Meta(&'a dyn Fn(&str) -> bool),
}
/// Every readable event of a story in order, without copying what they say.
/// A long story is gone through many times faster than with `walk`.
pub fn skim(tx: &Transaction<'_>, id: &str, look: Look<'_>) -> Result<Vec<Skimmed>> {
    let (column, fits) = match look {
        Look::Nothing => ("NULL", None),
        Look::Body(fits) => ("e.body", Some(fits)),
        Look::Meta(fits) => ("e.meta_json", Some(fits)),
    };
    let mut stmt = tx.prepare_cached(&format!(
        "{LINE} SELECT e.seq,e.channel,e.kind,e.story_id,e.deleted=0 AND e.purged=0,{column}
         FROM line l CROSS JOIN event e ON e.story_id=l.story_id AND e.seq<=l.upto_seq ORDER BY l.depth"
    ))?;
    let rows = stmt.query_map([id], |r| {
        let fits = match fits {
            Some(fits) => r.get_ref(5)?.as_str().is_ok_and(fits),
            None => true,
        };
        Ok(Skimmed {
            seq: r.get(0)?,
            channel: r.get(1)?,
            kind: r.get(2)?,
            owner: r.get(3)?,
            living: r.get(4)?,
            fits,
        })
    })?;
    let mut all = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    // The nearest story in the line has the last word on an entry.
    all.sort_by_key(|e| e.seq);
    all.dedup_by_key(|e| e.seq);
    all.retain(|e| e.living);
    Ok(all)
}

/// Readable events among the positions that `candidates` finds in the line, newest first.
pub(crate) fn picked(
    tx: &Transaction<'_>,
    id: &str,
    candidates: &[&str],
    wanted: &str,
    mut take: impl FnMut(EventRecord) -> Result<bool>,
) -> Result<()> {
    // Each condition has its own query, because an OR would read the whole story.
    let found = candidates.iter().map(|candidate| {
        format!(
            "SELECT e.seq FROM line l CROSS JOIN event e
             ON e.story_id=l.story_id AND e.seq<=l.upto_seq AND {candidate}"
        )
    });
    let found = found.collect::<Vec<_>>().join(" UNION ");
    let mut stmt = tx.prepare_cached(&format!(
        "{LINE} SELECT DISTINCT seq FROM ({found}) ORDER BY seq DESC"
    ))?;
    let mut rows = stmt.query(params![id, wanted])?;
    while let Some(row) = rows.next()? {
        let e = winner(tx, id, row.get(0)?)?;
        if !e.deleted && !e.purged && !take(e)? {
            break;
        }
    }
    Ok(())
}
/// The readable scene events of one kind, oldest first.
pub fn scenes_of_kind(tx: &Transaction<'_>, id: &str, kind: &str) -> Result<Vec<EventRecord>> {
    let mut out = vec![];
    picked(tx, id, &["e.kind=?2"], kind, |e| {
        if e.kind == kind && e.channel == "scene" {
            out.push(e);
        }
        Ok(true)
    })?;
    out.reverse();
    Ok(out)
}
/// The readable events outside of `channel`, newest first, until `take` says false.
pub fn walk_outside(
    tx: &Transaction<'_>,
    id: &str,
    channel: &str,
    mut take: impl FnMut(EventRecord) -> Result<bool>,
) -> Result<()> {
    let elsewhere = &["e.channel<?2", "e.channel>?2"];
    picked(tx, id, elsewhere, channel, |e| {
        Ok(e.channel == channel || take(e)?)
    })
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
    let range = (FIRST_SEQ, tip_seq(tx, id)?);
    let events = visible(tx, id, channel, viewers, range, limit, true)?;
    Ok(StoryTimeline {
        story,
        database_id,
        revision,
        events,
    })
}

/// The timeline as `sight` may read it.
pub fn timeline_for(
    tx: &Transaction<'_>,
    id: &str,
    sight: &Sight,
    limit: u32,
) -> Result<StoryTimeline> {
    let story = story(tx, id)?;
    let (database_id, revision) =
        tx.query_row("SELECT database_id,revision FROM story_meta", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let range = (FIRST_SEQ, tip_seq(tx, id)?);
    let events = visible_to(
        tx,
        id,
        sight.channel.as_deref(),
        sql_viewers(sight),
        Some(sight),
        range,
        limit,
        true,
    )?;
    Ok(StoryTimeline {
        story,
        database_id,
        revision,
        events,
    })
}

fn sql_viewers(sight: &Sight) -> &[String] {
    if sight.channel.is_some() {
        &sight.viewers
    } else {
        &[]
    }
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
    page_of(tx, id, channel, viewers, None, before_seq, after_seq, limit)
}

/// A page of the timeline as `sight` may read it.
pub fn timeline_page_for(
    tx: &Transaction<'_>,
    id: &str,
    sight: &Sight,
    before_seq: Option<i64>,
    after_seq: Option<i64>,
    limit: u32,
) -> Result<TimelinePage> {
    page_of(
        tx,
        id,
        sight.channel.as_deref(),
        sql_viewers(sight),
        Some(sight),
        before_seq,
        after_seq,
        limit,
    )
}

#[allow(clippy::too_many_arguments)]
fn page_of(
    tx: &Transaction<'_>,
    id: &str,
    channel: Option<&str>,
    viewers: &[String],
    sight: Option<&Sight>,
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
    let tip = tip_seq(tx, id)?;
    let newest_first = after_seq.is_none();
    let range = (
        after_seq.map_or(FIRST_SEQ, |n| n.saturating_add(1).max(FIRST_SEQ)),
        before_seq.map_or(tip, |n| n.saturating_sub(1).min(tip)),
    );
    let mut events = visible_to(
        tx,
        id,
        channel,
        viewers,
        sight,
        range,
        fetch_limit,
        newest_first,
    )?;
    let has_more = events.len() > capped as usize;
    if has_more && newest_first {
        events.remove(0);
    } else if has_more {
        events.pop();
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
    if literal_draft(&existing.meta_json) {
        return Err(INVALID);
    }
    if !library::installed(tx)? {
        let updated = mutate_event(tx, hook, story_id, seq, EventMutation::EditBody(new_body))?;
        return Ok((updated, 0));
    }
    // Freeze inherited versions before inserting any swipe. Only selection edits the event.
    preserve_children(tx, story_id, &existing)?;
    if existing.owner_story_id != story_id {
        snapshot(tx, story_id, &existing)?;
    }
    let updated = existing;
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
    search_in(tx, id, query, viewers, None, limit)
}

/// Matches that `sight` may read.
pub fn search_for(
    tx: &Transaction<'_>,
    id: &str,
    query: &str,
    sight: &Sight,
    limit: u32,
) -> Result<Vec<EventRecord>> {
    search_in(tx, id, query, sql_viewers(sight), Some(sight), limit)
}

fn search_in(
    tx: &Transaction<'_>,
    id: &str,
    query: &str,
    viewers: &[String],
    sight: Option<&Sight>,
    limit: u32,
) -> Result<Vec<EventRecord>> {
    tip_seq(tx, id)?;
    if query.trim().is_empty() {
        return Err(INVALID);
    }
    // A trigram index cannot match one or two characters. Use a literal scan for these.
    let (predicate, needle) = if query.chars().count() < 3 {
        ("instr(lower(w.body),lower(?4))>0", query.to_owned())
    } else {
        (
            "(w.story_id,w.seq) IN (
            SELECT m.story_id,m.seq FROM event_body_fts f
            JOIN event_fts_map m ON f.rowid=m.id WHERE event_body_fts MATCH ?4)",
            format!("\"{}\"", query.replace('"', "\"\"")),
        )
    };
    let mut stmt = tx.prepare(&format!(
        "{LINE}{WINS} SELECT * FROM wins w WHERE deleted=0 AND purged=0
         AND NOT EXISTS(SELECT value FROM json_each(?5) EXCEPT SELECT value FROM json_each(w.audience))
         AND {predicate} ORDER BY seq DESC"
    ))?;
    let wanted = query.to_lowercase();
    let mut rows = stmt.query(params![
        id,
        FIRST_SEQ,
        LAST_SEQ,
        needle,
        serde_json::json!(viewers)
    ])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        if out.len() >= limit as usize {
            break;
        }
        let mut ev = event_row(id, row)?;
        if sight.is_some_and(|s| !s.sees(&ev)) {
            continue;
        }
        ev.body = strip_hidden_tags(&ev.body);
        if ev.body.to_lowercase().contains(&wanted) {
            out.push(ev);
        }
    }
    Ok(out)
}

/// The body has already passed through `strip_hidden_tags`. Its output can still contain literal tags.
pub struct RecallCandidate {
    pub seq: i64,
    pub actor_name: Option<String>,
    pub at_ms: i64,
    pub body: String,
}

const MAX_RECALL_SCAN: usize = 50_000;

/// Scans readable non-bookkeeping events in the lineage without copying non-matching bodies,
/// then filters matches by the same witness and private-channel rules as structured memories.
pub fn scan_events_for_recall(
    tx: &Transaction<'_>,
    id: &str,
    excluded: &std::collections::HashSet<i64>,
    viewers: &[String],
    destination: &[String],
    only_cast: Option<&std::collections::HashSet<String>>,
    matches_body: impl Fn(&str) -> bool,
) -> Result<Vec<RecallCandidate>> {
    let tip = tip_seq_including_deleted(tx, id)?.max(0) as usize;
    let mut bitset = if tip <= 200_000 {
        vec![0u64; (tip / 64) + 1]
    } else {
        Vec::new()
    };
    let mut overflow = std::collections::HashSet::new();
    let mut mark_seen = |seq: i64| -> bool {
        if seq >= 0 && (seq as usize) < bitset.len() * 64 {
            let idx = (seq as usize) >> 6;
            let mask = 1u64 << ((seq as usize) & 63);
            let already = (bitset[idx] & mask) != 0;
            bitset[idx] |= mask;
            already
        } else {
            !overflow.insert(seq)
        }
    };

    // Seek each branch's primary key in descending order. Joining the whole lineage
    // with ORDER BY makes SQLite sort even the bodies beyond our scan budget.
    let mut stmt = tx.prepare_cached(
        "SELECT seq, deleted=0 AND purged=0, kind, body, story_id, channel, actor_name, at_ms, meta_json
         FROM event WHERE story_id=? AND seq<=? ORDER BY seq DESC",
    )?;
    let mut scanned = 0usize;
    let mut raw_hits: Vec<(i64, String, String, Option<String>, i64, String)> = Vec::new();
    for (owner, _, upper, _) in lineage_of(tx, id)? {
        if scanned == MAX_RECALL_SCAN {
            break;
        }
        let mut rows = stmt.query(params![owner, upper])?;
        while scanned < MAX_RECALL_SCAN {
            let Some(r) = rows.next()? else { break };
            let seq: i64 = r.get(0)?;
            if mark_seen(seq) {
                continue;
            }
            let living: bool = r.get(1)?;
            if !living {
                continue;
            }
            scanned += 1;
            if excluded.contains(&seq) {
                continue;
            }
            let kind = r.get_ref(2)?.as_str().unwrap_or("");
            if BOOKKEEPING.contains(&kind)
                || BOOKKEEPING_KINDS.contains(&kind)
                || kind == "transition"
            {
                continue;
            }
            if is_script_narration(r.get_ref(8)?.as_str().unwrap_or("")) {
                continue;
            }
            let body = r.get_ref(3)?.as_str().unwrap_or("");
            if !matches_body(body) {
                continue;
            }
            let clean = strip_hidden_tags(body);
            if clean.trim().is_empty() || !matches_body(&clean) {
                continue;
            }
            raw_hits.push((seq, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, clean));
        }
    }

    if raw_hits.is_empty() {
        return Ok(Vec::new());
    }
    let caught = if !viewers.is_empty() && raw_hits.iter().any(|(_, _, ch, _, _, _)| ch == "scene")
    {
        CaughtUp::load(tx, id)?
    } else {
        CaughtUp::default()
    };
    let mut aud_stmt =
        tx.prepare_cached("SELECT person_id FROM event_audience WHERE story_id=? AND seq=?")?;
    let persona = active_persona(tx, id)?;
    let mut out = Vec::with_capacity(raw_hits.len());
    for (seq, owner, channel, actor_name, at_ms, body) in raw_hits {
        if is_private_channel(&channel) || channel.starts_with("notice:") {
            // A room is recalled only for the person as played now, and only if they were in it.
            let aud: Vec<String> = aud_stmt
                .query_map(params![owner, seq], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            if !persona_may_see(persona.as_deref(), &channel, &aud)
                || channel.starts_with("notice:")
            {
                continue;
            }
        }
        if viewers.is_empty() && only_cast.is_none() {
            out.push(RecallCandidate {
                seq,
                actor_name,
                at_ms,
                body,
            });
            continue;
        }
        let aud: Vec<String> = aud_stmt
            .query_map(params![owner, seq], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if viewers.is_empty() {
            if let Some(cast) = only_cast {
                if !aud.iter().all(|p| cast.contains(p)) {
                    continue;
                }
            }
        } else {
            let is_private = channel.starts_with("dm:")
                || channel.starts_with("call:")
                || channel.starts_with("letter:");
            if is_private && !destination.iter().all(|p| aud.contains(p)) {
                continue;
            }
            let knows = viewers.iter().all(|p| aud.contains(p))
                || (channel == "scene" && caught.all_know(viewers, seq, &aud));
            if !knows {
                continue;
            }
        }
        out.push(RecallCandidate {
            seq,
            actor_name,
            at_ms,
            body,
        });
    }
    Ok(out)
}

/// Events that may change variables, as their line has them now and as `sight` may see them,
/// oldest first. Candidates are those whose words name a setter and those carrying effects in
/// their metadata; each position is then read once from the line.
pub fn events_mentioning(
    tx: &Transaction<'_>,
    id: &str,
    query: &str,
    upto: i64,
    sight: &Sight,
) -> Result<Vec<EventRecord>> {
    let mut seqs = std::collections::BTreeSet::new();
    {
        let mut stmt = tx.prepare_cached(&format!(
            "{LINE} SELECT m.seq FROM event_body_fts f
             CROSS JOIN event_fts_map m ON m.id=f.rowid
             CROSS JOIN line l ON l.story_id=m.story_id AND m.seq<=min(l.upto_seq,?3)
             WHERE event_body_fts MATCH ?2"
        ))?;
        let rows = stmt.query_map(params![id, query, upto], |r| r.get::<_, i64>(0))?;
        for seq in rows {
            seqs.insert(seq?);
        }
    }
    if user_scripts_installed(tx)? {
        let mut stmt = tx.prepare_cached(&format!(
            "{LINE} SELECT e.seq FROM line l CROSS JOIN event e
             ON e.story_id=l.story_id AND e.seq<=min(l.upto_seq,?2)
             WHERE e.kind='variables'
                OR json_extract(e.meta_json,'$.scriptEffects') IS NOT NULL
                OR json_extract(e.meta_json,'$.bridgeEffects') IS NOT NULL
                OR json_extract(e.meta_json,'$.continuationJournal') IS NOT NULL"
        ))?;
        let rows = stmt.query_map(params![id, upto], |r| r.get::<_, i64>(0))?;
        for seq in rows {
            seqs.insert(seq?);
        }
    }
    let mut out = vec![];
    for seq in seqs {
        let e = winner(tx, id, seq)?;
        if !e.deleted && !e.purged && sight.sees(&e) {
            out.push(e);
        }
    }
    Ok(out)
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
                let Some(k)=tx.query_row("SELECT seq FROM (SELECT seq,1 own FROM event WHERE uid=?2 AND +story_id=?1
                    UNION SELECT seq,0 FROM event WHERE origin_uid=?2 AND +story_id=?1) ORDER BY own DESC,seq LIMIT 1",(&id,&uid),|r|r.get(0)).optional()? else{return Ok(None)};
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
        if literal_draft(&e.meta_json) != input.meta_json.as_deref().is_some_and(literal_draft)
            || e.channel != input.channel
            || e.actor_id != input.actor_id
            || e.body != input.body
            || e.kind != input.kind
            || e.place != input.place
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
    let range = (FIRST_SEQ, tip_seq_including_deleted(tx, id)?);
    let events = visible(tx, id, Some(channel), &[], range, 1, true)?;
    Ok(events.first().map_or(0, |e| e.seq))
}
pub fn speaker_latest_seqs(
    tx: &Transaction<'_>,
    id: &str,
    speakers: &[String],
) -> Result<Vec<i64>> {
    let mut stmt = tx.prepare(&format!(
        "{LINE}{WINS} SELECT max(seq) FROM wins WHERE deleted=0 AND purged=0
         AND (actor_id=?4 OR ?4 IN (SELECT value FROM json_each(audience)))"
    ))?;
    let tip = tip_seq_including_deleted(tx, id)?;
    speakers
        .iter()
        .map(|speaker| {
            for (lo, hi) in seq_windows(FIRST_SEQ, tip, 1, true) {
                let found: Option<i64> =
                    stmt.query_row(params![id, lo, hi, speaker], |r| r.get(0))?;
                if let Some(seq) = found {
                    return Ok(seq);
                }
            }
            Ok(0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seq_windows_cover_every_position_once_from_either_end() {
        for (lo, hi) in [(1, 0), (1, 1), (1, 256), (1, 257), (7, 50_000)] {
            for newest_first in [true, false] {
                let mut windows: Vec<_> = seq_windows(lo, hi, 50, newest_first).collect();
                if newest_first {
                    windows.reverse();
                }
                let mut next = lo;
                for (a, b) in windows {
                    assert_eq!(a, next);
                    assert!(b >= a);
                    next = b + 1;
                }
                assert_eq!(next, hi.max(lo - 1) + 1);
            }
        }
        assert_eq!(
            seq_windows(1, 100_000, 50, true).next(),
            Some((99_745, 100_000))
        );
        assert_eq!(seq_windows(1, 9, u32::MAX, true).count(), 1);
    }

    #[test]
    fn reading_one_event_costs_the_same_in_a_long_story() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA_V1_SQL).unwrap();
        db.execute_batch(
            "INSERT INTO story_meta VALUES(1,'db',1,0);
             INSERT INTO story(id,title,clock_at,created_at,updated_at) VALUES('s','S',0,0,0);",
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        let mut cost = vec![];
        for total in [20, 2_000] {
            for _ in tip_seq(&tx, "s").unwrap()..total {
                append_event(
                    &tx,
                    AppendEventInput {
                        story_id: "s".into(),
                        uid: None,
                        channel: "scene".into(),
                        kind: "user".into(),
                        actor_id: None,
                        place: None,
                        body: "line".into(),
                        audience_ids: vec![],
                        at_ms: None,
                        meta_json: None,
                    },
                )
                .unwrap();
            }
            let mut stmt = tx.prepare(&winner_sql()).unwrap();
            let seq: i64 = stmt.query_row(params!["s", 10], |r| r.get("seq")).unwrap();
            assert_eq!(seq, 10);
            cost.push(stmt.get_status(rusqlite::StatementStatus::VmStep));
        }
        assert_eq!(cost[0], cost[1]);
        let page = |before, after| {
            let page = timeline_page(&tx, "s", Some("scene"), &[], before, after, 50).unwrap();
            let seqs: Vec<_> = page.events.iter().map(|e| e.seq).collect();
            (seqs[0], seqs[seqs.len() - 1], seqs.len(), page.has_more)
        };
        assert_eq!(page(None, None), (1_951, 2_000, 50, true));
        assert_eq!(page(Some(1_951), None), (1_901, 1_950, 50, true));
        assert_eq!(page(Some(11), None), (1, 10, 10, false));
        assert_eq!(page(None, Some(0)), (1, 50, 50, true));
        assert_eq!(page(None, Some(1_990)), (1_991, 2_000, 10, false));
        assert_eq!(latest_channel_seq(&tx, "s", "scene").unwrap(), 2_000);
        assert_eq!(latest_channel_seq(&tx, "s", "dm:x").unwrap(), 0);
    }
}
