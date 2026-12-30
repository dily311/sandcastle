//! Story time drives routines. Rate limits and deadlines use wall time.
//! Quiet hours and the daily cap follow the device's local day.
use crate::*;
use chrono::{Datelike, Timelike};
use rusqlite::{params, OptionalExtension, Row};
pub const DAY: i64 = 86_400_000;
pub const MISSING: StoryCoreError = StoryCoreError::Domain("SCHEDULED_EVENT_NOT_FOUND");

pub struct Routine {
    pub id: String,
    pub precedence: String,
    pub scope: String,
    pub mask: u32,
    pub start: u32,
    pub end: u32,
    pub status: String,
    pub place: String,
    pub label: String,
}
/// A wall-clock instant together with the device's UTC offset at that instant.
#[derive(Clone, Copy, Debug)]
pub struct WallClock {
    pub now: i64,
    pub utc_offset_ms: i64,
}
impl WallClock {
    fn minute(self) -> u32 {
        minute(self.now.saturating_add(self.utc_offset_ms))
    }
    fn day_start(self) -> i64 {
        let local = self.now.saturating_add(self.utc_offset_ms);
        self.now.saturating_sub(local.rem_euclid(DAY))
    }
}
fn minute(ms: i64) -> u32 {
    (ms.rem_euclid(DAY) / 60000) as u32
}
pub fn evaluate_routine_at<'a>(
    routines: &'a [Routine],
    clock: i64,
    channel: &str,
) -> Option<&'a Routine> {
    let at = local_time(clock)?;
    let day = at.weekday().num_days_from_monday();
    let m = at.hour() * 60 + at.minute();
    routines
        .iter()
        .filter(|r| {
            (r.scope == "*" || r.scope == channel)
                && r.mask & (1 << day) != 0
                && (r.start..r.end).contains(&m)
        })
        .min_by_key(|r| {
            (
                match r.status.as_str() {
                    "sleep" => 0,
                    "busy" => 1,
                    _ => 2,
                },
                r.scope == "*",
                &r.precedence,
                &r.id,
            )
        })
}
pub fn in_quiet_hours(wall: WallClock, start: u32, end: u32) -> bool {
    let m = wall.minute();
    if start > end {
        m >= start || m < end
    } else {
        (start..end).contains(&m)
    }
}

pub fn upsert_routine(tx: &Transaction<'_>, id: &str, person: &str, r: &Routine) -> Result<i64> {
    story(tx, id)?;
    require_cast(tx, id, person)?;
    if r.scope != "*" {
        validate_channel(&r.scope)?;
    }
    let now = now_ms();
    if tx.execute(
            "INSERT INTO character_routines VALUES(?1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11) ON
             CONFLICT(id) DO UPDATE SET
             channel_scope=?4,weekday_mask=?5,start_minute=?6,end_minute=?7,status=?8,place=?9,label=?10,updated_at=?11
             WHERE story_id=?2 AND person_id=?3",
        params![r.id, id, person, r.scope, r.mask, r.start, r.end, r.status, r.place, r.label, now],
    )? != 1 {
 return Err(INVALID);
 }
    Ok(now)
}

pub struct RoutineRecord {
    pub id: String,
    pub story_id: String,
    pub person_id: String,
    pub scope: String,
    pub mask: u32,
    pub start: u32,
    pub end: u32,
    pub status: String,
    pub place: String,
    pub label: String,
    pub updated_at_ms: i64,
}

