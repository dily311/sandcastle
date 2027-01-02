//! Schema v19: story automations, device-local visibility and the clock a branch starts from.
use crate::*;
use rusqlite::{params, OptionalExtension};
use script_core::StoryScriptData;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

mod runs;
pub use runs::*;

#[derive(Debug, Clone)]
pub struct StoryScriptInput {
    pub id: Option<String>,
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub data: StoryScriptData,
}

#[derive(Debug, Clone)]
pub struct StoryScript {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub sort_order: i32,
    pub order_key: String,
    pub data: StoryScriptData,
    pub current_sha256: String,
    pub approved: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

const SCRIPT_MISSING: StoryCoreError = StoryCoreError::Domain("SCRIPT_NOT_FOUND");

/// Callers check story liveness in the same transaction. An id always selects a live
/// definition in this story, never a tombstone or a manual library script.
fn definitions(tx: &Transaction<'_>, owner: &str, id: Option<&str>) -> Result<Vec<StoryScript>> {
    let mut statement = tx.prepare_cached(
        "SELECT i.*, a.approved_sha256 FROM library_items i
         LEFT JOIN user_script_approvals a ON a.story_id=i.scope_id AND a.script_id=i.id
         WHERE i.kind=?1 AND i.scope='story' AND i.scope_id=?2 AND i.deleted_at IS NULL
           AND i.purged=0 AND (?3 IS NULL OR i.id=?3)",
    )?;
    let mut rows = statement.query(params![STORY_SCRIPT, owner, id])?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        let data: StoryScriptData =
            serde_json::from_str(&row.get::<_, String>("data_json")?).map_err(|_| INVALID)?;
        data.validate().map_err(|_| INVALID)?;
        let current_sha256 = data.approval_sha256();
        let approved =
            row.get::<_, Option<String>>("approved_sha256")?.as_ref() == Some(&current_sha256);
        items.push(StoryScript {
            id: row.get("id")?,
            name: row.get("name")?,
            enabled: row.get("enabled")?,
            sort_order: row.get("sort_order")?,
            order_key: row.get("order_key")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
            data,
            current_sha256,
            approved,
        });
    }
    items.sort_by(|a, b| {
        script_core::script_order(a.sort_order, &a.order_key, &a.id).cmp(
            &script_core::script_order(b.sort_order, &b.order_key, &b.id),
        )
    });
    Ok(items)
}

fn definition(tx: &Transaction<'_>, owner: &str, id: &str) -> Result<StoryScript> {
    definitions(tx, owner, Some(id))?
        .pop()
        .ok_or(SCRIPT_MISSING)
}

pub fn list_story_scripts(tx: &Transaction<'_>, owner: &str) -> Result<(bool, Vec<StoryScript>)> {
    let record = story(tx, owner)?;
    let meta: Value = serde_json::from_str(&record.meta_json).map_err(|_| INVALID)?;
    Ok((
        meta["scriptsPaused"].as_bool().unwrap_or(false),
        definitions(tx, owner, None)?,
    ))
}

pub fn upsert_story_script(
    tx: &Transaction<'_>,
    owner: &str,
    input: StoryScriptInput,
) -> Result<StoryScript> {
    save_story_script(tx, owner, input, new_id(), now_ms())
}

/// The projected and committed story must use the same physical ids for sort ties.
pub fn insert_initial_script(
    tx: &Transaction<'_>,
    owner: &str,
    input: StoryScriptInput,
    id: String,
    now: i64,
) -> Result<StoryScript> {
    if input.id.is_some() {
        return Err(INVALID);
    }
    save_story_script(tx, owner, input, id, now)
}

fn save_story_script(
    tx: &Transaction<'_>,
    owner: &str,
    input: StoryScriptInput,
    fresh_id: String,
    now: i64,
) -> Result<StoryScript> {
    story(tx, owner)?;
    input.data.validate().map_err(|_| INVALID)?;
    if input.name.trim().is_empty() {
        return Err(INVALID);
    }
    let data = serde_json::to_string(&input.data).map_err(|_| INVALID)?;
    let id = if let Some(id) = input.id {
        let previous = definition(tx, owner, &id)?;
        if previous.data.logical_id != input.data.logical_id {
            return Err(INVALID);
        }
        if previous.current_sha256 != input.data.approval_sha256() {
            forget_script_approval(tx, owner, &id)?;
        }
        tx.execute(
            "UPDATE library_items SET name=?2,enabled=?3,sort_order=?4,data_json=?5,updated_at=?6
             WHERE id=?1",
            params![id, input.name, input.enabled, input.sort_order, data, now],
        )?;
        id
    } else {
        let id = fresh_id;
        tx.execute(
            "INSERT INTO library_items(id,kind,scope,scope_id,name,enabled,sort_order,order_key,data_json,raw_json,created_at,updated_at)
             VALUES(?1,?2,'story',?3,?4,?5,?6,?1,?7,'{}',?8,?8)",
            params![id, STORY_SCRIPT, owner, input.name, input.enabled, input.sort_order, data, now],
        )?;
        id
    };
    bump_revision(tx)?;
    definition(tx, owner, &id)
}

