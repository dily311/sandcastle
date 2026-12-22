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
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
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
const MAX_DB_JSONL_BYTES: usize = 512 * 1024 * 1024;
const V2_MAX_MANIFEST_BYTES: usize = 64 * 1024;
const V2_JSONL_CHUNK_BYTES: usize = 4 * 1024 * 1024;
const V2_MAX_LINE_BYTES: usize = 36 * 1024 * 1024;
const V2_REC_JSONL: u8 = 1;
const V2_REC_BLOB: u8 = 2;
const V2_REC_EOF: u8 = 3;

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
    fn check_header_common(&self, expected_format_version: u32) -> Result<()> {
        if self.format_version != expected_format_version
            || !(1..=crate::migrations().len() as u32).contains(&self.schema_version)
            || self.database_id.trim().is_empty()
            || self.device_id.trim().is_empty()
            || self.source_restore_generation == 0
            || self.source_restore_generation > i64::MAX as u64
            || self.source_revision < 0
            || self.source_revision == i64::MAX
            || [
                self.people_count,
                self.stories_count,
                self.events_count,
                self.library_items_count,
                self.memory_items_count,
                self.blobs_count,
            ]
            .into_iter()
            .any(|n| n > 100_000)
        {
            return Err(BAD);
        }
        Ok(())
    }
    fn derive_keys(&self, pass: Option<&str>) -> Result<Option<crypto::Keys>> {
        match (
            self.encrypted,
            self.kdf.as_deref(),
            self.kdf_salt_b64.as_deref(),
            self.kdf_memory_kib,
            self.kdf_iterations,
            self.kdf_parallelism,
            self.key_fingerprint.as_deref(),
        ) {
            (false, None, None, None, None, None, None) => Ok(None),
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
                Ok(Some(keys))
            }
            _ => Err(BAD),
        }
    }
    fn open(&self, pass: Option<&str>, aad: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
        self.check_header_common(1)?;
        let bytes = match self.derive_keys(pass)? {
            None => payload.to_vec(),
            Some(keys) => keys.open(crypto::Kind::Backup, aad, payload)?,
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

struct V2BlobIndex {
    record_index: u64,
    data_offset: u64,
    chunk_len: u32,
    hash: String,
    byte_len: usize,
}

enum BlobSource {
    InMemory(BTreeMap<String, Vec<u8>>),
    StreamingV2 {
        file: File,
        header_hash: [u8; 32],
        keys: Option<crypto::Keys>,
        records: Vec<V2BlobIndex>,
    },
}

pub struct Archive {
    pub manifest: BackupArchiveManifestV1,
    source: Connection,
    domain: sync::Domain,
    blobs: BlobSource,
}
impl Archive {
    pub fn stage(&self, data_dir: &Path) -> Result<()> {
        match &self.blobs {
            BlobSource::InMemory(map) => {
                for (hash, bytes) in map {
                    blobs::stage(data_dir, hash, bytes)?;
                }
            }
            BlobSource::StreamingV2 {
                file,
                header_hash,
                keys,
                records,
            } => {
                let mut reader = file.try_clone().map_err(|_| BAD)?;
                let mut buf = Vec::new();
                for rec in records {
                    reader
                        .seek(SeekFrom::Start(rec.data_offset))
                        .map_err(|_| BAD)?;
                    buf.resize(rec.chunk_len as usize, 0);
                    reader.read_exact(&mut buf).map_err(|_| BAD)?;
                    let plain = match keys {
                        Some(k) => {
                            let aad = v2_chunk_aad(header_hash, rec.record_index, V2_REC_BLOB);
                            k.open(crypto::Kind::Backup, &aad, &buf)?
                        }
                        None => buf.clone(),
                    };
                    if plain.len() < 64
                        || &plain[..64] != rec.hash.as_bytes()
                        || plain.len() - 64 != rec.byte_len
                    {
                        return Err(BAD);
                    }
                    blobs::stage(data_dir, &rec.hash, &plain[64..])?;
                }
            }
        }
        Ok(())
    }
}

fn v2_chunk_aad(header_hash: &[u8; 32], record_index: u64, record_kind: u8) -> [u8; 41] {
    let mut aad = [0u8; 41];
    aad[..32].copy_from_slice(header_hash);
    aad[32..40].copy_from_slice(&record_index.to_le_bytes());
    aad[40] = record_kind;
    aad
}

fn v2_payload_digest(jsonl_sha256: &str, blobs: &BTreeMap<String, usize>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"scbk-v2-payload\0");
    hasher.update(jsonl_sha256.as_bytes());
    hasher.update(b"\n");
    for (hash, size) in blobs {
        hasher.update(hash.as_bytes());
        hasher.update(b":");
        hasher.update((*size as u64).to_le_bytes());
        hasher.update(b"\n");
    }
    format!("{:x}", hasher.finalize())
}

fn v2_projected_payload_len(
    jsonl_len: usize,
    blobs: &BTreeMap<String, usize>,
    encrypted: bool,
) -> Result<u64> {
    let overhead = if encrypted {
        crypto::OVERHEAD as u64
    } else {
        0
    };
    let mut total = 0u64;
    if jsonl_len > 0 {
        let chunks = jsonl_len.div_ceil(V2_JSONL_CHUNK_BYTES) as u64;
        let per_chunk_meta = 5u64.checked_add(overhead).ok_or(BAD)?;
        total = total
            .checked_add(chunks.checked_mul(per_chunk_meta).ok_or(BAD)?)
            .and_then(|n| n.checked_add(jsonl_len as u64))
            .ok_or(BAD)?;
    }
    for &size in blobs.values() {
        let rec_len = 5u64
            .checked_add(64)
            .and_then(|n| n.checked_add(size as u64))
            .and_then(|n| n.checked_add(overhead))
            .ok_or(BAD)?;
        total = total.checked_add(rec_len).ok_or(BAD)?;
    }
    // EOF sentinel record (empty plaintext)
    let eof_len = 5u64.checked_add(overhead).ok_or(BAD)?;
    total.checked_add(eof_len).ok_or(BAD)
}

struct HashingWriter<W: Write> {
    inner: W,
    hasher: Sha256,
    written: u64,
}
impl<W: Write> HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
            written: 0,
        }
    }
    fn write_bytes(&mut self, data: &[u8]) -> Result<()> {
        self.inner.write_all(data)?;
        self.hasher.update(data);
        self.written = self.written.checked_add(data.len() as u64).ok_or(BAD)?;
        Ok(())
    }
    fn finish(mut self) -> Result<(u64, String)> {
        self.inner.flush()?;
        Ok((self.written, format!("{:x}", self.hasher.finalize())))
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
    if row.len() > V2_MAX_LINE_BYTES
        || out.len().checked_add(row.len()).ok_or(BAD)? >= MAX_DB_JSONL_BYTES
    {
        return Err(BAD);
    }
    out.extend_from_slice(&row);
    out.push(b'\n');
    Ok(())
}

