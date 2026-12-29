use super::*;
use std::{
    io::{Seek, SeekFrom},
    path::Path,
};
use uuid::Uuid;

/// Only generated UUID leaves are writable. Pin both directories for the
/// lifetime of a transfer. Never reopen a partial file by its pathname.
pub struct TransferDirectory {
    dir: Directory,
    path: std::path::PathBuf,
}

impl TransferDirectory {
    pub fn prepare(data: &Path, cache: &Path, inbox: bool) -> Result<Self> {
        std::fs::create_dir_all(cache)?;
        let (cache_dir, _) = Directory::external(data, cache, false)?;
        let name = if inbox { "inbox" } else { "outbox" };
        let root = cache_dir.child("device_link")?;
        let path = cache.join("device_link");
        Directory::external(data, &path, true)?;
        root.child(name)?;
        let path = path.join(name);
        let (dir, _) = Directory::external(data, &path, true)?;
        Ok(Self { dir, path })
    }
    pub fn path(&self, id: Uuid) -> std::path::PathBuf {
        self.path.join(format!("{id}.scbk"))
    }
    pub fn cleanup_stale_transfer_files(&self) -> Result<()> {
        for name in self.dir.list(100_000)? {
            if name.ends_with(".tmp") || name.ends_with(".part") || name.ends_with(".scbk") {
                self.dir.delete(&name)?;
            }
        }
        Ok(())
    }
    pub fn remove(&self, id: Uuid) -> Result<()> {
        self.dir.delete(&format!("{id}.scbk"))
    }
    pub fn start(self: &std::sync::Arc<Self>, id: Uuid) -> Result<TransferPart> {
        let leaf = format!("{id}.part");
        let file = self.dir.0.create(&leaf)?;
        Ok(TransferPart {
            dir: self.clone(),
            file,
            leaf,
            id,
            offset: 0,
            published: false,
        })
    }

    pub fn available_bytes(&self) -> Result<u64> {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let path: Vec<u16> = self.path.as_os_str().encode_wide().chain([0]).collect();
            let mut free = 0;
            // SAFETY: path is terminated, and free is a writable u64.
            if unsafe {
                windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                    path.as_ptr(),
                    &mut free,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            Ok(free)
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let path =
                std::ffi::CString::new(self.path.as_os_str().as_bytes()).map_err(|_| UNSAFE)?;
            let mut stat = std::mem::MaybeUninit::uninit();
            // SAFETY: path is terminated and stat is initialized on success.
            let stat = unsafe {
                if libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) != 0 {
                    return Err(io::Error::last_os_error().into());
                }
                stat.assume_init()
            };
            #[allow(clippy::unnecessary_cast)]
            Ok((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
        }
    }
}

pub struct TransferPart {
    dir: std::sync::Arc<TransferDirectory>,
    file: File,
    leaf: String,
    id: Uuid,
    offset: u64,
    published: bool,
}
impl Drop for TransferPart {
    fn drop(&mut self) {
        if !self.published {
            self.dir.dir.0.cleanup(&self.file, &self.leaf);
        }
    }
}
impl TransferPart {
    pub fn offset(&self) -> u64 {
        self.offset
    }
    pub fn reset(&mut self) -> Result<()> {
        self.file.set_len(0)?;
        self.offset = 0;
        Ok(())
    }
    pub fn append(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        let end = offset.checked_add(data.len() as u64).ok_or(UNSAFE)?;
        if offset != self.offset
            || end > MAX_STREAMING_BACKUP_FILE_BYTES
            || self.file.metadata()?.len() != offset
        {
            return Err(UNSAFE);
        }
        self.file.seek(SeekFrom::Start(offset))?;
        if let Err(e) = self.file.write_all(data) {
            self.file.set_len(offset)?;
            return Err(e.into());
        }
        self.offset = end;
        Ok(())
    }
    pub fn publish(
        mut self,
        len: u64,
        sha: &str,
    ) -> Result<crate::backup::BackupArchiveManifestV1> {
        self.file.sync_all()?;
        let manifest = crate::backup::verify_transfer(&mut self.file, len, sha)?;
        let dest = format!("{}.scbk", self.id);
        match self.dir.dir.0.publish(&self.file, &self.leaf, &dest, true) {
            PublishOutcome::Published => {
                self.published = true;
                Ok(manifest)
            }
            PublishOutcome::AlreadyExists => Err(UNSAFE),
            PublishOutcome::FailedAfterPublish(e) | PublishOutcome::FailedBeforePublish(e) => {
                Err(e)
            }
        }
    }
}

/// Bound memory and stop reading even if a remote consumer stops polling.
pub fn transfer_stream(
    file: File,
    mut cancel: tokio::sync::watch::Receiver<bool>,
) -> tokio_util::io::ReaderStream<tokio::io::DuplexStream> {
    let (mut writer, reader) = tokio::io::duplex(256 * 1024);
    tokio::spawn(async move {
        let mut file = tokio::fs::File::from_std(file);
        tokio::select! {
            biased;
            _=cancel.wait_for(|v|*v)=>{},
            _=tokio::io::copy(&mut file,&mut writer)=>{},
        }
    });
    tokio_util::io::ReaderStream::with_capacity(reader, 64 * 1024)
}