pub fn delete_story_script(tx: &Transaction<'_>, owner: &str, id: &str) -> Result<()> {
    story(tx, owner)?;
    if tx.execute(
        "UPDATE library_items SET deleted_at=?1,updated_at=?1
         WHERE id=?2 AND kind=?3 AND scope='story' AND scope_id=?4 AND deleted_at IS NULL AND purged=0",
        params![now_ms(), id, STORY_SCRIPT, owner],
    )? == 0 {
        return Err(SCRIPT_MISSING);
    }
    forget_script_approval(tx, owner, id)?;
    bump_revision(tx)?;
    Ok(())
}

pub fn set_script_approval(
    tx: &Transaction<'_>,
    owner: &str,
    id: &str,
    approve: bool,
    expected_sha256: &str,
) -> Result<()> {
    story(tx, owner)?;
    let current = definition(tx, owner, id)?;
    if !approve {
        return forget_script_approval(tx, owner, id);
    }
    if current.current_sha256 != expected_sha256 {
        return Err(StoryCoreError::Domain("SCRIPT_HASH_MISMATCH"));
    }
    tx.execute(
        "INSERT INTO user_script_approvals(story_id,script_id,approved_sha256,approved_at) VALUES(?,?,?,?)
         ON CONFLICT(story_id,script_id) DO UPDATE SET approved_sha256=excluded.approved_sha256,
            approved_at=excluded.approved_at",
        params![owner, id, current.current_sha256, now_ms()],
    )?;
    Ok(())
}

pub fn set_story_scripts_paused(tx: &Transaction<'_>, owner: &str, paused: bool) -> Result<()> {
    story(tx, owner)?;
    if tx.execute(
        "UPDATE story SET meta_json=json_set(meta_json,'$.scriptsPaused',json(?))
         WHERE id=? AND json_type(meta_json)='object'",
        params![paused.to_string(), owner],
    )? == 0
    {
        return Err(INVALID);
    }
    bump_revision(tx)?;
    Ok(())
}

pub const USER_SCRIPTS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 19,
    name: "0019_user_scripts_v1",
    sql: include_str!("../0019_user_scripts_v1.sql"),
};

/// Written only by the app's own bookkeeping, never by a person or an import.
pub const RESERVED_EVENT_META_KEYS: [&str; 13] = [
    "bridgeEffects",
    "otherBridgeEffects",
    "scriptEffects",
    "otherScriptEffects",
    "scriptRun",
    "scriptNarrate",
    "literalDraft",
    "varScope",
    "varChannel",
    "varTaintedKeys",
    "clockSnapshot",
    "continuationJournal",
    "otherContinuationJournal",
];

/// Kept by this device alone. A backup or another device never brings them.
pub const LOCAL_SCRIPT_TABLES: [&str; 8] = [
    "user_script_approvals",
    "user_script_runs",
    "partial_reply_acceptances",
    "generation_group_frontiers",
    "generation_group_claims",
    "generation_group_reservations",
    "clock_op_receipts",
    "utility_op_receipts",
];

const MAX_RESERVED_ITEMS: usize = 1_000;
const MAX_RESERVED_BYTES: usize = 1024 * 1024;

pub fn user_scripts_installed(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='local_visibility_state'",
        )?
        .exists([])?)
}

pub fn current_visibility_epoch(tx: &Transaction<'_>) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT visibility_epoch FROM local_visibility_state WHERE id=1",
        [],
        |r| r.get(0),
    )?)
}

pub fn bump_visibility_epoch(tx: &Transaction<'_>) -> Result<i64> {
    if !user_scripts_installed(tx)? {
        return Ok(0);
    }
    Ok(tx.query_row(
        "UPDATE local_visibility_state SET visibility_epoch=visibility_epoch+1 WHERE id=1 RETURNING visibility_epoch",
        [],
        |r| r.get(0),
    )?)
}

pub fn forget_story_approvals(tx: &Transaction<'_>, story: &str) -> Result<()> {
    if user_scripts_installed(tx)? {
        tx.execute(
            "DELETE FROM user_script_approvals WHERE story_id=?",
            [story],
        )?;
    }
    Ok(())
}

