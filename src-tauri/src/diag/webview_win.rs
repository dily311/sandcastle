//! Windows WebView2 crash & renderer process telemetry adapter (Phase 0 Q5).
//!
//! Uses `WebviewWindow::with_webview` to attach `ProcessFailed` and capture the
//! WebView2 runtime version without replacing Tauri's WebView setup.

use std::{io::Write, path::PathBuf, sync::{Arc, Mutex}};

use serde::Serialize;
use tauri::WebviewWindow;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ProcessFailedEventArgs2, COREWEBVIEW2_PROCESS_FAILED_KIND,
        COREWEBVIEW2_PROCESS_FAILED_REASON,
    },
    ProcessFailedEventHandler,
};
use windows_core::{Interface, PWSTR};

use super::logger::DiagLogger;

#[derive(Debug, Clone, Default)]
pub struct WebViewTelemetry {
    pub runtime_version: Arc<Mutex<Option<String>>>,
    pub process_failed_count: Arc<std::sync::atomic::AtomicU32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct WebViewFailureRecord {
    time_ms: i64,
    pid: u32,
    kind: i32,
    reason: Option<i32>,
    exit_code: Option<i32>,
    process_description: Option<String>,
}

pub fn attach(
    window: &WebviewWindow,
    logger: DiagLogger,
    app_data_dir: PathBuf,
    telemetry: WebViewTelemetry,
) {
    let log_file = app_data_dir.join("logs").join("webview.jsonl");
    let logger_for_err = logger.clone();

    let attach_result = window.with_webview(move |platform_webview| {
        let controller = platform_webview.controller();
        // Capture WebView2 runtime version from environment if available.
        let env = platform_webview.environment();
        let mut ver_ptr = PWSTR::null();
        // SAFETY: `env` is a valid COM interface owned by WebView2; `BrowserVersionString`
        // allocates via CoTaskMemAlloc and we read it before freeing with CoTaskMemFree.
        let version_res = unsafe { env.BrowserVersionString(&mut ver_ptr) };
        if version_res.is_ok() && !ver_ptr.is_null() {
            let ver = webview2_com::take_pwstr(ver_ptr);
            if !ver.is_empty() {
                logger.info("webview2", format!("WebView2 runtime version: {ver}"));
                let mut guard = telemetry.runtime_version.lock().unwrap_or_else(|e| e.into_inner());
                *guard = Some(ver);
            }
        }

        // SAFETY: `CoreWebView2()` returns the COM interface owned by the controller.
        let Ok(core) = (unsafe { controller.CoreWebView2() }) else {
            logger.warn("webview2", "CoreWebView2 handle unavailable during telemetry attach");
            return;
        };

        let logger_cb = logger.clone();
        let count_cb = telemetry.process_failed_count.clone();
        let log_file_cb = log_file.clone();

        let handler = ProcessFailedEventHandler::create(Box::new(move |_sender, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
            let _ = unsafe { args.ProcessFailedKind(&mut kind) };

            let mut reason_val: Option<i32> = None;
            let mut exit_code_val: Option<i32> = None;
            let mut desc_val: Option<String> = None;

            if let Ok(args2) = args.cast::<ICoreWebView2ProcessFailedEventArgs2>() {
                let mut reason = COREWEBVIEW2_PROCESS_FAILED_REASON(0);
                if unsafe { args2.Reason(&mut reason) }.is_ok() {
                    reason_val = Some(reason.0);
                }
                let mut exit_code: i32 = 0;
                if unsafe { args2.ExitCode(&mut exit_code) }.is_ok() {
                    exit_code_val = Some(exit_code);
                }
                let mut desc_ptr = PWSTR::null();
                if unsafe { args2.ProcessDescription(&mut desc_ptr) }.is_ok() && !desc_ptr.is_null() {
                    let s = webview2_com::take_pwstr(desc_ptr);
                    if !s.is_empty() {
                        desc_val = Some(s);
                    }
                }
            }

            count_cb.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

            let rec = WebViewFailureRecord {
                time_ms: chrono::Utc::now().timestamp_millis(),
                pid: std::process::id(),
                kind: kind.0,
                reason: reason_val,
                exit_code: exit_code_val,
                process_description: desc_val.clone(),
            };

            logger_cb.error(
                "webview2",
                format!(
                    "ProcessFailed kind={} reason={:?} exit_code={:?} desc={:?}",
                    rec.kind, rec.reason, rec.exit_code, rec.process_description
                ),
            );

            if let Some(parent) = log_file_cb.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&log_file_cb) {
                if let Ok(line) = serde_json::to_string(&rec) {
                    let _ = writeln!(file, "{line}");
                    let _ = file.flush();
                }
            }
            Ok(())
        }));

        let mut token: i64 = 0;
        let reg = unsafe { core.add_ProcessFailed(&handler, &mut token) };
        match reg {
            Ok(()) => logger.info("webview2", "Attached WebView2 ProcessFailed telemetry"),
            Err(err) => logger.warn("webview2", format!("Failed to attach WebView2 ProcessFailed: {err}")),
        }
    });

    if let Err(err) = attach_result {
        logger_for_err.warn("webview2", format!("with_webview failed: {err}"));
    }
}
