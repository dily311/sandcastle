use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[specta(type = specta_typescript::Unknown)]
    pub data: Value,
    #[specta(type = specta_typescript::Unknown)]
    pub raw: Value,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub kind: String,
    pub name: String,
    #[specta(type = specta_typescript::Unknown)]
    pub card: Value,
    #[specta(type = specta_typescript::Unknown)]
    pub meta: Value,
}

impl Store {
    pub fn save_library_item(&mut self, item: &LibraryItem) -> Result<()> {
        self.0.execute(
            "INSERT INTO library(id, kind, name, data, raw, created_at) VALUES (?, ?, ?, ?, ?, ?)",
            params![item.id, item.kind, item.name, item.data, item.raw, item.created_at],
        )?;
        Ok(())
    }

    pub fn library_item_by_raw(&self, kind: &str, raw: &Value) -> Result<Option<LibraryItem>> {
        let raw = serde_json::to_string(raw).expect("JSON serialization cannot fail");
        Ok(self
            .0
            .query_row(
                "SELECT id, kind, name, data, raw, created_at FROM library WHERE kind = ? AND raw = ? LIMIT 1",
                params![kind, raw],
                read_library_item,
            )
            .optional()?)
    }

    pub fn list_library(&self, kind: Option<&str>) -> Result<Vec<LibraryItem>> {
        let mut stmt = self
            .0
            .prepare("SELECT id, kind, name, data, raw, created_at FROM library WHERE (? IS NULL OR kind = ?) ORDER BY name, id")?;
        let items = stmt.query_map(params![kind, kind], read_library_item)?.collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }

    pub fn update_library_item(&mut self, item: &LibraryItem) -> Result<bool> {
        let changed = self.0.execute(
            "UPDATE library SET kind=?, name=?, data=?, raw=? WHERE id=?",
            params![item.kind, item.name, item.data, item.raw, item.id],
        )?;
        Ok(changed != 0)
    }

    pub fn library_item(&self, id: &str) -> Result<Option<LibraryItem>> {
        Ok(self
            .0
            .query_row(
                "SELECT id, kind, name, data, raw, created_at FROM library WHERE id = ?",
                [id],
                read_library_item,
            )
            .optional()?)
    }

    pub fn preset_story_count(&self, id: &str) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT count(*) FROM story WHERE json_extract(meta, '$.preset') = ?", [id], |row| row.get(0))?)
    }

    pub fn delete_library_item(&mut self, id: &str) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM library WHERE id=?", [id])? != 0)
    }

    pub fn save_person_card(&mut self, id: &str, name: &str, card: &Value, meta: &Value) -> Result<()> {
        self.0.execute(
            "INSERT INTO person(id, kind, name, card, meta) VALUES (?, 'character', ?, ?, ?)",
            params![id, name, card, meta],
        )?;
        Ok(())
    }

    pub fn person_by_hash(&self, hash: &str) -> Result<Option<Person>> {
        Ok(self
            .0
            .query_row(
                "SELECT id, kind, name, card, meta FROM person WHERE kind='character' AND json_extract(meta, '$.contentHash') = ? AND coalesce(json_extract(meta, '$.deleted'), 0) = 0 LIMIT 1",
                [hash],
                read_person,
            )
            .optional()?)
    }

    pub fn list_people(&self) -> Result<Vec<Person>> {
        let mut stmt = self
            .0
            .prepare("SELECT id, kind, name, card, meta FROM person WHERE coalesce(json_extract(meta, '$.deleted'), 0) = 0 ORDER BY name, id")?;
        let people = stmt.query_map([], read_person)?.collect::<rusqlite::Result<_>>()?;
        Ok(people)
    }

    pub fn person(&self, id: &str) -> Result<Option<Person>> {
        Ok(self
            .0
            .query_row("SELECT id, kind, name, card, meta FROM person WHERE id=?", [id], read_person)
            .optional()?)
    }

    pub fn upsert_person(&mut self, person: &Person) -> Result<()> {
        Self::write_person(&self.0, person)
    }

    pub fn save_cast(&mut self, members: &[Person], books: &[LibraryItem], story: Option<&str>) -> Result<()> {
        let tx = self.0.transaction()?;
        for member in members {
            Self::write_person(&tx, member)?;
            if let Some(story) = story {
                tx.execute(
                    "UPDATE story SET meta=json_insert(meta,'$.people[#]',?1) WHERE id=?2
                    AND NOT EXISTS(SELECT 1 FROM json_each(story.meta,'$.people') WHERE value=?1)",
                    params![member.id, story],
                )?;
            }
        }
        for book in books {
            tx.execute("UPDATE library SET data=? WHERE id=? AND kind='lorebook'", params![book.data, book.id])?;
        }
        tx.commit()?;
        Ok(())
    }

    fn write_person(conn: &rusqlite::Connection, person: &Person) -> Result<()> {
        conn.execute(
            "INSERT INTO person(id, kind, name, card, meta) VALUES(?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, name=excluded.name,
               card=excluded.card, meta=excluded.meta",
            params![person.id, person.kind, person.name, person.card, person.meta],
        )?;
        Ok(())
    }

    pub fn media_in_use(&self, path: &str) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM person WHERE json_extract(meta, '$.avatar')=?1
             OR json_extract(meta, '$.cover')=?1
             OR EXISTS(SELECT 1 FROM json_each(person.meta, '$.profileImages') WHERE value=?1))",
            [path],
            |row| row.get(0),
        )?)
    }

    pub fn person_references(&self, id: &str) -> Result<bool> {
        let event = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM person WHERE kind='cast' AND json_extract(meta, '$.host')=?1)
             OR EXISTS(SELECT 1 FROM event WHERE actor=?1)
             OR EXISTS(SELECT 1 FROM event_audience WHERE person=?1)
             OR EXISTS(SELECT 1 FROM story WHERE json_extract(meta, '$.persona')=?1
                 OR EXISTS(SELECT 1 FROM json_each(story.meta, '$.people') WHERE value=?1))",
            [id],
            |row| row.get::<_, bool>(0),
        )?;
        Ok(event)
    }

    /// 이야기에 나온 사람을 지울 때: 사건은 남기고 사람(과 그 출연진)을 목록에서 빼며, 그 사람이 나온 이야기도 숨긴다.
    /// 돌려주는 값은 숨긴 이야기 수
    pub fn retire_person(&mut self, id: &str) -> Result<usize> {
        let tx = self.0.transaction()?;
        tx.execute(
            "UPDATE person SET meta = json_set(meta, '$.deleted', json('true'))
             WHERE id = ?1 OR (kind = 'cast' AND json_extract(meta, '$.host') = ?1)",
            [id],
        )?;
        let hidden = tx.execute(
            "UPDATE story SET deleted = 1 WHERE deleted = 0 AND (json_extract(meta, '$.persona') = ?1
             OR EXISTS(SELECT 1 FROM json_each(story.meta, '$.people') WHERE value = ?1))",
            [id],
        )?;
        tx.commit()?;
        Ok(hidden)
    }

    pub fn delete_person(&mut self, id: &str) -> Result<bool> {
        if self.person_references(id)? {
            return Err(crate::Error::PersonReferenced(id.to_owned()));
        }
        Ok(self.0.execute("DELETE FROM person WHERE id=?", [id])? != 0)
    }

    pub fn person_message_count(&self, id: &str) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT COUNT(*) FROM event e JOIN story s ON e.story=s.id WHERE actor=? AND e.kind='message' AND e.deleted=0 AND s.deleted=0",
            [id],
            |row| row.get(0),
        )?)
    }

    pub fn person_story_count(&self, id: &str) -> Result<i64> {
        Ok(self.0.query_row(
            "SELECT COUNT(*) FROM story WHERE deleted=0 AND (json_extract(meta, '$.persona')=?
             OR EXISTS (SELECT 1 FROM json_each(story.meta, '$.people') WHERE value=?))",
            rusqlite::params![id, id],
            |row| row.get(0),
        )?)
    }
}

