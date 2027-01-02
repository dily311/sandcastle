//! Deleting a picture for good.
use crate::*;
use rusqlite::Transaction;
use std::collections::BTreeSet;

pub const DELETED_BLOBS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 21,
    name: "0021_deleted_blobs_v1",
    sql: include_str!("../0021_deleted_blobs_v1.sql"),
};

fn table_exists(tx: &Transaction<'_>, name: &str) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?")?
        .exists([name])?)
}

fn hashes(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !matches!(c, '0'..='9' | 'a'..='f'))
        .filter(|s| s.len() == 64)
}

pub fn extract_blob_hashes(json_texts: &[&str]) -> BTreeSet<String> {
    fn collect(value: &serde_json::Value, out: &mut BTreeSet<String>) {
        use serde_json::Value;
        match value {
            Value::String(text) => out.extend(hashes(text).map(str::to_owned)),
            Value::Array(values) => values.iter().for_each(|v| collect(v, out)),
            Value::Object(values) => values.values().for_each(|v| collect(v, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    for text in json_texts {
        if let Ok(value) = serde_json::from_str(text) {
            collect(&value, &mut out);
        }
    }
    out
}

/// Read each live document at most once, even for a large collection of trashed portraits.
pub fn trashed_picture_hashes(tx: &Transaction<'_>) -> Result<BTreeSet<String>> {
    let mut candidates = BTreeSet::new();
    if !table_exists(tx, "person")? {
        return Ok(candidates);
    }
    let mut people = tx.prepare("SELECT card_json,meta_json FROM person WHERE deleted_at IS NOT NULL AND name <> '[Purged]'")?;
    let mut rows = people.query([])?;
    while let Some(row) = rows.next()? {
        candidates.extend(extract_blob_hashes(&[
            &row.get::<_, String>(0)?,
            &row.get::<_, String>(1)?,
        ]));
    }
    for sql in [
        "SELECT card_json,meta_json FROM person WHERE deleted_at IS NULL",
        "SELECT data_json,raw_json FROM library_items WHERE deleted_at IS NULL AND purged=0",
        "SELECT meta_json FROM story WHERE deleted_at IS NULL AND purged=0",
        "SELECT meta_json FROM held_drafts",
        "SELECT body,meta_json FROM event WHERE deleted=0 AND purged=0",
        "SELECT body FROM event_swipes",
    ] {
        if candidates.is_empty() {
            return Ok(candidates);
        }
        let mut stmt = tx.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            for col in 0..row.as_ref().column_count() {
                if let rusqlite::types::ValueRef::Text(bytes) = row.get_ref(col)? {
                    if bytes.len() < 64 {
                        continue;
                    }
                    for hash in hashes(&String::from_utf8_lossy(bytes)) {
                        candidates.remove(hash);
                    }
                }
            }
            if candidates.is_empty() {
                return Ok(candidates);
            }
        }
    }
    if !candidates.is_empty() && table_exists(tx, "pending_image_results")? {
        let mut stmt = tx.prepare(
            "SELECT blob_sha256 FROM pending_image_results WHERE blob_sha256 IS NOT NULL",
        )?;
        for hash in stmt.query_map([], |r| r.get::<_, String>(0))? {
            candidates.remove(&hash?);
        }
    }
    Ok(candidates)
}

/// Whether anything kept here names the picture: people, stories and their entries, library items,
/// also those in the trash.
pub fn blob_in_use(tx: &Transaction<'_>, sha: &str) -> Result<bool> {
    if table_exists(tx, "pending_image_results")?
        && tx
            .prepare_cached("SELECT 1 FROM pending_image_results WHERE blob_sha256=?")?
            .exists([sha])?
    {
        return Ok(true);
    }
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM person WHERE instr(card_json,?1) OR instr(meta_json,?1)
             UNION ALL SELECT 1 FROM library_items WHERE purged=0 AND (instr(data_json,?1) OR instr(raw_json,?1))
             UNION ALL SELECT 1 FROM story WHERE purged=0 AND instr(meta_json,?1)
             UNION ALL SELECT 1 FROM held_drafts WHERE instr(meta_json,?1)
             UNION ALL SELECT 1 FROM event WHERE purged=0 AND (instr(meta_json,?1) OR instr(body,?1))
             UNION ALL SELECT 1 FROM event_swipes WHERE instr(body,?1)
             LIMIT 1",
        )?
        .exists([sha])?)
}

/// Forgets a picture that nothing uses. The file itself is removed by the caller afterwards.
pub fn delete_blob(tx: &Transaction<'_>, sha: &str) -> Result<()> {
    if blob_in_use(tx, sha)? {
        return Err(StoryCoreError::Domain("BLOB_IN_USE"));
    }
    if tx.execute("DELETE FROM sync_blobs WHERE sha256=?", [sha])? == 0 {
        return Err(StoryCoreError::Domain("BLOB_NOT_FOUND"));
    }
    tx.execute("DELETE FROM blob_visibility WHERE sha256=?", [sha])?;
    tx.execute(
        "INSERT OR REPLACE INTO deleted_blobs(sha256,deleted_at) VALUES(?,?)",
        (sha, now_ms()),
    )?;
    Ok(())
}

/// What was deleted here and not stored again since.
pub fn deleted_blobs(tx: &Transaction<'_>) -> Result<BTreeSet<String>> {
    let mut stmt = tx.prepare(
        "SELECT sha256 FROM deleted_blobs WHERE sha256 NOT IN (SELECT sha256 FROM sync_blobs)",
    )?;
    let found = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}
