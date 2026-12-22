use crate::{config::Context, fs_confined::Directory, invalid, sha, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io, path::Path};
use story_core::{
    now_ms,
    StoryCoreError::{self, Domain},
    INVALID,
};

pub const MAX_BLOB_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ANCESTRY_CHUNK_BYTES: usize = 1024 * 1024;
pub const ANCESTRY: &str = "application/x-sandcastle-ancestry-chunk+json";
pub(crate) const INTEGRITY: StoryCoreError = Domain("SYNC_BLOB_INTEGRITY_FAILED");
const CORRUPTED: StoryCoreError = Domain("BLOB_CORRUPTED");
pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn dir(data_dir: &Path, hash: &str) -> Result<Directory> {
    if !valid_hash(hash) {
        return Err(Domain("BLOB_INVALID_HASH"));
    }
    Directory::open(data_dir)?.child("blobs")
}
pub fn read(data_dir: &Path, hash: &str) -> Result<Vec<u8>> {
    let bytes = dir(data_dir, hash)?
        .read(hash, MAX_BLOB_BYTES)
        .map_err(|e| match e {
            StoryCoreError::Io(e) if e.kind() == io::ErrorKind::NotFound => {
                Domain("BLOB_NOT_FOUND")
            }
            _ => CORRUPTED,
        })?;
    if sha(&bytes) != hash {
        return Err(CORRUPTED);
    }
    Ok(bytes)
}
pub fn verify_hash(data_dir: &Path, hash: &str, expected_len: usize) -> Result<()> {
    let (len, digest) = dir(data_dir, hash)?
        .stream_hash(hash, MAX_BLOB_BYTES)
        .map_err(|e| match e {
            StoryCoreError::Io(e) if e.kind() == io::ErrorKind::NotFound => {
                Domain("BLOB_NOT_FOUND")
            }
            _ => CORRUPTED,
        })?;
    if len != expected_len as u64 || digest != hash {
        return Err(CORRUPTED);
    }
    Ok(())
}
/// How long the stored file is, without reading it.
pub fn stored_len(data_dir: &Path, hash: &str) -> Option<u64> {
    dir(data_dir, hash).ok()?.len(hash).ok()
}
pub fn has_verified(data_dir: &Path, hash: &str, expected_len: usize) -> bool {
    verify_hash(data_dir, hash, expected_len).is_ok()
}
pub fn stage(data_dir: &Path, hash: &str, bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_BLOB_BYTES {
        return Err(Domain("BLOB_TOO_LARGE"));
    }
    if sha(bytes) != hash {
        return Err(INTEGRITY);
    }
    dir(data_dir, hash)?.write(hash, bytes, true)?;
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Blob {
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: usize,
    pub created_at: i64,
}
impl Blob {
    /// Writes the content. The blob counts as stored once `register` commits.
    pub fn stage(data_dir: &Path, mime_type: &str, bytes: &[u8]) -> Result<Self> {
        let blob = Self {
            sha256: sha(bytes),
            mime_type: mime_type.into(),
            byte_len: bytes.len(),
            created_at: now_ms(),
        };
        stage(data_dir, &blob.sha256, bytes)?;
        Ok(blob)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if !valid_hash(&self.sha256)
            || self.mime_type.trim().is_empty()
            || self.mime_type.len() > 256
            || self.byte_len > MAX_BLOB_BYTES
            || (self.mime_type == ANCESTRY && self.byte_len > MAX_ANCESTRY_CHUNK_BYTES)
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn register(&self, tx: &Transaction) -> Result<()> {
        self.validate()?;
        tx.execute("INSERT INTO sync_blobs(sha256,mime_type,byte_len,created_at) VALUES(?,?,?,?) ON CONFLICT(sha256) DO NOTHING",
            params![self.sha256,self.mime_type,self.byte_len as i64,self.created_at])?;
        Ok(())
    }
    fn row(r: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            sha256: r.get(0)?,
            mime_type: r.get(1)?,
            byte_len: r.get::<_, u32>(2)? as usize,
            created_at: r.get(3)?,
        })
    }
    pub(crate) fn all(tx: &Transaction) -> Result<Vec<Self>> {
        let mut stmt=tx.prepare("SELECT sha256,mime_type,byte_len,created_at FROM sync_blobs WHERE mime_type<>? ORDER BY sha256")?;
        let rows = stmt.query_map([ANCESTRY], Self::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn load(&self, path: &Path) -> Result<Vec<u8>> {
        let bytes = read(path, &self.sha256)?;
        if self.byte_len != bytes.len() {
            return Err(INTEGRITY);
        }
        Ok(bytes)
    }
}
impl Context {
    pub async fn blob_put(&self, mime_type: String, data_b64: String) -> Result<Value> {
        if data_b64.len() > MAX_BLOB_BYTES.div_ceil(3) * 4 {
            return Err(Domain("BLOB_TOO_LARGE"));
        }
        if mime_type.trim().is_empty() || mime_type.len() > 256 || mime_type == ANCESTRY {
            return Err(INVALID);
        }
        let bytes = STANDARD.decode(data_b64).map_err(|_| INVALID)?;
        let blob = Blob::stage(&self.data_dir, &mime_type, &bytes)?;
        self.db.execute_write(move|tx|{
            blob.register(tx)?;
            let b=tx.query_row("SELECT sha256,mime_type,byte_len,created_at FROM sync_blobs WHERE sha256=?",[blob.sha256],Blob::row)?;
            Ok(json!({"sha256":b.sha256,"byteLen":b.byte_len,"mimeType":b.mime_type,"createdAt":b.created_at.to_string()}))
        }).await
    }
    /// Every picture kept here, newest first.
    pub async fn blob_images(&self) -> Result<Value> {
        self.db
            .execute_read(|tx| {
                let mut stmt = tx.prepare("SELECT sha256,mime_type,byte_len,created_at FROM sync_blobs WHERE mime_type LIKE 'image/%' ORDER BY created_at DESC,sha256")?;
                let rows = stmt.query_map([], Blob::row)?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(rows
                    .iter()
                    .map(|b| json!({"sha256":b.sha256,"byteLen":b.byte_len,"mimeType":b.mime_type,"createdAt":b.created_at.to_string()}))
                    .collect())
            })
            .await
    }
    pub async fn blob_get(&self, hash: String) -> Result<Value> {
        if !valid_hash(&hash) {
            return Err(Domain("BLOB_INVALID_HASH"));
        }
        let blob = self
            .db
            .execute_read(move |tx| {
                tx.query_row(
                    "SELECT sha256,mime_type,byte_len,created_at FROM sync_blobs WHERE sha256=?",
                    [hash],
                    Blob::row,
                )
                .optional()?
                .ok_or(Domain("BLOB_NOT_FOUND"))
            })
            .await?;
        let data = blob.load(&self.data_dir).map_err(|e| {
            if e.code() == "SYNC_BLOB_INTEGRITY_FAILED" {
                CORRUPTED
            } else {
                e
            }
        })?;
        Ok(
            json!({"sha256":blob.sha256,"byteLen":blob.byte_len,"mimeType":blob.mime_type,"dataB64":STANDARD.encode(data)}),
        )
    }
}
