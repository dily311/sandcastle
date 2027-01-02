use super::*;
use std::{io::Seek, sync::Arc};

/// Staging is per data directory, outside the backed-up story store.
pub struct EpubDirectory {
    dir: Arc<Directory>,
    data: PathBuf,
    staging: PathBuf,
}

impl EpubDirectory {
    pub fn prepare(data_dir: &Path, cache_dir: &Path) -> Result<Self> {
        let data = data_dir.canonicalize()?;
        let hash = crate::sha(data.as_os_str().as_encoded_bytes());
        let cache = match Directory::external(&data, cache_dir, false) {
            Ok((dir, _)) => dir,
            Err(Domain("SYNC_TARGET_NOT_FOUND")) => {
                let (parent, name) = external(&data, cache_dir)?;
                parent.child(&name)?
            }
            Err(err) => return Err(err),
        };
        let root = cache.child("epubs")?;
        let staging = cache_dir.join("epubs");
        let (_, staging) = Directory::external(&data, &staging, true)?;
        let dir = Arc::new(root.child(&hash)?);
        Ok(Self { dir, data, staging })
    }

    pub fn stage(&self) -> Result<EpubStagedFile> {
        Ok(EpubStagedFile {
            temp: Temp::create(self.dir.clone())?,
            data: self.data.clone(),
            staging: self.staging.clone(),
        })
    }
}

struct Temp {
    dir: Arc<Directory>,
    file: File,
    name: String,
    published: bool,
}

impl Temp {
    fn create(dir: Arc<Directory>) -> Result<Self> {
        let name = format!(".{}.tmp", story_core::new_id());
        let file = dir.0.create(&name)?;
        Ok(Self {
            dir,
            file,
            name,
            published: false,
        })
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if !self.published {
            self.dir.0.cleanup(&self.file, &self.name);
        }
    }
}

pub struct EpubStagedFile {
    temp: Temp,
    data: PathBuf,
    staging: PathBuf,
}

impl EpubStagedFile {
    pub fn writer(&mut self) -> impl Write + Seek + '_ {
        &mut self.temp.file
    }

    /// Rewind the pinned file for ZIP verification or streaming to a device.
    pub fn reader(&mut self) -> Result<impl Read + Seek + '_> {
        self.temp.file.sync_all()?;
        self.temp.file.rewind()?;
        Ok(&mut self.temp.file)
    }

    /// Do all cross-volume work before entering the actor. Dropping either
    /// stage (including on a rejected transaction) cleans up its own file.
    pub fn prepare_publish(mut self, destination: &Path) -> Result<EpubPendingPublish> {
        let name = destination
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(UNSAFE)?;
        leaf(name)?;
        let (dir, parent) =
            Directory::external(&self.data, destination.parent().ok_or(UNSAFE)?, false)?;
        if !destination
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"))
            || inside(&parent.join(name), &self.staging)
            || inside(&parent.join(name), &self.data)
        {
            return Err(UNSAFE);
        }
        let mut temp = Temp::create(Arc::new(dir))?;
        let len = self.temp.file.metadata()?.len();
        let mut source = self.reader()?;
        let mut buf = vec![0; 128 * 1024];
        let mut expected = Sha256::new();
        let mut remaining = len;
        while remaining > 0 {
            let n = remaining.min(buf.len() as u64) as usize;
            source.read_exact(&mut buf[..n])?;
            expected.update(&buf[..n]);
            temp.file.write_all(&buf[..n])?;
            remaining -= n as u64;
        }
        if source.read(&mut [0])? != 0 {
            return Err(Domain("EPUB_IO_ERROR"));
        }
        temp.file.sync_all()?;
        verify_copy(&mut temp.file, len, expected)?;
        Ok(EpubPendingPublish {
            temp,
            name: name.to_owned(),
        })
    }
}

fn verify_copy(file: &mut File, len: u64, expected: Sha256) -> Result<()> {
    file.rewind()?;
    let mut actual = Sha256::new();
    if file.metadata()?.len() != len
        || io::copy(file, &mut actual)? != len
        || expected.finalize() != actual.finalize()
    {
        return Err(Domain("EPUB_IO_ERROR"));
    }
    Ok(())
}

