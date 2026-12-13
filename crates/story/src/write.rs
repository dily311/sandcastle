use rusqlite::{params, TransactionBehavior};
use serde_json::{json, Value};

use crate::{clock, ClockMode, Error, Result, Store};

pub struct NewEvent<'a> {
    pub real_at: &'a str,
    /// When supplied, also sets the manual story clock.
    pub at: Option<&'a str>,
    pub channel: &'a str,
    pub kind: &'a str,
    pub actor: Option<&'a str>,
    pub place: Option<&'a str>,
    pub body: &'a str,
    pub meta: Value,
    pub audience: &'a [&'a str],
}

impl<'a> NewEvent<'a> {
    pub fn new(real_at: &'a str, channel: &'a str, kind: &'a str, body: &'a str, audience: &'a [&'a str]) -> Self {
        Self {
            real_at,
            at: None,
            channel,
            kind,
            actor: None,
            place: None,
            body,
            meta: json!({}),
            audience,
        }
    }

    pub fn actor(mut self, actor: &'a str) -> Self {
        self.actor = Some(actor);
        self
    }
}

impl Store {
    pub fn append(&mut self, story: &str, event: NewEvent<'_>) -> Result<i64> {
        self.write(story, event, false)
    }

    pub fn append_bundle(&mut self, story: &str, events: Vec<NewEvent<'_>>) -> Result<Vec<i64>> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut seqs = Vec::with_capacity(events.len());
        for event in events {
            clock::parse(event.real_at)?;
            let (seq, mode, current): (i64, String, String) = tx.query_row(
                "SELECT 1 + coalesce((SELECT max(seq) FROM event WHERE story = s.id), fork_seq, 0), clock_mode, clock_at FROM story s WHERE id = ?",
                [story],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let at = if mode == ClockMode::Real.as_str() {
                if event.at.is_some_and(|value| value != event.real_at) {
                    return Err(Error::RealClock);
                }
                event.real_at
            } else if let Some(value) = event.at {
                clock::parse(value)?;
                value
            } else {
                &current
            };
            tx.execute(
                "INSERT INTO event(story, seq, at, real_at, channel, kind, actor, place, body, meta) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    story,
                    seq,
                    at,
                    event.real_at,
                    event.channel,
                    event.kind,
                    event.actor,
                    event.place,
                    event.body,
                    event.meta
                ],
            )?;
            let mut insert = tx.prepare("INSERT INTO event_audience(story, seq, person) VALUES (?, ?, ?)")?;
            for person in event.audience {
                insert.execute(params![story, seq, person])?;
            }
            if at != current {
                tx.execute("UPDATE story SET clock_at = ? WHERE id = ?", [at, story])?;
            }
            seqs.push(seq);
        }
        tx.commit()?;
        Ok(seqs)
    }

    pub fn next_day(&mut self, story: &str, real_at: &str, audience: &[&str]) -> Result<i64> {
        self.write(story, NewEvent::new(real_at, "scene", "clock", "", audience), true)
    }

    fn write(&mut self, story: &str, event: NewEvent<'_>, advance: bool) -> Result<i64> {
        clock::parse(event.real_at)?;
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (seq, mode, current): (i64, String, String) = tx.query_row(
            "SELECT 1 + coalesce((SELECT max(seq) FROM event WHERE story = s.id), fork_seq, 0),
                    clock_mode, clock_at FROM story s WHERE id = ?",
            [story],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let tomorrow;
        let at = if mode == ClockMode::Real.as_str() {
            if advance || event.at.is_some_and(|at| at != event.real_at) {
                return Err(Error::RealClock);
            }
            event.real_at
        } else if advance {
            tomorrow = clock::next_day(&current)?;
            &tomorrow
        } else if let Some(at) = event.at {
            clock::parse(at)?;
            at
        } else {
            &current
        };
        tx.execute(
            "INSERT INTO event(story, seq, at, real_at, channel, kind, actor, place, body, meta)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                story,
                seq,
                at,
                event.real_at,
                event.channel,
                event.kind,
                event.actor,
                event.place,
                event.body,
                event.meta
            ],
        )?;
        {
            let mut insert = tx.prepare("INSERT INTO event_audience(story, seq, person) VALUES (?, ?, ?)")?;
            for person in event.audience {
                insert.execute(params![story, seq, person])?;
            }
        }
        if at != current {
            tx.execute("UPDATE story SET clock_at = ? WHERE id = ?", [at, story])?;
        }
        tx.commit()?;
        Ok(seq)
    }

    pub fn edit(&mut self, story: &str, seq: i64, body: &str) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE event
             SET meta = json_set(meta, '$.edits',
                         json_insert(coalesce(json_extract(meta, '$.edits'), '[]'), '$[#]', body)),
                 body = ?
             WHERE story = ? AND seq = ? AND deleted = 0",
            params![body, story, seq],
        )?;
        if changed == 0 {
            return Err(Error::MissingEvent);
        }
        Ok(())
    }

    pub fn delete(&mut self, story: &str, seq: i64) -> Result<()> {
        let changed = self
            .0
            .execute("UPDATE event SET deleted = 1 WHERE story = ? AND seq = ?", params![story, seq])?;
        if changed == 0 {
            return Err(Error::MissingEvent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{message, store};

    #[test]
    fn bad_audience_rolls_back_event_and_sequence() -> Result<()> {
        let mut db = store()?;
        assert!(db.append("root", message("bad", &["a", "missing"])).is_err());
        assert!(db.line("root")?.is_empty());
        assert_eq!(db.append("root", message("good", &["b"]))?, 1);
        assert!(db.view("root", &["a"])?.is_empty());
        Ok(())
    }

    #[test]
    fn event_bundle_is_atomic() -> Result<()> {
        let mut db = store()?;
        let good = message("main", &["a"]);
        let bad = message("tag", &["missing"]);
        assert!(db.append_bundle("root", vec![good, bad]).is_err());
        assert!(db.line("root")?.is_empty());
        assert_eq!(db.append("root", message("after", &["a"]))?, 1);
        Ok(())
    }

    #[test]
    fn edits_preserve_metadata_and_tombstones_reserve_the_sequence() -> Result<()> {
        let mut db = store()?;
        let mut first = message("one", &["a"]);
        first.meta = json!({"color": "red"});
        db.append("root", first)?;
        db.edit("root", 1, "two")?;
        db.edit("root", 1, "three")?;
        db.delete("root", 1)?;
        assert!(db.view("root", &["a"])?.is_empty());
        let row = &db.line("root")?[0];
        assert!(row.deleted);
        assert_eq!(row.body, "three");
        assert_eq!(row.meta, json!({"color": "red", "edits": ["one", "two"]}));
        assert!(db.edit("root", 1, "four").is_err());
        assert_eq!(db.append("root", message("new", &["a"]))?, 2);
        Ok(())
    }
}
