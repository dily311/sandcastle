//! Portable SCBK archives. The only operations touching the live database take
//! an actor transaction. File I/O, KDF, authentication and schema validation
//! happen before the restore caller acquires the maintenance gate.
use crate::{blobs, crypto, fs_confined, merge as sync, sha, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{
    params, params_from_iter,
    types::{Value as SqlValue, ValueRef},
    Connection, Transaction,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};
use story_core::StoryCoreError;

mod memory;
mod restore;
pub use restore::{merge, replace, Restored};
#[cfg(test)]
mod tests;

const BAD: StoryCoreError = StoryCoreError::Domain("BACKUP_INVALID");
const NEED_PASS: StoryCoreError = StoryCoreError::Domain("BACKUP_PASSPHRASE_REQUIRED");
pub const MAX_BACKUP_FILE_BYTES: usize = 128 * 1024 * 1024;

// Fixed FK order. No table or column identifier from the archive reaches SQL.
const TABLES: &[&str] = &[
    "provider_profiles",
    "budget_policy",
    "person",
    "library_items",
    "story",
    "story_cast",
    "story_library_links",
    "story_lorebooks",
    "story_era_settings",
    "threads",
    "story_threads",
    "thread_prefs",
    "thread_read_states",
    "character_routines",
    "proactive_policies",
    "event",
    "event_audience",
    "event_swipes",
    "thread_events",
    "read_annotations",
    "read_progress",
    "short_term_notes",
    "episodes",
    "world_facts",
    "character_beliefs",
    "character_memories",
    "arcs",
    "arc_blocks",
    "arc_version_sources",
    "arc_block_memberships",
    "short_term_note_witnesses",
    "episode_witnesses",
    "world_fact_witnesses",
    "arc_block_witnesses",
    "short_term_note_sources",
    "memory_sources",
    "memory_edges",
    "memory_version_edges",
    "memory_auto_origins",
    "memory_invalidations",
    "memory_generation_usages",
    "memory_extraction_spans",
    "memory_extraction_span_events",
    "memory_extraction_span_invalidations",
    "memory_extraction_watermarks",
    "event_version_ancestry",
    "sync_request_routes",
    "sync_entity_provenance",
    "sync_branch_routes",
    "sync_merge_records",
    "sync_blobs",
];

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupArchiveManifestV1 {
    pub format_version: u32,
    pub schema_version: u32,
    pub database_id: String,
    pub source_restore_generation: u64,
    pub device_id: String,
    pub source_revision: i64,
    pub encrypted: bool,
    pub kdf: Option<String>,
    pub kdf_memory_kib: Option<u32>,
    pub kdf_iterations: Option<u32>,
    pub kdf_parallelism: Option<u32>,
    pub kdf_salt_b64: Option<String>,
    pub key_fingerprint: Option<String>,
    pub payload_sha256: String,
    pub people_count: u32,
    pub stories_count: u32,
    pub events_count: u32,
    pub library_items_count: u32,
    pub memory_items_count: u32,
    pub blobs_count: u32,
    pub exported_at_ms: i64,
}

impl BackupArchiveManifestV1 {
    fn check_counts(&self, db: &Connection) -> Result<()> {
        for (table, expected) in [
            ("person", self.people_count),
            ("story", self.stories_count),
            ("event", self.events_count),
            ("library_items", self.library_items_count),
            ("memory_versions", self.memory_items_count),
            ("sync_blobs", self.blobs_count),
            ("budget_policy", 1),
        ] {
            if expected > 100_000 || count(db, table)? != expected {
                return Err(BAD);
            }
        }
        Ok(())
    }
    fn open(&self, pass: Option<&str>, aad: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
        if self.format_version != 1
            || !(1..=8).contains(&self.schema_version)
            || self.database_id.trim().is_empty()
            || self.device_id.trim().is_empty()
            || self.source_restore_generation == 0
            || self.source_restore_generation > i64::MAX as u64
            || self.source_revision < 0
            || self.source_revision == i64::MAX
        {
            return Err(BAD);
        }
        let bytes = match (
            self.encrypted,
            self.kdf.as_deref(),
            self.kdf_salt_b64.as_deref(),
            self.kdf_memory_kib,
            self.kdf_iterations,
            self.kdf_parallelism,
            self.key_fingerprint.as_deref(),
        ) {
            (false, None, None, None, None, None, None) => payload.to_vec(),
            (true, Some("argon2id"), Some(salt), Some(m), Some(t), Some(p), Some(fp)) => {
                if salt.len() != 24
                    || fp.len() != 16
                    || !fp
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(BAD);
                }
                let keys = crypto::Keys::derive(
                    pass.filter(|s| !s.is_empty()).ok_or(NEED_PASS)?,
                    salt,
                    m,
                    t,
                    p,
                )?;
                if fp != keys.fingerprint {
                    return Err(StoryCoreError::Domain("SYNC_PASSPHRASE_MISMATCH"));
                }
                keys.open(crypto::Kind::Backup, aad, payload)?
            }
            _ => return Err(BAD),
        };
        if sha(&bytes) != self.payload_sha256 {
            return Err(BAD);
        }
        Ok(bytes)
    }
}

