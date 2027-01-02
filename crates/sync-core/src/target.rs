use crate::{
    blobs::{valid_hash, MAX_BLOB_BYTES},
    config::folder_key,
    crypto::OVERHEAD,
    fs_confined::Directory,
    invalid, sha, Result,
};
use std::path::Path;
use story_core::StoryCoreError::{self, Domain};
mod drive;
pub(crate) use drive::validate_token;
pub use drive::GoogleDriveTarget;

pub const MAX_BUNDLE_JSON_BYTES: usize = 32 * 1024 * 1024;
/// One line can be this long. Pieces are otherwise about a megabyte.
pub const MAX_PIECE_BYTES: usize = 40 * 1024 * 1024;
pub const MAX_META_BYTES: usize = 64 * 1024;
pub const MAX_OBJECT_BYTES: usize = MAX_PIECE_BYTES + OVERHEAD;
pub const META: &str = "meta/sync_meta.json";
pub(crate) const REMOTE: StoryCoreError = Domain("SYNC_REMOTE_ERROR");
pub(crate) const CONFLICT: StoryCoreError = Domain("SYNC_INIT_CONFLICT");
const UNSAFE: StoryCoreError = Domain("SYNC_UNSAFE_PATH");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub size: u64,
    pub version_tag: String,
    pub created_time: Option<String>,
    pub remote_id: Option<String>,
}
#[async_trait::async_trait]
pub trait SyncTarget: Send + Sync {
    fn kind(&self) -> &'static str;
    fn target_key(&self) -> String;
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>>;
    async fn get_bytes(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>>;
    async fn get_bytes_by_id(
        &self,
        name: &str,
        _remote_id: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        self.get_bytes(name, max_bytes).await
    }
    async fn put_bytes(&self, name: &str, data: &[u8]) -> Result<String>;
    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> Result<Option<String>>;
    async fn delete(&self, name: &str) -> Result<()>;
    async fn delete_by_id(&self, _name: &str, _remote_id: &str) -> Result<()> {
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
pub(crate) fn device(name: &str) -> Option<&str> {
    name.strip_prefix("devices/")?
        .strip_suffix(".scsync")
        .filter(|id| valid_id(id))
}
pub fn limit(name: &str) -> Result<usize> {
    if name == META {
        Ok(MAX_META_BYTES)
    } else if device(name).is_some() {
        Ok(MAX_BUNDLE_JSON_BYTES + OVERHEAD)
    } else if name.strip_prefix("pieces/").is_some_and(valid_hash) {
        Ok(MAX_PIECE_BYTES + OVERHEAD)
    } else if name.strip_prefix("blobs/").is_some_and(valid_hash) {
        Ok(MAX_BLOB_BYTES + OVERHEAD)
    } else {
        Err(UNSAFE)
    }
}
pub fn validate_prefix(prefix: &str) -> Result<()> {
    if matches!(prefix, "devices/" | "blobs/" | "pieces/") {
        return Ok(());
    }
    limit(prefix).map(|_| ())
}

pub struct FolderTarget {
    root: Directory,
    key: String,
}
impl FolderTarget {
    pub fn new(data_dir: &Path, folder: &Path) -> Result<Self> {
        let (dir, path) = Directory::external(data_dir, folder, true)?;
        Ok(Self {
            root: dir.child("sandcastle-sync")?,
            key: folder_key(&path),
        })
    }
    pub fn open(data_dir: &Path, folder: &Path) -> Result<Self> {
        Self::new(data_dir, folder)
    }
    fn location<'a>(&self, name: &'a str) -> Result<(Directory, &'a str)> {
        limit(name)?;
        let (dir, leaf) = name.split_once('/').ok_or(UNSAFE)?;
        Ok((self.root.child(dir)?, leaf))
    }
    fn put(&self, name: &str, data: &[u8], replace: bool) -> Result<Option<String>> {
        if data.len() > limit(name)? {
            return Err(invalid());
        }
        let (dir, leaf) = self.location(name)?;
        Ok(dir.write(leaf, data, replace)?.then(|| sha(data)))
    }
    /// Whether a device manifest named like `name`, in any letter case, is already there.
    pub fn has_device_blocking(&self, name: &str) -> Result<bool> {
        let id = device(name).ok_or(UNSAFE)?;
        let leaf = format!("{id}.scsync");
        Ok(self
            .root
            .child("devices")?
            .list(usize::MAX)?
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&leaf)))
    }
    pub fn list_blocking(&self, prefix: &str) -> Result<Vec<RemoteEntry>> {
        validate_prefix(prefix)?;
        let (parent, filter) = prefix.split_once('/').ok_or(UNSAFE)?;
        let dir = self.root.child(parent)?;
        let scope = format!("{}/{parent}", self.key);
        let mut items = Vec::new();
        let leaves = match filter {
            "" => dir.list(usize::MAX)?,
            name if dir.len(name).is_ok() => vec![name.to_owned()],
            _ => vec![],
        };
        for leaf in leaves {
            let name = format!("{parent}/{leaf}");
            let Ok(cap) = limit(&name) else { continue };
            items.push((leaf, name, cap));
        }
        if items.len() < 8 {
            return hash_chunk(&scope, &dir, &items);
        }
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(4)
            .min(items.len());
        let chunk_size = items.len().div_ceil(workers);
        let (dir_ref, folder) = (&dir, scope.as_str());
        enum ChunkWork<'scope> {
            Spawned(std::thread::ScopedJoinHandle<'scope, Result<Vec<RemoteEntry>>>),
            Inline(Result<Vec<RemoteEntry>>),
        }
        std::thread::scope(|scope| {
            let mut tasks = Vec::with_capacity(workers);
            for chunk in items.chunks(chunk_size) {
                match std::thread::Builder::new()
                    .spawn_scoped(scope, move || hash_chunk(folder, dir_ref, chunk))
                {
                    Ok(handle) => tasks.push(ChunkWork::Spawned(handle)),
                    Err(_) => tasks.push(ChunkWork::Inline(hash_chunk(folder, dir_ref, chunk))),
                }
            }
            let mut all = Vec::with_capacity(items.len());
            for task in tasks {
                let part = match task {
                    ChunkWork::Spawned(h) => h.join().map_err(|_| REMOTE)??,
                    ChunkWork::Inline(res) => res?,
                };
                all.extend(part);
            }
            Ok(all)
        })
    }
    pub fn get_bytes_blocking(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        let (dir, leaf) = self.location(name)?;
        dir.read(leaf, max.min(limit(name)?))
    }
    pub fn put_bytes_blocking(&self, name: &str, data: &[u8]) -> Result<String> {
        self.put(name, data, true)?.ok_or(REMOTE)
    }
    pub fn put_bytes_if_absent_blocking(&self, name: &str, data: &[u8]) -> Result<Option<String>> {
        self.put(name, data, false)
    }
    pub fn delete_blocking(&self, name: &str) -> Result<()> {
        let (dir, leaf) = self.location(name)?;
        dir.delete(leaf)
    }
}
fn hash_chunk(
    scope: &str,
    dir: &Directory,
    chunk: &[(String, String, usize)],
) -> Result<Vec<RemoteEntry>> {
    let mut out = Vec::with_capacity(chunk.len());
    for (leaf, name, cap) in chunk {
        let (size, version_tag) = dir.known_hash(scope, leaf, *cap)?;
        out.push(RemoteEntry {
            name: name.clone(),
            size,
            version_tag,
            created_time: None,
            remote_id: None,
        });
    }
    Ok(out)
}

#[async_trait::async_trait]
impl SyncTarget for FolderTarget {
    fn kind(&self) -> &'static str {
        "folder"
    }
    fn target_key(&self) -> String {
        self.key.clone()
    }
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>> {
        self.list_blocking(prefix)
    }
    async fn get_bytes(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        self.get_bytes_blocking(name, max)
    }
    async fn put_bytes(&self, name: &str, data: &[u8]) -> Result<String> {
        self.put_bytes_blocking(name, data)
    }
    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> Result<Option<String>> {
        self.put_bytes_if_absent_blocking(name, data)
    }
    async fn delete(&self, name: &str) -> Result<()> {
        self.delete_blocking(name)
    }
}
