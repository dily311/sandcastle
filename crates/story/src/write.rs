use chrono::TimeDelta;
use rusqlite::{params, Transaction, TransactionBehavior};
use serde_json::{json, Value};

use crate::{clock, read, ClockDriver, Error, Result, Store};

pub(crate) enum Mutation<'a> {
    Reply {
        body: &'a str,
        lint: Option<Value>,
        push: bool,
    },
    Choose(usize),
    Hidden(bool),
    Delete,
    #[allow(dead_code)]
    Purge,
}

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
        let seq: i64 = tx.query_row(
            "SELECT 1 + max(coalesce((SELECT max(seq) FROM event WHERE story = s.id), 0), coalesce(s.fork_seq, 0))
             FROM story s WHERE id = ? AND purged = 0",
            [story],
            |row| row.get(0),
        )?;
        let eff = clock::effective_clock_conn(tx, story, event.real_at)?;
        let (_, _, narrative_step_secs) = clock::app_time_defaults(tx);

        let at: String = match eff.driver {
            ClockDriver::Realtime => {
                if advance || event.at.is_some_and(|at| at != event.real_at && at != eff.at) {
                    return Err(Error::RealClock);
                }
                eff.at.clone()
            }
            ClockDriver::Narrative => {
                if advance {
                    clock::next_day(&eff.at)?
                } else if let Some(explicit) = event.at {
                    clock::parse(explicit)?;
                    explicit.to_owned()
                } else if event.kind == "message" && narrative_step_secs > 0 {
                    (clock::parse(&eff.at)? + TimeDelta::seconds(narrative_step_secs)).to_rfc3339()
                } else {
                    eff.at.clone()
                }
            }
            ClockDriver::Manual => {
                if advance {
                    clock::next_day(&eff.at)?
                } else if let Some(explicit) = event.at {
                    clock::parse(explicit)?;
                    explicit.to_owned()
                } else {
                    eff.at.clone()
                }
            }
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
        match eff.driver {
            ClockDriver::Realtime => {
                tx.execute(
                    "UPDATE story SET clock_at = ?1, clock_anchor_real_at = ?2 WHERE id = ?3",
                    params![at, event.real_at, story],
                )?;
            }
            ClockDriver::Narrative | ClockDriver::Manual => {
                if at != eff.at {
                    tx.execute("UPDATE story SET clock_at = ?1 WHERE id = ?2", params![at, story])?;
                }
            }
        }
        Ok(seq)
    }

    pub fn set_message_hidden(&mut self, story: &str, seq: i64, hidden: bool) -> Result<()> {
        self.mutate_entry(story, seq, Mutation::Hidden(hidden))
    }

    pub fn edit(&mut self, story: &str, seq: i64, body: &str) -> Result<()> {
        self.replace_reply(story, seq, body, None)
    }

    pub fn replace_reply(&mut self, story: &str, seq: i64, body: &str, lint: Option<Value>) -> Result<()> {
        self.mutate_entry(story, seq, Mutation::Reply { body, lint, push: false })
    }

    pub fn choose_candidate(&mut self, story: &str, seq: i64, index: usize) -> Result<()> {
        self.mutate_entry(story, seq, Mutation::Choose(index))
    }

    pub fn add_candidate(&mut self, story: &str, seq: i64, body: &str) -> Result<()> {
        self.push_reply(story, seq, body, None)
    }

    pub fn push_reply(&mut self, story: &str, seq: i64, body: &str, lint: Option<Value>) -> Result<()> {
        self.mutate_entry(story, seq, Mutation::Reply { body, lint, push: true })
    }

    pub fn delete(&mut self, story: &str, seq: i64) -> Result<()> {
        self.mutate_entry(story, seq, Mutation::Delete)
    }

    pub(crate) fn mutate_entry(&mut self, branch: &str, seq: i64, mutation: Mutation<'_>) -> Result<()> {
        let tx = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((old, depth)) = read::winner(&tx, branch, seq)? else {
            return Err(Error::MissingEvent);
        };
        if old.deleted && !matches!(mutation, Mutation::Purge) {
            return Err(Error::MissingEvent);
        }
        if matches!(mutation, Mutation::Reply { .. } | Mutation::Choose(_) | Mutation::Hidden(_)) && old.kind != "message" {
            return Err(Error::MissingEvent);
        }

        // Compute the new state up front so validation errors abort before touching child rows.
        let break_reason = match &mutation {
            Mutation::Reply { .. } => "event_edited",
            Mutation::Choose(_) => "event_swiped",
            Mutation::Hidden(_) => "event_hidden",
            Mutation::Delete | Mutation::Purge => "event_deleted",
        };
        let mut next_body = old.body.clone();
        let mut next_meta = old.meta.clone();
        let mut next_deleted = old.deleted;
        let mut next_purged = false;
        match mutation {
            Mutation::Reply { body, lint, push } => {
                let current = next_meta["chosen"].as_u64().unwrap_or_default() as usize;
                if push {
                    let candidates = next_meta
                        .as_object_mut()
                        .ok_or(Error::MissingEvent)?
                        .entry("candidates")
                        .or_insert(json!([old.body]))
                        .as_array_mut()
                        .ok_or(Error::MissingEvent)?;
                    let index = candidates.len();
                    candidates.push(json!(body));
                    switch_candidate(&mut next_meta, current, index);
                    if let Some(lint) = lint {
                        next_meta["lint"] = lint;
                    }
                } else {
                    let obj = next_meta.as_object_mut().ok_or(Error::MissingEvent)?;
                    obj.entry("edits")
                        .or_insert(json!([]))
                        .as_array_mut()
                        .ok_or(Error::MissingEvent)?
                        .push(json!(old.body));
                    if next_meta["candidates"].is_array() {
                        *next_meta["candidates"].get_mut(current).ok_or(Error::MissingEvent)? = json!(body);
                    }
                    next_meta.as_object_mut().unwrap().remove("lint");
                    if let Some(lint) = lint {
                        next_meta["lint"] = lint;
                    }
                }
                next_body = body.to_owned();
            }
            Mutation::Choose(index) => {
                let current = next_meta["chosen"].as_u64().unwrap_or_default() as usize;
                let body = next_meta["candidates"][index].as_str().ok_or(Error::MissingEvent)?.to_owned();
                switch_candidate(&mut next_meta, current, index);
                next_body = body;
            }
            Mutation::Hidden(hidden) => {
                next_meta["hidden"] = json!(hidden);
            }
            Mutation::Delete => {
                next_deleted = true;
            }
            Mutation::Purge => {
                next_body.clear();
                next_meta = json!({});
                next_deleted = true;
                next_purged = true;
            }
        }

        // Preserve the pre-mutation state for every direct child branch that still inherits this seq.
        let children: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT c.id FROM story c
                 WHERE c.parent = ?1 AND c.fork_seq >= ?2 AND c.purged = 0
                   AND NOT EXISTS (SELECT 1 FROM event x WHERE x.story = c.id AND x.seq = ?2)",
            )?;
            let rows = stmt.query_map(params![branch, seq], |row| row.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for child in &children {
            copy_row(&tx, &old.story, seq, child)?;
        }

        // Materialize a shadow row in `branch` when mutating an inherited event.
        if depth > 0 {
            copy_row(&tx, &old.story, seq, branch)?;
        }

        if next_purged {
            tx.execute("DELETE FROM event_audience WHERE story = ?1 AND seq = ?2", params![branch, seq])?;
            tx.execute("DELETE FROM bookmark WHERE event_story = ?1 AND event_seq = ?2", params![branch, seq])?;
            tx.execute("DELETE FROM thread_events WHERE story_id = ?1 AND seq = ?2", params![branch, seq])?;
            tx.execute(
                "UPDATE event SET body = '', meta = '{}', actor_name = NULL, deleted = 1, purged = 1, base_rev = rev, rev = rev + 1
                 WHERE story = ?1 AND seq = ?2",
                params![branch, seq],
            )?;
        } else {
            if next_deleted {
                tx.execute("DELETE FROM bookmark WHERE event_story = ?1 AND event_seq = ?2", params![branch, seq])?;
            }
            tx.execute(
                "UPDATE event SET body = ?1, meta = ?2, deleted = ?3, base_rev = rev, rev = rev + 1
                 WHERE story = ?4 AND seq = ?5",
                params![next_body, next_meta, next_deleted, branch, seq],
            )?;
        }
        Self::cow_snapshot_memories_for_children(&tx, branch, seq, &children)?;
        Self::invalidate_memories_for_event(&tx, branch, seq)?;
        Self::bump_cache_epoch_tx(&tx, branch, break_reason)?;
        tx.commit()?;
        Ok(())
    }
}

