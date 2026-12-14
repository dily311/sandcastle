use chrono::{DateTime, Days, FixedOffset, TimeDelta};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result, Store};

pub const DEFAULT_CLOCK_CAP_HOURS: i64 = 24;
pub const DEFAULT_NARRATIVE_STEP_SECONDS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum ClockDriver {
    Realtime,
    Narrative,
    Manual,
}

impl ClockDriver {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Realtime => "realtime",
            Self::Narrative => "narrative",
            Self::Manual => "manual",
        }
    }

    pub(crate) fn compat_mode(self) -> &'static str {
        match self {
            Self::Realtime => "real",
            Self::Narrative | Self::Manual => "manual",
        }
    }

    pub(crate) fn parse(raw: &str) -> Self {
        match raw {
            "realtime" | "real" => Self::Realtime,
            "narrative" => Self::Narrative,
            _ => Self::Manual,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ClockGap {
    pub away_hours: u32,
    pub cap_hours: u32,
    pub resume_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryClock {
    pub at: String,
    pub driver: ClockDriver,
    pub paused: bool,
    pub gap: Option<ClockGap>,
}

pub(crate) fn parse(at: &str) -> Result<DateTime<FixedOffset>> {
    Ok(DateTime::parse_from_rfc3339(at)?)
}

pub fn day_changed(from: &str, to: &str) -> Result<bool> {
    Ok(parse(from)?.date_naive() != parse(to)?.date_naive())
}

pub fn elapsed(from: &str, to: &str) -> Result<TimeDelta> {
    Ok(parse(to)? - parse(from)?)
}

pub fn next_day(at: &str) -> Result<String> {
    let tomorrow = parse(at)?.checked_add_days(Days::new(1)).ok_or(Error::DateOverflow)?;
    Ok(tomorrow.to_rfc3339())
}

pub(crate) fn app_time_defaults(conn: &Connection) -> (ClockDriver, i64, i64) {
    let data: Option<Value> = conn
        .query_row("SELECT data FROM app_setting WHERE id = 1", [], |row| row.get(0))
        .optional()
        .ok()
        .flatten();
    let time = data
        .as_ref()
        .and_then(|root| root.get("time").or_else(|| root.get("app").and_then(|a| a.get("time"))));
    let default_driver = time
        .and_then(|t| t.get("defaultDriver"))
        .and_then(Value::as_str)
        .map(ClockDriver::parse)
        .unwrap_or(ClockDriver::Realtime);
    let cap_hours = time
        .and_then(|t| t.get("clockCapHours"))
        .and_then(Value::as_i64)
        .filter(|&h| h >= 0)
        .unwrap_or(DEFAULT_CLOCK_CAP_HOURS);
    let narrative_step = time
        .and_then(|t| t.get("narrativeStepSeconds"))
        .and_then(Value::as_i64)
        .filter(|&s| s >= 0)
        .unwrap_or(DEFAULT_NARRATIVE_STEP_SECONDS);
    (default_driver, cap_hours, narrative_step)
}

struct ClockRow {
    driver: String,
    at: String,
    anchor: Option<String>,
    paused: bool,
    cap_hours: Option<i64>,
}

pub(crate) fn effective_clock_conn(conn: &Connection, story: &str, now_real: &str) -> Result<StoryClock> {
    let now_dt = parse(now_real)?;
    let row = conn
        .query_row(
            "SELECT clock_driver, clock_at, clock_anchor_real_at, clock_paused, clock_cap_hours
             FROM story WHERE id = ?1 AND purged = 0",
            [story],
            |r| {
                Ok(ClockRow {
                    driver: r.get(0)?,
                    at: r.get(1)?,
                    anchor: r.get(2)?,
                    paused: r.get::<_, i64>(3)? != 0,
                    cap_hours: r.get(4)?,
                })
            },
        )
        .optional()?;
    let Some(ClockRow {
        driver: driver_str,
        at: clock_at,
        anchor: anchor_real,
        paused,
        cap_hours: story_cap,
    }) = row
    else {
        return Err(Error::MissingStory);
    };
    let driver = ClockDriver::parse(&driver_str);
    let (_, global_cap, _) = app_time_defaults(conn);
    let cap_hours = story_cap.unwrap_or(global_cap);

    if driver == ClockDriver::Realtime && !paused {
        let anchor_str = anchor_real.as_deref().unwrap_or(&clock_at);
        let anchor_dt = parse(anchor_str)?;
        let clock_dt = parse(&clock_at)?;
        let delta = (now_dt - anchor_dt).max(TimeDelta::zero());
        let effective_dt = clock_dt + delta;
        let gap = if cap_hours > 0 && delta > TimeDelta::hours(cap_hours) {
            Some(ClockGap {
                away_hours: delta.num_hours().clamp(0, i64::from(u32::MAX)) as u32,
                cap_hours: cap_hours.clamp(0, i64::from(u32::MAX)) as u32,
                resume_at: clock_at,
            })
        } else {
            None
        };
        Ok(StoryClock {
            at: effective_dt.to_rfc3339(),
            driver,
            paused,
            gap,
        })
    } else {
        Ok(StoryClock {
            at: clock_at,
            driver,
            paused,
            gap: None,
        })
    }
}

impl Store {
    pub fn effective_clock(&self, story: &str, now_real: &str) -> Result<StoryClock> {
        effective_clock_conn(&self.0, story, now_real)
    }

    pub fn set_clock_driver(&mut self, story: &str, driver: ClockDriver, now_real: &str) -> Result<StoryClock> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let eff = effective_clock_conn(&tx, story, now_real)?;
        tx.execute(
            "UPDATE story SET clock_at = ?1, clock_driver = ?2, clock_mode = ?3, clock_anchor_real_at = ?4
             WHERE id = ?5 AND purged = 0",
            params![eff.at, driver.as_str(), driver.compat_mode(), now_real, story],
        )?;
        let next = effective_clock_conn(&tx, story, now_real)?;
        tx.commit()?;
        Ok(next)
    }

    pub fn set_clock_paused(&mut self, story: &str, paused: bool, now_real: &str) -> Result<StoryClock> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let eff = effective_clock_conn(&tx, story, now_real)?;
        tx.execute(
            "UPDATE story SET clock_at = ?1, clock_paused = ?2, clock_anchor_real_at = ?3
             WHERE id = ?4 AND purged = 0",
            params![eff.at, i64::from(paused), now_real, story],
        )?;
        let next = effective_clock_conn(&tx, story, now_real)?;
        tx.commit()?;
        Ok(next)
    }

    pub fn resolve_clock_gap(&mut self, story: &str, keep_elapsed: bool, now_real: &str) -> Result<StoryClock> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let eff = effective_clock_conn(&tx, story, now_real)?;
        if keep_elapsed {
            tx.execute(
                "UPDATE story SET clock_at = ?1, clock_anchor_real_at = ?2 WHERE id = ?3 AND purged = 0",
                params![eff.at, now_real, story],
            )?;
        } else {
            tx.execute(
                "UPDATE story SET clock_anchor_real_at = ?1 WHERE id = ?2 AND purged = 0",
                params![now_real, story],
            )?;
        }
        let next = effective_clock_conn(&tx, story, now_real)?;
        tx.commit()?;
        Ok(next)
    }

    pub fn set_clock_cap(&mut self, story: &str, hours: Option<u32>) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE story SET clock_cap_hours = ?1 WHERE id = ?2 AND purged = 0",
            params![hours.map(i64::from), story],
        )?;
        if changed == 0 {
            return Err(Error::MissingStory);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::fixture::{message, store, NOW};

    #[test]
    fn local_midnight_and_elapsed_time_are_independent() -> Result<()> {
        let a = "2024-02-28T23:59:59+09:00";
        let b = "2024-02-29T00:00:01+09:00";
        assert!(day_changed(a, b)?);
        assert_eq!(elapsed(a, b)?.num_seconds(), 2);
        assert_eq!(elapsed("2024-02-28T15:00:01Z", b)?, TimeDelta::zero());
        assert_eq!(next_day(a)?, "2024-02-29T23:59:59+09:00");
        assert!(elapsed("bad", b).is_err());
        Ok(())
    }

    #[test]
    fn real_follows_wall_time_and_manual_waits_for_a_move() -> Result<()> {
        let mut db = store()?;
        db.create_story("real", "Live", ClockDriver::Realtime, "2025-01-01T00:00:00Z")?;
        db.append("real", message("now", &["a"]))?;
        assert_eq!(parse(&db.line("real")?[0].at)?, parse(NOW)?);
        assert!(matches!(db.next_day("real", NOW, &["a"]), Err(Error::RealClock)));
        let later = "2026-12-02T19:00:00Z";
        let mut event = message("still", &["a"]);
        event.real_at = later;
        assert!(db.next_day("root", later, &["unknown"]).is_err());
        db.append("root", event)?;
        assert_eq!(db.line("root")?[0].at, NOW);
        db.next_day("root", later, &["a"])?;
        assert_eq!(db.line("root")?[1].at, next_day(NOW)?);
        assert_eq!(db.line("real")?.len(), 1);
        Ok(())
    }

    #[test]
    fn s6_single_clock_drivers_pause_and_inactivity_cap() -> Result<()> {
        let mut db = store()?;
        let t0 = "2026-12-01T23:30:00Z";
        let t0_plus_1h = "2026-12-02T00:30:00Z";
        let t0_plus_5h = "2026-12-02T04:30:00Z";
        let t0_plus_30h = "2026-12-03T05:30:00Z";

        db.create_story("live", "Live", ClockDriver::Realtime, t0)?;

        // Realtime +1h crosses midnight -> day_changed is true.
        let c1 = db.effective_clock("live", t0_plus_1h)?;
        assert_eq!(c1.at.get(..10), Some("2026-12-02"));
        assert!(day_changed(t0, &c1.at)?);
        assert!(c1.gap.is_none());

        // Pausing freezes effective clock at T0+1h even at T0+5h.
        db.set_clock_paused("live", true, t0_plus_1h)?;
        let paused_clock = db.effective_clock("live", t0_plus_5h)?;
        assert!(paused_clock.paused);
        assert_eq!(parse(&paused_clock.at)?, parse(t0_plus_1h)?);
        db.set_clock_paused("live", false, t0_plus_5h)?;

        // Switching to Narrative advances by +narrativeStepSeconds per message.
        db.set_app_setting(&json!({"time": {"clockCapHours": 24, "narrativeStepSeconds": 300}}))?;
        db.set_clock_driver("live", ClockDriver::Narrative, t0_plus_5h)?;
        let mut m1 = message("step 1", &["a"]);
        m1.real_at = t0_plus_5h;
        let mut m2 = message("step 2", &["a"]);
        m2.real_at = t0_plus_5h;
        db.append("live", m1)?;
        db.append("live", m2)?;
        let after_2 = db.effective_clock("live", t0_plus_5h)?;
        assert_eq!(elapsed(t0_plus_1h, &after_2.at)?.num_seconds(), 600);

        // Switching back to Realtime flows forward from that narrative timestamp.
        db.set_clock_driver("live", ClockDriver::Realtime, t0_plus_5h)?;
        let c_later = db.effective_clock("live", "2026-12-02T05:30:00Z")?;
        assert_eq!(elapsed(&after_2.at, &c_later.at)?.num_seconds(), 3600);

        // Inactivity cap: global 24h, story None -> 30h triggers gap.
        db.create_story("away", "Away", ClockDriver::Realtime, t0)?;
        let away = db.effective_clock("away", t0_plus_30h)?;
        let gap = away.gap.expect("30h away must exceed 24h cap");
        assert_eq!(gap.cap_hours, 24);
        assert_eq!(gap.away_hours, 30);
        assert_eq!(gap.resume_at, t0);

        // Story override 72h -> no gap; 0 (disabled) -> no gap.
        db.set_clock_cap("away", Some(72))?;
        assert!(db.effective_clock("away", t0_plus_30h)?.gap.is_none());
        db.set_clock_cap("away", Some(0))?;
        assert!(db.effective_clock("away", t0_plus_30h)?.gap.is_none());

        // Reset to global cap and resolve_clock_gap(false) resumes at stored clock_at with gap cleared.
        db.set_clock_cap("away", None)?;
        let resolved = db.resolve_clock_gap("away", false, t0_plus_30h)?;
        assert_eq!(parse(&resolved.at)?, parse(t0)?);
        assert!(resolved.gap.is_none());
        assert!(db.effective_clock("away", t0_plus_30h)?.gap.is_none());
        Ok(())
    }

    #[test]
    fn s10a_fork_isolates_clock_cap_pause_and_diaries() -> Result<()> {
        let mut db = store()?;
        let t0 = "2026-12-01T12:00:00Z";
        let t1 = "2026-12-01T15:00:00Z";
        db.create_story("a_story", "A", ClockDriver::Realtime, t0)?;
        db.set_clock_cap("a_story", Some(48))?;
        db.set_clock_paused("a_story", true, t0)?;
        let mut m = message("hello", &["a", "b"]);
        m.real_at = t0;
        let seq = db.append("a_story", m)?;

        let b_story = db.fork("a_story", seq, t1)?;
        let b_clock = db.effective_clock(&b_story, t1)?;
        assert!(b_clock.paused);
        let b_cap: Option<i64> = db.0.query_row("SELECT clock_cap_hours FROM story WHERE id = ?1", [&b_story], |r| r.get(0))?;
        assert_eq!(b_cap, Some(48));

        // Mutating B's driver and advancing B's day does NOT affect A.
        db.set_clock_paused(&b_story, false, t1)?;
        db.set_clock_driver(&b_story, ClockDriver::Manual, t1)?;
        db.next_day(&b_story, t1, &["a", "b"])?;

        let a_after = db.effective_clock("a_story", t1)?;
        let b_after = db.effective_clock(&b_story, t1)?;
        assert_eq!(a_after.driver, ClockDriver::Realtime);
        assert!(a_after.paused);
        assert_eq!(parse(&a_after.at)?, parse(t0)?);
        assert_eq!(b_after.driver, ClockDriver::Manual);
        assert_eq!(b_after.at.get(..10), Some("2026-12-02"));

        // Editing diary in B does not modify A's diaries.
        let key = db.diary_source("a_story", "b", "2026-12-01")?.0;
        db.save_diary("a_story", "b", "2026-12-01", &key, "root diary")?;
        db.edit_diary(&b_story, "b", "2026-12-01", "branch diary")?;
        let a_diaries = db.list_diaries("a_story", "b")?;
        assert_eq!(a_diaries.len(), 1);
        assert_eq!(a_diaries[0].text, "root diary");
        let b_diaries = db.list_diaries(&b_story, "b")?;
        assert_eq!(b_diaries.len(), 1);
        assert_eq!(b_diaries[0].text, "branch diary");
        Ok(())
    }
}
