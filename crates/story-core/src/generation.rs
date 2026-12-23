use crate::*;
use rusqlite::{params, OptionalExtension, Row};

#[derive(Debug, PartialEq, Eq)]
pub struct ClockConfig {
    pub driver: String,
    pub at: i64,
    pub anchor_real_at: Option<i64>,
    pub paused: bool,
    pub cap_hours: Option<u32>,
}
pub struct RawStoryMeta {
    pub deleted_at: Option<i64>,
    pub purged: bool,
    pub cache_epoch: i64,
    pub clock: ClockConfig,
}
pub fn raw_story_meta(tx: &Transaction<'_>, id: &str) -> Result<Option<RawStoryMeta>> {
    Ok(tx
        .query_row(
            "SELECT deleted_at,purged,cache_epoch,clock_driver,clock_at,
                clock_anchor_real_at,clock_paused,clock_cap_hours FROM story WHERE id=?",
            [id],
            |r| {
                Ok(RawStoryMeta {
                    deleted_at: r.get(0)?,
                    purged: r.get(1)?,
                    cache_epoch: r.get(2)?,
                    clock: ClockConfig {
                        driver: r.get(3)?,
                        at: r.get(4)?,
                        anchor_real_at: r.get(5)?,
                        paused: r.get(6)?,
                        cap_hours: r.get(7)?,
                    },
                })
            },
        )
        .optional()?)
}

