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

#[derive(Debug)]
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
    pub action_mode: String,
    pub target_binding_json: Option<String>,
    pub consumed_prev_prefix_bytes: usize,
}
/// What was settled when a held reply was asked for, and has to hold when it is accepted.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HeldContext {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}
const HELD_CONTEXT: &str = "heldContext";
fn with_context(meta_json: Option<&str>, context: &HeldContext) -> Result<String> {
    let meta_json = meta_json.unwrap_or("{}");
    if *context == HeldContext::default() {
        return Ok(meta_json.to_owned());
    }
    let mut meta: serde_json::Value = serde_json::from_str(meta_json).map_err(|_| INVALID)?;
    meta.as_object_mut().ok_or(INVALID)?.insert(
        HELD_CONTEXT.into(),
        serde_json::to_value(context).map_err(|_| INVALID)?,
    );
    Ok(meta.to_string())
}
/// What a held reply was going to do, so it can still do that after a restart.
pub struct HeldMode<'a> {
    pub action_mode: &'a str,
    pub target_binding_json: Option<&'a str>,
    pub consumed_prev_prefix_bytes: usize,
}
impl HeldMode<'static> {
    pub const REPLY: Self = Self {
        action_mode: "reply",
        target_binding_json: None,
        consumed_prev_prefix_bytes: 0,
    };
}
fn draft(r: &Row<'_>) -> rusqlite::Result<HeldDraft> {
    let audience: serde_json::Value = r.get("audience_ids_json")?;
    let consumed: i64 = r.get("consumed_prev_prefix_bytes")?;
    Ok(HeldDraft {
        action_mode: r.get("action_mode")?,
        target_binding_json: r.get("target_binding_json")?,
        consumed_prev_prefix_bytes: usize::try_from(consumed)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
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
    mode: HeldMode<'_>,
) -> Result<String> {
    let id = new_id();
    let context = HeldContext {
        place: event.place.clone(),
    };
    tx.execute(
        "INSERT INTO held_drafts(id,attempt_id,story_id,channel,actor_id,
                    audience_ids_json,content,conflict_reason,snapshot_seq,current_seq,created_at,meta_json,
                    action_mode,target_binding_json,consumed_prev_prefix_bytes)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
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
            with_context(event.meta_json.as_deref(), &context)?,
            mode.action_mode,
            mode.target_binding_json,
            i64::try_from(mode.consumed_prev_prefix_bytes).map_err(|_| INVALID)?
        ],
    )?;
    Ok(id)
}
pub fn held_draft(tx: &Transaction<'_>, id: &str) -> Result<HeldDraft> {
    tx.query_row("SELECT * FROM held_drafts WHERE id=?", [id], draft)
        .optional()?
        .ok_or(StoryCoreError::Domain("HELD_DRAFT_NOT_FOUND"))
}
pub fn list_held_drafts(tx: &Transaction<'_>, story: &str, all: bool) -> Result<Vec<HeldDraft>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM held_drafts
            WHERE story_id=? AND (? OR status='pending') ORDER BY created_at DESC,rowid DESC",
    )?;
    let rows = stmt.query_map(params![story, all], draft)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