pub struct Snapshot {
    manifest: BackupArchiveManifestV1,
    jsonl: Vec<u8>,
    blobs: BTreeMap<String, usize>,
}
pub struct Export {
    pub manifest: BackupArchiveManifestV1,
    pub byte_len: u64,
    pub archive_sha256: String,
}

pub struct Archive {
    pub manifest: BackupArchiveManifestV1,
    source: Connection,
    domain: sync::Domain,
    blobs: BTreeMap<String, Vec<u8>>,
}
impl Archive {
    pub fn stage(&self, data_dir: &Path) -> Result<()> {
        for (hash, bytes) in &self.blobs {
            blobs::stage(data_dir, hash, bytes)?;
        }
        Ok(())
    }
}

fn count(db: &Connection, table: &str) -> Result<u32> {
    Ok(db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?)
}

fn blob_sizes(db: &Connection) -> Result<BTreeMap<String, usize>> {
    let mut stmt = db.prepare("SELECT sha256,byte_len FROM sync_blobs")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, u32>(1)? as usize)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn append_line(out: &mut Vec<u8>, table: &str, fields: &[Value]) -> Result<()> {
    let row = serde_json::to_vec(&(table, fields)).map_err(|_| BAD)?;
    if out.len().checked_add(row.len()).ok_or(BAD)? >= MAX_BACKUP_FILE_BYTES {
        return Err(BAD);
    }
    out.extend_from_slice(&row);
    out.push(b'\n');
    Ok(())
}

pub fn snapshot(tx: &Transaction<'_>) -> Result<Snapshot> {
    let (schema_version,database_id,source_restore_generation,source_revision,device_id)=tx.query_row(
        "SELECT schema_version,database_id,restore_generation,revision,device_id FROM story_meta JOIN sync_device_config USING(id) WHERE id=1",
        [],|r|Ok((r.get(0)?,r.get(1)?,r.get::<_,i64>(2)? as u64,r.get(3)?,r.get(4)?)))?;
    let manifest = BackupArchiveManifestV1 {
        format_version: 1,
        schema_version,
        database_id,
        source_restore_generation,
        device_id,
        source_revision,
        encrypted: false,
        kdf: None,
        kdf_memory_kib: None,
        kdf_iterations: None,
        kdf_parallelism: None,
        kdf_salt_b64: None,
        key_fingerprint: None,
        payload_sha256: String::new(),
        people_count: count(tx, "person")?,
        stories_count: count(tx, "story")?,
        events_count: count(tx, "event")?,
        library_items_count: count(tx, "library_items")?,
        memory_items_count: count(tx, "memory_versions")?,
        blobs_count: count(tx, "sync_blobs")?,
        exported_at_ms: story_core::now_ms(),
    };
    manifest.check_counts(tx)?;
    let mut jsonl = Vec::new();
    for table in TABLES {
        let projection = if *table == "provider_profiles" {
            "id,name,provider_kind,base_url,default_model,NULL,max_context_tokens,max_output_tokens,enabled,created_at,updated_at,NULL"
        } else {
            "*"
        };
        let mut stmt = tx.prepare(&format!("SELECT {projection} FROM {table}"))?;
        let n = stmt.column_count();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let mut fields = Vec::with_capacity(n);
            for col in 0..n {
                fields.push(match row.get_ref(col)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(i) => Value::from(i),
                    ValueRef::Text(s) => Value::from(std::str::from_utf8(s).map_err(|_| BAD)?),
                    _ => return Err(BAD),
                });
            }
            append_line(&mut jsonl, table, &fields)?;
        }
    }
    Ok(Snapshot {
        manifest,
        jsonl,
        blobs: blob_sizes(tx)?,
    })
}

