//! Bounded in-memory ring + rotating local JSONL diagnostic logger.
//! Never panics on lock poisoning and never writes secrets.

use std::{
    collections::VecDeque,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use specta::Type;

const RING_CAPACITY: usize = 500;
const MAX_LOG_FILE_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagLogEntry {
    /// Unix epoch milliseconds as decimal string (64-bit safe over IPC).
    pub time_ms: String,
    pub level: String,
    pub source: String,
    pub message: String,
}

#[derive(Clone)]
pub struct DiagLogger {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    ring: VecDeque<DiagLogEntry>,
    file_path: Option<PathBuf>,
}

impl Default for DiagLogger {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                ring: VecDeque::with_capacity(RING_CAPACITY),
                file_path: None,
            })),
        }
    }
}

impl DiagLogger {
    pub fn with_data_dir(app_data_dir: &Path) -> Self {
        let path = app_data_dir.join("logs").join("app.jsonl");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        rotate_if_needed(&path);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                ring: VecDeque::with_capacity(RING_CAPACITY),
                file_path: Some(path),
            })),
        }
    }

    pub fn attach_data_dir(&self, app_data_dir: &Path) {
        let path = app_data_dir.join("logs").join("app.jsonl");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        rotate_if_needed(&path);
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.file_path = Some(path);
    }

    pub fn push(&self, level: &str, source: &str, message: impl Into<String>) {
        let entry = DiagLogEntry {
            time_ms: chrono::Utc::now().timestamp_millis().to_string(),
            level: level.to_owned(),
            source: source.to_owned(),
            message: message.into(),
        };

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.ring.len() >= RING_CAPACITY {
            guard.ring.pop_front();
        }
        guard.ring.push_back(entry.clone());

        if let Some(path) = guard.file_path.as_ref() {
            if let Ok(line) = serde_json::to_string(&entry) {
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(file, "{line}");
                }
                #[cfg(target_os = "android")]
                super::android::mirror_app_line(line);
            }
        }
    }

    pub fn info(&self, source: &str, message: impl Into<String>) {
        self.push("info", source, message);
    }

    pub fn warn(&self, source: &str, message: impl Into<String>) {
        self.push("warn", source, message);
    }

    pub fn error(&self, source: &str, message: impl Into<String>) {
        self.push("error", source, message);
    }

    pub fn tail(&self, limit: usize) -> Vec<DiagLogEntry> {
        let clamped = limit.min(RING_CAPACITY);
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.ring.iter().rev().take(clamped).cloned().collect()
    }

    pub fn log_path(&self) -> Option<String> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.file_path.as_ref().map(|p| p.to_string_lossy().into_owned())
    }
}

pub(super) fn rotate_if_needed(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() <= MAX_LOG_FILE_BYTES {
        return;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let half = text.floor_char_boundary(text.len() / 2);
    let cut = text[half..].find('\n').map_or(text.len(), |i| half + i + 1);
    let _ = std::fs::write(path, &text[cut..]);
}
