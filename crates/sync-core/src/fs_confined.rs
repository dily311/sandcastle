//! All user-selected paths are validated before opening or publishing files.
//! Retain the directory handles across each entire operation.
use crate::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, SystemTime},
};
use story_core::StoryCoreError::{self, Domain};
mod epub;
pub use epub::*;
mod transfer;
pub use transfer::*;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::Dir;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Dir;

pub const MAX_STREAMING_BACKUP_FILE_BYTES: u64 = 64 * 1024 * 1024 * 1024;
const UNSAFE: StoryCoreError = Domain("SYNC_UNSAFE_PATH");
const NOT_FOUND: StoryCoreError = Domain("SYNC_TARGET_NOT_FOUND");
pub struct Directory(Dir);

#[derive(Debug, thiserror::Error)]
pub enum ConfinedReadError {
    #[error("Missing file or directory")]
    NotFound,
    #[error("Access denied")]
    PermissionDenied,
    #[error("Read failed")]
    IoFailure(#[source] io::Error),
    #[error("Unsafe path")]
    UnsafePath,
    #[error("File exceeds size limit")]
    SizeExceeded,
    #[error("File length differs from registration")]
    LengthMismatch,
}

impl From<io::Error> for ConfinedReadError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::IoFailure(e),
        }
    }
}

impl From<StoryCoreError> for ConfinedReadError {
    fn from(e: StoryCoreError) -> Self {
        match e {
            StoryCoreError::Io(e) => e.into(),
            Domain("SYNC_UNSAFE_PATH") => Self::UnsafePath,
            other => Self::IoFailure(io::Error::other(other)),
        }
    }
}

type ReadResult<T> = std::result::Result<T, ConfinedReadError>;

// Preserve the legacy directory API's public error codes.
fn directory_error(e: StoryCoreError) -> StoryCoreError {
    match e {
        StoryCoreError::Io(e) if e.kind() == io::ErrorKind::NotFound => NOT_FOUND,
        #[cfg(windows)]
        _ => UNSAFE,
        #[cfg(unix)]
        other => other,
    }
}

pub(super) enum PublishOutcome {
    Published,
    AlreadyExists,
    FailedBeforePublish(StoryCoreError),
    FailedAfterPublish(StoryCoreError),
}

#[cfg(test)]
std::thread_local! {
    static FAIL_POST_PUBLISH_FLUSH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn check_test_flush_fault() -> io::Result<()> {
    if FAIL_POST_PUBLISH_FLUSH.with(std::cell::Cell::get) {
        return Err(io::Error::other("simulated post-publish flush failure"));
    }
    Ok(())
}

fn leaf(name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['\\', '/', ':', '\0'])
        || name.ends_with([' ', '.'])
    {
        return Err(UNSAFE);
    }
    Ok(())
}

fn inside(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        Path::new(&a.to_string_lossy().to_lowercase())
            .starts_with(b.to_string_lossy().to_lowercase())
    }
    #[cfg(unix)]
    {
        a.starts_with(b)
    }
}

/// Directory handle for existing, user-selected content. No create or publish API.
pub struct ExternalDir(Directory);

#[derive(Debug, PartialEq, Eq)]
pub struct ConfinedEntry {
    pub name: String,
    pub is_dir: bool,
}

impl ExternalDir {
    pub fn open_existing_dir(
        data_dir: &Path,
        path: &Path,
        reject_data_dir_ancestor: bool,
    ) -> Result<(Self, PathBuf)> {
        let (dir, canonical) = Directory::external(data_dir, path, reject_data_dir_ancestor)?;
        Ok((Self(dir), canonical))
    }
    pub fn child_existing(&self, name: &str) -> Result<Self> {
        self.0.child_existing(name).map(Self)
    }
    pub fn open_file_read(&self, name: &str) -> Result<File> {
        self.0.open_file_read(name)
    }
    pub fn list_entries(&self, max: usize) -> Result<Vec<ConfinedEntry>> {
        self.0.list_entries(max)
    }
}

impl Directory {
    /// Read one app-owned child file through confined directory handles.
    pub fn open_child_file_read(root: &Path, folder: &str, name: &str) -> Result<File> {
        Self::open(root)?
            .child_existing(folder)?
            .open_file_read(name)
    }

