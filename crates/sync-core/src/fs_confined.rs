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
pub(crate) struct Directory(Dir);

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
