//! Clean-exit session sentinel (Phase 0 observability).
//!
//! Note: An unclean sentinel indicates missing graceful shutdown evidence, NOT a
//! confirmed crash cause. DB recovery always inspects persisted DB rows regardless.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub session_id: String,
    pub pid: u32,
    pub process_started_at_ms: i64,
    pub app_version: String,
    pub build_profile: String,
    pub clean_exit: bool,
    pub exit_reason: Option<String>,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone)]
pub struct PreviousSessionReport {
    pub unclean: bool,
    pub corrupt: bool,
    pub previous_session_id: Option<String>,
    pub previous_exit_reason: Option<String>,
}

pub struct SessionSentinel {
    path: PathBuf,
    current: SessionRecord,
    previous: PreviousSessionReport,
}

impl SessionSentinel {
    pub fn path_for(app_data_dir: &Path) -> PathBuf {
        app_data_dir.join("state").join("session.json")
    }

    /// Reads any previous sentinel (tolerating missing/corrupt files) and writes
    /// a new active sentinel with `clean_exit = false`.
    pub fn start(app_data_dir: &Path) -> Result<Self, std::io::Error> {
        let path = Self::path_for(app_data_dir);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let previous = Self::inspect_previous(&path);
        let now = chrono::Utc::now().timestamp_millis();
        let build_profile = if cfg!(debug_assertions) { "debug" } else { "release" };
        let current = SessionRecord {
            session_id: uuid::Uuid::new_v4().to_string(),
            pid: std::process::id(),
            process_started_at_ms: now,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            build_profile: build_profile.to_owned(),
            clean_exit: false,
            exit_reason: None,
            updated_at_ms: now,
        };

        write_atomic(&path, &current)?;
        Ok(Self { path, current, previous })
    }

    fn inspect_previous(path: &Path) -> PreviousSessionReport {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<SessionRecord>(&raw) {
                Ok(prev) => PreviousSessionReport {
                    unclean: !prev.clean_exit,
                    corrupt: false,
                    previous_session_id: Some(prev.session_id),
                    previous_exit_reason: prev.exit_reason,
                },
                Err(_) => PreviousSessionReport {
                    unclean: true,
                    corrupt: true,
                    previous_session_id: None,
                    previous_exit_reason: Some("CORRUPT_SENTINEL".to_owned()),
                },
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => PreviousSessionReport {
                unclean: false,
                corrupt: false,
                previous_session_id: None,
                previous_exit_reason: None,
            },
            Err(_) => PreviousSessionReport {
                unclean: true,
                corrupt: true,
                previous_session_id: None,
                previous_exit_reason: Some("UNREADABLE_SENTINEL".to_owned()),
            },
        }
    }

    pub fn session_id(&self) -> &str {
        &self.current.session_id
    }

    pub fn previous(&self) -> &PreviousSessionReport {
        &self.previous
    }

    pub fn mark_exit(&mut self, clean: bool, reason: &str) -> Result<(), std::io::Error> {
        self.current.clean_exit = clean;
        self.current.exit_reason = Some(reason.to_owned());
        self.current.updated_at_ms = chrono::Utc::now().timestamp_millis();
        write_atomic(&self.path, &self.current)
    }
}

fn write_atomic(path: &Path, record: &SessionRecord) -> Result<(), std::io::Error> {
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(record)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&tmp)?;
    file.write_all(&data)?;
    file.sync_all()?;
    drop(file);

    // On Windows, fs::rename fails if destination exists on older filesystems/configurations;
    // remove target only if rename fails, then retry.
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)?;
    }
    #[cfg(target_os = "android")]
    super::android::mirror_snapshot(path, data);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_clean_unclean_and_corrupt_sentinels() {
        let dir = tempfile::tempdir().unwrap();

        let mut s1 = SessionSentinel::start(dir.path()).unwrap();
        assert!(!s1.previous().unclean);
        assert!(!s1.previous().corrupt);
        s1.mark_exit(true, "GracefulShutdown").unwrap();

        let s2 = SessionSentinel::start(dir.path()).unwrap();
        assert!(!s2.previous().unclean);
        // s2 dropped without mark_exit(true) -> next launch sees unclean.
        drop(s2);

        let s3 = SessionSentinel::start(dir.path()).unwrap();
        assert!(s3.previous().unclean);
        assert!(!s3.previous().corrupt);
        drop(s3);

        fs::write(SessionSentinel::path_for(dir.path()), "{truncated").unwrap();
        let s4 = SessionSentinel::start(dir.path()).unwrap();
        assert!(s4.previous().unclean);
        assert!(s4.previous().corrupt);
    }
}