/// Pictures the database knows of whose files are gone or cut short.
pub fn missing_blobs(tx: &Transaction<'_>, data_dir: &Path) -> Result<BTreeSet<String>> {
    let mut sizes = blob_sizes(tx)?;
    sizes.retain(|hash, len| blobs::stored_len(data_dir, hash) != Some(*len as u64));
    Ok(sizes.into_keys().collect())
}

pub fn snapshot(tx: &Transaction<'_>) -> Result<Snapshot> {
    snapshot_without(tx, &BTreeSet::new())
}
/// Leaves out blobs that have no file, so that they do not keep everything else from being saved.
pub fn snapshot_without(tx: &Transaction<'_>, missing: &BTreeSet<String>) -> Result<Snapshot> {
    let mut blobs = blob_sizes(tx)?;
    blobs.retain(|hash, _| !missing.contains(hash));
    let (schema_version,database_id,source_restore_generation,source_revision,device_id)=tx.query_row(
        "SELECT schema_version,database_id,restore_generation,revision,device_id FROM story_meta JOIN sync_device_config USING(id) WHERE id=1",
        [],|r|Ok((r.get(0)?,r.get(1)?,r.get::<_,i64>(2)? as u64,r.get(3)?,r.get(4)?)))?;
    let mut manifest = BackupArchiveManifestV1 {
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
    manifest.blobs_count = u32::try_from(blobs.len()).map_err(|_| BAD)?;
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
            if *table == "sync_blobs" && fields[0].as_str().is_some_and(|h| missing.contains(h)) {
                continue;
            }
            append_line(&mut jsonl, table, &fields)?;
        }
    }
    Ok(Snapshot {
        manifest,
        jsonl,
        blobs,
    })
}

