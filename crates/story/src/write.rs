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
            seqs.push(Self::insert_event(&tx, story, event, false)?);
        }
        tx.commit()?;
        Ok(seqs)
    }

    pub fn next_day(&mut self, story: &str, real_at: &str, audience: &[&str]) -> Result<i64> {
        self.write(story, NewEvent::new(real_at, "scene", "clock", "", audience), true)
    }

    fn write(&mut self, story: &str, event: NewEvent<'_>, advance: bool) -> Result<i64> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let seq = Self::insert_event(&tx, story, event, advance)?;
        tx.commit()?;
        Ok(seq)
    }

    pub(crate) fn insert_event(tx: &rusqlite::Transaction<'_>, story: &str, event: NewEvent<'_>, advance: bool) -> Result<i64> {
        clock::parse(event.real_at)?;
        let (seq, mode, current): (i64, String, String) = tx.query_row(
            "SELECT 1 + max(coalesce((SELECT max(seq) FROM event WHERE story = s.id), 0), coalesce(s.fork_seq, 0)),
                    clock_mode, clock_at FROM story s WHERE id = ? AND purged = 0",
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
            "INSERT INTO event(story, seq, at, real_at, channel, kind, actor, actor_name, place, body, meta, uid)
             VALUES (?, ?, ?, ?, ?, ?, ?, (SELECT name FROM person WHERE id = ?), ?, ?, ?, lower(hex(randomblob(16))))",
            params![
                story,
                seq,
                at,
                event.real_at,
                event.channel,
                event.kind,
                event.actor,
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
        Ok(seq)
    }

    pub fn set_message_hidden(&mut self, story: &str, seq: i64, hidden: bool) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE event SET meta=json_set(meta,'$.hidden',json(?)) WHERE story=? AND seq=? AND kind='message' AND deleted=0",
            params![hidden.to_string(), story, seq],
        )?;
        if changed == 0 {
            return Err(Error::MissingEvent);
        }
        Ok(())
    }

    pub fn edit(&mut self, story: &str, seq: i64, body: &str) -> Result<()> {
        self.replace_reply(story, seq, body, None)
    }

    pub fn replace_reply(&mut self, story: &str, seq: i64, body: &str, lint: Option<Value>) -> Result<()> {
        self.update_message(story, seq, |old, meta, index| {
            meta.as_object_mut()
                .unwrap()
                .entry("edits")
                .or_insert(json!([]))
                .as_array_mut()
                .unwrap()
                .push(json!(old));
            if meta["candidates"].is_array() {
                *meta["candidates"].get_mut(index).ok_or(Error::MissingEvent)? = json!(body);
            }
            meta.as_object_mut().unwrap().remove("lint");
            if let Some(lint) = lint {
                meta["lint"] = lint;
            }
            Ok(body.to_owned())
        })
    }

    pub fn choose_candidate(&mut self, story: &str, seq: i64, index: usize) -> Result<()> {
        self.update_message(story, seq, |_, meta, current| {
            let body = meta["candidates"][index].as_str().ok_or(Error::MissingEvent)?.to_owned();
            switch_candidate(meta, current, index);
            Ok(body)
        })
    }

    pub fn add_candidate(&mut self, story: &str, seq: i64, body: &str) -> Result<()> {
        self.push_reply(story, seq, body, None)
    }

    pub fn push_reply(&mut self, story: &str, seq: i64, body: &str, lint: Option<Value>) -> Result<()> {
        self.update_message(story, seq, |old, meta, current| {
            let candidates = meta
                .as_object_mut()
                .unwrap()
                .entry("candidates")
                .or_insert(json!([old]))
                .as_array_mut()
                .ok_or(Error::MissingEvent)?;
            let index = candidates.len();
            candidates.push(json!(body));
            switch_candidate(meta, current, index);
            if let Some(lint) = lint {
                meta["lint"] = lint;
            }
            Ok(body.to_owned())
        })
    }

    fn update_message(&mut self, story: &str, seq: i64, change: impl FnOnce(&str, &mut Value, usize) -> Result<String>) -> Result<()> {
        use rusqlite::OptionalExtension;
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (body, mut meta): (String, Value) = tx
            .query_row(
                "SELECT body,meta FROM event WHERE story=? AND seq=? AND deleted=0 AND kind='message'",
                params![story, seq],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::MissingEvent)?;
        let index = meta["chosen"].as_u64().unwrap_or_default() as usize;
        let next = change(&body, &mut meta, index)?;
        tx.execute("UPDATE event SET body=?,meta=? WHERE story=? AND seq=?", params![next, meta, story, seq])?;
        tx.commit()?;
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

fn switch_candidate(meta: &mut Value, current: usize, next: usize) {
    if let Some(lint) = meta.as_object_mut().unwrap().remove("lint") {
        meta["candidateLint"][current.to_string()] = lint;
    }
    if let Some(lint) = meta
        .get_mut("candidateLint")
        .and_then(Value::as_object_mut)
        .and_then(|m| m.remove(&next.to_string()))
    {
        meta["lint"] = lint;
    }
    meta["chosen"] = json!(next);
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
    fn editing_an_inactive_then_reselected_candidate_cannot_restore_the_old_body() -> Result<()> {
        let mut db = store()?;
        let seq = db.append("root", message("one", &["a"]))?;
        db.add_candidate("root", seq, "two")?;
        db.choose_candidate("root", seq, 0)?;
        db.edit("root", seq, "new")?;
        assert!(db.choose_candidate("root", seq, 2).is_err());
        db.choose_candidate("root", seq, 1)?;
        db.choose_candidate("root", seq, 0)?;
        let row = &db.line("root")?[0];
        assert_eq!(row.body, "new");
        assert_eq!(row.meta["edits"], json!(["one"]));
        assert_eq!(row.meta["candidates"], json!(["new", "two"]));
        Ok(())
    }

    #[test]
    fn hidden_or_deleted_messages_are_not_recalled_even_when_pinned() -> Result<()> {
        let mut db = store()?;
        let seq = db.append("root", message("secret", &["a"]))?;
        db.add_bookmark("root", seq, None)?;
        db.add_memory_pin("root", "a", "event", "1", "line")?;
        let day = "2026-12-01";
        let key = db.diary_source("root", "a", day)?.0;
        db.save_diary("root", "a", day, &key, "cached secret")?;
        db.pin_diary("root", "a", day, true)?;
        assert!(db.memory_block("root", &["a"], "secret", 1000)?.text.contains("cached secret"));
        db.set_message_hidden("root", seq, true)?;
        assert_eq!(db.story_events("root", "a")?[0].body, "secret");
        assert_eq!(db.story_events("root", "a")?[0].meta["hidden"], true);
        assert!(db.recall("root", &["a"], "secret", 10)?.is_empty());
        assert!(db.memory_block("root", &["a"], "secret", 1000)?.text.is_empty());
        assert!(db.diary_source("root", "a", day)?.1.is_empty());
        db.set_message_hidden("root", seq, false)?;
        assert_eq!(db.recall("root", &["a"], "secret", 10)?.len(), 1);
        db.add_candidate("root", seq, "public")?;
        assert!(db.list_diaries("root", "a")?.is_empty());
        db.delete("root", seq)?;
        assert!(db.set_message_hidden("root", seq, false).is_err());
        assert!(db.story_events("root", "a")?.is_empty());
        assert!(db.list_bookmarks("root")?.is_empty());
        assert!(db.memory_block("root", &["a"], "public", 1000)?.text.is_empty());
        assert!(db.line("root")?[0].deleted);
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

    #[test]
    fn append_after_shadow_never_collides_with_inherited_seq() -> Result<()> {
        let mut db = store()?;
        for i in 1..=5 {
            db.append("root", message(&format!("m{i}"), &["a"]))?;
        }
        let child = db.fork("root", 5)?;
        db.0.execute(
            "INSERT INTO event(story, seq, at, real_at, channel, kind, body, meta, uid)
             VALUES (?1, 3, ?2, ?2, 'scene', 'message', 'shadow3', '{}', lower(hex(randomblob(16))))",
            params![child, crate::fixture::NOW],
        )?;
        let next = db.append(&child, message("m6", &["a"]))?;
        assert_eq!(next, 6);
        Ok(())
    }
}
