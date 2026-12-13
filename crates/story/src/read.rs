use rusqlite::{params_from_iter, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Result, Store};

pub(crate) const LINE: &str = "
    WITH RECURSIVE line(id, upto) AS (
        SELECT id, 9223372036854775807 FROM story WHERE id = ?1
        UNION ALL
        SELECT s.parent, min(l.upto, s.fork_seq)
        FROM story s JOIN line l ON s.id = l.id
        WHERE s.parent IS NOT NULL
    )";

#[derive(Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub story: String,
    pub seq: i64,
    pub at: String,
    pub real_at: String,
    pub channel: String,
    pub kind: String,
    pub actor: Option<String>,
    pub place: Option<String>,
    pub body: String,
    pub meta: Value,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub story: String,
    pub seq: String,
    pub note: Option<String>,
}

impl Event {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            story: row.get(0)?,
            seq: row.get(1)?,
            at: row.get(2)?,
            real_at: row.get(3)?,
            channel: row.get(4)?,
            kind: row.get(5)?,
            actor: row.get(6)?,
            place: row.get(7)?,
            body: row.get(8)?,
            meta: row.get(9)?,
            deleted: row.get(10)?,
        })
    }
}

impl Store {
    pub fn add_bookmark(&mut self, story: &str, seq: i64, note: Option<&str>) -> Result<()> {
        let event = self
            .line(story)?
            .into_iter()
            .find(|event| event.seq == seq && !event.deleted)
            .ok_or(crate::Error::MissingEvent)?;
        self.0.execute(
            "INSERT INTO bookmark(event_story, event_seq, note) VALUES (?, ?, ?)
             ON CONFLICT(event_story, event_seq) DO UPDATE SET note=excluded.note",
            rusqlite::params![event.story, event.seq, note],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&mut self, story: &str, seq: i64) -> Result<()> {
        let event = self.line(story)?.into_iter().find(|event| event.seq == seq).ok_or(crate::Error::MissingEvent)?;
        self.0.execute(
            "DELETE FROM bookmark WHERE event_story=? AND event_seq=?",
            rusqlite::params![event.story, event.seq],
        )?;
        Ok(())
    }

    pub fn list_bookmarks(&self, story: &str) -> Result<Vec<Bookmark>> {
        let sql = format!(
            "{LINE}
             SELECT b.event_story, b.event_seq, b.note
             FROM line l JOIN bookmark b ON b.event_story=l.id AND b.event_seq <= l.upto
             ORDER BY b.event_seq"
        );
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map([story], |row| {
            Ok(Bookmark {
                story: row.get(0)?,
                seq: row.get::<_, i64>(1)?.to_string(),
                note: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn choose_candidate(&mut self, story: &str, seq: i64, index: usize) -> Result<()> {
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        let changed = self.0.execute(
            "UPDATE event SET body = json_extract(meta, '$.candidates[' || ? || ']'),
                meta = json_set(meta, '$.chosen', ?)
             WHERE story = ? AND seq = ? AND deleted = 0
               AND json_array_length(meta, '$.candidates') > ?",
            rusqlite::params![index, index, story, seq, index],
        )?;
        if changed == 0 {
            return Err(crate::Error::MissingEvent);
        }
        Ok(())
    }

    pub fn add_candidate(&mut self, story: &str, seq: i64, body: &str) -> Result<()> {
        let event = self
            .line(story)?
            .into_iter()
            .find(|e| e.story == story && e.seq == seq && !e.deleted)
            .ok_or(crate::Error::MissingEvent)?;
        let candidates = event.meta["candidates"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![serde_json::Value::String(event.body.clone())]);
        let mut candidates = candidates;
        candidates.push(serde_json::Value::String(body.to_owned()));
        let chosen = i64::try_from(candidates.len() - 1).unwrap_or(i64::MAX);
        self.0.execute(
            "UPDATE event SET body=?, meta=json_set(meta,'$.candidates',json(?),'$.chosen',?) WHERE story=? AND seq=? AND deleted=0",
            rusqlite::params![body, serde_json::to_string(&candidates).unwrap(), chosen, story, seq],
        )?;
        Ok(())
    }

    /// Raw lineage, including deleted rows and their original story IDs.
    pub fn line(&self, story: &str) -> Result<Vec<Event>> {
        self.events(story, None, None)
    }

    pub fn view(&self, story: &str, viewers: &[&str]) -> Result<Vec<Event>> {
        self.events(story, Some(viewers), None)
    }

    pub fn channel(&self, story: &str, viewers: &[&str], channel: &str) -> Result<Vec<Event>> {
        self.events(story, Some(viewers), Some(channel))
    }

    fn events(&self, story: &str, viewers: Option<&[&str]>, channel: Option<&str>) -> Result<Vec<Event>> {
        let mut sql = format!(
            "{LINE}
            SELECT e.story, e.seq, e.at, e.real_at, e.channel, e.kind, e.actor, e.place,
                   e.body, e.meta, e.deleted
            FROM line l"
        );
        let mut args = vec![story];
        if let Some(viewers) = viewers {
            let Some((first, rest)) = viewers.split_first() else {
                return Ok(Vec::new());
            };
            // Keep each audience index scan inside one ancestor's sequence range.
            sql.push_str(
                " CROSS JOIN event_audience a ON a.story = l.id AND a.seq <= l.upto
                  CROSS JOIN event e ON e.story = a.story AND e.seq = a.seq
                  WHERE e.deleted = 0 AND a.person = ?",
            );
            args.push(first);
            for viewer in rest {
                sql.push_str(
                    " AND EXISTS (SELECT 1 FROM event_audience v
                                  WHERE v.story = e.story AND v.seq = e.seq AND v.person = ?)",
                );
                args.push(viewer);
            }
            if let Some(channel) = channel {
                sql.push_str(" AND e.channel = ?");
                args.push(channel);
            }
        } else {
            sql.push_str(" JOIN event e ON e.story = l.id AND e.seq <= l.upto");
        }
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), Event::read)?;
        let mut events = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        // Avoid a SQLite temporary table containing every event body.
        events.sort_unstable_by_key(|e| e.seq);
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use crate::fixture::{message, store};
    use crate::Result;

    #[test]
    fn visibility_requires_every_viewer_even_in_a_channel() -> Result<()> {
        let mut db = store()?;
        db.append("root", message("only a", &["a"]))?;
        db.append("root", message("both", &["a", "b"]))?;
        let mut feed = message("only b", &["b"]);
        feed.channel = "feed";
        db.append("root", feed)?;
        assert!(db.view("root", &[])?.is_empty());
        assert!(db.view("root", &["a", "unknown"])?.is_empty());
        let both = db.view("root", &["b", "a", "b"])?;
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].body, "both");
        assert_eq!(db.channel("root", &["a", "b"], "scene")?, both);
        assert!(db.channel("root", &["a"], "feed")?.is_empty());
        assert_eq!(db.channel("root", &["b"], "feed")?[0].seq, 3);
        Ok(())
    }

    #[test]
    fn channel_prefixes_require_an_id() -> Result<()> {
        let mut db = store()?;
        for channel in ["dm:", "call:", "group:", "Scene", "unknown"] {
            let mut bad = message("invalid", &["a"]);
            bad.channel = channel;
            assert!(db.append("root", bad).is_err());
        }
        let mut group = message("hi", &["a"]);
        group.channel = "group:friends";
        db.append("root", group)?;
        assert_eq!(db.channel("root", &["a"], "group:friends")?.len(), 1);
        Ok(())
    }

    #[test]
    fn candidate_selection_changes_body_without_creating_an_event() -> Result<()> {
        let mut db = store()?;
        let seq = db.append("root", message("first", &["a"]))?;
        db.add_candidate("root", seq, "second")?;
        db.choose_candidate("root", seq, 0)?;
        assert_eq!(db.line("root")?.len(), 1);
        assert_eq!(db.line("root")?[0].body, "first");
        db.choose_candidate("root", seq, 1)?;
        let event = &db.line("root")?[0];
        assert_eq!(event.body, "second");
        assert_eq!(event.meta["chosen"], 1);
        Ok(())
    }
}