impl HeldDraft {
    pub fn context(&self) -> HeldContext {
        let meta: serde_json::Value = serde_json::from_str(&self.meta_json).unwrap_or_default();
        serde_json::from_value(meta[HELD_CONTEXT].clone()).unwrap_or_default()
    }
    /// What goes with the reply into the story.
    fn event_meta(&self) -> String {
        let kept =
            serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&self.meta_json);
        match kept {
            Ok(mut meta) => {
                meta.remove(HELD_CONTEXT);
                serde_json::Value::Object(meta).to_string()
            }
            Err(_) => self.meta_json.clone(),
        }
    }
    /// The reply as an event of its own.
    pub fn as_new_event(&self) -> AppendEventInput {
        AppendEventInput {
            story_id: self.story_id.clone(),
            channel: self.channel.clone(),
            uid: Some(format!("draft:{}", self.id)),
            kind: "assistant".into(),
            actor_id: self.actor_id.clone(),
            audience_ids: self.audience_ids.clone(),
            body: self.content.clone(),
            place: self.context().place,
            at_ms: None,
            meta_json: Some(self.event_meta()),
        }
    }
}
pub fn resolve_held_draft(
    tx: &Transaction<'_>,
    id: &str,
    commit: bool,
) -> Result<(HeldDraft, Option<EventRecord>)> {
    resolve_held_draft_with(tx, id, commit, |d, _| {
        Ok((append_event(tx, d.as_new_event())?, true))
    })
}
/// `place` puts a committed reply into the story and says whether the draft's memory rows go
/// with it as they are. A continuation merges them itself. The callback receives
/// the private messages that survived the final authorization check.
pub fn resolve_held_draft_with(
    tx: &Transaction<'_>,
    id: &str,
    commit: bool,
    place: impl FnOnce(&HeldDraft, &[Dispatch]) -> Result<(EventRecord, bool)>,
) -> Result<(HeldDraft, Option<EventRecord>)> {
    let status = if commit { "committed" } else { "discarded" };
    let resolved_at = now_ms();
    let claimed = tx.execute(
        "UPDATE held_drafts SET status=?,resolved_at=? WHERE id=? AND status='pending'",
        params![status, resolved_at, id],
    )?;
    let d = held_draft(tx, id)?;
    if claimed != 1 {
        return Err(StoryCoreError::Domain("HELD_DRAFT_ALREADY_RESOLVED"));
    }
    let dispatches = if surfaces_installed(tx)? {
        held_dispatches(tx, &d, commit)?
    } else {
        vec![]
    };
    let event = if commit {
        let (event, keep_usages) = place(&d, &dispatches)?;
        if keep_usages && memory_ops_installed(tx)? {
            tx.execute("INSERT INTO memory_generation_usages SELECT ?,?,position,memory_kind,memory_id,label,story_date
                FROM held_draft_memory_usages WHERE draft_id=?",params![event.owner_story_id,event.seq,id])?;
        }
        tx.execute(
            "UPDATE generation_receipts SET outcome_kind='committed',event_uid=?,event_seq=? WHERE held_draft_id=?",
            params![event.uid, event.seq, id],
        )?;
        Some(event)
    } else {
        None
    };
    if memory_ops_installed(tx)? {
        tx.execute(
            "DELETE FROM held_draft_memory_usages WHERE draft_id=?",
            [id],
        )?;
    }
    for dispatch in dispatches {
        dispatch.save(tx, &d.story_id, None, 0)?;
    }
    Ok((d, event))
}
/// The one result a generation group keeps. A second claim fails.
pub fn claim_generation_group(
    tx: &Transaction<'_>,
    group: &str,
    story: &str,
    task: &str,
    attempt: &str,
    status: &str,
) -> Result<()> {
    tx.execute(
        "INSERT INTO generation_group_claims(generation_group_id,story_id,winner_task_id,winner_attempt_id,status,created_at)
         VALUES(?,?,?,?,?,?)",
        params![group, story, task, attempt, status, now_ms()],
    )?;
    Ok(())
}
pub fn settle_generation_claim(tx: &Transaction<'_>, held_draft: &str, status: &str) -> Result<()> {
    tx.execute(
        "UPDATE generation_group_claims SET status=? WHERE status='held' AND winner_task_id IN
         (SELECT task_id FROM generation_receipts WHERE held_draft_id=?)",
        params![status, held_draft],
    )?;
    Ok(())
}
/// Who a paid draft may be shown to, so it can still reach the writing box after a restart.
/// The story is named by `storyId` in the result.
pub struct DraftReceipt {
    pub channel: String,
    pub persona_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub restore_generation: i64,
}
pub struct PendingDraft {
    pub request_id: String,
    pub task_id: String,
    pub channel: String,
    pub persona_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub result_json: String,
    pub created_at: i64,
}
fn pending_draft(r: &Row<'_>) -> rusqlite::Result<PendingDraft> {
    let audience: Option<String> = r.get("audience_ids_json")?;
    Ok(PendingDraft {
        request_id: r.get("request_id")?,
        task_id: r.get("task_id")?,
        channel: r.get::<_, Option<String>>("channel")?.unwrap_or_default(),
        persona_id: r.get("persona_id")?,
        audience_ids: serde_json::from_str(audience.as_deref().unwrap_or("[]"))
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        result_json: r.get("result_json")?,
        created_at: r.get("created_at")?,
    })
}
/// Undelivered paid drafts of this story and room, from before the last restore never.
pub fn pending_drafts(
    tx: &Transaction<'_>,
    story: &str,
    channel: &str,
) -> Result<Vec<PendingDraft>> {
    let mut stmt = tx.prepare(
        "SELECT * FROM generation_receipts WHERE outcome_kind='draft' AND delivered_at IS NULL
         AND channel=?2 AND json_extract(result_json,'$.storyId')=?1
         AND restore_generation=(SELECT restore_generation FROM story_meta WHERE id=1)
         ORDER BY created_at,request_id",
    )?;
    let rows = stmt.query_map(params![story, channel], pending_draft)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn draft_receipt(tx: &Transaction<'_>, request: &str) -> Result<(String, PendingDraft)> {
    tx.query_row(
        "SELECT *,json_extract(result_json,'$.storyId') story FROM generation_receipts
         WHERE request_id=? AND outcome_kind='draft'
         AND restore_generation=(SELECT restore_generation FROM story_meta WHERE id=1)",
        [request],
        |r| {
            Ok((
                r.get::<_, Option<String>>("story")?.unwrap_or_default(),
                pending_draft(r)?,
            ))
        },
    )
    .optional()?
    .ok_or(StoryCoreError::Domain("DRAFT_NOT_FOUND"))
}
pub fn ack_draft(tx: &Transaction<'_>, request: &str) -> Result<()> {
    tx.execute(
        "UPDATE generation_receipts SET delivered_at=? WHERE request_id=? AND outcome_kind='draft' AND delivered_at IS NULL",
        params![now_ms(), request],
    )?;
    Ok(())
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
    Held(&'a str),
    Draft(&'a DraftReceipt),
}
pub fn insert_receipt(
    tx: &Transaction<'_>,
    task: &str,
    request: &str,
    attempt: &str,
    target: GenerationTarget<'_>,
    result: &str,
) -> Result<()> {
    let (kind, uid, seq, held) = match &target {
        GenerationTarget::Event(e) => ("committed", Some(&e.uid), Some(e.seq), None),
        GenerationTarget::Held(id) => ("held_draft", None, None, Some(*id)),
        GenerationTarget::Draft(_) => ("draft", None, None, None),
    };
    let draft = match &target {
        GenerationTarget::Draft(d) => Some(d),
        _ => None,
    };
    let audience = draft
        .map(|d| serde_json::to_string(&d.audience_ids))
        .transpose()
        .map_err(|_| INVALID)?;
    tx.execute(
        "INSERT INTO generation_receipts(task_id,request_id,winning_attempt_id,
                    outcome_kind,event_uid,event_seq,held_draft_id,result_json,created_at,
                    channel,persona_id,audience_ids_json,restore_generation)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
        params![
            task,
            request,
            attempt,
            kind,
            uid,
            seq,
            held,
            result,
            now_ms(),
            draft.map(|d| &d.channel),
            draft.and_then(|d| d.persona_id.as_ref()),
            audience,
            draft.map(|d| d.restore_generation)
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
