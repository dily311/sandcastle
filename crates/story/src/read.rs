use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Result, Store};

pub(crate) const LINE: &str = "
    WITH RECURSIVE line(id, upto, depth) AS (
        SELECT id, 9223372036854775807, 0 FROM story WHERE id = ?1
        UNION ALL
        SELECT s.parent, min(l.upto, s.fork_seq), l.depth + 1
        FROM story s JOIN line l ON s.id = l.id
        WHERE s.parent IS NOT NULL
    )";

/// `e` (from line `l`) is the minimum-depth winner for its `seq` along the branch lineage.
/// `CROSS JOIN` forces SQLite to drive from the tiny `line` CTE into `event`'s PK `(story, seq)`.
pub(crate) const WINS: &str = "NOT EXISTS (
    SELECT 1 FROM line n CROSS JOIN event x
    WHERE x.story = n.id AND x.seq = e.seq AND n.depth < l.depth AND e.seq <= n.upto
)";

pub(crate) const EVENT_COLS: &str =
    "e.story, e.seq, e.at, e.real_at, e.channel, e.kind, e.actor, e.actor_name, e.place, e.body, e.meta, e.deleted, e.uid, e.rev";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub story: String,
    pub seq: i64,
    pub at: String,
    pub real_at: String,
    pub channel: String,
    pub kind: String,
    pub actor: Option<String>,
    pub actor_name: Option<String>,
    pub place: Option<String>,
    pub body: String,
    pub meta: Value,
    pub deleted: bool,
    pub uid: String,
    pub rev: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub events: Vec<Event>,
    pub next_before: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub story: String,
    pub seq: String,
    pub note: Option<String>,
}

impl Event {
    pub(crate) fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            story: row.get(0)?,
            seq: row.get(1)?,
            at: row.get(2)?,
            real_at: row.get(3)?,
            channel: row.get(4)?,
            kind: row.get(5)?,
            actor: row.get(6)?,
            actor_name: row.get(7)?,
            place: row.get(8)?,
            body: row.get(9)?,
            meta: row.get(10)?,
            deleted: row.get(11)?,
            uid: row.get(12)?,
            rev: row.get(13)?,
        })
    }
}

pub(crate) fn winner(conn: &Connection, story: &str, seq: i64) -> Result<Option<(Event, i64)>> {
    let sql = format!(
        "{LINE}
         SELECT {EVENT_COLS}, l.depth
         FROM line l JOIN event e ON e.story = l.id AND e.seq = ?2 AND e.seq <= l.upto
         ORDER BY l.depth
         LIMIT 1"
    );
    Ok(conn
        .query_row(&sql, params![story, seq], |row| Ok((Event::read(row)?, row.get(14)?)))
        .optional()?)
}

