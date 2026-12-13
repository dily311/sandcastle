use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{Result, Store};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImageAsset {
    pub path: String,
    pub name: Option<String>,
    pub tags: Vec<String>,
    pub source: String,
    pub created_at: i64,
}

impl Store {
    pub fn image_asset(&self, path: &str) -> Result<Option<ImageAsset>> {
        Ok(self
            .0
            .query_row(
                "SELECT path,name,tags,source,created_at FROM image_asset WHERE path=?",
                [path],
                read_image_asset,
            )
            .optional()?)
    }

    pub fn upsert_image_asset(&mut self, asset: &ImageAsset) -> Result<()> {
        let tags = serde_json::to_string(&asset.tags).expect("tags serialize");
        self.0.execute(
            "INSERT INTO image_asset(path,name,tags,source,created_at) VALUES(?,?,?,?,?)
             ON CONFLICT(path) DO UPDATE SET name=excluded.name,tags=excluded.tags,
               source=excluded.source",
            params![asset.path, asset.name, tags, asset.source, asset.created_at],
        )?;
        Ok(())
    }

    pub fn delete_image_asset(&mut self, path: &str) -> Result<()> {
        self.0.execute("DELETE FROM image_asset WHERE path=?", [path])?;
        Ok(())
    }
}

fn read_image_asset(row: &rusqlite::Row<'_>) -> rusqlite::Result<ImageAsset> {
    let tags: String = row.get(2)?;
    Ok(ImageAsset {
        path: row.get(0)?,
        name: row.get(1)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        source: row.get(3)?,
        created_at: row.get(4)?,
    })
}
