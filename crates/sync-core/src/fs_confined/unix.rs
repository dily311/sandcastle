use super::*;
use std::{
    ffi::{CStr, CString},
    os::fd::{AsRawFd, FromRawFd},
};

pub(super) struct Dir(File);
fn name(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| UNSAFE)
}
fn open(dir: i32, path: &CStr, flags: i32) -> Result<File> {
    // SAFETY: path is NUL terminated and the returned fd transfers ownership.
    let fd = unsafe {
        libc::openat(
            dir,
            path.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600 as libc::c_int,
        )
    };
    if fd < 0 {
        let e = io::Error::last_os_error();
        return if matches!(e.raw_os_error(), Some(libc::ELOOP | libc::ENOTDIR)) {
            Err(UNSAFE)
        } else {
            Err(e.into())
        };
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
impl Dir {
    pub(super) fn root(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err(UNSAFE);
        }
        // In an app process Android makes /data/user/0 a link to /data/data.
        // Only the system can create it, so it is the one link followed here.
        #[cfg(target_os = "android")]
        let resolved = match path.strip_prefix("/data/user/0") {
            Ok(rest) => Path::new("/data/data").join(rest),
            Err(_) => path.to_path_buf(),
        };
        #[cfg(target_os = "android")]
        let path = resolved.as_path();
        // Android permits traversal of ancestors such as /data without
        // granting enumeration. Only the chosen directory needs a syncable fd.
        #[cfg(any(target_os = "android", target_os = "linux"))]
        let flags = libc::O_DIRECTORY | libc::O_PATH;
        #[cfg(not(any(target_os = "android", target_os = "linux")))]
        let flags = libc::O_DIRECTORY | libc::O_RDONLY;
        let mut dir = open(libc::AT_FDCWD, c"/", flags)?;
        for component in path.components() {
            let s = match component {
                Component::RootDir => continue,
                Component::Normal(s) => s.to_str().ok_or(UNSAFE)?,
                _ => return Err(UNSAFE),
            };
            leaf(s)?;
            dir = open(dir.as_raw_fd(), &name(s)?, flags).map_err(|e| match e {
                StoryCoreError::Io(e) if e.kind() == io::ErrorKind::NotFound => NOT_FOUND,
                other => other,
            })?;
        }
        Ok(Self(open(
            dir.as_raw_fd(),
            c".",
            libc::O_RDONLY | libc::O_DIRECTORY,
        )?))
    }
    pub(super) fn canonical(&self, path: &Path) -> Result<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        let canonical = path.canonicalize().map_err(|_| NOT_FOUND)?;
        let opened = self.0.metadata()?;
        let current = canonical.symlink_metadata()?;
        if (opened.dev(), opened.ino()) != (current.dev(), current.ino()) {
            return Err(UNSAFE);
        }
        Ok(canonical)
    }
    fn fd(&self) -> i32 {
        self.0.as_raw_fd()
    }
    pub(super) fn child(&self, s: &str, create: bool) -> Result<Self> {
        let path = name(s)?;
        if create {
            // SAFETY: fd remains owned by self, path is a single validated component.
            if unsafe { libc::mkdirat(self.fd(), path.as_ptr(), 0o700) } < 0 {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::AlreadyExists {
                    return Err(e.into());
                }
            } else {
                self.0.sync_all()?;
            }
        }
        open(self.fd(), &path, libc::O_RDONLY | libc::O_DIRECTORY)
            .map(Self)
            .map_err(|e| match e {
                StoryCoreError::Io(e) if e.kind() == io::ErrorKind::NotFound => NOT_FOUND,
                other => other,
            })
    }
    pub(super) fn list(&self, max: usize) -> Result<Vec<String>> {
        use std::os::fd::IntoRawFd;
        let fd = open(self.fd(), c".", libc::O_RDONLY | libc::O_DIRECTORY)?.into_raw_fd();
        // SAFETY: fdopendir takes ownership on success. dirent pointers are
        // copied before readdir is called again and the stream is always closed.
        unsafe {
            let dir = libc::fdopendir(fd);
            if dir.is_null() {
                let err = io::Error::last_os_error();
                libc::close(fd);
                return Err(err.into());
            }
            let mut entries = Vec::new();
            let result = loop {
                let entry = libc::readdir(dir);
                if entry.is_null() {
                    break Ok(entries);
                }
                let Ok(s) = CStr::from_ptr((*entry).d_name.as_ptr()).to_str() else {
                    break Err(UNSAFE);
                };
                if s == "." || s == ".." {
                    continue;
                }
                if entries.len() >= max {
                    break Err(crate::invalid());
                }
                entries.push(s.to_owned());
            };
            libc::closedir(dir);
            result
        }
    }
    pub(super) fn file(&self, s: &str) -> Result<File> {
        use std::os::unix::fs::MetadataExt;
        let file = open(self.fd(), &name(s)?, libc::O_RDONLY | libc::O_NONBLOCK)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(UNSAFE);
        }
        Ok(file)
    }
    pub(super) fn create(&self, s: &str) -> Result<File> {
        open(
            self.fd(),
            &name(s)?,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        )
    }
    pub(super) fn publish(
        &self,
        _file: &File,
        temp: &str,
        dest: &str,
        replace: bool,
    ) -> PublishOutcome {
        let from = match name(temp) {
            Ok(s) => s,
            Err(e) => return PublishOutcome::FailedBeforePublish(e),
        };
        let to = match name(dest) {
            Ok(s) => s,
            Err(e) => return PublishOutcome::FailedBeforePublish(e),
        };
        let fd = self.fd();
        // Android forbids hard links, so create-only is a check and a rename.
        #[cfg(target_os = "android")]
        if !replace {
            match self.file(dest) {
                Ok(_) => return PublishOutcome::AlreadyExists,
                Err(StoryCoreError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return PublishOutcome::FailedBeforePublish(e),
            }
        }
        // SAFETY: paths are single components relative to this pinned directory.
        let status = unsafe {
            if replace || cfg!(target_os = "android") {
                libc::renameat(fd, from.as_ptr(), fd, to.as_ptr())
            } else {
                libc::linkat(fd, from.as_ptr(), fd, to.as_ptr(), 0)
            }
        };
        if status < 0 {
            let e = io::Error::last_os_error();
            if !replace && e.kind() == io::ErrorKind::AlreadyExists {
                return PublishOutcome::AlreadyExists;
            }
            return PublishOutcome::FailedBeforePublish(e.into());
        }
        if !replace && !cfg!(target_os = "android") {
            if let Err(e) = self.delete(temp) {
                return PublishOutcome::FailedAfterPublish(e);
            }
        }
        match self.flush() {
            Ok(()) => PublishOutcome::Published,
            Err(e) => PublishOutcome::FailedAfterPublish(e),
        }
    }
    fn flush(&self) -> Result<()> {
        #[cfg(test)]
        super::check_test_flush_fault()?;
        self.0.sync_all()?;
        Ok(())
    }
    pub(super) fn delete(&self, s: &str) -> Result<()> {
        let path = name(s)?;
        // SAFETY: no following symlinks or directory deletion.
        if unsafe { libc::unlinkat(self.fd(), path.as_ptr(), 0) } < 0 {
            return Err(io::Error::last_os_error().into());
        }
        self.0.sync_all()?;
        Ok(())
    }
    pub(super) fn cleanup(&self, _file: &File, temp: &str) {
        let _ = self.delete(temp);
    }
}
