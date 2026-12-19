//! Exclusive OS-backed process ownership lock (Phase 0 P0.5).
//!
//! Acquired BEFORE modifying `session.json` or running SQLite recovery.
//! Uses stdlib `File::try_lock()` (OS `LockFileEx` on Windows, `flock` on Unix/Android),
//! which is automatically released by the OS kernel if the process terminates abruptly.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum InstanceLockError {
    #[error("another Sandcastle v3 instance already owns {path}")]
    AlreadyRunning { path: PathBuf },
    #[error("failed to acquire instance lock at {path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
}

pub struct InstanceLock {
    _file: File,
    path: PathBuf,
}

impl InstanceLock {
    pub fn acquire(app_data_dir: &Path) -> Result<Self, InstanceLockError> {
        let state_dir = app_data_dir.join("state");
        std::fs::create_dir_all(&state_dir).map_err(|source| InstanceLockError::Io {
            path: state_dir.clone(),
            source,
        })?;
        let path = state_dir.join("instance.lock");
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| InstanceLockError::Io {
                path: path.clone(),
                source,
            })?;

        match file.try_lock() {
            Ok(()) => {
                let _ = file.set_len(0);
                let _ = writeln!(file, "pid={}", std::process::id());
                let _ = file.flush();
                Ok(Self { _file: file, path })
            }
            Err(TryLockError::WouldBlock) => Err(InstanceLockError::AlreadyRunning { path }),
            Err(TryLockError::Error(source)) => Err(InstanceLockError::Io { path, source }),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Intentionally leaks the OS file handle until process termination so no second
    /// instance can open the DB while an unclosed actor/worker might still be alive.
    pub fn retain_until_process_exit(self) {
        std::mem::forget(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_is_rejected_until_first_drops() {
        let dir = tempfile::tempdir().unwrap();
        let first = InstanceLock::acquire(dir.path()).unwrap();
        let second = InstanceLock::acquire(dir.path());
        assert!(matches!(second, Err(InstanceLockError::AlreadyRunning { .. })));
        drop(first);
        let third = InstanceLock::acquire(dir.path());
        assert!(third.is_ok());
    }
}
