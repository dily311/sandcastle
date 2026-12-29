//! One generation group has one current try. A retry, a resume, and keeping a stopped reply
//! all act on that try alone, and the group keeps at most one result.
use crate::*;
use rusqlite::{params, OptionalExtension, Row};
use std::collections::HashSet;

/// The try a task will make before it has made one.
pub fn pending_attempt(task: &str) -> String {
    format!("pending:{task}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frontier {
    pub group: String,
    pub story_id: String,
    pub task_id: String,
    pub attempt_id: String,
}
fn frontier_row(r: &Row<'_>) -> rusqlite::Result<Frontier> {
    Ok(Frontier {
        group: r.get("generation_group_id")?,
        story_id: r.get("story_id")?,
        task_id: r.get("current_task_id")?,
        attempt_id: r.get("current_attempt_id")?,
    })
}
pub fn frontier(tx: &Transaction<'_>, group: &str) -> Result<Option<Frontier>> {
    Ok(tx
        .query_row(
            "SELECT * FROM generation_group_frontiers WHERE generation_group_id=?",
            [group],
            frontier_row,
        )
        .optional()?)
}
pub fn frontier_of_task(tx: &Transaction<'_>, task: &str) -> Result<Option<Frontier>> {
    Ok(tx
        .query_row(
            "SELECT * FROM generation_group_frontiers WHERE current_task_id=?",
            [task],
            frontier_row,
        )
        .optional()?)
}
/// Moves the group on to this try. Every earlier try that was not kept is retired.
pub fn advance_frontier(
    tx: &Transaction<'_>,
    group: &str,
    story: &str,
    task: &str,
    attempt: &str,
) -> Result<()> {
    let now = now_ms();
    tx.execute(
        "INSERT INTO generation_group_frontiers(generation_group_id,story_id,current_task_id,current_attempt_id,updated_at)
         VALUES(?1,?2,?3,?4,?5) ON CONFLICT(generation_group_id) DO UPDATE SET
         current_task_id=?3,current_attempt_id=?4,updated_at=?5
         WHERE current_task_id<>?3 OR current_attempt_id<>?4",
        params![group, story, task, attempt, now],
    )?;
    tx.execute(
        "UPDATE partial_reply_acceptances SET retired_at=?4,
           retired_reason=CASE WHEN task_id=?2 THEN 'resumed' ELSE 'superseded' END,
           superseded_by_task_id=CASE WHEN task_id=?2 THEN NULL ELSE ?2 END
         WHERE generation_group_id=?1 AND attempt_id<>?3 AND retired_at IS NULL AND consumed_at IS NULL",
        params![group, task, attempt, now],
    )?;
    Ok(())
}

pub fn group_claimed(tx: &Transaction<'_>, group: &str) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM generation_group_claims WHERE generation_group_id=?")?
        .exists([group])?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reservation {
    pub op_id: String,
    pub op_kind: String,
    pub group: String,
    pub story_id: String,
    pub predecessor_attempt_id: Option<String>,
    pub expected_task_fingerprint: Option<String>,
    pub task_id: Option<String>,
    pub status: String,
}
fn reservation_row(r: &Row<'_>) -> rusqlite::Result<Reservation> {
    Ok(Reservation {
        op_id: r.get("op_id")?,
        op_kind: r.get("op_kind")?,
        group: r.get("generation_group_id")?,
        story_id: r.get("story_id")?,
        predecessor_attempt_id: r.get("predecessor_attempt_id")?,
        expected_task_fingerprint: r.get("expected_task_fingerprint")?,
        task_id: r.get("task_id")?,
        status: r.get("status")?,
    })
}
pub fn reservation(tx: &Transaction<'_>, op: &str) -> Result<Option<Reservation>> {
    Ok(tx
        .query_row(
            "SELECT * FROM generation_group_reservations WHERE op_id=?",
            [op],
            reservation_row,
        )
        .optional()?)
}
/// Oldest first.
pub fn group_reservations(tx: &Transaction<'_>, group: &str) -> Result<Vec<Reservation>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM generation_group_reservations WHERE generation_group_id=? ORDER BY created_at,op_id",
    )?;
    let rows = stmt.query_map([group], reservation_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn reservations_with_status(tx: &Transaction<'_>, status: &str) -> Result<Vec<Reservation>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM generation_group_reservations WHERE status=? ORDER BY created_at,op_id",
    )?;
    let rows = stmt.query_map([status], reservation_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
/// Another operation is still between asking and the task being there.
pub fn group_reserved_by_other(tx: &Transaction<'_>, group: &str, op: &str) -> Result<bool> {
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM generation_group_reservations WHERE generation_group_id=? AND status='reserved' AND op_id<>?",
        )?
        .exists([group, op])?)
}
/// Takes the operation, new or released before. A reserved or registered one stays as it is.
pub fn reserve(tx: &Transaction<'_>, r: &Reservation) -> Result<()> {
    let changed = tx.execute(
        "INSERT INTO generation_group_reservations(op_id,op_kind,generation_group_id,story_id,
           predecessor_attempt_id,expected_task_fingerprint,task_id,status,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,'reserved',?8)
         ON CONFLICT(op_id) DO UPDATE SET status='reserved',generation_group_id=?3,
           predecessor_attempt_id=?5,task_id=?7,created_at=?8 WHERE status='released'",
        params![
            r.op_id,
            r.op_kind,
            r.group,
            r.story_id,
            r.predecessor_attempt_id,
            r.expected_task_fingerprint,
            r.task_id,
            now_ms()
        ],
    )?;
    if changed != 1 {
        return Err(StoryCoreError::Domain("GENERATION_GROUP_BUSY"));
    }
    Ok(())
}
pub fn settle_reservation(
    tx: &Transaction<'_>,
    op: &str,
    status: &str,
    task: Option<&str>,
) -> Result<()> {
    tx.execute(
        "UPDATE generation_group_reservations SET status=?2,task_id=coalesce(?3,task_id) WHERE op_id=?1",
        params![op, status, task],
    )?;
    Ok(())
}
/// The group a request's task was admitted into.
pub fn group_of_request(tx: &Transaction<'_>, request: &str) -> Result<Option<String>> {
    Ok(tx
        .query_row(
            "SELECT generation_group_id FROM generation_group_reservations WHERE op_id=? AND op_kind<>'resume'",
            [request],
            |r| r.get(0),
        )
        .optional()?)
}

/// A stopped reply as it stood, word for word, so it can still be kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartialReply {
    pub attempt_id: String,
    pub group: String,
    pub task_id: String,
    /// The request whose message the reply answers.
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    pub mode: String,
    pub generation_snapshot_json: String,
    pub target_binding_json: Option<String>,
    pub reply_classification: String,
    pub reply_text: String,
    pub consumed_prev_prefix_bytes: usize,
    pub dispatches_json: String,
    pub reasoning_text: Option<String>,
    pub superseded_by_task_id: Option<String>,
    pub retired_at: Option<i64>,
    pub retired_reason: Option<String>,
    pub consumed_at: Option<i64>,
    pub created_at: i64,
}
impl PartialReply {
    /// `readable` tells whether the reply leaves anything to read once its tags are out. Tags
    /// alone, like `<bgm>off</bgm>`, are never a reply that can be kept.
    pub fn classify(reply: &str, readable: bool, reasoning: &str) -> &'static str {
        if readable && !reply.trim().is_empty() {
            "reply_text"
        } else if !reasoning.trim().is_empty() {
            "reasoning_only"
        } else {
            "empty"
        }
    }
    pub fn open(&self) -> bool {
        self.reply_classification == "reply_text"
            && self.retired_at.is_none()
            && self.retired_reason.is_none()
            && self.superseded_by_task_id.is_none()
            && self.consumed_at.is_none()
    }
}
fn partial_row(r: &Row<'_>) -> rusqlite::Result<PartialReply> {
    let consumed: i64 = r.get("consumed_prev_prefix_bytes")?;
    Ok(PartialReply {
        attempt_id: r.get("attempt_id")?,
        group: r.get("generation_group_id")?,
        task_id: r.get("task_id")?,
        request_id: r.get("request_id")?,
        story_id: r.get("story_id")?,
        channel: r.get("channel")?,
        mode: r.get("mode")?,
        generation_snapshot_json: r.get("generation_snapshot_json")?,
        target_binding_json: r.get("target_binding_json")?,
        reply_classification: r.get("reply_classification")?,
        reply_text: r.get("reply_text")?,
        consumed_prev_prefix_bytes: usize::try_from(consumed)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        dispatches_json: r.get("dispatches_json")?,
        reasoning_text: r.get("reasoning_text")?,
        superseded_by_task_id: r.get("superseded_by_task_id")?,
        retired_at: r.get("retired_at")?,
        retired_reason: r.get("retired_reason")?,
        consumed_at: r.get("consumed_at")?,
        created_at: r.get("created_at")?,
    })
}
/// Keeps the latest words of a try. A try already kept or retired keeps what it had.
pub fn save_partial_reply(tx: &Transaction<'_>, p: &PartialReply) -> Result<()> {
    tx.execute(
        "INSERT INTO partial_reply_acceptances(attempt_id,generation_group_id,task_id,request_id,story_id,channel,mode,
           generation_snapshot_json,target_binding_json,reply_classification,reply_text,consumed_prev_prefix_bytes,
           dispatches_json,reasoning_text,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
         ON CONFLICT(attempt_id) DO UPDATE SET reply_classification=?10,reply_text=?11,
           consumed_prev_prefix_bytes=?12,dispatches_json=?13,reasoning_text=?14
         WHERE consumed_at IS NULL AND retired_at IS NULL",
        params![
            p.attempt_id,
            p.group,
            p.task_id,
            p.request_id,
            p.story_id,
            p.channel,
            p.mode,
            p.generation_snapshot_json,
            p.target_binding_json,
            p.reply_classification,
            p.reply_text,
            i64::try_from(p.consumed_prev_prefix_bytes).map_err(|_| INVALID)?,
            p.dispatches_json,
            p.reasoning_text,
            now_ms()
        ],
    )?;
    Ok(())
}
pub fn partial_reply(tx: &Transaction<'_>, attempt: &str) -> Result<Option<PartialReply>> {
    Ok(tx
        .query_row(
            "SELECT * FROM partial_reply_acceptances WHERE attempt_id=?",
            [attempt],
            partial_row,
        )
        .optional()?)
}
/// Stopped replies of this room that are still the current try of a group nobody has kept.
pub fn frontier_partial_replies(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
) -> Result<Vec<PartialReply>> {
    let mut stmt = tx.prepare(
        "SELECT p.* FROM partial_reply_acceptances p
         JOIN generation_group_frontiers f ON f.generation_group_id=p.generation_group_id AND f.current_attempt_id=p.attempt_id
         WHERE p.story_id=?1 AND p.channel=?2 AND f.story_id=?1 AND p.reply_classification='reply_text'
           AND p.retired_at IS NULL AND p.retired_reason IS NULL AND p.superseded_by_task_id IS NULL AND p.consumed_at IS NULL
           AND NOT EXISTS(SELECT 1 FROM generation_group_claims c WHERE c.generation_group_id=p.generation_group_id)
           AND NOT EXISTS(SELECT 1 FROM generation_group_reservations r WHERE r.generation_group_id=p.generation_group_id AND r.status='reserved')
         ORDER BY p.created_at,p.attempt_id",
    )?;
    let rows = stmt.query_map([story, channel], partial_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn consume_partial_reply(tx: &Transaction<'_>, attempt: &str) -> Result<()> {
    let changed = tx.execute(
        "UPDATE partial_reply_acceptances SET consumed_at=? WHERE attempt_id=? AND consumed_at IS NULL AND retired_at IS NULL",
        params![now_ms(), attempt],
    )?;
    if changed != 1 {
        return Err(StoryCoreError::Domain("PARTIAL_REPLY_UNAVAILABLE"));
    }
    Ok(())
}

/// A sync split the story at `k` and moved what came after to `f`. Held replies and generation
/// groups that belong to a moved request or reply go along, so the old story shows none of them.
/// A stopped reply from before the split was written for the old story, so it can no longer be kept.
/// Returns the held drafts that moved.
pub fn relocate_generation_state(
    tx: &Transaction<'_>,
    target: &str,
    f: &str,
    k: i64,
    requests: &HashSet<String>,
) -> Result<Vec<String>> {
    if !user_scripts_installed(tx)? {
        return Ok(vec![]);
    }
    let moved = |request: &str, binding: Option<&str>| -> bool {
        requests.contains(request)
            || binding
                .and_then(|b| serde_json::from_str::<serde_json::Value>(b).ok())
                .and_then(|b| b["targetSeq"].as_i64())
                .is_some_and(|seq| seq >= k)
    };
    let mut groups = HashSet::new();
    {
        let mut stmt = tx.prepare(
            "SELECT generation_group_id,request_id,target_binding_json FROM partial_reply_acceptances WHERE story_id=?",
        )?;
        let rows = stmt.query_map([target], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (group, request, binding) = row?;
            if moved(&request, binding.as_deref()) {
                groups.insert(group);
            }
        }
    }
    let now = now_ms();
    for group in &groups {
        for table in [
            "generation_group_frontiers",
            "generation_group_claims",
            "generation_group_reservations",
        ] {
            tx.execute(
                &format!(
                    "UPDATE {table} SET story_id=?3 WHERE generation_group_id=?1 AND story_id=?2"
                ),
                params![group, target, f],
            )?;
        }
        tx.execute(
            "UPDATE partial_reply_acceptances SET story_id=?3,
               retired_at=CASE WHEN consumed_at IS NULL AND retired_at IS NULL THEN ?4 ELSE retired_at END,
               retired_reason=CASE WHEN consumed_at IS NULL AND retired_at IS NULL THEN 'sync_conflict_relocated' ELSE retired_reason END
             WHERE generation_group_id=?1 AND story_id=?2",
            params![group, target, f, now],
        )?;
    }
    let mut drafts = vec![];
    {
        let mut stmt = tx.prepare(
            "SELECT d.id,d.target_binding_json,
               coalesce((SELECT p.request_id FROM partial_reply_acceptances p WHERE p.attempt_id=d.attempt_id),
                        (SELECT g.request_id FROM generation_receipts g WHERE g.held_draft_id=d.id),'')
             FROM held_drafts d WHERE d.story_id=? AND d.status='pending'",
        )?;
        let rows = stmt.query_map([target], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (id, binding, request) = row?;
            if moved(&request, binding.as_deref()) {
                drafts.push(id);
            }
        }
    }
    for id in &drafts {
        tx.execute(
            "UPDATE held_drafts SET story_id=? WHERE id=?",
            params![f, id],
        )?;
    }
    Ok(drafts)
}