    /// Atomically replace one device-local file while pinning both parent directories.
    /// Neither component may be a path or traverse a reparse point.
    pub fn write_child_file(root: &Path, folder: &str, name: &str, bytes: &[u8]) -> Result<()> {
        Self::open(root)?.child(folder)?.write(name, bytes, true)?;
        Ok(())
    }

    pub fn open_readonly_with_cause(path: &Path) -> ReadResult<Self> {
        Ok(Self(Dir::root_readonly(path)?))
    }

    pub fn child_readonly_with_cause(&self, name: &str) -> ReadResult<Self> {
        leaf(name)?;
        Ok(Self(self.0.child_readonly(name)?))
    }

    pub fn read_exact_with_cause(
        &self,
        name: &str,
        expected_len: u64,
        max_len: u64,
    ) -> ReadResult<Vec<u8>> {
        leaf(name)?;
        let mut file = self.0.file(name)?;
        let check = |len| {
            if len > max_len || expected_len > max_len {
                Err(ConfinedReadError::SizeExceeded)
            } else if len != expected_len {
                Err(ConfinedReadError::LengthMismatch)
            } else {
                Ok(())
            }
        };
        check(file.metadata()?.len())?;
        let size = usize::try_from(expected_len).map_err(|_| ConfinedReadError::SizeExceeded)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(io::Error::other)?;
        bytes.resize(size, 0);
        file.read_exact(&mut bytes).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => ConfinedReadError::LengthMismatch,
            _ => e.into(),
        })?;
        let extra = file.read(&mut [0u8])?;
        check(file.metadata()?.len())?;
        if extra != 0 {
            return Err(ConfinedReadError::LengthMismatch);
        }
        Ok(bytes)
    }

    fn child_existing(&self, name: &str) -> Result<Self> {
        leaf(name)?;
        self.0.child(name, false).map(Self)
    }
    fn open_file_read(&self, name: &str) -> Result<File> {
        leaf(name)?;
        let file = self.0.file(name)?;
        if !file.metadata()?.is_file() {
            return Err(UNSAFE);
        }
        Ok(file)
    }
    fn list_entries(&self, max: usize) -> Result<Vec<ConfinedEntry>> {
        let mut entries = Vec::new();
        for name in self.0.list(max)? {
            let is_dir = self.child_existing(&name).is_ok();
            if is_dir || self.open_file_read(&name).is_ok() {
                entries.push(ConfinedEntry { name, is_dir });
            }
        }
        Ok(entries)
    }

    pub(crate) fn open(path: &Path) -> Result<Self> {
        Dir::root(path).map(Self)
    }
    pub(crate) fn external(data_dir: &Path, path: &Path, folder: bool) -> Result<(Self, PathBuf)> {
        let dir = Self::open(path)?;
        let protected = data_dir.canonicalize().map_err(|_| UNSAFE)?;
        #[cfg(windows)]
        let canonical = dir.0.canonical()?;
        #[cfg(unix)]
        let canonical = dir.0.canonical(path)?;
        if inside(&canonical, &protected) || (folder && inside(&protected, &canonical)) {
            return Err(UNSAFE);
        }
        Ok((dir, canonical))
    }
    pub(crate) fn child(&self, name: &str) -> Result<Self> {
        leaf(name)?;
        self.0.child(name, true).map(Self)
    }
    pub(crate) fn list(&self, max: usize) -> Result<Vec<String>> {
        self.0.list(max)
    }
    pub(crate) fn len(&self, name: &str) -> Result<u64> {
        leaf(name)?;
        Ok(self.0.file(name)?.metadata()?.len())
    }
    pub(crate) fn stream_hash(&self, name: &str, max: usize) -> Result<(u64, String)> {
        leaf(name)?;
        let mut file = self.0.file(name)?;
        let len = file.metadata()?.len();
        if len > max as u64 {
            return Err(crate::invalid());
        }
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            total = total.checked_add(n as u64).ok_or_else(crate::invalid)?;
            if total > max as u64 {
                return Err(crate::invalid());
            }
            hasher.update(&buf[..n]);
        }
        Ok((total, format!("{:x}", hasher.finalize())))
    }
    /// The same, but a file that has not changed since it was last read is not read again.
    /// `scope` says which folder this is.
    pub(crate) fn known_hash(&self, scope: &str, name: &str, max: usize) -> Result<(u64, String)> {
        type Known = HashMap<(String, String), (u64, SystemTime, String)>;
        static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
        // Two writes this close together can carry the same time.
        const SETTLED: Duration = Duration::from_secs(3);
        leaf(name)?;
        let meta = self.0.file(name)?.metadata()?;
        let (len, at) = (meta.len(), meta.modified()?);
        let key = (scope.to_owned(), name.to_owned());
        let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, hash)) = known()
            .get(&key)
            .filter(|(size, time, _)| (*size, *time) == (len, at) && len <= max as u64)
        {
            return Ok((len, hash.clone()));
        }
        let found = self.stream_hash(name, max)?;
        if at.elapsed().is_ok_and(|age| age > SETTLED) && found.0 == len {
            known().insert(key, (len, at, found.1.clone()));
        }
        Ok(found)
    }
    pub(crate) fn read(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        leaf(name)?;
        let file = self.0.file(name)?;
        let len = file.metadata()?.len();
        if len > max as u64 {
            return Err(crate::invalid());
        }
        let mut bytes = Vec::with_capacity(len as usize);
        file.take((max as u64).checked_add(1).ok_or_else(crate::invalid)?)
            .read_to_end(&mut bytes)?;
        if bytes.len() > max {
            return Err(crate::invalid());
        }
        Ok(bytes)
    }
    pub(crate) fn delete(&self, name: &str) -> Result<()> {
        leaf(name)?;
        self.0.delete(name)
    }
    pub(crate) fn write(&self, name: &str, data: &[u8], replace: bool) -> Result<bool> {
        leaf(name)?;
        match self.0.file(name) {
            Ok(_) if !replace => return Ok(false),
            Ok(_) => {}
            Err(StoryCoreError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let temp = format!(".{}.tmp", story_core::new_id());
        let mut file = self.0.create(&temp)?;
        if let Err(e) = file.write_all(data).and_then(|()| file.sync_all()) {
            self.0.cleanup(&file, &temp);
            return Err(e.into());
        }
        match self.0.publish(&file, &temp, name, replace) {
            PublishOutcome::Published => Ok(true),
            PublishOutcome::AlreadyExists => {
                self.0.cleanup(&file, &temp);
                Ok(false)
            }
            PublishOutcome::FailedBeforePublish(e) => {
                self.0.cleanup(&file, &temp);
                Err(e)
            }
            PublishOutcome::FailedAfterPublish(e) => Err(e),
        }
    }
}

/// Keep the staging directory and source pinned across a native save dialog.
pub struct StagedOutput {
    dir: Directory,
    name: String,
    source: File,
}

impl StagedOutput {
    pub fn open(root: &Path, id: &str, name: &str) -> Result<Self> {
        let dir = Directory::open(root)?.child_existing(id)?;
        let source = dir.open_file_read(name)?;
        Ok(Self {
            dir,
            name: name.to_owned(),
            source,
        })
    }

    pub fn save(mut self, staging: &Path, destination: &Path) -> Result<()> {
        write_external_stream(staging, destination, |out| {
            let mut buffer = vec![0; 1024 * 1024];
            loop {
                let n = self.source.read(&mut buffer)?;
                if n == 0 {
                    return Ok(());
                }
                out.write_all(&buffer[..n])?;
            }
        })?;
        drop(self.source);
        self.dir.delete(&self.name)
    }
}

fn external(data_dir: &Path, path: &Path) -> Result<(Directory, String)> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(UNSAFE)?;
    leaf(name)?;
    let (dir, canonical) = Directory::external(data_dir, path.parent().ok_or(UNSAFE)?, false)?;
    if inside(&canonical.join(name), &data_dir.canonicalize()?) {
        return Err(UNSAFE);
    }
    Ok((dir, name.to_owned()))
}
pub fn open_external_read(data_dir: &Path, path: &Path) -> Result<(File, u64)> {
    let (dir, name) = external(data_dir, path)?;
    let file = dir.0.file(&name).map_err(|e| {
        if e.code() == "SYNC_UNSAFE_PATH" {
            e
        } else {
            Domain("BACKUP_INVALID")
        }
    })?;
    let len = file.metadata().map_err(|_| Domain("BACKUP_INVALID"))?.len();
    Ok((file, len))
}
pub fn write_external_stream<F>(data_dir: &Path, path: &Path, write_fn: F) -> Result<()>
where
    F: FnOnce(&mut File) -> Result<()>,
{
    let (dir, name) = external(data_dir, path)?;
    let temp = format!(".{}.tmp", story_core::new_id());
    let mut file = dir.0.create(&temp)?;
    if let Err(e) = write_fn(&mut file).and_then(|()| Ok(file.sync_all()?)) {
        dir.0.cleanup(&file, &temp);
        return Err(e);
    }
    match dir.0.publish(&file, &temp, &name, true) {
        PublishOutcome::Published => Ok(()),
        PublishOutcome::AlreadyExists => {
            dir.0.cleanup(&file, &temp);
            Err(Domain("BACKUP_INVALID"))
        }
        PublishOutcome::FailedBeforePublish(e) => {
            dir.0.cleanup(&file, &temp);
            Err(e)
        }
        PublishOutcome::FailedAfterPublish(e) => Err(e),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readonly_chain_never_creates_and_checks_handle_lengths() {
        use ConfinedReadError::*;
        let base = tempfile::tempdir().unwrap();
        let path = base.path().join("root");
        assert!(matches!(
            Directory::open_readonly_with_cause(&path),
            Err(NotFound)
        ));
        assert!(!path.exists());
        std::fs::create_dir(&path).unwrap();
        let root = Directory::open_readonly_with_cause(&path).unwrap();
        assert!(matches!(
            root.child_readonly_with_cause("blobs"),
            Err(NotFound)
        ));
        assert!(!path.join("blobs").exists());
        for bad in ["..", "x:y", "a/b", "a\\b", "bad."] {
            assert!(matches!(
                root.child_readonly_with_cause(bad),
                Err(UnsafePath)
            ));
            assert!(matches!(
                root.read_exact_with_cause(bad, 0, 0),
                Err(UnsafePath)
            ));
        }
        let dir = root.child("blobs").unwrap();
        assert!(matches!(
            dir.read_exact_with_cause("file", 0, 1),
            Err(NotFound)
        ));
        dir.write("file", b"abc", false).unwrap();
        assert!(matches!(
            dir.child_readonly_with_cause("file"),
            Err(UnsafePath)
        ));
        assert!(matches!(
            root.read_exact_with_cause("blobs", 3, 3),
            Err(UnsafePath)
        ));
        assert!(matches!(
            dir.read_exact_with_cause("file", 2, 2),
            Err(SizeExceeded)
        ));
        assert!(matches!(
            dir.read_exact_with_cause("file", 4, 3),
            Err(SizeExceeded)
        ));
        for len in [2, 4] {
            assert!(matches!(
                dir.read_exact_with_cause("file", len, 4),
                Err(LengthMismatch)
            ));
        }
        assert_eq!(dir.read_exact_with_cause("file", 3, 3).unwrap(), b"abc");
        let path = path.join("blobs");
        std::fs::hard_link(path.join("file"), path.join("alias")).unwrap();
        assert!(matches!(
            dir.read_exact_with_cause("file", 3, 3),
            Err(UnsafePath)
        ));
    }

    #[cfg(windows)]
    #[test]
    fn sharing_violations_survive_at_every_read_boundary() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
        let base = tempfile::tempdir().unwrap();
        let data = base.path().join("data");
        let blobs = data.join("blobs");
        std::fs::create_dir_all(&blobs).unwrap();
        let hash = crate::sha(b"hello");
        let file = blobs.join(&hash);
        std::fs::write(&file, b"hello").unwrap();
        let lock = |path: &Path| {
            File::options()
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .unwrap()
        };
        let check = || {
            assert!(
                matches!(crate::blobs::read_exact_registered(&data, &hash, 5),
            Err(crate::blobs::BlobReadError::IoFailure(e)) if e.raw_os_error() == Some(32))
            )
        };
        let hold = lock(&data);
        check();
        drop(hold);
        let hold = lock(&blobs);
        check();
        drop(hold);
        let _hold = lock(&file);
        check();
    }

    #[cfg(unix)]
    #[test]
    fn permissions_survive_at_every_read_boundary() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let data = base.path().join("data");
        let blobs = data.join("blobs");
        std::fs::create_dir_all(&blobs).unwrap();
        let hash = crate::sha(b"hello");
        let file = blobs.join(&hash);
        std::fs::write(&file, b"hello").unwrap();
        for path in [&data, &blobs, &file] {
            let original = path.metadata().unwrap().permissions();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0)).unwrap();
            let result = crate::blobs::read_exact_registered(&data, &hash, 5);
            let privileged = File::open(path).is_ok();
            std::fs::set_permissions(path, original).unwrap();
            if !privileged {
                assert!(matches!(
                    result,
                    Err(crate::blobs::BlobReadError::PermissionDenied)
                ));
            }
        }
    }
    fn write_external(data_dir: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
        write_external_stream(data_dir, path, |file| Ok(file.write_all(bytes)?))
    }
    #[test]
    fn a_file_is_read_again_only_after_it_changed() {
        let base = tempfile::tempdir().unwrap();
        let dir = Directory::open(base.path()).unwrap();
        let scope = base.path().to_string_lossy().into_owned();
        let long_ago = SystemTime::now() - Duration::from_secs(60);
        let put = |bytes: &[u8], at: SystemTime| {
            let mut file = File::create(base.path().join("picture")).unwrap();
            file.write_all(bytes).unwrap();
            file.set_modified(at).unwrap();
        };
        let hash = || dir.known_hash(&scope, "picture", 10).unwrap().1;
        put(b"one", long_ago);
        let first = hash();
        // Nothing on the outside tells these apart, so the file was not read.
        put(b"two", long_ago);
        assert_eq!(hash(), first);
        put(b"two", long_ago + Duration::from_secs(1));
        assert_ne!(hash(), first);
        std::fs::remove_file(base.path().join("picture")).unwrap();
        assert!(dir.known_hash(&scope, "picture", 10).is_err());
    }
    #[test]
    fn replacement_create_only_and_exclusion() {
        let base = tempfile::tempdir().unwrap();
        let data = base.path().join("private");
        std::fs::create_dir(&data).unwrap();
        let dir = Directory::open(base.path()).unwrap();
        assert!(Directory::external(&data, base.path(), true).is_err());
        std::fs::create_dir(data.join("inside")).unwrap();
        assert!(Directory::external(&data, &data, true).is_err());
        assert!(Directory::external(&data, &data.join("inside"), true).is_err());
        assert!(write_external(&data, &data.join("story.db"), b"unsafe").is_err());
        assert!(dir.write("file", b"first", false).unwrap());
        assert!(!dir.write("file", b"second", false).unwrap());
        assert_eq!(dir.read("file", 10).unwrap(), b"first");
        assert!(dir.write("file", b"second", true).unwrap());
        assert!(dir.read("file", 5).is_err());
        assert_eq!(dir.read("file", 6).unwrap(), b"second");
        assert!(dir.read("../file", 10).is_err());
        let link = base.path().join("link");
        #[cfg(unix)]
        let symlink = std::os::unix::fs::symlink(&data, &link);
        #[cfg(windows)]
        let symlink = std::os::windows::fs::symlink_dir(&data, &link);
        #[cfg(windows)]
        if symlink.is_err() {
            // Junctions don't require the developer-mode symlink privilege.
            assert!(std::process::Command::new("cmd.exe")
                .current_dir(base.path())
                .args(["/D", "/C", "mklink", "/J", "link", "private"])
                .output()
                .unwrap()
                .status
                .success());
        }
        #[cfg(unix)]
        symlink.unwrap();
        assert!(Directory::open(&link).is_err());
        for path in [&link, &link.join("inside")] {
            assert!(matches!(
                Directory::open_readonly_with_cause(path),
                Err(ConfinedReadError::UnsafePath)
            ));
        }
        assert!(matches!(
            dir.child_readonly_with_cause("link"),
            Err(ConfinedReadError::UnsafePath)
        ));
        assert!(matches!(
            dir.read_exact_with_cause("link", 0, 0),
            Err(ConfinedReadError::UnsafePath)
        ));
        assert!(Directory::open(&link.join("inside")).is_err());
        assert!(dir.child("link").is_err());
        let (external, _) = ExternalDir::open_existing_dir(&data, base.path(), false).unwrap();
        assert!(external.child_existing("link").is_err());
        assert!(external.open_file_read("link").is_err());
        assert!(!external
            .list_entries(10)
            .unwrap()
            .iter()
            .any(|e| e.name == "link"));
    }
    #[test]
    fn external_read_only_rejects_unsafe_components_and_protected_paths() {
        let base = tempfile::tempdir().unwrap();
        let data = base.path().join("data");
        let path = base.path().join("songs");
        std::fs::create_dir_all(data.join("inside")).unwrap();
        std::fs::create_dir(&path).unwrap();
        for p in [&data, &data.join("inside"), base.path()] {
            assert!(ExternalDir::open_existing_dir(&data, p, true).is_err());
        }
        let (dir, _) = ExternalDir::open_existing_dir(&data, &path, true).unwrap();
        for bad in ["..", "song.mp3:stream", "a/b", "a\\b", "x."] {
            assert!(dir.child_existing(bad).is_err());
            assert!(dir.open_file_read(bad).is_err());
        }
        assert!(dir.child_existing("missing").is_err());
        assert!(!path.join("missing").exists());
        std::fs::write(path.join("song.mp3"), b"ok").unwrap();
        assert!(!dir.list_entries(1).unwrap()[0].is_dir);
        assert!(dir.open_file_read("song.mp3").is_ok());
    }

    #[test]
    fn post_publish_flush_failure_preserves_published_destination() {
        struct FaultGuard;
        impl Drop for FaultGuard {
            fn drop(&mut self) {
                FAIL_POST_PUBLISH_FLUSH.with(|f| f.set(false));
            }
        }
        let base = tempfile::tempdir().unwrap();
        let data = base.path().join("private");
        let ext = base.path().join("external");
        std::fs::create_dir(&data).unwrap();
        std::fs::create_dir(&ext).unwrap();

        let dir = Directory::open(&ext).unwrap();
        assert!(dir.write("dest", b"original", false).unwrap());
        assert_eq!(dir.read("dest", 64).unwrap(), b"original");

        // 1) Directory::write(replace = true) post-publish flush error MUST NOT delete destination
        FAIL_POST_PUBLISH_FLUSH.with(|f| f.set(true));
        let _guard = FaultGuard;
        assert!(dir.write("dest", b"replacement", true).is_err());
        assert_eq!(dir.read("dest", 64).unwrap(), b"replacement");
        assert_eq!(dir.list(10).unwrap(), vec!["dest".to_owned()]);

        // 2) Directory::write(replace = false) post-publish flush error MUST leave newly published file intact
        assert!(dir.write("created_once", b"fresh", false).is_err());
        assert_eq!(dir.read("created_once", 64).unwrap(), b"fresh");
        let mut listed = dir.list(10).unwrap();
        listed.sort();
        assert_eq!(listed, vec!["created_once".to_owned(), "dest".to_owned()]);

        // 3) write_external_stream post-publish flush error MUST leave streamed destination intact
        FAIL_POST_PUBLISH_FLUSH.with(|f| f.set(false));
        let archive_path = ext.join("archive.scbackup");
        write_external(&data, &archive_path, b"v1-prior").unwrap();
        FAIL_POST_PUBLISH_FLUSH.with(|f| f.set(true));
        assert!(write_external_stream(&data, &archive_path, |f| {
            f.write_all(b"v2-published")?;
            Ok(())
        })
        .is_err());
        FAIL_POST_PUBLISH_FLUSH.with(|f| f.set(false));
        assert_eq!(std::fs::read(&archive_path).unwrap(), b"v2-published");

        // 4) Pre-publish stream error still cleans up temp file and leaves prior destination intact
        assert!(write_external_stream(&data, &archive_path, |f| {
            f.write_all(b"aborted-partial")?;
            Err(Domain("BACKUP_INVALID"))
        })
        .is_err());
        assert_eq!(std::fs::read(&archive_path).unwrap(), b"v2-published");
        let mut after = dir.list(10).unwrap();
        after.sort();
        assert_eq!(
            after,
            vec![
                "archive.scbackup".to_owned(),
                "created_once".to_owned(),
                "dest".to_owned()
            ]
        );
    }
}
