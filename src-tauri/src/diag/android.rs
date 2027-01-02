//! Android lifecycle telemetry breadcrumbs (Phase 0 Q5).
//!
//! Distinguishes process lifetime (`PROCESS_BOOT_ID`) from Activity/WebView recreation.
//! MainActivity records Activity IDs, WebView provider and historical process exits.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, SyncSender},
        OnceLock,
    },
};

use super::{logger::DiagLogger, panic_log};

static PROCESS_BOOT_ID: OnceLock<String> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

/// Never reset this on Activity destruction, even if startup failed or is still pending.
pub fn claim_process_start() -> bool {
    !STARTED.swap(true, Ordering::AcqRel)
}

pub fn process_boot_id() -> &'static str {
    PROCESS_BOOT_ID.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

pub fn record_lifecycle_event(logger: &DiagLogger, event: &str) {
    logger.info(
        "android.lifecycle",
        format!("event={event} pid={} processBootId={}", std::process::id(), process_boot_id()),
    );
}

static MIRROR: OnceLock<SyncSender<Update>> = OnceLock::new();

enum Update {
    AppLine(String),
    Snapshot(&'static str, Vec<u8>),
    #[cfg(any(test, feature = "phase0-fault-inject"))]
    Flush(tokio::sync::oneshot::Sender<()>),
}

/// Bind diagnostics to the same run for the lifetime of the engine. No external
/// storage access on the logger, panic hook, or session/DB threads.
pub fn start_mirror(data_dir: &Path) {
    let Some(root) = std::env::var_os("SANDCASTLE_V3_ANDROID_DIAG_DIR").map(PathBuf::from) else {
        return;
    };
    if root.is_absolute() && root != data_dir {
        if let Ok(sender) = spawn_mirror(root, panic_log::log_path(data_dir)) {
            let _ = MIRROR.set(sender);
        }
    }
}

fn spawn_mirror(root: PathBuf, panic_path: PathBuf) -> io::Result<SyncSender<Update>> {
    let (sender, receiver) = sync_channel(256);
    std::thread::Builder::new().name("android-diag".into()).spawn(move || {
        let logs = root.join("logs");
        let _ = fs::create_dir_all(&logs);
        let _ = fs::create_dir_all(root.join("state"));
        if let Ok(data) = fs::read(panic_path) {
            let _ = replace(&logs.join("panic.jsonl"), &data);
        }
        let app_log = logs.join("app.jsonl");
        super::logger::rotate_if_needed(&app_log);
        for update in receiver {
            match update {
                Update::AppLine(line) => {
                    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&app_log) {
                        let _ = writeln!(file, "{line}");
                    }
                }
                Update::Snapshot(relative, data) => {
                    let _ = replace(&root.join(relative), &data);
                }
                #[cfg(any(test, feature = "phase0-fault-inject"))]
                Update::Flush(done) => {
                    let _ = done.send(());
                }
            }
        }
    })?;
    Ok(sender)
}

// Publish by rename so adb never observes a partially written flag or report.
fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, path)
}

pub fn mirror_app_line(line: String) {
    if let Some(sender) = MIRROR.get() {
        let _ = sender.try_send(Update::AppLine(line));
    }
}

fn snapshot_path(path: &Path) -> Option<&'static str> {
    match path.file_name()?.to_str()? {
        "session.json" => Some("state/session.json"),
        #[cfg(feature = "phase0-fault-inject")]
        "soak_ready.flag" => Some("logs/soak_ready.flag"),
        #[cfg(feature = "phase0-fault-inject")]
        "soak_result.json" => Some("logs/soak_result.json"),
        _ => None,
    }
}

pub fn mirror_snapshot(path: &Path, data: Vec<u8>) {
    if let (Some(sender), Some(relative)) = (MIRROR.get(), snapshot_path(path)) {
        let _ = sender.try_send(Update::Snapshot(relative, data));
    }
}

/// Give the final report and session update a bounded chance to reach adb before exit.
#[cfg(feature = "phase0-fault-inject")]
pub async fn flush_mirror() {
    if let Some(sender) = MIRROR.get() {
        let (done, pending) = tokio::sync::oneshot::channel();
        if sender.try_send(Update::Flush(done)).is_ok() {
            let _ = tokio::time::timeout(std::time::Duration::from_millis(250), pending).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_entry_keeps_one_boot_id_and_one_start() {
        assert!(claim_process_start());
        let boot = process_boot_id();
        assert!(!claim_process_start());
        let logger = DiagLogger::default();
        record_lifecycle_event(&logger, "Resumed");
        let entry = &logger.tail(1)[0];
        assert!(entry.message.contains(&format!("processBootId={boot}")));
        assert!(entry.message.contains(&format!("pid={}", std::process::id())));
    }

    #[test]
    fn snapshot_allowlist_excludes_database_and_lock() {
        for name in ["tasks.db", "tasks.db-wal", "state/instance.lock"] {
            assert_eq!(snapshot_path(Path::new(name)), None);
        }
        for name in ["logs/soak_ready.flag", "logs/soak_result.json"] {
            assert_eq!(snapshot_path(Path::new(name)).is_some(), cfg!(feature = "phase0-fault-inject"));
        }
    }

    #[tokio::test]
    async fn mirror_appends_lines_and_replaces_snapshots_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("external");
        let panic_path = tmp.path().join("panic.jsonl");
        fs::write(&panic_path, "prior panic\n").unwrap();
        let sender = spawn_mirror(root.clone(), panic_path).unwrap();
        let session = snapshot_path(Path::new("state/session.json")).unwrap();
        for line in ["first", "second"] {
            sender.try_send(Update::AppLine(line.to_owned())).unwrap();
            sender.try_send(Update::Snapshot(session, line.as_bytes().to_vec())).unwrap();
        }
        let (done, pending) = tokio::sync::oneshot::channel();
        sender.try_send(Update::Flush(done)).unwrap();
        pending.await.unwrap();
        assert_eq!(fs::read_to_string(root.join("logs/app.jsonl")).unwrap(), "first\nsecond\n");
        assert_eq!(fs::read_to_string(root.join("logs/panic.jsonl")).unwrap(), "prior panic\n");
        assert_eq!(fs::read_to_string(root.join(session)).unwrap(), "second");
    }
}
