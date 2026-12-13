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
                .find(|event| event.story == id && !event.deleted)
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

    pub fn story_events(&self, story: &str, persona: &str) -> Result<Vec<Event>> {
        self.view(story, &[persona])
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