pub fn forget_script_approval(tx: &Transaction<'_>, story: &str, script: &str) -> Result<()> {
    if user_scripts_installed(tx)? {
        tx.execute(
            "DELETE FROM user_script_approvals WHERE story_id=? AND script_id=?",
            [story, script],
        )?;
    }
    Ok(())
}

/// Nothing of a purged story stays behind: not its local state, not who could see its pictures.
pub fn forget_purged_story(tx: &Transaction<'_>, story: &str) -> Result<()> {
    if !user_scripts_installed(tx)? {
        return Ok(());
    }
    for table in LOCAL_SCRIPT_TABLES
        .iter()
        .chain(&["blob_visibility", "branch_clock_baselines"])
    {
        tx.execute(&format!("DELETE FROM {table} WHERE story_id=?"), [story])?;
    }
    Ok(())
}

/// The people of a room as one key. The scene is open to everyone in the story and has none.
pub fn audience_key(channel: &str, ids: &[String]) -> String {
    if channel == "scene" {
        return String::new();
    }
    let ids: BTreeSet<&String> = ids.iter().collect();
    json!(ids).to_string()
}

/// Turns a library item into a tombstone that holds nothing of what it was.
pub fn scrub_library_item(tx: &Transaction<'_>, id: &str, deleted_at: i64, now: i64) -> Result<()> {
    tx.execute("DELETE FROM story_lorebooks WHERE lorebook_id = ?1", [id])?;
    tx.execute(
        "UPDATE story_library_links SET preset_id = NULL, updated_at = ?2 WHERE preset_id = ?1",
        params![id, now],
    )?;
    tx.execute(
        "UPDATE library_items SET name = '[Purged]', data_json = '{}', raw_json = '{}', purged = 1,
         deleted_at = coalesce(deleted_at, ?2), updated_at = ?3 WHERE id = ?1",
        params![id, deleted_at, now],
    )?;
    Ok(())
}

fn text_of(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

fn bridge_effects(value: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        items.len() <= 100
            && items.iter().all(|item| {
                item.as_object().is_some_and(|o| o.len() == 2)
                    && item["key"].as_str().is_some_and(|s| !s.trim().is_empty())
                    && matches!(
                        item["value"],
                        Value::String(_) | Value::Number(_) | Value::Bool(_)
                    )
            })
    })
}

/// Checks the reserved keys of an event that came from elsewhere. Their presence alone grants nothing.
pub fn validate_reserved_event_meta(channel: &str, kind: &str, meta_json: &str) -> Result<()> {
    let Ok(Value::Object(meta)) = serde_json::from_str::<Value>(meta_json) else {
        return Ok(());
    };
    if !RESERVED_EVENT_META_KEYS
        .iter()
        .any(|k| meta.contains_key(*k))
    {
        return Ok(());
    }
    if meta_json.len() > MAX_RESERVED_BYTES {
        return Err(INVALID);
    }
    let bookkeeping = channel == "notice:variables";
    let list = |v: &Value| v.as_array().is_some_and(|a| a.len() <= MAX_RESERVED_ITEMS);
    for (key, value) in &meta {
        let ok = match key.as_str() {
            "bridgeEffects" => kind == "assistant" && bridge_effects(value),
            "otherBridgeEffects" | "otherScriptEffects" | "otherContinuationJournal" => {
                kind == "assistant"
                    && value.as_object().is_some_and(|m| {
                        m.len() <= MAX_RESERVED_ITEMS
                            && m.iter().all(|(k, v)| {
                                k.parse::<u32>().is_ok()
                                    && match key.as_str() {
                                        "otherBridgeEffects" => {
                                            k.bytes().all(|b| b.is_ascii_digit())
                                                && bridge_effects(v)
                                        }
                                        "otherScriptEffects" => {
                                            list(v)
                                                && v.as_array()
                                                    .is_some_and(|a| a.iter().all(Value::is_object))
                                        }
                                        _ => v.is_array() && journal_is_monotonic(v, true),
                                    }
                            })
                    })
            }
            "scriptEffects" => {
                matches!(kind, "assistant" | "variables")
                    && list(value)
                    && value
                        .as_array()
                        .is_some_and(|a| a.iter().all(Value::is_object))
            }
            "continuationJournal" => {
                matches!(kind, "assistant" | "variables")
                    && journal_is_monotonic(value, kind == "assistant")
            }
            "scriptRun" => value.is_object(),
            "scriptNarrate" => kind == "system" && value.is_boolean(),
            "literalDraft" => matches!(kind, "user" | "assistant" | "system") && value.is_boolean(),
            "varScope" => {
                bookkeeping
                    && matches!(kind, "variables" | "clock")
                    && (value == "story_public"
                        || (value == "audience" && meta.contains_key("varChannel")))
            }
            "clockSnapshot" => {
                bookkeeping
                    && matches!(kind, "variables" | "clock")
                    && ClockState::parse(value).is_some()
            }
            "varChannel" => {
                bookkeeping
                    && kind == "variables"
                    && meta.get("varScope").and_then(Value::as_str) == Some("audience")
                    && text_of(value)
                        .is_some_and(|c| is_private_channel(c) && validate_channel(c).is_ok())
            }
            "varTaintedKeys" => {
                bookkeeping
                    && kind == "variables"
                    && list(value)
                    && value
                        .as_array()
                        .is_some_and(|a| a.iter().all(Value::is_string))
            }
            _ => true,
        };
        if !ok {
            return Err(INVALID);
        }
    }
    Ok(())
}