fn exact_v1_wire_len(snapshot: &Snapshot, encrypted: bool) -> Result<u64> {
    let mut v1_jsonl_len = snapshot.jsonl.len() as u64;
    for (hash, &size) in &snapshot.blobs {
        if !blobs::valid_hash(hash) || size > blobs::MAX_BLOB_BYTES {
            return Err(BAD);
        }
        let line_len = 81u64
            .checked_add((size as u64).div_ceil(3).saturating_mul(4))
            .ok_or(BAD)?;
        v1_jsonl_len = v1_jsonl_len.checked_add(line_len).ok_or(BAD)?;
    }
    let mut proto = snapshot.manifest.clone();
    proto.format_version = 1;
    proto.payload_sha256 = "0".repeat(64);
    if encrypted {
        proto.encrypted = true;
        proto.kdf = Some("argon2id".into());
        proto.kdf_memory_kib = Some(65536);
        proto.kdf_iterations = Some(3);
        proto.kdf_parallelism = Some(1);
        proto.kdf_salt_b64 = Some("A".repeat(24));
        proto.key_fingerprint = Some("0".repeat(16));
    } else {
        proto.encrypted = false;
        proto.kdf = None;
        proto.kdf_memory_kib = None;
        proto.kdf_iterations = None;
        proto.kdf_parallelism = None;
        proto.kdf_salt_b64 = None;
        proto.key_fingerprint = None;
    }
    let v1_manifest_len = serde_json::to_vec(&proto).map_err(|_| BAD)?.len() as u64;
    let overhead = if encrypted {
        crypto::OVERHEAD as u64
    } else {
        0
    };
    12u64
        .checked_add(v1_manifest_len)
        .and_then(|n| n.checked_add(8))
        .and_then(|n| n.checked_add(v1_jsonl_len))
        .and_then(|n| n.checked_add(overhead))
        .ok_or(BAD)
}

pub fn export(
    snapshot: Snapshot,
    data_dir: &Path,
    path: &Path,
    pass: Option<&str>,
) -> Result<Export> {
    if matches!(pass, Some("")) {
        return Err(NEED_PASS);
    }
    if exact_v1_wire_len(&snapshot, pass.is_some())? > MAX_BACKUP_FILE_BYTES as u64 {
        return export_v2(snapshot, data_dir, path, pass);
    }
    export_v1(snapshot, data_dir, path, pass)
}