impl Store {
    pub fn add_bookmark(&mut self, story: &str, seq: i64, note: Option<&str>) -> Result<()> {
        let Some((event, _)) = winner(&self.0, story, seq)? else {
            return Err(crate::Error::MissingEvent);
        };
        if event.deleted {
            return Err(crate::Error::MissingEvent);
        }
        self.0.execute(
            "INSERT INTO bookmark(event_story, event_seq, note) VALUES (?, ?, ?)
             ON CONFLICT(event_story, event_seq) DO UPDATE SET note=excluded.note",
            params![event.story, event.seq, note],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&mut self, story: &str, seq: i64) -> Result<()> {
        let Some((event, _)) = winner(&self.0, story, seq)? else {
            return Err(crate::Error::MissingEvent);
        };
        self.0
            .execute("DELETE FROM bookmark WHERE event_story=? AND event_seq=?", params![event.story, event.seq])?;
        Ok(())
    }

    pub fn list_bookmarks(&self, story: &str) -> Result<Vec<Bookmark>> {
        let sql = format!(
            "{LINE}
             SELECT b.event_story, b.event_seq, b.note
             FROM line l
             JOIN event e ON e.story = l.id AND e.seq <= l.upto
             JOIN bookmark b ON b.event_story = e.story AND b.event_seq = e.seq
             WHERE {WINS} AND e.deleted = 0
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

    /// Raw lineage, including deleted rows and their original story IDs.
    pub fn line(&self, story: &str) -> Result<Vec<Event>> {
        self.events(story, None, None, true)
    }

    pub fn view(&self, story: &str, viewers: &[&str]) -> Result<Vec<Event>> {
        self.events(story, Some(viewers), None, false)
    }

    pub fn channel(&self, story: &str, viewers: &[&str], channel: &str) -> Result<Vec<Event>> {
        self.events(story, Some(viewers), Some(channel), false)
    }

    pub fn page(&self, story: &str, viewers: &[&str], channel: Option<&str>, before: Option<i64>, limit: usize) -> Result<Page> {
        self.page_inner(story, viewers, channel, before, limit, false)
    }

    pub fn story_page(&self, story: &str, persona: &str, channel: Option<&str>, before: Option<i64>, limit: usize) -> Result<Page> {
        self.page_inner(story, &[persona], channel, before, limit, true)
    }

    fn page_inner(&self, story: &str, viewers: &[&str], channel: Option<&str>, before: Option<i64>, limit: usize, include_hidden: bool) -> Result<Page> {
        if limit == 0 || viewers.is_empty() {
            return Ok(Page {
                events: Vec::new(),
                next_before: None,
            });
        }
        let mut uniq_viewers: Vec<&str> = Vec::with_capacity(viewers.len());
        for &v in viewers {
            if !uniq_viewers.contains(&v) {
                uniq_viewers.push(v);
            }
        }
        let alive: Option<i64> = self
            .0
            .query_row("SELECT 1 FROM story WHERE id = ?1 AND deleted = 0 AND purged = 0", [story], |r| r.get(0))
            .optional()?;
        if alive.is_none() {
            return Ok(Page {
                events: Vec::new(),
                next_before: None,
            });
        }

        let lineage: Vec<(String, i64, i64)> = {
            let sql = format!("{LINE} SELECT id, upto, depth FROM line ORDER BY depth");
            let mut stmt = self.0.prepare(&sql)?;
            let rows = stmt
                .query_map([story], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        if lineage.is_empty() {
            return Ok(Page {
                events: Vec::new(),
                next_before: None,
            });
        }

        let placeholders: String = (0..uniq_viewers.len()).map(|i| format!("?{}", i + 5)).collect::<Vec<_>>().join(",");
        let n_viewers = uniq_viewers.len() as i64;
        let scan_sql = format!(
            "SELECT {EVENT_COLS},
                    (SELECT count(*) FROM event_audience a WHERE a.story = e.story AND a.seq = e.seq AND a.person IN ({placeholders})) = {n_viewers} AS visible
             FROM event e
             WHERE e.story = ?1 AND e.seq < ?2 AND e.seq <= ?3
             ORDER BY e.seq DESC
             LIMIT ?4"
        );
        let mut stmt = self.0.prepare(&scan_sql)?;

        let target = limit + 1;
        let mut collected: Vec<Event> = Vec::with_capacity(target);
        let mut cursor = before.unwrap_or(i64::MAX);
        let mut chunk = (limit * 2).max(32);
        let mut exhausted = vec![false; lineage.len()];
        let mut has_more = false;

        loop {
            let mut safe_min: i64 = 0;
            let mut window: std::collections::BTreeMap<i64, (i64, Event, bool)> = std::collections::BTreeMap::new();
            let mut fetched_bounds: Vec<(usize, Option<i64>, bool)> = Vec::with_capacity(lineage.len());

            for (idx, (anc_id, upto, depth)) in lineage.iter().enumerate() {
                if exhausted[idx] || *upto < 1 {
                    continue;
                }
                let mut bind: Vec<rusqlite::types::Value> = Vec::with_capacity(4 + uniq_viewers.len());
                bind.push(rusqlite::types::Value::Text(anc_id.clone()));
                bind.push(rusqlite::types::Value::Integer(cursor));
                bind.push(rusqlite::types::Value::Integer(*upto));
                bind.push(rusqlite::types::Value::Integer(chunk as i64));
                for &v in &uniq_viewers {
                    bind.push(rusqlite::types::Value::Text(v.to_owned()));
                }

                let rows: Vec<(Event, bool)> = stmt
                    .query_map(params_from_iter(bind.iter()), |row| Ok((Event::read(row)?, row.get::<_, i64>(14)? != 0)))?
                    .collect::<rusqlite::Result<_>>()?;

                let is_full = rows.len() == chunk;
                let last_seq = rows.last().map(|(ev, _)| ev.seq);
                if is_full {
                    if let Some(s) = last_seq {
                        safe_min = safe_min.max(s);
                    }
                }
                fetched_bounds.push((idx, last_seq, is_full));

                for (ev, visible) in rows {
                    match window.get(&ev.seq) {
                        Some((existing_depth, _, _)) if *existing_depth <= *depth => {}
                        _ => {
                            window.insert(ev.seq, (*depth, ev, visible));
                        }
                    }
                }
            }

            // Only mark an ancestor exhausted if all of its returned rows fall within `seq >= safe_min`.
            // If it returned rows below `safe_min`, those rows are deferred to a later window.
            for (idx, last_seq, is_full) in fetched_bounds {
                if !is_full && last_seq.is_none_or(|s| s >= safe_min) {
                    exhausted[idx] = true;
                }
            }

            for (seq, (_, ev, visible)) in window.into_iter().rev() {
                if seq < safe_min {
                    break;
                }
                if !visible || ev.deleted {
                    continue;
                }
                if !include_hidden && ev.meta["hidden"] == true {
                    continue;
                }
                if ev.kind == "presence" || ev.kind == "thread" {
                    continue;
                }
                if channel.is_some_and(|ch| ev.channel != ch) {
                    continue;
                }
                collected.push(ev);
                if collected.len() == target {
                    collected.pop();
                    has_more = true;
                    break;
                }
            }

            if has_more || safe_min == 0 || safe_min >= cursor {
                break;
            }
            cursor = safe_min;
            chunk = (chunk * 2).min(2048);
        }

        collected.reverse();
        let next_before = if has_more { collected.first().map(|e| e.seq) } else { None };
        Ok(Page {
            events: collected,
            next_before,
        })
    }

    pub(crate) fn events(&self, story: &str, viewers: Option<&[&str]>, channel: Option<&str>, include_hidden: bool) -> Result<Vec<Event>> {
        let mut sql = format!(
            "{LINE}
            SELECT {EVENT_COLS}
            FROM line l"
        );
        let mut args = vec![story];
        if let Some(viewers) = viewers {
            let Some((first, rest)) = viewers.split_first() else {
                return Ok(Vec::new());
            };
            // Keep each audience index scan inside one ancestor's sequence range.
            sql.push_str(&format!(
                " CROSS JOIN event_audience a ON a.story = l.id AND a.seq <= l.upto
                  CROSS JOIN event e ON e.story = a.story AND e.seq = a.seq
                  WHERE {WINS} AND e.deleted = 0 AND a.person = ? AND EXISTS(SELECT 1 FROM story WHERE id=?1 AND deleted=0 AND purged=0)"
            ));
            if !include_hidden {
                sql.push_str(" AND coalesce(json_extract(e.meta,'$.hidden'),0)=0");
            }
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
            sql.push_str(&format!(" JOIN event e ON e.story = l.id AND e.seq <= l.upto WHERE {WINS}"));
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