/// Segment boundaries of a continued reply only move forward.
fn journal_is_monotonic(value: &Value, allow_bridge: bool) -> bool {
    let segments = match value {
        Value::Array(a) => a,
        Value::Object(o) => match o.get("segments") {
            Some(Value::Array(a)) => a,
            None => return true,
            _ => return false,
        },
        _ => return false,
    };
    if segments.len() > MAX_RESERVED_ITEMS {
        return false;
    }
    let mut last = 0u64;
    for s in segments {
        let Some(o) = s.as_object() else { return false };
        if o.get("bridgeEffects")
            .is_some_and(|v| !allow_bridge || !bridge_effects(v))
        {
            return false;
        }
        if let Some(end_byte) = o.get("bodyEndByte") {
            let Some(end_byte) = end_byte.as_u64() else {
                return false;
            };
            if end_byte < last {
                return false;
            }
            if let Some(effects) = o.get("scriptEffects") {
                if !effects.as_array().is_some_and(|a| {
                    a.len() <= MAX_RESERVED_ITEMS && a.iter().all(Value::is_object)
                }) {
                    return false;
                }
            }
            last = end_byte;
            continue;
        }
        let (start, end) = (
            o.get("start").map(Value::as_u64),
            o.get("end").map(Value::as_u64),
        );
        match (start, end) {
            (None, None) => {}
            (Some(Some(start)), Some(Some(end))) if start >= last && end >= start => last = end,
            _ => return false,
        }
    }
    true
}

/// A story clock as one value: what `set_clock` writes into a checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClockState {
    pub driver: String,
    pub clock_at_ms: i64,
    pub anchor_real_at_ms: Option<i64>,
    pub paused: bool,
    pub cap_hours: Option<i64>,
}
impl ClockState {
    pub fn parse(v: &Value) -> Option<Self> {
        let driver = v["driver"].as_str()?;
        if !matches!(driver, "realtime" | "narrative" | "manual") {
            return None;
        }
        let optional = |key: &str| match &v[key] {
            Value::Null => Some(None),
            n => n.as_i64().map(Some),
        };
        Some(Self {
            driver: driver.into(),
            clock_at_ms: v["clockAtMs"].as_i64()?,
            anchor_real_at_ms: optional("anchorRealAtMs")?,
            paused: v["paused"].as_bool().unwrap_or(false),
            cap_hours: optional("capHours")?.filter(|h| *h >= 0),
        })
    }
    pub fn to_json(&self) -> Value {
        json!({"driver":self.driver,"clockAtMs":self.clock_at_ms,"anchorRealAtMs":self.anchor_real_at_ms,
            "paused":self.paused,"capHours":self.cap_hours})
    }
    pub fn checkpoint(&self, offset: i32) -> Value {
        let mut value = self.to_json();
        value["calendarOffsetMinutes"] = json!(offset);
        value
    }
    pub(crate) fn of_story(tx: &Transaction<'_>, id: &str) -> Result<Self> {
        Ok(tx.query_row(
            "SELECT clock_driver,clock_at,clock_anchor_real_at,clock_paused,clock_cap_hours FROM story WHERE id=?",
            [id],
            |r| {
                Ok(Self {
                    driver: r.get(0)?,
                    clock_at_ms: r.get(1)?,
                    anchor_real_at_ms: r.get(2)?,
                    paused: r.get(3)?,
                    cap_hours: r.get(4)?,
                })
            },
        )?)
    }
}

/// Where the clock of a branch was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockSource {
    Checkpoint(i64),
    Initial,
    Baseline,
    Divergence(String),
}

struct Checkpoint {
    seq: i64,
    uid: String,
    meta: Value,
}

