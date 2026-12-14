use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{clock, Event, Result, Store};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryInfo {
    pub id: String,
    pub title: String,
    pub pinned: bool,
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

impl StoryInfo {
    fn needs_persona(&self) -> bool {
        self.persona.is_none() && !self.people.is_empty()
    }

    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let meta: Value = row.get(2)?;
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            pinned: row.get(3)?,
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
    }
}

impl Store {
    pub fn story_clock(&self, story: &str, now_real: &str) -> Result<Option<String>> {
        match self.effective_clock(story, now_real) {
            Ok(c) => Ok(Some(c.at)),
            Err(crate::Error::MissingStory) => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn list_branches(&self, story: &str) -> Result<Branch> {
        let mut stmt = self
            .0
            .prepare("SELECT id,parent,fork_seq FROM story WHERE deleted=0 AND purged=0 ORDER BY rowid")?;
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
            .filter(|parent| rows.iter().any(|(id, _, _)| id == parent))
            .unwrap_or(story);
        build(self, &rows, root, None)
    }
    pub fn list_stories(&self) -> Result<Vec<StoryInfo>> {
        let mut stmt = self
            .0
            .prepare("SELECT id,title,meta,pinned FROM story WHERE deleted=0 AND purged=0 ORDER BY pinned DESC,rowid DESC")?;
        let rows = stmt.query_map([], StoryInfo::read)?;
        let mut stories = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        if stories.iter().any(StoryInfo::needs_persona) {
            let default = self.default_persona()?;
            for story in stories.iter_mut().filter(|s| s.needs_persona()) {
                story.persona.clone_from(&default);
            }
        }
        Ok(stories)
    }

    pub fn story_info(&self, id: &str) -> Result<Option<StoryInfo>> {
        let mut info = self
            .0
            .query_row(
                "SELECT id,title,meta,pinned FROM story WHERE id=? AND deleted=0 AND purged=0",
                [id],
                StoryInfo::read,
            )
            .optional()?;
        if let Some(story) = info.as_mut().filter(|s| s.needs_persona()) {
            story.persona = self.default_persona()?;
        }
        Ok(info)
    }

    pub fn rename_story(&mut self, id: &str, title: &str) -> Result<()> {
        if title.trim().is_empty() {
            return Err(crate::Error::EmptyTitle);
        }
        if self
            .0
            .execute("UPDATE story SET title=? WHERE id=? AND deleted=0 AND purged=0", [title.trim(), id])?
            == 0
        {
            return Err(crate::Error::MissingStory);
        }
        Ok(())
    }

    pub fn pin_story(&mut self, id: &str, pinned: bool) -> Result<()> {
        if self
            .0
            .execute("UPDATE story SET pinned=? WHERE id=? AND deleted=0 AND purged=0", params![pinned, id])?
            == 0
        {
            return Err(crate::Error::MissingStory);
        }
        Ok(())
    }

    pub fn delete_story(&mut self, id: &str) -> Result<()> {
        self.trash_story(id)?;
        Ok(())
    }

    pub fn create_scene_story(&mut self, story: &StoryInfo, at: &str) -> Result<()> {
        let mut initial = story.clone();
        if initial.needs_persona() {
            initial.persona = self.default_persona()?;
        }
        let greetings = self.greetings(&initial, at)?;
        let meta = json!({"persona": story.persona, "people": story.people, "preset": story.preset, "profile": story.profile});
        let (driver, _, _) = clock::app_time_defaults(&self.0);
        let tx = self.0.transaction()?;
        tx.execute(
            "INSERT INTO story(id,title,clock_mode,clock_driver,clock_at,clock_anchor_real_at,meta,pinned) VALUES (?,?,?,?,?,?,?,?)",
            params![story.id, story.title, driver.compat_mode(), driver.as_str(), at, at, meta, story.pinned],
        )?;
        if let Some(first) = greetings.first() {
            let audience = initial.persona.iter().chain(&story.people).map(String::as_str).collect::<Vec<_>>();
            let mut event = crate::NewEvent::new(at, "scene", "message", first, &audience).actor(&story.people[0]);
            event.meta = json!({"candidates":greetings,"chosen":0});
            Self::insert_event(&tx, &story.id, event, false)?;
        }
        tx.commit()?;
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
             WHERE {} AND e.kind='presence' AND e.channel='scene' AND e.deleted=0
             ORDER BY e.seq DESC LIMIT 1",
            crate::read::LINE,
            crate::read::WINS,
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
        self.bump_cache_epoch(story, "presence_changed")?;
        Ok(())
    }

    pub fn event_audience(&self, story: &str, seq: i64) -> Result<Vec<String>> {
        let sql = format!(
            "{} SELECT a.person
                FROM line l
                JOIN event e ON e.story = l.id AND e.seq = ?2 AND e.seq <= l.upto
                JOIN event_audience a ON a.story = e.story AND a.seq = e.seq
                WHERE {}",
            crate::read::LINE,
            crate::read::WINS,
        );
        let mut stmt = self.0.prepare(&sql)?;
        let rows = stmt.query_map(params![story, seq], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn story_events(&self, story: &str, persona: &str) -> Result<Vec<Event>> {
        let mut events = self.events(story, Some(&[persona]), None, true)?;
        events.retain(|event| event.kind != "presence" && event.kind != "thread");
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
    fn story_actions_preserve_events_and_do_not_hide_children() -> Result<()> {
        let mut db = store()?;
        db.append("root", crate::fixture::message("keep", &["a"]))?;
        db.append("root", crate::fixture::message("extra", &["b"]).actor("b"))?;
        assert_eq!(db.person_message_count("b")?, 1);
        let child = db.fork("root", 1, NOW)?;
        db.rename_story("root", "Renamed")?;
        db.pin_story("root", true)?;
        let first = &db.list_stories()?[0];
        assert_eq!(first.title, "Renamed");
        assert!(first.pinned);
        db.pin_story("root", false)?;
        assert_eq!(db.list_stories()?[0].id, child);
        assert!(db.rename_story("root", "  ").is_err());
        db.delete_story("root")?;
        assert!(db.story_info("root")?.is_none());
        assert!(db.story_events("root", "a")?.is_empty());
        assert_eq!(db.list_branches(&child)?.id, child);
        assert!(db.list_branches("root").is_err());
        assert_eq!(db.list_stories()?.len(), 1);
        assert_eq!(db.line(&child)?[0].body, "keep");
        assert_eq!(db.line("root")?.len(), 2);
        assert_eq!(db.person_message_count("b")?, 0);
        assert!(db.pin_story("root", true).is_err());
        Ok(())
    }

    #[test]
    fn imported_greetings_skip_blanks_and_preserve_unknown_macros() -> Result<()> {
        let mut db = store()?;
        db.set_app_setting(&json!({"globalVariables":{"score":3}}))?;
        db.save_person_card("host","Bot",&json!({
            "first_message":"  ",
            "variables":{"caseSensitive":"Cafe"},
            "alternate_first_message":[
                "{{phone_date}} {{phone_time}} {{phone_datetime}} {{getvar::unknown}}{{noop}}{{trim}}{{unknown}}",
                "{{getVar::caseSensitive}} {{getGlobalVar::score}} {{img_keys}}{{multi_char}}{{vars}}{{img_inprompt}}{{auto_image}}{{phone_link}}{{sns_rules}}{{sns_accounts}}"
            ]
        }),&json!({"characterImages":[{"key":"photo"},{"key":"disabled","enabled":false}]}))?;
        let mut info = StoryInfo {
            id: "book".into(),
            title: "Book".into(),
            persona: Some("a".into()),
            people: vec!["host".into(), "missing".into()],
            preset: None,
            profile: None,
            pinned: false,
        };
        assert!(db.create_scene_story(&info, NOW).is_err());
        assert!(db.story_info("book")?.is_none());
        info.people.pop();
        db.create_scene_story(&info, NOW)?;
        let local = crate::clock::parse(NOW)?.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string();
        assert_eq!(db.line("book")?[0].body, format!("{local} {local} {{{{unknown}}}}"));
        db.choose_candidate("book", 1, 1)?;
        assert_eq!(db.line("book")?[0].body, "Cafe 3 photo");
        Ok(())
    }

    #[test]
    fn presence_follows_the_branch_and_only_changes_on_explicit_selection() -> Result<()> {
        let mut db = store()?;
        db.add_person("yuna", "cast", "Yuna")?;
        db.add_person("minji", "cast", "Minji")?;
        db.create_scene_story(
            &StoryInfo {
                pinned: false,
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
        let child = db.fork("s", seq, NOW)?;
        assert_eq!(db.get_presence(&child)?, ["b", "yuna"]);
        assert_eq!(db.get_presence("s")?, ["b", "minji"]);
        Ok(())
    }
}
