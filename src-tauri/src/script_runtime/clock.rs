use super::*;
use chrono::NaiveDate;

#[derive(Clone)]
struct Operation {
    id: String,
    fingerprint: String,
    req: Request,
}

impl Operation {
    fn receipt(&self, tx: &Tx<'_>) -> s::Result<Option<s::StoryClockSnapshot>> {
        self.req.fence.check(tx)?;
        let mut query = tx.prepare_cached("SELECT story_id,request_fingerprint,result_snapshot_json FROM clock_op_receipts WHERE clock_op_id=?")?;
        let mut rows = query.query([&self.id])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        if row.get::<_, String>(0)? != self.req.story || row.get::<_, String>(1)? != self.fingerprint {
            return Err(s::StoryCoreError::Domain("IDEMPOTENCY_CONFLICT"));
        }
        serde_json::from_str(&row.get::<_, String>(2)?).map(Some).map_err(|_| s::INVALID)
    }
}

/// Walk backwards only until the 32nd uncredited day, even for a centuries-long jump.
/// The schedule itself is evaluated in ascending calendar and script order.
fn days(snap: &mut Snapshot, previous: &str, effects: &mut EffectBundle) -> s::Result<()> {
    if snap.daily.is_empty() {
        return Ok(());
    }
    let parse = |day: &str| NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| s::INVALID);
    let start = parse(previous)?;
    let end = parse(&snap.ctx.story_date)?;
    if end <= start {
        return Ok(());
    }
    let mut schedule = BTreeMap::<NaiveDate, Vec<s::StoryScript>>::new();
    let mut jumps = BTreeMap::new();
    for script in &snap.daily {
        let id = &script.data.logical_id;
        if jumps.contains_key(id) {
            continue;
        }
        let mut count = 0;
        let mut day = end;
        while day > start {
            if !snap.credited.contains(&(id.clone(), format!("day:{day}"))) {
                if count == 31 {
                    effects.record(
                        &snap.ctx,
                        script,
                        &ScriptResultV1 {
                            script_id: script.id.clone(),
                            status: ScriptRunStatus::Skipped,
                            reason: Some("day_jump_limit".into()),
                            effects: vec![],
                            duration_ms: 0,
                            prompt_bytes: 0,
                        },
                    );
                    break;
                }
                schedule.entry(day).or_default().push(script.clone());
                count += 1;
            }
            day = day.pred_opt().ok_or(s::INVALID)?;
        }
        jumps.insert(id.clone(), count);
    }
    let ctx = &mut snap.ctx;
    ctx.days_passed = 1;
    for (day, scripts) in schedule {
        ctx.story_date = day.to_string();
        ctx.trigger_key = format!("day:{day}");
        effects.primary(ctx, &scripts, &snap.watchers, &jumps);
    }
    Ok(())
}

pub(crate) async fn change_clock(
    store: &StoryStore,
    input: s::SetClockInput,
    relative: Option<i64>,
    clock_op_id: Option<String>,
    fence: s::VisibilityFence,
) -> s::Result<s::StoryClockSnapshot> {
    let id = clock_op_id.unwrap_or_else(s::new_id);
    if id.trim().is_empty() {
        return Err(s::INVALID);
    }
    // Fingerprint the requested delta, never its resolution against a moving clock.
    let op = Operation {
        fingerprint: s::payload_hash(&json!([input, relative])),
        req: Request {
            story: input.story_id.clone(),
            channel: "scene".into(),
            hook: ScriptHook::ClockChanged,
            trigger: format!("clock:{id}"),
            script: None,
            fence,
            target_seq: None,
        },
        id,
    };
    for _ in 0..2 {
        let read = op.clone();
        let prepared = store
            .db
            .execute_read(move |tx| {
                if let Some(clock) = read.receipt(tx)? {
                    return Ok(Err(clock));
                }
                let sample = s::now_ms();
                Ok(Ok((snapshot(tx, &read.req, sample)?, sample)))
            })
            .await?;
        let (mut snap, sample) = match prepared {
            Err(clock) => return Ok(clock),
            Ok(data) => data,
        };
        let mut update = input.clone();
        let previous = snap.ctx.clock_at_ms;
        if let Some(delta) = relative {
            update.clock_at_ms = Some(previous.saturating_add(delta));
        }
        let next = update.clock_at_ms.unwrap_or(previous);
        let prev_date = std::mem::replace(&mut snap.ctx.story_date, date(next, snap.ctx.calendar_offset_minutes)?);
        snap.ctx.delta_ms = next.saturating_sub(previous);
        snap.ctx.clock_at_ms = next;
        let (snap, effects, ()) = snap
            .prepare(move |snap, effects| {
                effects.run(snap);
                snap.ctx.hook = ScriptHook::DayChanged;
                days(snap, &prev_date, effects)
            })
            .await?;
        let write = op.clone();
        if let Some(result) = store
            .db
            .execute_write(move |tx| {
                if let Some(clock) = write.receipt(tx)? {
                    return Ok(Some(clock));
                }
                if snapshot(tx, &write.req, sample)?.fingerprint != snap.fingerprint {
                    return Ok(None);
                }
                let audience = if effects.entries.is_empty() { &[][..] } else { snap.audience.as_slice() };
                let clock = s::set_clock_with_effects(tx, update, sample, &effects.entries, audience)?;
                effects.commit(tx, &snap, false)?;
                tx.execute(
                    "INSERT INTO clock_op_receipts(clock_op_id,story_id,request_fingerprint,result_snapshot_json,created_at) VALUES(?,?,?,?,?)",
                    (write.id, write.req.story, write.fingerprint, json!(clock).to_string(), s::now_ms()),
                )?;
                Ok(Some(clock))
            })
            .await?
        {
            return Ok(result);
        }
    }
    Err(STALE)
}