/// Every checkpoint a story sees, oldest first. Only the version that wins at each position counts.
fn checkpoints(tx: &Transaction<'_>, story: &str, from: i64, upto: i64) -> Result<Vec<Checkpoint>> {
    let mut stmt = tx.prepare_cached(&format!(
        "{LINE} SELECT DISTINCT e.seq FROM line l JOIN event e ON e.story_id=l.story_id
         WHERE e.seq>=?2 AND e.seq<=min(l.upto_seq,?3) AND e.purged=0
           AND json_type(e.meta_json,'$.clockSnapshot')='object' ORDER BY e.seq"
    ))?;
    let seqs = stmt
        .query_map(params![story, from, upto], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = vec![];
    for seq in seqs {
        let e = winner(tx, story, seq)?;
        if e.deleted || e.purged {
            continue;
        }
        let meta: Value = serde_json::from_str(&e.meta_json).unwrap_or_default();
        if meta["clockSnapshot"].is_object() {
            out.push(Checkpoint {
                seq,
                uid: e.uid,
                meta: meta["clockSnapshot"].clone(),
            });
        }
    }
    Ok(out)
}

fn own_checkpoints(tx: &Transaction<'_>, story: &str, from: i64) -> Result<Vec<Checkpoint>> {
    let mut stmt = tx.prepare_cached(
        "SELECT seq,uid,meta_json FROM event WHERE story_id=? AND seq>=? AND purged=0 AND deleted=0
         AND json_type(meta_json,'$.clockSnapshot')='object' ORDER BY seq,uid",
    )?;
    let rows = stmt.query_map(params![story, from], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = vec![];
    for row in rows {
        let (seq, uid, meta) = row?;
        let meta: Value = serde_json::from_str(&meta).unwrap_or_default();
        out.push(Checkpoint {
            seq,
            uid,
            meta: meta["clockSnapshot"].clone(),
        });
    }
    Ok(out)
}

fn story_meta(tx: &Transaction<'_>, id: &str) -> Result<Map<String, Value>> {
    let meta: String =
        tx.query_row("SELECT meta_json FROM story WHERE id=?", [id], |r| r.get(0))?;
    match serde_json::from_str(&meta) {
        Ok(Value::Object(m)) => Ok(m),
        _ => Ok(Map::new()),
    }
}

/// The clock a story stands at after `upto`, from checkpoints only and never from when events happened.
/// `divergence` names where this branch split from another, either `(parent, fork_seq)` of a branch
/// a person made or `(sibling, k)` of a branch a sync conflict made. Only that pair and the story's own
/// line are read, never other branches of the family.
pub fn reconstruct_branch_clock(
    tx: &Transaction<'_>,
    story: &str,
    upto: i64,
    divergence: Option<(&str, i64)>,
) -> Result<Option<(ClockState, ClockSource)>> {
    if let Some(last) = checkpoints(tx, story, 1, upto)?.pop() {
        if let Some(clock) = ClockState::parse(&last.meta) {
            return Ok(Some((clock, ClockSource::Checkpoint(last.seq))));
        }
    }
    if let Some(clock) = story_meta(tx, story)?
        .get("initialClockSnapshot")
        .and_then(ClockState::parse)
    {
        return Ok(Some((clock, ClockSource::Initial)));
    }
    if user_scripts_installed(tx)? {
        let baseline: Option<String> = tx
            .query_row(
                "SELECT baseline_clock_json FROM branch_clock_baselines WHERE story_id=?",
                [story],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(clock) = baseline
            .and_then(|b| serde_json::from_str::<Value>(&b).ok())
            .and_then(|b| ClockState::parse(&b))
        {
            return Ok(Some((clock, ClockSource::Baseline)));
        }
    }
    let Some((other, k)) = divergence else {
        return Ok(None);
    };
    // The first change of the clock after the split still says what it was before.
    let mut later = checkpoints(tx, story, k, i64::MAX)?;
    later.extend(checkpoints(tx, other, k, i64::MAX)?);
    later.extend(own_checkpoints(tx, other, k)?);
    later.sort_by(|a, b| (a.seq, &a.uid).cmp(&(b.seq, &b.uid)));
    for c in later {
        if let Some(clock) = c.meta.get("prevClockSnapshot").and_then(ClockState::parse) {
            return Ok(Some((clock, ClockSource::Divergence(c.uid))));
        }
    }
    Ok(None)
}

/// Whether any checkpoint exists along the story's line or the other side of its split.
pub fn has_clock_checkpoints(
    tx: &Transaction<'_>,
    story: &str,
    other: Option<(&str, i64)>,
) -> Result<bool> {
    if !checkpoints(tx, story, 1, i64::MAX)?.is_empty() {
        return Ok(true);
    }
    match other {
        Some((other, _)) => Ok(!checkpoints(tx, other, 1, i64::MAX)?.is_empty()
            || !own_checkpoints(tx, other, 1)?.is_empty()),
        None => Ok(false),
    }
}

/// Sets the clock columns. Returns whether anything changed.
pub fn apply_clock(tx: &Transaction<'_>, story: &str, clock: &ClockState) -> Result<bool> {
    if ClockState::of_story(tx, story)? == *clock {
        return Ok(false);
    }
    tx.execute(
        "UPDATE story SET clock_driver=?2,clock_at=?3,clock_anchor_real_at=?4,clock_paused=?5,clock_cap_hours=?6 WHERE id=?1",
        params![story, clock.driver, clock.clock_at_ms, clock.anchor_real_at_ms, clock.paused, clock.cap_hours],
    )?;
    Ok(true)
}

pub fn calendar_offset(tx: &Transaction<'_>, story: &str) -> Result<i32> {
    i32::try_from(
        story_meta(tx, story)?
            .get("calendarOffsetMinutes")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
    )
    .map_err(|_| INVALID)
}

pub fn set_initial_clock(tx: &Transaction<'_>, story: &str, clock: &ClockState) -> Result<()> {
    tx.execute(
        "UPDATE story SET meta_json=json_set(meta_json,'$.initialClockSnapshot',json(?2)) WHERE id=?1",
        params![story, clock.checkpoint(calendar_offset(tx,story)?).to_string()],
    )?;
    Ok(())
}

/// Recomputes the payload hash of entity rows whose replicated columns changed outside of a write
/// that stamps them, keeping who wrote them last and when.
pub fn refresh_entity_hashes(tx: &Transaction<'_>, table: &str, only: Option<&str>) -> Result<u32> {
    let &(_, kind, keys) = ENTITIES.iter().find(|e| e.0 == table).ok_or(INVALID)?;
    let cols = entity_columns(tx, table)?;
    let fields = cols
        .iter()
        .map(|c| format!("'{}',{c}", wire_field(c)))
        .collect::<Vec<_>>()
        .join(",");
    let key = keys.join("||char(0)||");
    let filter = if only.is_some() {
        format!(" WHERE {key}=?1")
    } else {
        String::new()
    };
    let mut stmt = tx.prepare(&format!(
        "SELECT {key},json_object({fields}) FROM {table}{filter}"
    ))?;
    let mut rows = match only {
        Some(id) => stmt.query([id])?,
        None => stmt.query([])?,
    };
    let mut update = tx.prepare_cached(
        "UPDATE sync_entity_provenance SET payload_sha256=?3 WHERE entity_kind=?1 AND entity_id=?2 AND payload_sha256<>?3",
    )?;
    let mut changed = 0;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let mut payload: Value = row.get(1)?;
        if table == "story_lorebooks" {
            payload["active"] = json!(true);
        }
        changed += update.execute(params![kind, id, payload_hash(&payload)])? as u32;
    }
    Ok(changed)
}

fn grant_key(scope: &str, story: Option<&str>, channel: Option<&str>, audience: &str) -> String {
    match scope {
        "global" => "global".into(),
        "legacy_restricted" => "legacy".into(),
        "story_public" => format!("story:{}", story.unwrap_or_default()),
        _ => format!(
            "audience:{}:{}:{audience}",
            story.unwrap_or_default(),
            channel.unwrap_or_default()
        ),
    }
}

pub fn grant_blob(
    tx: &Transaction<'_>,
    sha: &str,
    scope: &str,
    story: Option<&str>,
    channel: Option<&str>,
    audience: &[String],
) -> Result<()> {
    let ids: BTreeSet<&String> = audience.iter().collect();
    let audience = json!(ids).to_string();
    tx.prepare_cached(
        "INSERT OR IGNORE INTO blob_visibility(sha256,scope_key,visibility_scope,story_id,channel,audience_ids_json) VALUES(?,?,?,?,?,?)",
    )?
    .execute(params![sha, grant_key(scope, story, channel, &audience), scope, story, channel, audience])?;
    Ok(())
}

/// A branch sees the pictures of the story it came from in the same rooms.
pub fn copy_blob_grants(tx: &Transaction<'_>, from: &str, to: &str) -> Result<()> {
    if !user_scripts_installed(tx)? {
        return Ok(());
    }
    let mut stmt = tx.prepare(
        "SELECT sha256,visibility_scope,channel,audience_ids_json FROM blob_visibility WHERE story_id=?",
    )?;
    let rows = stmt
        .query_map([from], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (sha, scope, channel, audience) in rows {
        let ids: Vec<String> = serde_json::from_str(&audience).unwrap_or_default();
        grant_blob(tx, &sha, &scope, Some(to), channel.as_deref(), &ids)?;
    }
    Ok(())
}

fn hex_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_hexdigit())
        .filter(|t| t.len() == 64)
}

/// Scope, story, channel and people of one place a picture is used.
type Grant = (String, Option<String>, Option<String>, Vec<String>);
#[derive(Default)]
struct Grants(BTreeMap<String, Vec<Grant>>);
impl Grants {
    fn scan(
        &mut self,
        known: &BTreeSet<String>,
        text: &str,
        grant: (&str, Option<&str>, Option<&str>, &[String]),
    ) {
        for token in hex_tokens(text) {
            let token = token.to_ascii_lowercase();
            if known.contains(&token) {
                self.0.entry(token).or_default().push((
                    grant.0.into(),
                    grant.1.map(Into::into),
                    grant.2.map(Into::into),
                    grant.3.to_vec(),
                ));
            }
        }
    }
}

fn scan_blob_references(tx: &Transaction<'_>) -> Result<()> {
    let known: BTreeSet<String> = tx
        .prepare("SELECT sha256 FROM sync_blobs")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if known.is_empty() {
        return Ok(());
    }
    let mut grants = Grants::default();
    {
        let mut stmt = tx.prepare("SELECT card_json||' '||meta_json FROM person")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for text in rows {
            grants.scan(&known, &text?, ("global", None, None, &[]));
        }
    }
    {
        let mut stmt = tx.prepare(
            "SELECT scope,scope_id,data_json,raw_json FROM library_items WHERE purged=0",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            let (scope, owner, data, raw) = row?;
            let grant = if scope == "story" {
                ("story_public", owner.as_deref(), None, &[][..])
            } else {
                ("global", None, None, &[][..])
            };
            grants.scan(&known, &data, grant);
            grants.scan(&known, &raw, grant);
        }
    }
    {
        let mut stmt = tx.prepare("SELECT id,meta_json FROM story WHERE purged=0")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, meta) = row?;
            let mut meta: Value = serde_json::from_str(&meta).unwrap_or_default();
            if let Some(Value::Array(later)) = meta.as_object_mut().and_then(|m| m.remove("later"))
            {
                for entry in later {
                    let channel = entry["channel"].as_str().unwrap_or("scene").to_owned();
                    let to: Vec<String> = entry["to"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|v| v.as_str().map(Into::into))
                                .collect()
                        })
                        .unwrap_or_default();
                    grants.scan(
                        &known,
                        &entry.to_string(),
                        ("audience", Some(&id), Some(&channel), &to),
                    );
                }
            }
            grants.scan(
                &known,
                &meta.to_string(),
                ("story_public", Some(&id), None, &[]),
            );
        }
    }
    {
        let mut stmt = tx.prepare(
            "SELECT e.story_id,e.channel,e.body,e.meta_json,(SELECT json_group_array(person_id ORDER BY person_id)
             FROM event_audience a WHERE a.story_id=e.story_id AND a.seq=e.seq) FROM event e
             JOIN story s ON s.id=e.story_id WHERE e.purged=0 AND s.purged=0",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (story, mut channel, body, meta, audience) = row?;
            let mut audience: Vec<String> = serde_json::from_str(&audience).unwrap_or_default();
            if channel == "notice:illustrations" {
                let meta: Value = serde_json::from_str(&meta).unwrap_or_default();
                let after = meta["afterSeq"]
                    .as_i64()
                    .or_else(|| meta["afterSeq"].as_str().and_then(|s| s.parse().ok()));
                if let Some(anchor) = after.and_then(|k| winner(tx, &story, k).ok()) {
                    channel = anchor.channel;
                    audience = anchor.audience_ids;
                }
            }
            let grant = if channel == "scene"
                || (channel.starts_with("notice:") && channel != "notice:illustrations")
            {
                ("story_public", Some(story.as_str()), None, &[][..])
            } else {
                (
                    "audience",
                    Some(story.as_str()),
                    Some(channel.as_str()),
                    &audience[..],
                )
            };
            grants.scan(&known, &body, grant);
            grants.scan(&known, &meta, grant);
        }
    }
    for sha in &known {
        match grants.0.get(sha) {
            None => grant_blob(tx, sha, "legacy_restricted", None, None, &[])?,
            Some(list) => {
                for (scope, story, channel, audience) in list {
                    grant_blob(
                        tx,
                        sha,
                        scope,
                        story.as_deref(),
                        channel.as_deref(),
                        audience,
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn sanitize_events(tx: &Transaction<'_>) -> Result<()> {
    let any = RESERVED_EVENT_META_KEYS
        .iter()
        .map(|k| format!("json_type(meta_json,'$.{k}') IS NOT NULL"))
        .collect::<Vec<_>>()
        .join(" OR ");
    let paths = RESERVED_EVENT_META_KEYS
        .iter()
        .map(|k| format!("'$.{k}'"))
        .collect::<Vec<_>>()
        .join(",");
    let rows = tx
        .prepare(&format!(
            "SELECT story_id,seq FROM event WHERE purged=0 AND json_valid(meta_json) AND ({any}) ORDER BY story_id,seq"
        ))?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, seq) in rows {
        let parent = current_event_hash(tx, &id, seq)?;
        tx.execute(
            &format!("UPDATE event SET meta_json=json_remove(meta_json,{paths}),base_rev=rev,rev=rev+1 WHERE story_id=? AND seq=?"),
            params![id, seq],
        )?;
        let e = physical_event(tx, &id, seq)?;
        let hash = event_version_hash(&e, &sync_swipes(tx, &id, seq)?, Some(&parent))?;
        tx.execute(
            "INSERT INTO event_version_ancestry SELECT story_id,seq,?3,?4,rev,origin_device_id,real_at_ms FROM event WHERE story_id=?1 AND seq=?2",
            params![id, seq, hash, parent],
        )?;
    }
    Ok(())
}

fn sanitize_threads(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "DELETE FROM thread_events WHERE thread_id IN (SELECT id FROM threads WHERE channel GLOB 'notice:*');
         DELETE FROM thread_prefs WHERE thread_id IN (SELECT id FROM threads WHERE channel GLOB 'notice:*');
         DELETE FROM thread_read_states WHERE thread_id IN (SELECT id FROM story_threads WHERE channel GLOB 'notice:*');
         DELETE FROM sync_entity_provenance WHERE entity_kind='legacy_thread' AND entity_id IN
             (SELECT story_id||char(0)||channel FROM threads WHERE channel GLOB 'notice:*');
         DELETE FROM sync_entity_provenance WHERE entity_kind='story_thread' AND entity_id IN
             (SELECT story_id||char(0)||channel FROM story_threads WHERE channel GLOB 'notice:*');
         DELETE FROM threads WHERE channel GLOB 'notice:*';
         DELETE FROM story_threads WHERE channel GLOB 'notice:*';",
    )?;
    Ok(())
}

fn sanitize_stories(tx: &Transaction<'_>) -> Result<()> {
    let rows = tx
        .prepare(
            "SELECT id,meta_json FROM story WHERE json_valid(meta_json) AND
             (json_type(meta_json,'$.initialClockSnapshot') IS NOT NULL OR json_type(meta_json,'$.later') IS NOT NULL)",
        )?
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, meta) in rows {
        let Ok(Value::Object(mut meta)) = serde_json::from_str::<Value>(&meta) else {
            continue;
        };
        meta.remove("initialClockSnapshot");
        if let Some(Value::Array(later)) = meta.get_mut("later") {
            for entry in later.iter_mut().filter_map(Value::as_object_mut) {
                entry.remove("ownerDeviceId");
                entry.insert("legacyQuarantined".into(), json!(true));
            }
        }
        tx.execute(
            "UPDATE story SET meta_json=? WHERE id=?",
            params![Value::Object(meta).to_string(), id],
        )?;
    }
    Ok(())
}

fn backfill_notes(tx: &Transaction<'_>) -> Result<()> {
    let rows = tx
        .prepare("SELECT id,story_id,origin_seq FROM short_term_notes")?
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut witnesses = tx.prepare(
        "SELECT person_id FROM short_term_note_witnesses WHERE note_id=? ORDER BY person_id",
    )?;
    for (id, story, seq) in rows {
        let channel = match seq {
            0 => "scene".to_owned(),
            k => winner(tx, &story, k).map_or_else(|_| "scene".to_owned(), |e| e.channel),
        };
        let ids = witnesses
            .query_map([&id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        tx.execute(
            "UPDATE short_term_notes SET channel=?2,audience_key=?3 WHERE id=?1",
            params![id, channel, audience_key(&channel, &ids)],
        )?;
    }
    Ok(())
}

/// Brings data written before schema 18 in line with it. Runs inside the migration to 18 and on
/// every backup from before it, after the rows are in and before anything reads them.
pub fn upgrade_pre_v19(tx: &Transaction<'_>) -> Result<()> {
    sanitize_events(tx)?;
    sanitize_threads(tx)?;
    sanitize_stories(tx)?;
    backfill_notes(tx)?;
    scan_blob_references(tx)?;
    for table in ["story", "library_items"] {
        refresh_entity_hashes(tx, table, None)?;
    }
    Ok(())
}
