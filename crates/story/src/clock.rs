use chrono::{DateTime, Days, FixedOffset, TimeDelta};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockMode {
    Real,
    Manual,
}

impl ClockMode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Real => "real",
            Self::Manual => "manual",
        }
    }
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
    let tomorrow = parse(at)?
        .checked_add_days(Days::new(1))
        .ok_or(Error::DateOverflow)?;
    Ok(tomorrow.to_rfc3339())
}

#[cfg(test)]
mod tests {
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
        db.create_story("real", "Live", ClockMode::Real, "2025-01-01T00:00:00Z")?;
        db.append("real", message("now", &["a"]))?;
        assert_eq!(db.line("real")?[0].at, NOW);
        assert!(matches!(
            db.next_day("real", NOW, &["a"]),
            Err(Error::RealClock)
        ));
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
}