pub fn list_routines(
    tx: &Transaction<'_>,
    story_id: &str,
    person_id: Option<&str>,
) -> Result<Vec<RoutineRecord>> {
    story(tx, story_id)?;
    let mut stmt = tx.prepare(
        "SELECT id, story_id, person_id, channel_scope, weekday_mask, start_minute, end_minute,
                status, place, label, updated_at
         FROM character_routines
         WHERE story_id = ?1 AND (?2 IS NULL OR person_id = ?2)
         ORDER BY person_id, start_minute, id",
    )?;
    let rows = stmt.query_map(params![story_id, person_id], |r| {
        Ok(RoutineRecord {
            id: r.get(0)?,
            story_id: r.get(1)?,
            person_id: r.get(2)?,
            scope: r.get(3)?,
            mask: r.get(4)?,
            start: r.get(5)?,
            end: r.get(6)?,
            status: r.get(7)?,
            place: r.get(8)?,
            label: r.get(9)?,
            updated_at_ms: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn routine_row(r: &Row<'_>) -> rusqlite::Result<Routine> {
    Ok(Routine {
        id: r.get("id")?,
        precedence: r.get("precedence_key")?,
        scope: r.get("channel_scope")?,
        mask: r.get("weekday_mask")?,
        start: r.get("start_minute")?,
        end: r.get("end_minute")?,
        status: r.get("status")?,
        place: r.get("place")?,
        label: r.get("label")?,
    })
}

/// What each person is doing in the scene at a moment, or now. Someone without a routine then is
/// not listed.
pub fn routines_at(
    tx: &Transaction<'_>,
    story_id: &str,
    at_ms: Option<i64>,
) -> Result<Vec<(String, Routine)>> {
    let at = at_ms.unwrap_or(story(tx, story_id)?.clock.effective_clock_at_ms);
    let mut all = std::collections::BTreeMap::<String, Vec<Routine>>::new();
    let mut stmt = tx.prepare("SELECT * FROM character_routines WHERE story_id=?")?;
    let mut rows = stmt.query([story_id])?;
    while let Some(r) = rows.next()? {
        all.entry(r.get("person_id")?)
            .or_default()
            .push(routine_row(r)?);
    }
    Ok(all
        .into_iter()
        .filter_map(|(person, mut routines)| {
            let now = evaluate_routine_at(&routines, at, "scene")?.id.clone();
            let i = routines.iter().position(|r| r.id == now)?;
            Some((person, routines.swap_remove(i)))
        })
        .collect())
}

pub fn delete_routine(tx: &Transaction<'_>, story_id: &str, routine_id: &str) -> Result<()> {
    story(tx, story_id)?;
    let n = tx.execute(
        "DELETE FROM character_routines WHERE id = ?1 AND story_id = ?2",
        params![routine_id, story_id],
    )?;
    if n == 0 {
        return Err(StoryCoreError::Domain("ROUTINE_NOT_FOUND"));
    }
    bump_revision(tx)?;
    Ok(())
}

pub struct Policy {
    pub enabled: bool,
    pub start: u32,
    pub end: u32,
    pub cooldown: i64,
    pub debounce: i64,
    pub max: u32,
    pub chat: u32,
}
/// The saved policy and when it was saved, or the one in effect before anyone chose.
pub fn policy(tx: &Transaction<'_>, story_id: &str) -> Result<(Policy, i64)> {
    let saved = tx
        .query_row(
            "SELECT * FROM proactive_policies WHERE story_id=?",
            [story_id],
            |r| {
                let policy = Policy {
                    enabled: r.get(1)?,
                    start: r.get(2)?,
                    end: r.get(3)?,
                    cooldown: r.get(4)?,
                    debounce: r.get(5)?,
                    max: r.get(6)?,
                    chat: r.get(7)?,
                };
                Ok((policy, r.get(8)?))
            },
        )
        .optional()?;
    Ok(saved.unwrap_or((
        Policy {
            enabled: false,
            start: 1380,
            end: 420,
            cooldown: 1800000,
            debounce: 300000,
            max: 5,
            chat: 500,
        },
        0,
    )))
}
/// How many calls in a row may fail before a story stops trying.
const STRIKES: usize = 3;
/// Whether the latest calls all failed. Each may have been paid for, so no more are made until the
/// person saves the policy again.
pub fn failing(tx: &Transaction<'_>, story_id: &str) -> Result<bool> {
    let mut stmt = tx.prepare(
        "SELECT e.status='failed' FROM scheduled_events e JOIN proactive_policies p USING(story_id)
         WHERE e.story_id=?1 AND e.status IN ('delivered','failed') AND e.dispatched_at_ms>p.updated_at
         ORDER BY e.dispatched_at_ms DESC,e.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![story_id, STRIKES as i64], |r| r.get::<_, bool>(0))?;
    let latest = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(latest.len() == STRIKES && latest.iter().all(|failed| *failed))
}
pub fn set_policy(tx: &Transaction<'_>, story_id: &str, p: &Policy) -> Result<i64> {
    story(tx, story_id)?;
    let now = now_ms();
    tx.execute(
            "INSERT INTO proactive_policies VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(story_id)
             DO UPDATE SET
             enabled=?2,quiet_start_minute=?3,quiet_end_minute=?4,min_cooldown_ms=?5,busy_debounce_ms=?6,max_daily_proactive=?7,chattiness_milli=?8,updated_at=?9",
    params![story_id, p.enabled, p.start, p.end, p.cooldown, p.debounce, p.max, p.chat, now],
    )?;
    Ok(now)
}

#[derive(Clone, Debug)]
pub struct Event {
    pub id: String,
    pub story: String,
    pub channel: String,
    pub kind: String,
    pub actor: String,
    pub audience: Vec<String>,
    pub profile: String,
    pub model: Option<String>,
    pub due: i64,
    pub real_due: i64,
    pub status: String,
    pub reason: String,
    pub task: Option<String>,
    pub seq: Option<i64>,
    pub nudges: u32,
    pub created: i64,
    pub updated: i64,
}
impl Event {
    pub fn request(&self) -> String {
        format!("proactive:{}", self.id)
    }
    pub fn authorize(&self, tx: &Transaction<'_>) -> Result<()> {
        story(tx, &self.story)?;
        if !self.audience.contains(&self.actor)
            || !self.channel.contains(':')
            || (self.channel.starts_with("dm:") || self.channel.starts_with("letter:"))
                && !is_pair(&self.channel)
        {
            return Err(INVALID);
        }
        validate_canonical_channel_audience(
            tx,
            &self.story,
            &self.channel,
            std::slice::from_ref(&self.actor),
            &self.audience,
        )?;
        for id in &self.audience {
            require_cast(tx, &self.story, id)?
        }
        // Someone writes first only to the person as played now.
        authorize_room_audience(tx, &self.story, &self.audience)
    }
}
fn event(r: &Row<'_>) -> rusqlite::Result<Event> {
    Ok(Event {
        id: r.get("id")?,
        story: r.get("story_id")?,
        channel: r.get("channel")?,
        kind: r.get("kind")?,
        actor: r.get("actor_id")?,
        audience: serde_json::from_str(&r.get::<_, String>("audience_ids_json")?)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        profile: r.get("profile_id")?,
        model: r.get("model_override")?,
        due: r.get("due_at_ms")?,
        real_due: r.get("real_due_at_ms")?,
        status: r.get("status")?,
        reason: r.get("trigger_reason")?,
        task: r.get("task_id")?,
        seq: r.get("delivered_event_seq")?,
        nudges: r.get("nudge_count")?,
        created: r.get("created_at")?,
        updated: r.get("updated_at")?,
    })
}
pub fn get(tx: &Transaction<'_>, id: &str) -> Result<Event> {
    tx.query_row("SELECT * FROM scheduled_events WHERE id=?", [id], event)
        .optional()?
        .ok_or(MISSING)
}
pub fn list(tx: &Transaction<'_>, id: &str, all: bool) -> Result<Vec<Event>> {
    story(tx, id)?;
    let mut stmt = tx.prepare(
        "SELECT * FROM scheduled_events WHERE story_id=? AND (? OR status IN
             ('pending','dispatched')) ORDER BY real_due_at_ms,id",
    )?;
    let rows = stmt.query_map(params![id, all], event)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn has_pending_delayed_reply(tx: &Transaction<'_>, e: &Event) -> Result<bool> {
    Ok(tx
        .prepare(
            "SELECT 1 FROM scheduled_events
             WHERE story_id = ?1
               AND (actor_id = ?2 OR channel = ?3)
               AND kind = 'delayed_reply'
               AND status IN ('pending', 'dispatched')
               AND id != ?4",
        )?
        .exists(params![e.story, e.actor, e.channel, e.id])?)
}

/// Schedules (or updates/coalesces) a delayed reply for an explicit target wall-clock
/// timestamp (e.g. 00:00). While this reply remains `pending` or `dispatched`, all
/// proactive outreach for that actor/channel is suppressed until it completes or is cancelled.
pub fn schedule_delayed_reply(
    tx: &Transaction<'_>,
    mut e: Event,
    real_due_at_ms: i64,
    now: i64,
) -> Result<Event> {
    if real_due_at_ms < now {
        return Err(INVALID);
    }
    e.audience.sort();
    e.audience.dedup();
    e.kind = "delayed_reply".into();
    e.authorize(tx)?;
    let clock = story(tx, &e.story)?.clock.effective_clock_at_ms;
    if let Some(active) = tx
        .query_row(
            "SELECT * FROM scheduled_events
             WHERE story_id = ?1 AND channel = ?2 AND actor_id = ?3
               AND kind = 'delayed_reply' AND status IN ('pending', 'dispatched')",
            [&e.story, &e.channel, &e.actor],
            event,
        )
        .optional()?
    {
        if active.status == "dispatched" {
            return Ok(active);
        }
        tx.execute(
            "UPDATE scheduled_events
             SET real_due_at_ms = ?1, due_at_ms = ?2, nudge_count = nudge_count + 1,
                 trigger_reason = 'scheduled_reply_at', updated_at = ?3
             WHERE id = ?4 AND status = 'pending'",
            params![real_due_at_ms, clock, now, active.id],
        )?;
        return get(tx, &active.id);
    }
    tx.execute(
        "INSERT INTO scheduled_events(
             id,story_id,channel,kind,actor_id,audience_ids_json,profile_id,model_override,
             due_at_ms,real_due_at_ms,trigger_reason,last_wake_at_ms,created_at,updated_at)
         VALUES(?1,?2,?3,'delayed_reply',?4,?5,?6,?7,?8,?9,'scheduled_reply_at',?10,?10,?10)",
        params![
            e.id,
            e.story,
            e.channel,
            e.actor,
            serde_json::json!(e.audience),
            e.profile,
            e.model,
            clock,
            real_due_at_ms,
            now
        ],
    )?;
    get(tx, &e.id)
}

pub fn list_due_story_ids(tx: &Transaction<'_>, now: i64) -> Result<Vec<String>> {
    let mut stmt = tx.prepare(
        "SELECT DISTINCT se.story_id
         FROM scheduled_events se
         JOIN story s ON s.id = se.story_id
         WHERE se.status = 'pending'
           AND se.real_due_at_ms <= ?1
           AND s.deleted_at IS NULL
           AND s.purged = 0
         ORDER BY se.story_id",
    )?;
    let rows = stmt.query_map([now], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

struct Gate {
    policy: Policy,
    clock: i64,
    routine: String,
}
impl Gate {
    fn load(tx: &Transaction<'_>, e: &Event) -> Result<Self> {
        let clock = story(tx, &e.story)?.clock.effective_clock_at_ms;
        let policy = policy(tx, &e.story)?.0;
        let mut stmt =
            tx.prepare("SELECT * FROM character_routines WHERE story_id=? AND person_id=?")?;
        let routines = stmt
            .query_map([&e.story, &e.actor], routine_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let routine = evaluate_routine_at(&routines, clock, &e.channel)
            .map_or("free", |r| &r.status)
            .to_owned();
        Ok(Self {
            policy,
            clock,
            routine,
        })
    }
    fn cooling(&self, tx: &Transaction<'_>, e: &Event, now: i64) -> Result<bool> {
        let last:Option<i64>=tx.query_row(
            "SELECT MAX(CASE WHEN status='delivered' THEN delivered_at_ms ELSE
             coalesce(dispatched_at_ms,claimed_at_ms) END) FROM scheduled_events WHERE story_id=? AND
             channel=? AND actor_id=? AND id!=? AND (status IN ('delivered','dispatched')
             OR (status='failed' AND dispatched_at_ms IS NOT NULL))",
            [&e.story,&e.channel,&e.actor,&e.id],|r|r.get(0))?;
        Ok(last.is_some_and(|v| now.saturating_sub(v) < self.policy.cooldown))
    }
    fn blocked(
        &self,
        tx: &Transaction<'_>,
        e: &Event,
        wall: WallClock,
        roll: Option<u32>,
    ) -> Result<Option<&'static str>> {
        let p = &self.policy;
        if !p.enabled {
            return Ok(Some("disabled"));
        }
        if failing(tx, &e.story)? {
            return Ok(Some("failing"));
        }
        // If a delayed reply is already scheduled/pending (e.g. scheduled for 00:00),
        // suppress all proactive contact until that reply is delivered or cancelled.
        if e.kind != "delayed_reply" && has_pending_delayed_reply(tx, e)? {
            return Ok(Some("pending_reply_scheduled"));
        }
        if self.routine != "free" {
            return Ok(Some(if self.routine == "sleep" {
                "routine_sleep"
            } else {
                "routine_busy"
            }));
        }
        if in_quiet_hours(wall, p.start, p.end) {
            return Ok(Some("quiet_hours"));
        }
        if self.cooling(tx, e, wall.now)? {
            return Ok(Some("cooldown_active"));
        }
        let count: i64 = tx.query_row(
            "SELECT count(*) FROM scheduled_events WHERE story_id=?1 AND id!=?2 AND
             (status IN ('delivered','dispatched') OR (status='failed' AND dispatched_at_ms IS NOT NULL))
             AND coalesce(dispatched_at_ms,?3)>=?4",
            params![e.story, e.id, wall.now, wall.day_start()],
            |r| r.get(0),
        )?;
        if count >= i64::from(p.max) {
            return Ok(Some("daily_cap"));
        }
        if e.kind != "delayed_reply" && roll.is_some_and(|n| n >= p.chat) {
            return Ok(Some("chattiness"));
        }
        Ok(None)
    }
}

pub struct Evaluation {
    pub decision: &'static str,
    pub routine: String,
    pub event: Option<Event>,
    pub claims: Vec<Event>,
}
pub fn evaluate(
    tx: &Transaction<'_>,
    mut e: Event,
    wake: bool,
    wall: WallClock,
    roll: u32,
) -> Result<Evaluation> {
    let now = wall.now;
    e.audience.sort();
    e.audience.dedup();
    e.authorize(tx)?;
    let gate = Gate::load(tx, &e)?;
    let result = |decision, event| Evaluation {
        decision,
        routine: gate.routine.clone(),
        event,
        claims: vec![],
    };
    let mut due = now;
    if wake {
        e.kind = "delayed_reply".into();
        due = now.checked_add(gate.policy.debounce).ok_or(INVALID)?;
        if let Some(active) = tx
            .query_row(
                "SELECT * FROM scheduled_events WHERE story_id=? AND channel=? AND actor_id=? AND
             kind='delayed_reply' AND status IN ('pending','dispatched')",
                [&e.story, &e.channel, &e.actor],
                event,
            )
            .optional()?
        {
            if active.status == "dispatched" {
                return Ok(result("cooldown_active", Some(active)));
            }
            tx.execute(
            "UPDATE scheduled_events SET
             nudge_count=nudge_count+1,real_due_at_ms=?1,last_wake_at_ms=?2,updated_at=?2 WHERE id=?3
             AND status='pending'",
        params![due, now, active.id],
    )?;
            return Ok(result("coalesced", Some(get(tx, &active.id)?)));
        }
        if gate.cooling(tx, &e, now)? {
            return Ok(result("cooldown_active", None));
        }
    } else {
        if e.kind == "delayed_reply" {
            return Err(INVALID);
        }
        if let Some(reason) = gate.blocked(tx, &e, wall, Some(roll))? {
            return Ok(result(reason, None));
        }
    }
    tx.execute(
        "INSERT INTO scheduled_events(
             id,story_id,channel,kind,actor_id,audience_ids_json,profile_id,model_override,
             due_at_ms,real_due_at_ms,trigger_reason,last_wake_at_ms,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13)",
        params![
            e.id,
            e.story,
            e.channel,
            e.kind,
            e.actor,
            serde_json::json!(e.audience),
            e.profile,
            e.model,
            gate.clock,
            due,
            if wake { "busy_wake" } else { "routine_free" },
            wake.then_some(now),
            now
        ],
    )?;
    let mut out = result("allowed_scheduled", None);
    if !wake {
        out.claims = claim(tx, &e.story, now, Some(&e.id))?
    }
    out.event = Some(get(tx, &e.id)?);
    Ok(out)
}

pub fn claim(tx: &Transaction<'_>, id: &str, now: i64, only: Option<&str>) -> Result<Vec<Event>> {
    story(tx, id)?;
    let mut stmt = tx.prepare(
        "UPDATE scheduled_events SET
             status='dispatched',request_id='proactive:'||id,claimed_at_ms=?1,updated_at=?1 WHERE
             story_id=?2 AND real_due_at_ms<=?1 AND status='pending' AND (?3 IS NULL OR id=?3)
             RETURNING *",
    )?;
    let rows = stmt.query_map(params![now, id, only], event)?;
    let mut claims = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    claims.sort_by_key(|e| (e.real_due, e.id.clone()));
    Ok(claims)
}
pub fn live_gate(tx: &Transaction<'_>, e: &Event, wall: WallClock) -> Result<Option<&'static str>> {
    let now = wall.now;
    e.authorize(tx)?;
    if !matches_request(tx, &e.id, &e.request())? || get(tx, &e.id)?.status != "dispatched" {
        return Err(INVALID);
    }
    let blocked = Gate::load(tx, e)?.blocked(tx, e, wall, None)?;
    if blocked.is_none()
        && tx.execute(
            "UPDATE scheduled_events SET dispatched_at_ms=?1,quota_day_utc=?2,updated_at=?1 WHERE
             id=?3 AND status='dispatched' AND request_id=?4 AND dispatched_at_ms IS NULL",
            params![now, now.div_euclid(DAY), e.id, e.request()],
        )? != 1
    {
        return Err(INVALID);
    }
    Ok(blocked)
}

pub fn matches_request(tx: &Transaction<'_>, id: &str, request: &str) -> Result<bool> {
    Ok(tx
        .prepare("SELECT 1 FROM scheduled_events WHERE id=? AND request_id=?")?
        .exists([id, request])?)
}
pub fn bind(tx: &Transaction<'_>, id: &str, request: &str, task: &str) -> Result<Event> {
    if tx.execute(
        "UPDATE scheduled_events SET task_id=?1 WHERE id=?2 AND request_id=?3 AND
             status='dispatched' AND (task_id IS NULL OR task_id=?1)",
        [task, id, request],
    )? != 1
    {
        return Err(INVALID);
    }
    get(tx, id)
}
pub fn dispatched(tx: &Transaction<'_>) -> Result<Vec<Event>> {
    let mut stmt = tx.prepare("SELECT * FROM scheduled_events WHERE status='dispatched'")?;
    let rows = stmt.query_map([], event)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn terminal(
    tx: &Transaction<'_>,
    id: &str,
    request: &str,
    status: &str,
    reason: &str,
    seq: Option<i64>,
) -> Result<bool> {
    Ok(tx.execute(
            "UPDATE scheduled_events SET
             status=?1,trigger_reason=coalesce(nullif(?2,''),trigger_reason),updated_at=?3,delivered_event_seq=?4,
             delivered_at_ms=CASE WHEN ?1='delivered' THEN ?3 END WHERE id=?5 AND status='dispatched'
             AND request_id=?6 AND (?2!='admission_failed' OR task_id IS NULL)",
        params![status, reason, now_ms(), seq, id, request],
    )? == 1)
}
pub fn receipt(
    tx: &Transaction<'_>,
    id: &str,
    request: &str,
    task: &str,
) -> Result<Option<GenerationReceipt>> {
    Ok(tx
        .query_row(
            "SELECT task_id,attempt_id,result_json FROM proactive_job_receipts WHERE
             scheduled_event_id=? AND request_id=? AND task_id=?",
            [id, request, task],
            |r| {
                Ok(GenerationReceipt {
                    task_id: r.get(0)?,
                    winning_attempt_id: r.get(1)?,
                    result_json: r.get(2)?,
                })
            },
        )
        .optional()?)
}
pub fn save_receipt(tx: &Transaction<'_>, e: &Event, attempt: &str, result: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO proactive_job_receipts VALUES(?,?,?,?,?,?,?)",
        params![
            e.task.as_ref().ok_or(INVALID)?,
            e.request(),
            attempt,
            e.id,
            e.story,
            result,
            now_ms()
        ],
    )?;
    Ok(())
}