pub struct HeldDraft {
    pub id: String,
    pub attempt_id: String,
    pub story_id: String,
    pub channel: String,
    pub actor_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub content: String,
    pub meta_json: String,
    pub conflict_reason: String,
    pub snapshot_seq: i64,
    pub current_seq: i64,
    pub status: String,
    pub created_at_ms: i64,
    pub resolved_at_ms: Option<i64>,
}
fn draft(r: &Row<'_>) -> rusqlite::Result<HeldDraft> {
    let audience: serde_json::Value = r.get("audience_ids_json")?;
    Ok(HeldDraft {
        id: r.get("id")?,
        attempt_id: r.get("attempt_id")?,
        story_id: r.get("story_id")?,
        channel: r.get("channel")?,
        actor_id: r.get("actor_id")?,
        audience_ids: serde_json::from_value(audience)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        content: r.get("content")?,
        meta_json: r.get("meta_json")?,
        conflict_reason: r.get("conflict_reason")?,
        snapshot_seq: r.get("snapshot_seq")?,
        current_seq: r.get("current_seq")?,
        status: r.get("status")?,
        created_at_ms: r.get("created_at")?,
        resolved_at_ms: r.get("resolved_at")?,
    })
}
pub fn insert_held_draft(
    tx: &Transaction<'_>,
    attempt: &str,
    event: &AppendEventInput,
    reason: &str,
    snapshot: i64,
    current: i64,
) -> Result<String> {
    let id = new_id();
    tx.execute(
        "INSERT INTO held_drafts(id,attempt_id,story_id,channel,actor_id,
                    audience_ids_json,content,conflict_reason,snapshot_seq,current_seq,created_at,meta_json)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            id,
            attempt,
            event.story_id,
            event.channel,
            event.actor_id,
            serde_json::json!(event.audience_ids),
            event.body,
            reason,
            snapshot,
            current,
            now_ms(),
            event.meta_json.as_deref().unwrap_or("{}")
        ],
    )?;
    Ok(id)
}
pub fn list_held_drafts(tx: &Transaction<'_>, story: &str, all: bool) -> Result<Vec<HeldDraft>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM held_drafts
            WHERE story_id=? AND (? OR status='pending') ORDER BY created_at DESC,rowid DESC",
    )?;
    let rows = stmt.query_map(params![story, all], draft)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn resolve_held_draft(
    tx: &Transaction<'_>,
    id: &str,
    commit: bool,
) -> Result<(HeldDraft, Option<EventRecord>)> {
    let mut d = tx
        .query_row("SELECT * FROM held_drafts WHERE id=?", [id], draft)
        .optional()?
        .ok_or(StoryCoreError::Domain("HELD_DRAFT_NOT_FOUND"))?;
    if d.status != "pending" {
        return Err(StoryCoreError::Domain("HELD_DRAFT_ALREADY_RESOLVED"));
    }
    let dispatches = if surfaces_installed(tx)? {
        held_dispatches(tx, &d, commit)?
    } else {
        vec![]
    };
    let event = if commit {
        Some(append_event(
            tx,
            AppendEventInput {
                story_id: d.story_id.clone(),
                channel: d.channel.clone(),
                uid: Some(format!("draft:{id}")),
                kind: "assistant".into(),
                actor_id: d.actor_id.clone(),
                audience_ids: d.audience_ids.clone(),
                body: d.content.clone(),
                place: None,
                at_ms: None,
                meta_json: Some(d.meta_json.clone()),
            },
        )?)
    } else {
        None
    };
    if memory_ops_installed(tx)? {
        if let Some(e) = &event {
            tx.execute("INSERT INTO memory_generation_usages SELECT ?,?,position,memory_kind,memory_id,label,story_date
                FROM held_draft_memory_usages WHERE draft_id=?",params![d.story_id,e.seq,id])?;
        }
        tx.execute(
            "DELETE FROM held_draft_memory_usages WHERE draft_id=?",
            [id],
        )?;
    }
    for dispatch in dispatches {
        dispatch.save(tx, &d.story_id, None, 0)?;
    }
    d.status = if commit { "committed" } else { "discarded" }.into();
    d.resolved_at_ms = Some(now_ms());
    tx.execute(
        "UPDATE held_drafts SET status=?,resolved_at=? WHERE id=?",
        params![d.status, d.resolved_at_ms, id],
    )?;
    Ok((d, event))
}
pub struct GenerationReceipt {
    pub task_id: String,
    pub winning_attempt_id: String,
    pub result_json: String,
}
fn receipt(r: &Row<'_>) -> rusqlite::Result<GenerationReceipt> {
    Ok(GenerationReceipt {
        task_id: r.get("task_id")?,
        winning_attempt_id: r.get("winning_attempt_id")?,
        result_json: r.get("result_json")?,
    })
}
pub enum GenerationTarget<'a> {
    Event(&'a EventRecord),
    Draft(&'a str),
}
pub fn insert_receipt(
    tx: &Transaction<'_>,
    task: &str,
    request: &str,
    attempt: &str,
    target: GenerationTarget<'_>,
    result: &str,
) -> Result<()> {
    let (kind, uid, seq, draft) = match target {
        GenerationTarget::Event(e) => ("committed", Some(&e.uid), Some(e.seq), None),
        GenerationTarget::Draft(id) => ("held_draft", None, None, Some(id)),
    };
    tx.execute(
        "INSERT INTO generation_receipts(task_id,request_id,winning_attempt_id,
                    outcome_kind,event_uid,event_seq,held_draft_id,result_json,created_at)
                 VALUES(?,?,?,?,?,?,?,?,?)",
        params![
            task,
            request,
            attempt,
            kind,
            uid,
            seq,
            draft,
            result,
            now_ms()
        ],
    )?;
    Ok(())
}
pub fn lookup_receipt(
    tx: &Transaction<'_>,
    task: &str,
    request: Option<&str>,
) -> Result<Option<GenerationReceipt>> {
    let sql = if memory_ops_installed(tx)? {
        "SELECT task_id,winning_attempt_id,result_json FROM generation_receipts WHERE task_id=?1 OR request_id=?2
         UNION ALL SELECT task_id,attempt_id,result_json FROM memory_job_receipts WHERE task_id=?1 OR request_id=?2"
    } else {
        "SELECT * FROM generation_receipts WHERE task_id=? OR request_id=?"
    };
    Ok(tx
        .query_row(sql, params![task, request], receipt)
        .optional()?)
}
pub fn list_receipts(tx: &Transaction<'_>) -> Result<Vec<GenerationReceipt>> {
    let sql = if memory_ops_installed(tx)? {
        "SELECT task_id,winning_attempt_id,result_json FROM generation_receipts
         UNION ALL SELECT task_id,attempt_id,result_json FROM memory_job_receipts"
    } else {
        "SELECT * FROM generation_receipts"
    };
    let mut stmt = tx.prepare(sql)?;
    let rows = stmt.query_map([], receipt)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
