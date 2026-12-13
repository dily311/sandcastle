use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{clock, read::LINE, Event, Result, Store};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecallHit {
    pub story: String,
    pub seq: String,
    pub at: String,
    pub body: String,
    pub relative_time: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OpenItem {
    pub id: String,
    pub text: String,
    pub seq: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Diary {
    pub story: String,
    pub person: String,
    pub day: String,
    pub text: String,
    pub source_key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub story: String,
    pub seq: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryBlock {
    pub text: String,
    pub char_count: usize,
}

impl Store {
    pub fn chapters(&self, story: &str, viewers: &[&str]) -> Result<Vec<Chapter>> {
        let mut latest = std::collections::BTreeMap::<i64, Chapter>::new();
        for event in self.view(story, viewers)?.into_iter().filter(|e| e.kind == "chapter") {
            let boundary = event.meta["boundarySeq"].as_i64().unwrap_or(event.seq);
            latest.insert(
                boundary,
                Chapter {
                    story: event.story,
                    seq: boundary.to_string(),
                    title: event.body,
                },
            );
        }
        Ok(latest.into_values().collect())
    }

    pub fn split_chapter(&mut self, story: &str, seq: i64, title: &str, audience: &[&str], at: &str) -> Result<i64> {
        if !self.line(story)?.iter().any(|event| event.seq == seq && !event.deleted) {
            return Err(crate::Error::MissingEvent);
        }
        let mut event = crate::NewEvent::new(at, "scene", "chapter", title, audience);
        event.meta = serde_json::json!({"boundarySeq":seq,"edit":true});
        self.append(story, event)
    }

    pub fn rename_chapter(&mut self, story: &str, seq: i64, title: &str, audience: &[&str], at: &str) -> Result<i64> {
        let chapter = self
            .chapters(story, audience)?
            .into_iter()
            .find(|item| item.seq == seq.to_string())
            .ok_or(crate::Error::MissingEvent)?;
        let mut event = crate::NewEvent::new(at, "scene", "chapter", title, audience);
        event.meta = serde_json::json!({"boundarySeq":seq,"edit":true,"previousTitle":chapter.title});
        self.append(story, event)
    }

    pub fn save_chapter_summary(&mut self, story: &str, person: &str, chapter_seq: i64, source_key: &str, text: &str) -> Result<()> {
        self.0.execute("INSERT INTO chapter_summary_cache(story,person,chapter_seq,source_key,text) VALUES(?,?,?,?,?) ON CONFLICT(story,person,chapter_seq) DO UPDATE SET source_key=excluded.source_key,text=excluded.text", params![story,person,chapter_seq,source_key,text])?;
        Ok(())
    }

    pub fn chapter_summary(&self, story: &str, person: &str, chapter_seq: i64, source_key: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row(
                "SELECT text FROM chapter_summary_cache WHERE story=? AND person=? AND chapter_seq=? AND source_key=?",
                params![story, person, chapter_seq, source_key],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn recall(&self, story: &str, viewers: &[&str], query: &str, limit: usize) -> Result<Vec<RecallHit>> {
        let Some((first, rest)) = viewers.split_first() else { return Ok(Vec::new()) };
        let (match_query, short_terms) = fts_query(query);
        if match_query.is_none() && short_terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = format!(
            "{LINE}
             SELECT e.story, e.seq, e.at, e.body, s.clock_at
             FROM event_body_fts f
             JOIN line l ON l.id = f.story AND CAST(f.seq AS INTEGER) <= l.upto
             JOIN event e ON e.story = f.story AND e.seq = CAST(f.seq AS INTEGER)
             JOIN story s ON s.id = ?1
             JOIN event_audience a ON a.story=e.story AND a.seq=e.seq AND a.person=?2
             WHERE e.deleted=0 AND ((?3 <> '' AND event_body_fts MATCH ?3)"
        );
        let mut args = vec![story.to_owned(), (*first).to_owned(), match_query.unwrap_or_default()];
        for term in short_terms {
            sql.push_str(&format!(" OR instr(e.body, ?{}) > 0", args.len() + 1));
            args.push(term);
        }
        sql.push(')');
        for (index, _) in rest.iter().enumerate() {
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM event_audience v{index} WHERE v{index}.story=e.story AND v{index}.seq=e.seq AND v{index}.person=?{})",
                args.len() + 1
            ));
            args.push((*rest[index]).to_owned());
        }
        sql.push_str(" ORDER BY e.seq DESC LIMIT ?");
        args.push(limit.to_string());
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args.iter()), |row| {
            let at: String = row.get(2)?;
            let now: String = row.get(4)?;
            let days = clock::elapsed(&at, &now).map(|duration| duration.num_days().max(0)).unwrap_or(0);
            Ok(RecallHit {
                story: row.get(0)?,
                seq: row.get::<_, i64>(1)?.to_string(),
                at: at.clone(),
                body: row.get(3)?,
                relative_time: relative_days(days),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn open_items(&self, story: &str, viewers: &[&str]) -> Result<Vec<OpenItem>> {
        let events = self.view(story, viewers)?;
        let mut open = std::collections::BTreeMap::<String, OpenItem>::new();
        for event in events {
            if event.kind == "open" {
                if let Some((id, text)) = event.body.split_once('\n') {
                    open.insert(
                        id.to_owned(),
                        OpenItem {
                            id: id.into(),
                            text: text.into(),
                            seq: event.seq.to_string(),
                            at: event.at,
                        },
                    );
                }
            } else if event.kind == "close" {
                open.remove(&event.body);
            }
        }
        let mut items: Vec<_> = open.into_values().collect();
        items.sort_by_key(|item| item.seq.parse::<i64>().unwrap_or_default());
        Ok(items)
    }

    pub fn memory_block(&self, story: &str, viewers: &[&str], query: &str, budget: usize) -> Result<MemoryBlock> {
        let events = self.view(story, viewers)?;
        let items = self.open_items(story, viewers)?;
        let current_day = self
            .0
            .query_row("SELECT substr(clock_at,1,10) FROM story WHERE id=?", [story], |r| r.get::<_, String>(0))?;
        let boundaries = self.chapters(story, viewers)?;
        let current_boundary = boundaries.last().and_then(|chapter| chapter.seq.parse::<i64>().ok()).unwrap_or(0);
        let mut sections = Vec::<String>::new();
        for item in &items {
            sections.push(format!("Open: {}", item.text));
        }
        let chapter: Vec<_> = events.iter().filter(|e| e.kind == "message" && e.seq >= current_boundary).collect();
        for event in chapter.iter().skip(chapter.len().saturating_sub(10)) {
            sections.push(format!("Recent: {}", event.body));
        }
        let chapter_starts = boundaries.iter().filter_map(|chapter| chapter.seq.parse::<i64>().ok()).collect::<Vec<_>>();
        for (index, start) in chapter_starts.iter().enumerate() {
            if *start >= current_boundary {
                continue;
            }
            let end = chapter_starts.get(index + 1).copied().unwrap_or(current_boundary);
            let source = events
                .iter()
                .filter(|event| event.kind == "message" && event.seq >= *start && event.seq < end && event.at.get(..10) == Some(current_day.as_str()))
                .collect::<Vec<_>>();
            let source_key =
                serde_json::to_string(&source.iter().map(|event| (event.story.as_str(), event.seq, &event.body)).collect::<Vec<_>>()).unwrap_or_default();
            let mut summaries = viewers
                .iter()
                .map(|person| self.chapter_summary(story, person, *start, &source_key))
                .collect::<Result<Vec<_>>>()?;
            if let Some(Some(summary)) = summaries.pop() {
                if summaries.iter().all(|other| other.as_deref() == Some(summary.as_str())) {
                    sections.push(format!("Chapter summary: {summary}"));
                }
            }
        }
        let mut recall_query = query.to_owned();
        for item in &items {
            recall_query.push(' ');
            recall_query.push_str(&item.text);
        }
        let refs = viewers;
        for hit in self.recall(story, refs, &recall_query, 8)? {
            if !chapter.iter().any(|event| event.seq.to_string() == hit.seq && event.story == hit.story) {
                sections.push(format!("Recall ({}): {}", hit.relative_time, hit.body));
            }
        }
        let mut diaries = self.list_diaries_for_view(story, viewers)?;
        diaries.retain(|diary| diary.day < current_day);
        diaries.sort_by(|a, b| b.day.cmp(&a.day));
        for diary in diaries {
            sections.push(format!("Diary ({}): {}", diary.day, diary.text));
        }
        let mut kept = Vec::new();
        let mut used = 0usize;
        for section in sections {
            let size = section.chars().count() + usize::from(!kept.is_empty());
            if used.saturating_add(size) > budget {
                break;
            }
            used += size;
            kept.push(section);
        }
        let text = kept.join("\n");
        Ok(MemoryBlock {
            char_count: text.chars().count(),
            text,
        })
    }

    pub fn diary_source(&self, story: &str, person: &str, day: &str) -> Result<(String, Vec<Event>)> {
        let events: Vec<_> = self
            .view(story, &[person])?
            .into_iter()
            .filter(|event| event.at.get(..10) == Some(day))
            .collect();
        let key = serde_json::to_string(
            &events
                .iter()
                .map(|event| {
                    let edits = event.meta["edits"].as_array().map_or(0, Vec::len);
                    (&event.story, event.seq, edits)
                })
                .collect::<Vec<_>>(),
        )
        .unwrap_or_default();
        Ok((key, events))
    }

    pub fn cached_diary(&self, story: &str, person: &str, day: &str, source_key: &str) -> Result<Option<Diary>> {
        let cached = self
            .0
            .query_row(
                "SELECT story,person,story_day,text,source_key FROM diary_cache WHERE story=? AND person=? AND story_day=? AND source_key=?",
                params![story, person, day, source_key],
                |row| {
                    Ok(Diary {
                        story: row.get(0)?,
                        person: row.get(1)?,
                        day: row.get(2)?,
                        text: row.get(3)?,
                        source_key: row.get(4)?,
                    })
                },
            )
            .optional()?;
        if let Some(diary) = cached {
            return Ok(Some(diary));
        }
        Ok(self
            .0
            .query_row(
                "SELECT story,person,story_day,text,source_key FROM diary_cache WHERE person=? AND story_day=? AND source_key=? ORDER BY story LIMIT 1",
                params![person, day, source_key],
                |row| {
                    Ok(Diary {
                        story: row.get(0)?,
                        person: row.get(1)?,
                        day: row.get(2)?,
                        text: row.get(3)?,
                        source_key: row.get(4)?,
                    })
                },
            )
            .optional()?
            .map(|mut diary| {
                diary.story = story.to_owned();
                diary
            }))
    }

    pub fn save_diary(&mut self, story: &str, person: &str, day: &str, source_key: &str, text: &str) -> Result<()> {
        self.0.execute("INSERT INTO diary_cache(story,person,story_day,source_key,text) VALUES(?,?,?,?,?) ON CONFLICT(story,person,story_day) DO UPDATE SET source_key=excluded.source_key,text=excluded.text", params![story,person,day,source_key,text])?;
        Ok(())
    }

    pub fn list_diaries(&self, story: &str, person: &str) -> Result<Vec<Diary>> {
        let mut stmt = self.0.prepare("WITH RECURSIVE lineage(id) AS (SELECT id FROM story WHERE id=? UNION ALL SELECT s.parent FROM story s JOIN lineage l ON s.id=l.id WHERE s.parent IS NOT NULL) SELECT DISTINCT d.story_day FROM diary_cache d JOIN lineage l ON l.id=d.story WHERE d.person=? ORDER BY d.story_day")?;
        let days = stmt
            .query_map(params![story, person], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut diaries = Vec::new();
        for day in days {
            let (key, _) = self.diary_source(story, person, &day)?;
            if let Some(diary) = self.cached_diary(story, person, &day, &key)? {
                diaries.push(diary);
            }
        }
        Ok(diaries)
    }

    fn list_diaries_for_view(&self, story: &str, viewers: &[&str]) -> Result<Vec<Diary>> {
        let Some((first, rest)) = viewers.split_first() else {
            return Ok(Vec::new());
        };
        let mut common = self.list_diaries(story, first)?;
        for viewer in rest {
            let theirs = self.list_diaries(story, viewer)?;
            common.retain(|diary| {
                theirs
                    .iter()
                    .any(|other| other.day == diary.day && other.text == diary.text && other.source_key == diary.source_key)
            });
        }
        Ok(common)
    }
}

fn fts_query(query: &str) -> (Option<String>, Vec<String>) {
    let terms = query
        .split_whitespace()
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .map(|s| s.trim_matches(|c: char| !c.is_alphanumeric()).to_owned())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let long = terms
        .iter()
        .filter(|s| s.chars().count() >= 3)
        .map(|s| format!("\"{}\"", s.replace('"', "")))
        .collect::<Vec<_>>();
    let short = terms.into_iter().filter(|s| s.chars().count() < 3).take(8).collect();
    ((!long.is_empty()).then(|| long.join(" OR ")), short)
}

fn relative_days(days: i64) -> String {
    match days {
        0 => "today".into(),
        1 => "1 day ago".into(),
        n => format!("{n} days ago"),
    }
}

#[cfg(test)]
mod tests {
    use crate::{fixture::store, NewEvent, Result};

    #[test]
    fn korean_recall_supports_short_and_inflected_terms_without_leaking_viewers() -> Result<()> {
        let mut db = store()?;
        db.append(
            "root",
            NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "민지 선물로 빨간 목도리를 사자", &["a"]),
        )?;
        assert_eq!(db.recall("root", &["a"], "선물", 10)?.len(), 1);
        assert_eq!(db.recall("root", &["a"], "목도리", 10)?.len(), 1);
        assert!(db.recall("root", &["b"], "선물", 10)?.is_empty());
        db.append(
            "root",
            NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "Let's buy a red scarf as a gift", &["a"]),
        )?;
        assert_eq!(db.recall("root", &["a"], "scarf", 10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn chapter_boundaries_are_events_and_current_window_keeps_at_least_ten_lines() -> Result<()> {
        let mut db = store()?;
        for i in 1..=20 {
            db.append(
                "root",
                NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", &format!("line {i}"), &["a", "b"]),
            )?;
        }
        db.split_chapter("root", 3, "First", &["a", "b"], "2026-12-01T12:00:00Z")?;
        db.split_chapter("root", 8, "Second", &["a", "b"], "2026-12-01T12:00:00Z")?;
        assert_eq!(db.chapters("root", &["a"])?.len(), 2);
        db.rename_chapter("root", 3, "Renamed", &["a", "b"], "2026-12-01T12:00:00Z")?;
        assert_eq!(db.chapters("root", &["a"])?[0].title, "Renamed");
        let source = db.view("root", &["a"])?;
        let first = source
            .iter()
            .filter(|event| event.kind == "message" && event.seq >= 3 && event.seq < 8)
            .collect::<Vec<_>>();
        let source_key = serde_json::to_string(&first.iter().map(|event| (event.story.as_str(), event.seq, &event.body)).collect::<Vec<_>>()).unwrap();
        db.save_chapter_summary("root", "a", 3, &source_key, "Closed chapter recap")?;
        let block = db.memory_block("root", &["a"], "", 5000)?;
        for n in 11..=20 {
            assert!(block.text.contains(&format!("line {n}")));
        }
        assert!(!block.text.contains("line 7"));
        assert!(block.text.contains("Closed chapter recap"));
        assert!(!block.text.contains("line 3"));
        Ok(())
    }

    #[test]
    fn chapter_summary_cache_reuses_only_matching_source_keys() -> Result<()> {
        let mut db = store()?;
        db.append("root", NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "chapter source", &["a"]))?;
        db.save_chapter_summary("root", "a", 1, "source-v1", "English summary with quote [event seq: 1]")?;
        assert_eq!(
            db.chapter_summary("root", "a", 1, "source-v1")?.as_deref(),
            Some("English summary with quote [event seq: 1]")
        );
        assert!(db.chapter_summary("root", "a", 1, "source-v2")?.is_none());
        Ok(())
    }
}