fn copy_row(tx: &Transaction<'_>, src_story: &str, seq: i64, dst_story: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO event(story, seq, at, real_at, channel, kind, actor, actor_name, place, body, meta, deleted, uid, rev, base_rev, origin_device_id, purged)
         SELECT ?1, seq, at, real_at, channel, kind, actor, actor_name, place, body, meta, deleted,
                lower(hex(randomblob(16))), rev, rev, origin_device_id, purged
         FROM event WHERE story = ?2 AND seq = ?3",
        params![dst_story, src_story, seq],
    )?;
    tx.execute(
        "INSERT INTO event_audience(story, seq, person)
         SELECT ?1, seq, person FROM event_audience WHERE story = ?2 AND seq = ?3",
        params![dst_story, src_story, seq],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO bookmark(event_story, event_seq, note)
         SELECT ?1, event_seq, note FROM bookmark WHERE event_story = ?2 AND event_seq = ?3",
        params![dst_story, src_story, seq],
    )?;
    tx.execute(
        "INSERT OR IGNORE INTO thread_events(story_id, seq, thread_id, op, payload)
         SELECT ?1, seq, thread_id, op, payload FROM thread_events WHERE story_id = ?2 AND seq = ?3",
        params![dst_story, src_story, seq],
    )?;
    Ok(())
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
        let child = db.fork("root", 5, crate::fixture::NOW)?;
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
