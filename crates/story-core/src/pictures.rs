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

/// Whether anything kept here names the picture: people, stories and their entries, library items,
/// also those in the trash.
pub fn blob_in_use(tx: &Transaction<'_>, sha: &str) -> Result<bool> {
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
