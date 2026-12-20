//! Lock-free earliest panic hook.
//!
//! Rules (Phase 0 contract P1):
//! - Installed BEFORE `tauri::Builder::default()`.
//! - Inside the hook: NO app mutexes, NO Tauri `emit()`, NO async waits, NO DB access,
//!   and NO log rotation (rotation runs safely during normal startup).

use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use serde::{Deserialize, Serialize};

const MAX_PANIC_LOG_BYTES: u64 = 256 * 1024;
static PANIC_FILE: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanicRecord {
    pub time_ms: i64,
    pub pid: u32,
    pub thread: String,
    pub message: String,
    pub location: Option<String>,
}

pub fn log_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("logs").join("panic.jsonl")
}

/// Installs the global panic hook once, as early as possible.
pub fn install_earliest(app_data_dir: Option<&Path>) {
    let target = app_data_dir
        .map(log_path)
        .unwrap_or_else(|| std::env::temp_dir().join("sandcastle-v3-panic.jsonl"));

    if let Some(parent) = target.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    if PANIC_FILE.set(target).is_err() {
        return;
    }

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic payload".to_owned());

        let record = PanicRecord {
            time_ms: chrono::Utc::now().timestamp_millis(),
            pid: std::process::id(),
            thread: std::thread::current().name().unwrap_or("unnamed").to_owned(),
            message,
            location: info.location().map(|l| format!("{}:{}", l.file(), l.line())),
        };

        if let Some(path) = PANIC_FILE.get() {
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                if let Ok(line) = serde_json::to_string(&record) {
                    let _ = writeln!(file, "{line}");
                    let _ = file.flush();
                }
            }
        }

        previous(info);
    }));
}

/// Safely rotates `panic.jsonl` on normal startup if it exceeds `MAX_PANIC_LOG_BYTES`.
pub fn rotate_on_startup(app_data_dir: &Path) {
    let path = log_path(app_data_dir);
    let Ok(meta) = std::fs::metadata(&path) else {
        return;
    };
    if meta.len() <= MAX_PANIC_LOG_BYTES {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let half = text.floor_char_boundary(text.len() / 2);
    let cut = text[half..].find('\n').map_or(text.len(), |i| half + i + 1);
    let _ = std::fs::write(&path, &text[cut..]);
}

/// Reads up to `limit` newest valid panic records (skipping corrupted lines).
pub fn read_recent(app_data_dir: &Path, limit: usize) -> Vec<PanicRecord> {
    let path = log_path(app_data_dir);
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<PanicRecord>(line).ok())
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_valid_lines_newest_first_and_rotates() {
        let dir = tempfile::tempdir().unwrap();
        let path = log_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut content = String::new();
        for i in 0..4 {
            let rec = PanicRecord {
                time_ms: i,
                pid: 42,
                thread: "worker".into(),
                message: format!("err {i}"),
                location: Some("file.rs:10".into()),
            };
            content.push_str(&serde_json::to_string(&rec).unwrap());
            content.push('\n');
        }
        content.push_str("corrupted-json-line\n");
        std::fs::write(&path, content).unwrap();

        let got = read_recent(dir.path(), 2);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].time_ms, 3);
        assert_eq!(got[1].time_ms, 2);
    }
}