fn read_library_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryItem> {
    Ok(LibraryItem {
        id: row.get(0)?,
        kind: row.get(1)?,
        name: row.get(2)?,
        data: row.get(3)?,
        raw: row.get(4)?,
        created_at: row.get(5)?,
    })
}

fn read_person(row: &rusqlite::Row<'_>) -> rusqlite::Result<Person> {
    Ok(Person {
        id: row.get(0)?,
        kind: row.get(1)?,
        name: row.get(2)?,
        card: row.get(3)?,
        meta: row.get(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClockDriver, ImageAsset, NewEvent};
    use serde_json::json;

    #[test]
    fn a_retired_character_is_hidden_and_its_card_can_be_imported_again() -> Result<()> {
        let mut db = Store::in_memory()?;
        db.upsert_person(&Person {
            id: "c".into(),
            kind: "character".into(),
            name: "C".into(),
            card: json!({}),
            meta: json!({"contentHash": "h1"}),
        })?;
        assert!(db.person_by_hash("h1")?.is_some());
        db.retire_person("c")?;
        assert!(db.person_by_hash("h1")?.is_none(), "지운 카드를 다시 가져오면 새로 만든다");
        assert!(db.list_people()?.is_empty());
        assert!(db.person("c")?.is_some());
        Ok(())
    }

    #[test]
    fn person_crud_and_references_are_safe() -> Result<()> {
        let mut db = Store::in_memory()?;
        let person = Person {
            id: "p".into(),
            kind: "persona".into(),
            name: "P".into(),
            card: json!({"description":"one"}),
            meta: json!({}),
        };
        db.upsert_person(&person)?;
        assert_eq!(db.person("p")?.unwrap().name, "P");
        assert!(db.delete_person("p")?);

        db.upsert_person(&person)?;
        db.create_story("s", "Story", ClockDriver::Manual, "2026-12-01T12:00:00Z")?;
        db.append("s", NewEvent::new("2026-12-01T12:00:00Z", "scene", "message", "hello", &["p"]))?;
        let error = db.delete_person("p").unwrap_err();
        assert!(error.to_string().contains("referenced"));
        assert!(db.person("p")?.is_some());
        Ok(())
    }

    #[test]
    fn settings_and_image_metadata_round_trip() -> Result<()> {
        let mut db = Store::in_memory()?;
        db.set_app_setting(&json!({"app":{"language":"ko"}}))?;
        assert_eq!(db.app_setting()?.unwrap()["app"]["language"], "ko");
        db.upsert_image_asset(&ImageAsset {
            path: "images/gallery/a.png".into(),
            name: Some("A".into()),
            tags: vec!["hero".into()],
            source: "upload".into(),
            created_at: 1,
        })?;
        assert_eq!(db.image_asset("images/gallery/a.png")?.unwrap().tags, vec!["hero"]);
        db.delete_image_asset("images/gallery/a.png")?;
        assert!(db.image_asset("images/gallery/a.png")?.is_none());
        Ok(())
    }
}