fn export_v1(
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

pub fn export_v2(
    snapshot: Snapshot,
    data_dir: &Path,
    path: &Path,
    pass: Option<&str>,
) -> Result<Export> {
    let Snapshot {
        mut manifest,
        jsonl,
        blobs,
    } = snapshot;
    manifest.format_version = 2;
    manifest.payload_sha256 = v2_payload_digest(&sha(&jsonl), &blobs);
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
    let manifest_json = serde_json::to_vec(&manifest).map_err(|_| BAD)?;
    if manifest_json.len() > V2_MAX_MANIFEST_BYTES {
        return Err(BAD);
    }
    let payload_len = v2_projected_payload_len(jsonl.len(), &blobs, manifest.encrypted)?;
    let mut header = Vec::with_capacity(12 + manifest_json.len());
    header.extend_from_slice(b"SCBK\x02\x00");
    header.extend_from_slice(&u16::from(manifest.encrypted).to_le_bytes());
    header.extend_from_slice(
        &u32::try_from(manifest_json.len())
            .map_err(|_| BAD)?
            .to_le_bytes(),
    );
    header.extend_from_slice(&manifest_json);
    let total_len = (header.len() as u64)
        .checked_add(8)
        .and_then(|n| n.checked_add(payload_len))
        .ok_or(BAD)?;
    if total_len > fs_confined::MAX_STREAMING_BACKUP_FILE_BYTES {
        return Err(BAD);
    }
    let header_hash: [u8; 32] = Sha256::digest(&header).into();

    let mut out_len = 0u64;
    let mut out_sha = String::new();
    fs_confined::write_external_stream(data_dir, path, |file| {
        let mut writer = HashingWriter::new(BufWriter::with_capacity(1024 * 1024, file));
        writer.write_bytes(&header)?;
        writer.write_bytes(&payload_len.to_le_bytes())?;
        let mut record_index = 0u64;

        let mut emit = |kind: u8, plain: &[u8]| -> Result<()> {
            let wire = match &keys {
                Some(k) => {
                    let aad = v2_chunk_aad(&header_hash, record_index, kind);
                    k.seal(crypto::Kind::Backup, &aad, plain)?
                }
                None => plain.to_vec(),
            };
            let chunk_len = u32::try_from(wire.len()).map_err(|_| BAD)?;
            writer.write_bytes(&[kind])?;
            writer.write_bytes(&chunk_len.to_le_bytes())?;
            writer.write_bytes(&wire)?;
            record_index = record_index.checked_add(1).ok_or(BAD)?;
            Ok(())
        };

        for chunk in jsonl.chunks(V2_JSONL_CHUNK_BYTES) {
            emit(V2_REC_JSONL, chunk)?;
        }
        let mut blob_plain = Vec::new();
        for (hash, size) in &blobs {
            let bytes = blobs::read(data_dir, hash)?;
            if bytes.len() != *size || sha(&bytes) != *hash {
                return Err(BAD);
            }
            blob_plain.clear();
            blob_plain.reserve(64 + bytes.len());
            blob_plain.extend_from_slice(hash.as_bytes());
            blob_plain.extend_from_slice(&bytes);
            emit(V2_REC_BLOB, &blob_plain)?;
        }
        emit(V2_REC_EOF, &[])?;

        let (written, digest) = writer.finish()?;
        if written != total_len {
            return Err(BAD);
        }
        out_len = written;
        out_sha = digest;
        Ok(())
    })?;

    Ok(Export {
        manifest,
        byte_len: out_len,
        archive_sha256: out_sha,
    })
}

pub fn read(data_dir: &Path, path: &Path, pass: Option<&str>) -> Result<Archive> {
    let (mut file, total_len) = fs_confined::open_external_read(data_dir, path)?;
    if total_len < 20 {
        return Err(BAD);
    }
    let mut magic = [0u8; 6];
    file.read_exact(&mut magic).map_err(|_| BAD)?;
    match &magic {
        b"SCBK\x01\x00" => {
            if total_len > MAX_BACKUP_FILE_BYTES as u64 {
                return Err(BAD);
            }
            let mut bytes = Vec::with_capacity(total_len as usize);
            bytes.extend_from_slice(&magic);
            file.take(MAX_BACKUP_FILE_BYTES as u64)
                .read_to_end(&mut bytes)
                .map_err(|_| BAD)?;
            if bytes.len() as u64 != total_len {
                return Err(BAD);
            }
            decode(&bytes, pass)
        }
        b"SCBK\x02\x00" => {
            if total_len > fs_confined::MAX_STREAMING_BACKUP_FILE_BYTES {
                return Err(BAD);
            }
            decode_v2(file, total_len, pass)
        }
        _ => Err(BAD),
    }
}

fn decode_v2(file: File, total_len: u64, pass: Option<&str>) -> Result<Archive> {
    let stage_handle = file.try_clone().map_err(|_| BAD)?;
    let mut reader = BufReader::with_capacity(1024 * 1024, file);
    let mut meta_prefix = [0u8; 6];
    reader.read_exact(&mut meta_prefix).map_err(|_| BAD)?;
    let flags = u16::from_le_bytes([meta_prefix[0], meta_prefix[1]]);
    let manifest_len = u32::from_le_bytes([
        meta_prefix[2],
        meta_prefix[3],
        meta_prefix[4],
        meta_prefix[5],
    ]) as usize;
    if flags > 1
        || manifest_len > V2_MAX_MANIFEST_BYTES
        || (manifest_len as u64)
            .checked_add(20)
            .is_none_or(|n| n > total_len)
    {
        return Err(BAD);
    }
    let mut manifest_json = vec![0u8; manifest_len];
    reader.read_exact(&mut manifest_json).map_err(|_| BAD)?;
    let mut len_buf = [0u8; 8];
    reader.read_exact(&mut len_buf).map_err(|_| BAD)?;
    let payload_len = u64::from_le_bytes(len_buf);
    let payload_start = 12u64 + manifest_len as u64 + 8;
    if payload_start
        .checked_add(payload_len)
        .is_none_or(|n| n != total_len)
    {
        return Err(BAD);
    }

    let mut header_hasher = Sha256::new();
    header_hasher.update(b"SCBK\x02\x00");
    header_hasher.update(meta_prefix);
    header_hasher.update(&manifest_json);
    let header_hash: [u8; 32] = header_hasher.finalize().into();

    let manifest: BackupArchiveManifestV1 =
        serde_json::from_slice(&manifest_json).map_err(|_| BAD)?;
    if manifest.encrypted != (flags == 1) {
        return Err(BAD);
    }
    manifest.check_header_common(2)?;
    let keys = manifest.derive_keys(pass)?;

    let mut source = scratch()?;
    let tx = source.transaction()?;
    init_scratch_meta(&tx, &manifest)?;
    let schemas = load_schemas(&tx)?;

    let mut jsonl_hasher = Sha256::new();
    let mut decoded_jsonl_bytes = 0usize;
    let mut pending_line = Vec::<u8>::new();
    let mut seen_blobs = BTreeMap::<String, usize>::new();
    let mut blob_records = Vec::<V2BlobIndex>::new();
    let mut record_index = 0u64;
    let mut consumed = 0u64;
    let mut saw_blob = false;
    let mut saw_eof = false;
    let mut wire_buf = Vec::<u8>::new();
    let max_chunk_wire = 64 + blobs::MAX_BLOB_BYTES + crypto::OVERHEAD;

    while consumed < payload_len {
        if saw_eof {
            return Err(BAD);
        }
        if payload_len - consumed < 5 {
            return Err(BAD);
        }
        let mut rec_hdr = [0u8; 5];
        reader.read_exact(&mut rec_hdr).map_err(|_| BAD)?;
        let kind = rec_hdr[0];
        let chunk_len = u32::from_le_bytes([rec_hdr[1], rec_hdr[2], rec_hdr[3], rec_hdr[4]]);
        if chunk_len as usize > max_chunk_wire
            || consumed
                .checked_add(5)
                .and_then(|n| n.checked_add(chunk_len as u64))
                .is_none_or(|n| n > payload_len)
        {
            return Err(BAD);
        }
        let data_offset = payload_start + consumed + 5;
        wire_buf.resize(chunk_len as usize, 0);
        reader.read_exact(&mut wire_buf).map_err(|_| BAD)?;
        consumed += 5 + chunk_len as u64;

        let plain = match &keys {
            Some(k) => {
                let aad = v2_chunk_aad(&header_hash, record_index, kind);
                k.open(crypto::Kind::Backup, &aad, &wire_buf)?
            }
            None => wire_buf.clone(),
        };

        match kind {
            V2_REC_JSONL => {
                if saw_blob || plain.is_empty() {
                    return Err(BAD);
                }
                decoded_jsonl_bytes = decoded_jsonl_bytes
                    .checked_add(plain.len())
                    .filter(|n| *n <= MAX_DB_JSONL_BYTES)
                    .ok_or(BAD)?;
                jsonl_hasher.update(&plain);
                for &b in &plain {
                    if b == b'\n' {
                        insert_jsonl_row(&tx, &schemas, &pending_line)?;
                        pending_line.clear();
                    } else {
                        if pending_line.len() >= V2_MAX_LINE_BYTES {
                            return Err(BAD);
                        }
                        pending_line.push(b);
                    }
                }
            }
            V2_REC_BLOB => {
                if !pending_line.is_empty()
                    || plain.len() < 64
                    || seen_blobs.len() >= manifest.blobs_count as usize
                {
                    return Err(BAD);
                }
                saw_blob = true;
                let hash = std::str::from_utf8(&plain[..64]).map_err(|_| BAD)?;
                let raw = &plain[64..];
                if !blobs::valid_hash(hash)
                    || raw.len() > blobs::MAX_BLOB_BYTES
                    || sha(raw) != hash
                    || seen_blobs.insert(hash.to_owned(), raw.len()).is_some()
                {
                    return Err(BAD);
                }
                blob_records.push(V2BlobIndex {
                    record_index,
                    data_offset,
                    chunk_len,
                    hash: hash.to_owned(),
                    byte_len: raw.len(),
                });
            }
            V2_REC_EOF => {
                if !plain.is_empty() || !pending_line.is_empty() || consumed != payload_len {
                    return Err(BAD);
                }
                saw_eof = true;
            }
            _ => return Err(BAD),
        }
        record_index = record_index.checked_add(1).ok_or(BAD)?;
    }
    if !saw_eof || consumed != payload_len || !pending_line.is_empty() {
        return Err(BAD);
    }

    let jsonl_sha = format!("{:x}", jsonl_hasher.finalize());
    if v2_payload_digest(&jsonl_sha, &seen_blobs) != manifest.payload_sha256 {
        return Err(BAD);
    }
    let domain = finalize_scratch(&tx, &manifest, &seen_blobs)?;
    tx.commit()?;
    Ok(Archive {
        manifest,
        source,
        domain,
        blobs: BlobSource::StreamingV2 {
            file: stage_handle,
            header_hash,
            keys,
            records: blob_records,
        },
    })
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
    for migration in crate::migrations() {
        db.execute_batch(migration.sql)?;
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

type TableSchemas = HashMap<&'static str, (String, Vec<(String, String)>)>;

fn init_scratch_meta(tx: &Transaction<'_>, manifest: &BackupArchiveManifestV1) -> Result<()> {
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;")?;
    tx.execute(
        "INSERT INTO story_meta VALUES(1,?,?,?,?)",
        params![
            manifest.database_id,
            crate::migrations().len() as i64,
            manifest.source_revision,
            i64::try_from(manifest.source_restore_generation).map_err(|_| BAD)?
        ],
    )?;
    tx.execute(
        "INSERT INTO sync_device_config(id,device_id,updated_at) VALUES(1,?,?)",
        params![manifest.device_id, manifest.exported_at_ms],
    )?;
    Ok(())
}

fn load_schemas(tx: &Transaction<'_>) -> Result<TableSchemas> {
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
    Ok(schemas)
}

fn insert_jsonl_row(tx: &Transaction<'_>, schemas: &TableSchemas, line: &[u8]) -> Result<()> {
    let (table, fields): (&str, Vec<Value>) = serde_json::from_slice(line).map_err(|_| BAD)?;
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
    Ok(())
}

fn finalize_scratch(
    tx: &Transaction<'_>,
    manifest: &BackupArchiveManifestV1,
    blob_lens: &BTreeMap<String, usize>,
) -> Result<sync::Domain> {
    manifest.check_counts(tx)?;
    if blob_lens.len() != manifest.blobs_count as usize
        || blob_sizes(tx)?
            .into_iter()
            .any(|(hash, len)| blob_lens.get(&hash).copied() != Some(len))
    {
        return Err(BAD);
    }
    integrity(tx)?;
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
    if tx
        .prepare("SELECT 1 FROM memory_generation_usages u JOIN event e ON e.story_id=u.story_id AND e.seq=u.event_seq WHERE e.purged")?
        .exists([])?
    {
        return Err(BAD);
    }
    tx.execute_batch(
        "CREATE TEMP TABLE usages AS SELECT * FROM memory_generation_usages;
        DELETE FROM memory_generation_usages;",
    )?;
    let domain = sync::snapshot(tx)?;
    tx.execute_batch(
        "INSERT INTO memory_generation_usages SELECT * FROM usages; DROP TABLE usages;",
    )?;
    Ok(domain)
}

fn validate(manifest: BackupArchiveManifestV1, payload: &[u8]) -> Result<Archive> {
    let mut source = scratch()?;
    let tx = source.transaction()?;
    init_scratch_meta(&tx, &manifest)?;
    let schemas = load_schemas(&tx)?;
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
        insert_jsonl_row(&tx, &schemas, line)?;
    }
    let blob_lens: BTreeMap<String, usize> =
        blobs.iter().map(|(k, v)| (k.clone(), v.len())).collect();
    let domain = finalize_scratch(&tx, &manifest, &blob_lens)?;
    tx.commit()?;
    Ok(Archive {
        manifest,
        source,
        domain,
        blobs: BlobSource::InMemory(blobs),
    })
}

fn integrity(tx: &Transaction<'_>) -> Result<()> {
    if tx.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(BAD);
    }
    Ok(())
}
