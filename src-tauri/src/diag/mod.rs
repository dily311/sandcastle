pub mod instance_lock;
pub mod logger;
pub mod panic_log;
pub mod session;

#[cfg(target_os = "windows")]
pub mod webview_win;

#[cfg(any(target_os = "android", test))]
pub mod android;

use std::path::PathBuf;

pub const APP_IDENTIFIER: &str = "com.dilly311.sandcastle.v3";

/// Resolves the app data directory deterministically *before* Tauri starts so
/// the earliest panic hook and startup error fallback use the exact same root.
///
/// If `SANDCASTLE_V3_DATA_DIR` is set (used by isolated soak/crash harnesses),
/// it takes precedence across the entire process.
pub fn resolve_early_data_dir() -> Option<PathBuf> {
    if let Ok(override_dir) = std::env::var("SANDCASTLE_V3_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return Some(PathBuf::from(appdata).join(APP_IDENTIFIER));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return Some(PathBuf::from(xdg).join(APP_IDENTIFIER));
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return Some(PathBuf::from(home).join(".local/share").join(APP_IDENTIFIER));
            }
        }
    }
    None
}

/// Writes a startup failure that occurred before a usable window/logger existed.
pub fn write_startup_error(data_dir: Option<&std::path::Path>, message: &str) {
    let path = data_dir
        .map(|d| d.join("logs").join("startup_error.log"))
        .unwrap_or_else(|| std::env::temp_dir().join("sandcastle-v3-startup-error.log"));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ts = chrono::Utc::now().to_rfc3339();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = writeln!(f, "[{ts}] pid={} {message}", std::process::id());
        let _ = f.flush();
    }
}
