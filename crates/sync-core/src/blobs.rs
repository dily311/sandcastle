use crate::{
    config::Context,
    fs_confined::{ConfinedReadError, Directory},
    invalid, sha, Result,
};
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
pub(crate) const INTEGRITY: StoryCoreError = Domain("SYNC_BLOB_INTEGRITY_FAILED");
const CORRUPTED: StoryCoreError = Domain("BLOB_CORRUPTED");

#[derive(Debug, thiserror::Error)]
pub enum BlobReadError {
    #[error("Missing blob")]
    Missing,
    #[error("Blob integrity mismatch")]
    IntegrityMismatch,
    #[error("Blob access denied")]
    PermissionDenied,
    #[error("Blob read failed")]
    IoFailure(#[source] io::Error),
    #[error("Unsafe blob path")]
    UnsafePath,
}

impl From<ConfinedReadError> for BlobReadError {
    fn from(e: ConfinedReadError) -> Self {
        match e {
            ConfinedReadError::NotFound => Self::Missing,
            ConfinedReadError::LengthMismatch | ConfinedReadError::SizeExceeded => {
                Self::IntegrityMismatch
            }
            ConfinedReadError::PermissionDenied => Self::PermissionDenied,
            ConfinedReadError::IoFailure(e) => Self::IoFailure(e),
            ConfinedReadError::UnsafePath => Self::UnsafePath,
        }
    }
}

/// Read already authorized metadata without creating storage or trusting the hash cache.
pub fn read_exact_registered(
    data_dir: &Path,
    sha256: &str,
    expected_len: u64,
) -> std::result::Result<Vec<u8>, BlobReadError> {
    if !valid_hash(sha256) {
        return Err(BlobReadError::UnsafePath);
    }
    let bytes = Directory::open_readonly_with_cause(data_dir)?
        .child_readonly_with_cause("blobs")?
        .read_exact_with_cause(sha256, expected_len, MAX_BLOB_BYTES as u64)?;
    if sha(&bytes) != sha256 {
        return Err(BlobReadError::IntegrityMismatch);
    }
    Ok(bytes)
}

pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

#[test]
fn registered_blob_errors_are_not_conflated() {
    use BlobReadError::*;
    let base = tempfile::tempdir().unwrap();
    let data = base.path().join("data");
    let hash = sha(b"abc");
    let read = |n| read_exact_registered(&data, &hash, n);
    assert!(matches!(
        read_exact_registered(&data, "../bad", 3),
        Err(UnsafePath)
    ));
    assert!(matches!(read(3), Err(Missing)));
    assert!(!data.exists());
    std::fs::create_dir(&data).unwrap();
    assert!(matches!(read(3), Err(Missing)));
    let dir = data.join("blobs");
    assert!(!dir.exists());
    std::fs::create_dir(&dir).unwrap();
    assert!(matches!(read(3), Err(Missing)));
    let file = dir.join(&hash);
    std::fs::write(&file, b"abc").unwrap();
    assert_eq!(read(3).unwrap(), b"abc");
    assert!(matches!(read(4), Err(IntegrityMismatch)));
    assert!(matches!(
        read(MAX_BLOB_BYTES as u64 + 1),
        Err(IntegrityMismatch)
    ));
    std::fs::write(&file, b"xyz").unwrap();
    assert!(matches!(read(3), Err(IntegrityMismatch)));
    std::fs::hard_link(&file, dir.join("alias")).unwrap();
    assert!(matches!(read(3), Err(UnsafePath)));
    let map = |kind| {
        BlobReadError::from(ConfinedReadError::from(StoryCoreError::Io(
            io::Error::from(kind),
        )))
    };
    assert!(matches!(
        map(io::ErrorKind::PermissionDenied),
        PermissionDenied
    ));
    assert!(matches!(map(io::ErrorKind::Other), IoFailure(e) if e.kind()==io::ErrorKind::Other));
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
        .known_hash(&data_dir.to_string_lossy(), hash, MAX_BLOB_BYTES)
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
/// Removes the content of a blob that was forgotten.
pub fn discard(data_dir: &Path, hash: &str) -> Result<()> {
    dir(data_dir, hash)?.delete(hash)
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
    // A local gallery attribute, never part of backup or sync manifests.
    #[serde(skip)]
    pub in_trash: bool,
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: usize,
    pub created_at: i64,
}
impl Blob {
    /// Writes the content. The blob counts as stored once `register` commits.
    pub fn stage(data_dir: &Path, mime_type: &str, bytes: &[u8]) -> Result<Self> {
        let blob = Self {
            in_trash: false,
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
            in_trash: false,
            sha256: r.get(0)?,
            mime_type: r.get(1)?,
            byte_len: r.get::<_, u32>(2)? as usize,
            created_at: r.get(3)?,
        })
    }
    pub(crate) fn all(tx: &Transaction) -> Result<Vec<Self>> {
        let mut stmt = tx.prepare(
            "SELECT sha256,mime_type,byte_len,created_at FROM sync_blobs ORDER BY sha256",
        )?;
        let rows = stmt.query_map([], Self::row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn load(&self, path: &Path) -> Result<Vec<u8>> {
        let bytes = read(path, &self.sha256)?;
        if self.byte_len != bytes.len() {
            return Err(INTEGRITY);
        }
        Ok(bytes)
    }

    pub fn stage_base64(data_dir: &Path, mime_type: &str, data_b64: &str) -> Result<Self> {
        if data_b64.len() > MAX_BLOB_BYTES.div_ceil(3) * 4 {
            return Err(Domain("BLOB_TOO_LARGE"));
        }
        if mime_type.trim().is_empty() || mime_type.len() > 256 {
            return Err(INVALID);
        }
        let bytes = STANDARD.decode(data_b64).map_err(|_| INVALID)?;
        Self::stage(data_dir, mime_type, &bytes)
    }

    /// Deduplication preserves the first registration's MIME type and timestamp.
    pub fn registered(&self, tx: &Transaction<'_>) -> Result<Self> {
        Ok(tx.query_row(
            "SELECT sha256,mime_type,byte_len,created_at FROM sync_blobs WHERE sha256=?",
            [&self.sha256],
            Self::row,
        )?)
    }
}

/// Shared gallery, including grant-less legacy images, in one read snapshot.
pub fn list_global_images(tx: &Transaction<'_>) -> Result<Vec<Blob>> {
    let sql = if story_core::user_scripts_installed(tx)? {
        "SELECT b.sha256, b.mime_type, b.byte_len, b.created_at
         FROM sync_blobs AS b
         WHERE b.mime_type LIKE 'image/%'
           AND (
             NOT EXISTS (SELECT 1 FROM blob_visibility AS v WHERE v.sha256 = b.sha256)
             OR EXISTS (SELECT 1 FROM blob_visibility AS v WHERE v.sha256 = b.sha256 AND v.visibility_scope = 'global')
           )
         ORDER BY b.created_at DESC, b.sha256"
    } else {
        "SELECT sha256, mime_type, byte_len, created_at FROM sync_blobs WHERE mime_type LIKE 'image/%' ORDER BY created_at DESC, sha256"
    };
    let mut stmt = tx.prepare(sql)?;
    let rows = stmt.query_map([], Blob::row)?;
    let mut images = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let trash = story_core::trashed_picture_hashes(tx)?;
    for image in &mut images {
        image.in_trash = trash.contains(&image.sha256);
    }
    Ok(images)
}

fn record(b: &Blob) -> Value {
    json!({"inTrash":b.in_trash,"sha256":b.sha256,"byteLen":b.byte_len,"mimeType":b.mime_type,"createdAt":b.created_at.to_string()})
}

impl Context {
    pub async fn blob_put(&self, mime_type: String, data_b64: String) -> Result<Value> {
        let blob = Blob::stage_base64(&self.data_dir, &mime_type, &data_b64)?;
        self.db
            .execute_write(move |tx| {
                blob.register(tx)?;
                Ok(record(&blob.registered(tx)?))
            })
            .await
    }
    pub async fn blob_images(&self) -> Result<Value> {
        let images = self.db.execute_read(list_global_images).await?;
        Ok(images.iter().map(record).collect())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gallery_preserves_all_sixteen_scope_combinations_and_order() {
        let home = tempfile::tempdir().unwrap();
        let db = crate::test_db(home.path());
        db.execute_write(|tx| {
            for mask in 0..16 {
                let sha = format!("{mask:064x}");
                tx.execute(
                    "INSERT INTO sync_blobs VALUES(?, 'image/png', 8, ?)",
                    (&sha, mask % 2),
                )?;
                for (bit, scope, story, room) in [
                    (1, "global", None, None),
                    (2, "story_public", Some("s"), None),
                    (4, "audience", Some("s"), Some("feed")),
                    (8, "legacy_restricted", None, None),
                ] {
                    if mask & bit != 0 {
                        story_core::grant_blob(tx, &sha, scope, story, room, &[])?;
                    }
                }
            }
            tx.execute(
                "INSERT INTO sync_blobs VALUES(?, 'audio/mp3', 9, 2)",
                [sha(b"music")],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        let images = db.execute_read(list_global_images).await.unwrap();
        let hashes: Vec<_> = images.into_iter().map(|b| b.sha256).collect();
        let expected: Vec<_> = [1, 3, 5, 7, 9, 11, 13, 15, 0]
            .map(|mask| format!("{mask:064x}"))
            .into();
        assert_eq!(hashes, expected);
    }

    #[test]
    fn legacy_gallery_without_visibility_tables() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch(
            "CREATE TABLE sync_blobs(sha256, mime_type, byte_len, created_at);
            INSERT INTO sync_blobs VALUES ('a','image/png',1,1),('c','image/jpeg',2,2),
              ('b','image/gif',3,2),('d','text/plain',4,3);",
        )
        .unwrap();
        let images = list_global_images(&tx).unwrap();
        assert_eq!(
            images.iter().map(|b| b.sha256.as_str()).collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
    }
}
