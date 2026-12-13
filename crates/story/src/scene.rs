use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{ClockMode, Event, Result, Store};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryInfo {
    pub id: String,
    pub title: String,
    pub persona: Option<String>,
    pub people: Vec<String>,
    pub preset: Option<String>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub id: String,
    pub fork_seq: Option<String>,
    pub preview: Option<String>,
    pub children: Vec<Branch>,
}

impl Store {
    pub fn story_clock(&self, story: &str) -> Result<Option<String>> {
        Ok(self
            .0
            .query_row("SELECT clock_at FROM story WHERE id=?", [story], |row| row.get(0))
            .optional()?)
    }

    pub fn list_branches(&self, story: &str) -> Result<Branch> {
        let mut stmt = self.0.prepare("SELECT id,parent,fork_seq FROM story ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<i64>>(2)?))
        })?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        fn build(store: &Store, rows: &[(String, Option<String>, Option<i64>)], id: &str, fork_seq: Option<i64>) -> Result<Branch> {
            let line = store.line(id)?;
            let preview = line
                .iter()
                .find(|event| event.story == id && !event.deleted && event.kind != "presence")
                .map(|event| event.body.chars().take(120).collect());
            let children = rows
                .iter()
                .filter(|(_, parent, _)| parent.as_deref() == Some(id))
                .map(|(child, _, seq)| build(store, rows, child, *seq))
                .collect::<Result<Vec<_>>>()?;
            Ok(Branch {
                id: id.to_owned(),
                fork_seq: fork_seq.map(|seq| seq.to_string()),
                preview,
                children,
            })
        }
        if !rows.iter().any(|(id, _, _)| id == story) {
            return Err(crate::Error::MissingEvent);
        }
        let root = rows
            .iter()
            .find(|(id, _, _)| id == story)
            .and_then(|(_, parent, _)| parent.as_deref())
            .unwrap_or(story);
        build(self, &rows, root, None)
    }
    pub fn list_stories(&self) -> Result<Vec<StoryInfo>> {
        let mut stmt = self.0.prepare("SELECT id,title,meta FROM story ORDER BY rowid DESC")?;
        let rows = stmt.query_map([], |row| {
            let meta: Value = row.get(2)?;
            Ok(StoryInfo {
                id: row.get(0)?,
                title: row.get(1)?,
                persona: meta["persona"].as_str().map(str::to_owned),
                people: meta["people"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                preset: meta["preset"].as_str().map(str::to_owned),
                profile: meta["profile"].as_str().map(str::to_owned),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn story_info(&self, id: &str) -> Result<Option<StoryInfo>> {
        Ok(self
            .0
            .query_row("SELECT id,title,meta FROM story WHERE id=?", [id], |row| {
                let meta: Value = row.get(2)?;
                Ok(StoryInfo {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    persona: meta["persona"].as_str().map(str::to_owned),
                    people: meta["people"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                    preset: meta["preset"].as_str().map(str::to_owned),
                    profile: meta["profile"].as_str().map(str::to_owned),
                })
            })
            .optional()?)
    }

    pub fn create_scene_story(&mut self, story: &StoryInfo, at: &str) -> Result<()> {
        let meta = json!({"persona": story.persona, "people": story.people, "preset": story.preset, "profile": story.profile});
        self.0.execute(
            "INSERT INTO story(id,title,clock_mode,clock_at,meta) VALUES (?,?,?, ?, ?)",
            params![story.id, story.title, ClockMode::Real.as_str(), at, meta],
        )?;
        Ok(())
    }

    pub fn get_presence(&self, story: &str) -> Result<Vec<String>> {
        let info = self.story_info(story)?.ok_or(crate::Error::InvalidPresence)?;
        self.scene_people(&info)
    }

    pub fn scene_people(&self, info: &StoryInfo) -> Result<Vec<String>> {
        let sql = format!(
            "{}
             SELECT e.meta FROM line l JOIN event e ON e.story=l.id AND e.seq<=l.upto
             WHERE e.kind='presence' AND e.channel='scene' AND e.deleted=0
             ORDER BY e.seq DESC LIMIT 1",
            crate::read::LINE
        );
        let last: Option<Value> = self.0.query_row(&sql, [&info.id], |row| row.get(0)).optional()?;
        match last {
            Some(meta) => serde_json::from_value(meta["people"].clone()).map_err(|_| crate::Error::InvalidPresence),
            None => Ok(info.people.clone()),
        }
    }

    pub fn set_presence(&mut self, story: &str, people: &[String], at: &str) -> Result<()> {
        let info = self.story_info(story)?.ok_or(crate::Error::InvalidPresence)?;
        let persona = info.persona.as_deref().ok_or(crate::Error::InvalidPresence)?;
        let host = info.people.first().ok_or(crate::Error::InvalidPresence)?;
        if people.iter().any(|id| id != persona && !info.people.contains(id)) {
            return Err(crate::Error::InvalidPresence);
        }
        let present: Vec<_> = info.people.iter().filter(|id| *id == host || people.contains(id)).cloned().collect();
        let previous = self.scene_people(&info)?;
        if previous == present {
            return Ok(());
        }
        let mut audience: Vec<_> = info
            .people
            .iter()
            .filter(|id| previous.contains(id) || present.contains(id))
            .map(String::as_str)
            .collect();
        audience.push(persona);
        let body = json!(present).to_string();
        let mut event = crate::NewEvent::new(at, "scene", "presence", &body, &audience).actor(persona);
        event.meta = json!({"people": present});
        self.append(story, event)?;
        Ok(())
    }

    pub fn event_audience(&self, story: &str, seq: i64) -> Result<Vec<String>> {
        let sql = format!(
            "{} SELECT a.person FROM line l JOIN event_audience a ON a.story=l.id AND a.seq<=l.upto WHERE a.seq=?2",
            crate::read::LINE
        );
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map(params![story, seq], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn story_events(&self, story: &str, persona: &str) -> Result<Vec<Event>> {
        let mut events = self.view(story, &[persona])?;
        events.retain(|event| event.kind != "presence");
        Ok(events)
    }

    pub fn append_user_message(&mut self, story: &str, persona: &str, people: &[String], body: &str, at: &str) -> Result<i64> {
        let mut audience: Vec<&str> = people.iter().map(String::as_str).collect();
        if !audience.contains(&persona) {
            audience.push(persona);
        }
        self.append(
            story,
            crate::NewEvent {
                real_at: at,
                at: None,
                channel: "scene",
                kind: "message",
                actor: Some(persona),
                place: None,
                body,
                meta: json!({}),
                audience: &audience,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{store, NOW};

    #[test]
    fn presence_follows_the_branch_and_only_changes_on_explicit_selection() -> Result<()> {
        let mut db = store()?;
        db.add_person("yuna", "cast", "Yuna")?;
        db.add_person("minji", "cast", "Minji")?;
        db.create_scene_story(
            &StoryInfo {
                id: "s".into(),
                title: "Bookstore".into(),
                persona: Some("a".into()),
                people: vec!["b".into(), "yuna".into(), "minji".into()],
                preset: None,
                profile: None,
            },
            NOW,
        )?;
        assert_eq!(db.get_presence("s")?, ["b", "yuna", "minji"]);
        db.set_presence("s", &["yuna".into()], NOW)?;
        db.set_presence("s", &["yuna".into(), "b".into()], NOW)?;
        assert!(db.set_presence("s", &["unknown".into()], NOW).is_err());
        let events = db.view("s", &["a", "b", "yuna", "minji"])?;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "presence");
        assert!(db.story_events("s", "a")?.is_empty());
        assert_eq!(events[0].meta["people"], json!(["b", "yuna"]));
        let present = db.get_presence("s")?;
        let seq = db.append_user_message("s", "a", &present, "Help me pick Minji's gift", NOW)?;
        assert_eq!(db.get_presence("s")?, ["b", "yuna"]);
        assert_eq!(db.view("s", &["minji"])?.len(), 1);
        assert!(db.diary_source("s", "minji", "2026-12-01")?.1.is_empty());
        assert!(db.recall("s", &["minji"], "yuna", 5)?.is_empty());
        assert!(!db.event_audience("s", seq)?.contains(&"minji".to_string()));
        db.set_presence("s", &["minji".into()], NOW)?;
        let child = db.fork("s", seq)?;
        assert_eq!(db.get_presence(&child)?, ["b", "yuna"]);
        assert_eq!(db.get_presence("s")?, ["b", "minji"]);
        Ok(())
    }
}