pub fn export(
    snapshot: Snapshot,
    data_dir: &Path,
    path: &Path,
    pass: Option<&str>,
) -> Result<Export> {
    let Snapshot {
        mut manifest,
        mut jsonl,
        blobs,
    } = snapshot;
    for (hash, size) in blobs {
        let bytes = blobs::read(data_dir, &hash)?;
        if bytes.len() != size || sha(&bytes) != hash {
            return Err(BAD);
        }
        append_line(
            &mut jsonl,
            "blob",
            &[Value::from(hash), Value::from(STANDARD.encode(bytes))],
        )?;
    }
    manifest.payload_sha256 = sha(&jsonl);
    let keys = if let Some(pass) = pass {
        if pass.is_empty() {
            return Err(NEED_PASS);
        }
        let salt = crypto::salt_b64();
        let keys = crypto::Keys::derive(pass, &salt, 65536, 3, 1)?;
        manifest.encrypted = true;
        manifest.kdf = Some("argon2id".into());
        manifest.kdf_memory_kib = Some(65536);
        manifest.kdf_iterations = Some(3);
        manifest.kdf_parallelism = Some(1);
        manifest.kdf_salt_b64 = Some(salt);
        manifest.key_fingerprint = Some(keys.fingerprint.clone());
        Some(keys)
    } else {
        None
    };
    let header = serde_json::to_vec(&manifest).map_err(|_| BAD)?;
    let mut bytes = b"SCBK\x01\x00".to_vec();
    bytes.extend_from_slice(&u16::from(manifest.encrypted).to_le_bytes());
    bytes.extend_from_slice(&u32::try_from(header.len()).map_err(|_| BAD)?.to_le_bytes());
    bytes.extend_from_slice(&header);
    let payload = if let Some(keys) = keys {
        keys.seal(crypto::Kind::Backup, &bytes, &jsonl)?
    } else {
        jsonl
    };
    if bytes
        .len()
        .checked_add(8)
        .and_then(|n| n.checked_add(payload.len()))
        .ok_or(BAD)?
        > MAX_BACKUP_FILE_BYTES
    {
        return Err(BAD);
    }
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&payload);
    fs_confined::write_external(data_dir, path, &bytes)?;
    Ok(Export {
        manifest,
        byte_len: bytes.len() as u64,
        archive_sha256: sha(&bytes),
    })
}

pub fn read(data_dir: &Path, path: &Path, pass: Option<&str>) -> Result<Archive> {
    decode(
        &fs_confined::read_external(data_dir, path, MAX_BACKUP_FILE_BYTES)?,
        pass,
    )
}

fn decode(bytes: &[u8], pass: Option<&str>) -> Result<Archive> {
    if bytes.len() < 20 || bytes.len() > MAX_BACKUP_FILE_BYTES || &bytes[..6] != b"SCBK\x01\x00" {
        return Err(BAD);
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    let size = u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| BAD)?) as usize;
    if flags > 1 || size > bytes.len() - 20 {
        return Err(BAD);
    }
    let end = 12 + size;
    let len = u64::from_le_bytes(bytes[end..end + 8].try_into().map_err(|_| BAD)?);
    if len != (bytes.len() - end - 8) as u64 {
        return Err(BAD);
    }
    let manifest: BackupArchiveManifestV1 =
        serde_json::from_slice(&bytes[12..end]).map_err(|_| BAD)?;
    if manifest.encrypted != (flags == 1) {
        return Err(BAD);
    }
    let payload = manifest.open(pass, &bytes[..end], &bytes[end + 8..])?;
    validate(manifest, &payload).map_err(|_| BAD)
}

// Scratch database has no connection to or attachments from the live store.
// Run only compiled migrations and bound scalar INSERTs, never archive SQL.
fn scratch() -> Result<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(
        "PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=OFF; PRAGMA legacy_alter_table=ON;",
    )?;
    for sql in [
        story_core::SCHEMA_V1_SQL,
        memory_core::SCHEMA_V1_SQL,
        provider_core::SCHEMA_V1_SQL,
        story_core::GENERATION_MIGRATION.sql,
        story_core::LIBRARY_MIGRATION.sql,
        story_core::MEMORY_OPS_MIGRATION.sql,
        story_core::SURFACES_MIGRATION.sql,
        story_core::SYNC_BACKUP_MIGRATION.sql,
    ] {
        db.execute_batch(sql)?;
    }
    db.execute_batch(
        "DELETE FROM budget_policy; PRAGMA legacy_alter_table=OFF; PRAGMA foreign_keys=ON;",
    )?;
    Ok(db)
}

fn insert_sql(table: &str, n: usize) -> String {
    let placeholders = vec!["?"; n].join(",");
    format!("INSERT INTO {table} VALUES({placeholders})")
}

