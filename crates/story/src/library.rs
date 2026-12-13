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
                "SELECT id, kind, name, card, meta FROM person WHERE json_extract(meta, '$.contentHash') = ? LIMIT 1",
                [hash],
                read_person,
            )
            .optional()?)
    }

    pub fn list_people(&self) -> Result<Vec<Person>> {
        let mut stmt = self.0.prepare("SELECT id, kind, name, card, meta FROM person ORDER BY name, id")?;
        let people = stmt.query_map([], read_person)?.collect::<rusqlite::Result<_>>()?;
        Ok(people)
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
