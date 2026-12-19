//! Android lifecycle telemetry breadcrumbs (Phase 0 Q5).
//!
//! Distinguishes process lifetime (`PROCESS_BOOT_ID`) from Activity/WebView recreation.
//! Full `ApplicationExitInfo` (API 30+) and `onRenderProcessGone` Kotlin hook attach
//! when `src-tauri/gen/android` is initialized for `com.dilly311.sandcastle.v3`.

use std::sync::OnceLock;

use super::logger::DiagLogger;

static PROCESS_BOOT_ID: OnceLock<String> = OnceLock::new();

pub fn process_boot_id() -> &'static str {
    PROCESS_BOOT_ID.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

pub fn record_lifecycle_event(logger: &DiagLogger, event: &str) {
    logger.info(
        "android.lifecycle",
        format!(
            "event={event} pid={} processBootId={}",
            std::process::id(),
            process_boot_id()
        ),
    );
}