fn validate(manifest: BackupArchiveManifestV1, payload: &[u8]) -> Result<Archive> {
    let mut source = scratch()?;
    let tx = source.transaction()?;
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;")?;
    tx.execute(
        "INSERT INTO story_meta VALUES(1,?,8,?,?)",
        params![
            manifest.database_id,
            manifest.source_revision,
            i64::try_from(manifest.source_restore_generation).map_err(|_| BAD)?
        ],
    )?;
    tx.execute(
        "INSERT INTO sync_device_config(id,device_id,updated_at) VALUES(1,?,?)",
        params![manifest.device_id, manifest.exported_at_ms],
    )?;
    let mut schemas = HashMap::new();
    for &table in TABLES {
        let mut stmt = tx.prepare("SELECT name,type FROM pragma_table_info(?) ORDER BY cid")?;
        let fields = stmt
            .query_map([table], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        schemas.insert(table, (insert_sql(table, fields.len()), fields));
    }
    let mut blobs = BTreeMap::new();
    let lines = payload
        .strip_suffix(b"\n")
        .ok_or(BAD)?
        .split(|b| *b == b'\n');
    for line in lines {
        let (table, fields): (&str, Vec<Value>) = serde_json::from_slice(line).map_err(|_| BAD)?;
        if table == "blob" {
            let [Value::String(hash), Value::String(encoded)] = &fields[..] else {
                return Err(BAD);
            };
            if encoded.len() > blobs::MAX_BLOB_BYTES.div_ceil(3) * 4 {
                return Err(BAD);
            }
            let bytes = STANDARD.decode(encoded).map_err(|_| BAD)?;
            if bytes.len() > blobs::MAX_BLOB_BYTES
                || sha(&bytes) != *hash
                || blobs.insert(hash.clone(), bytes).is_some()
            {
                return Err(BAD);
            }
            continue;
        }
        let (sql, schema) = schemas.get(table).ok_or(BAD)?;
        if schema.len() != fields.len() {
            return Err(BAD);
        }
        for ((name, ty), v) in schema.iter().zip(&fields) {
            if v.is_null() {
                continue;
            }
            if matches!(name.as_str(), "secret_ref" | "secret_bound_target")
                || !((ty == "INTEGER" && v.is_i64()) || (ty == "TEXT" && v.is_string()))
            {
                return Err(BAD);
            }
        }
        // serde_json::Value's ToSql serializes strings as JSON. Bind the raw SQLite scalars.
        let values = fields.into_iter().map(|v| match v {
            Value::String(s) => SqlValue::Text(s),
            _ => v.as_i64().map_or(SqlValue::Null, SqlValue::Integer),
        });
        tx.prepare_cached(sql)?.execute(params_from_iter(values))?;
    }
    manifest.check_counts(&tx)?;
    if blobs.len() != manifest.blobs_count as usize
        || blob_sizes(&tx)?
            .into_iter()
            .any(|(hash, len)| blobs.get(&hash).map(Vec::len) != Some(len))
    {
        return Err(BAD);
    }
    integrity(&tx)?;
    // Reject cycles before any unbounded lineage CTE is evaluated.
    if tx
        .prepare(
            "WITH RECURSIVE parents(id,depth) AS (
        SELECT parent_id,1 FROM story WHERE parent_id IS NOT NULL UNION ALL
        SELECT s.parent_id,p.depth+1 FROM parents p JOIN story s ON s.id=p.id
        WHERE s.parent_id IS NOT NULL AND p.depth<=64) SELECT 1 FROM parents WHERE depth>64",
        )?
        .exists([])?
    {
        return Err(BAD);
    }
    // The generic sync event contains usage labels. Defer them to the memory
    // merge so incompatible or remapped versions never retain their old IDs.
    if tx.prepare("SELECT 1 FROM memory_generation_usages u JOIN event e ON e.story_id=u.story_id AND e.seq=u.event_seq WHERE e.purged")?.exists([])?{
        return Err(BAD);
    }
    tx.execute_batch(
        "CREATE TEMP TABLE usages AS SELECT * FROM memory_generation_usages;
        DELETE FROM memory_generation_usages;",
    )?;
    let domain = sync::snapshot(&tx)?;
    tx.execute_batch(
        "INSERT INTO memory_generation_usages SELECT * FROM usages; DROP TABLE usages;",
    )?;
    tx.commit()?;
    Ok(Archive {
        manifest,
        source,
        domain,
        blobs,
    })
}

fn integrity(tx: &Transaction<'_>) -> Result<()> {
    if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(BAD);
    }
    Ok(())
}