pub struct EpubPendingPublish {
    temp: Temp,
    name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpubPublishOutcome {
    Published,
    PublishedSyncWarning,
}

impl EpubPendingPublish {
    /// The only step that changes the selected destination. A sync failure
    /// after the same-directory rename must never trigger cleanup of the book.
    pub fn publish(mut self) -> Result<EpubPublishOutcome> {
        let t = &mut self.temp;
        let outcome = match t.dir.0.publish(&t.file, &t.name, &self.name, true) {
            PublishOutcome::Published => EpubPublishOutcome::Published,
            PublishOutcome::FailedAfterPublish(_) => EpubPublishOutcome::PublishedSyncWarning,
            PublishOutcome::FailedBeforePublish(e) => return Err(e),
            PublishOutcome::AlreadyExists => return Err(Domain("EPUB_IO_ERROR")),
        };
        t.published = true;
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publish_copies_first_and_only_renames_after_commit() -> Result<()> {
        let base = tempfile::tempdir()?;
        let data = base.path().join("data");
        let cache = base.path().join("cache");
        let dest = base.path().join("saved.epub");
        std::fs::create_dir(&data)?;
        std::fs::write(&dest, b"prior")?;
        let staging = EpubDirectory::prepare(&data, &cache)?;
        let root = cache.join("epubs").join(crate::sha(
            data.canonicalize()?.as_os_str().as_encoded_bytes(),
        ));
        assert!(root.is_dir());
        let stage = |bytes: &[u8]| -> Result<EpubStagedFile> {
            let mut book = staging.stage()?;
            book.writer().write_all(bytes)?;
            let mut read = Vec::new();
            book.reader()?.read_to_end(&mut read)?;
            assert_eq!(read, bytes);
            Ok(book)
        };
        let tmp_count = || {
            std::fs::read_dir(base.path())
                .unwrap()
                .filter(|e| {
                    e.as_ref()
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|x| x == "tmp")
                })
                .count()
        };
        for bad in [
            data.join("x.epub"),
            root.join("x.epub"),
            base.path().join("x.zip"),
        ] {
            assert!(stage(b"bad")?.prepare_publish(&bad).is_err());
        }
        let pending = stage(b"cancel")?.prepare_publish(&dest)?;
        assert_eq!(tmp_count(), 1);
        assert_eq!(std::fs::read(&dest)?, b"prior");
        drop(pending);
        assert_eq!(tmp_count(), 0);
        assert_eq!(std::fs::read(&dest)?, b"prior");
        let payload = vec![0x55; 300_001];
        let pending = stage(&payload)?.prepare_publish(&dest)?;
        assert_eq!(std::fs::read_dir(root)?.count(), 0);
        assert_eq!(pending.publish()?, EpubPublishOutcome::Published);
        assert_eq!(std::fs::read(&dest)?, payload);
        let pending = stage(b"last")?.prepare_publish(&dest)?;
        FAIL_POST_PUBLISH_FLUSH.with(|flag| flag.set(true));
        let outcome = pending.publish();
        FAIL_POST_PUBLISH_FLUSH.with(|flag| flag.set(false));
        assert_eq!(outcome?, EpubPublishOutcome::PublishedSyncWarning);
        assert_eq!(std::fs::read(&dest)?, b"last");
        let blocked = base.path().join("dir.epub");
        std::fs::create_dir(&blocked)?;
        assert!(stage(b"no")?.prepare_publish(&blocked)?.publish().is_err());
        assert!(blocked.is_dir());
        assert_eq!(tmp_count(), 0);
        Ok(())
    }

    #[test]
    fn copy_verifier_rejects_short_and_equal_length_corruption() -> Result<()> {
        let mut file = tempfile::tempfile()?;
        file.write_all(b"bad")?;
        assert!(verify_copy(&mut file, 4, Sha256::new_with_prefix(b"book")).is_err());
        assert!(verify_copy(&mut file, 3, Sha256::new_with_prefix(b"zip")).is_err());
        Ok(())
    }
}
