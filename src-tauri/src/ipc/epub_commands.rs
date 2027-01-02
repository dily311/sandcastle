//! Book export. Host only: a linked device never reads a whole story at once.
use tauri::State;

use super::{
    epub_contract::*,
    phase1_commands::{error, ready, track},
    IpcErrorV1,
};
use crate::{epub, AppState};

#[tauri::command]
#[specta::specta]
pub async fn epub_preview_v1(state: State<'_, AppState>, input: EpubPreviewInputV1) -> Result<EpubPreviewV1, IpcErrorV1> {
    let store = ready(&state)?;
    epub::preview(store, &store.epub, input).await.map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn epub_preview_covers_v1(state: State<'_, AppState>, preview_id: String, cursor: Option<u32>, limit: u32) -> Result<EpubCoversPageV1, IpcErrorV1> {
    let store = ready(&state)?;
    let session = epub::page_session(store, &preview_id).await.map_err(|e| track(&state, e))?;
    epub::covers_page(&session, cursor, limit).map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn epub_preview_entries_v1(
    state: State<'_, AppState>,
    preview_id: String,
    cursor: Option<String>,
    limit: u32,
) -> Result<EpubEntriesPageV1, IpcErrorV1> {
    let store = ready(&state)?;
    let session = epub::page_session(store, &preview_id).await.map_err(|e| track(&state, e))?;
    epub::entries_page(&session, cursor, limit).map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn epub_export_v1(app: tauri::AppHandle, state: State<'_, AppState>, input: EpubExportInputV1) -> Result<EpubExportResultV1, IpcErrorV1> {
    use tauri::Manager;
    use tauri_specta::Event;
    let store = ready(&state)?;
    let cache = app.path().app_cache_dir().map_err(|_| error("EPUB_IO_ERROR"))?;
    let emitter = app.clone();
    let progress = move |p: EpubProgressV1| {
        let _ = p.emit(&emitter);
    };
    #[cfg(target_os = "windows")]
    let result = epub::export_to_path(
        store,
        &store.epub,
        input,
        &cache,
        |name| async move {
            crate::music_picker_win::save_as(name)
                .await
                .map(|picked| picked.map(std::path::PathBuf::from))
                .map_err(|_| story_core::StoryCoreError::Domain("EPUB_IO_ERROR"))
        },
        &progress,
    )
    .await;
    #[cfg(target_os = "android")]
    let result = epub::export_to_android(store, &store.epub, input, &cache, &progress).await;
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let result = {
        let _ = (input, cache, progress);
        Err(story_core::StoryCoreError::Domain("EPUB_UNSUPPORTED_PLATFORM"))
    };
    result.map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn epub_cancel_v1(state: State<'_, AppState>, preview_id: String) -> Result<EpubCancelResultV1, IpcErrorV1> {
    let store = ready(&state)?;
    if preview_id.trim().is_empty() {
        return Err(error("VALIDATION_ERROR"));
    }
    Ok(store.epub.cancel(&preview_id))
}

#[tauri::command]
#[specta::specta]
pub async fn epub_android_recovery_get_v1() -> Result<Option<EpubAndroidRecoveryV1>, IpcErrorV1> {
    #[cfg(target_os = "android")]
    return crate::android_bridge::epub_recovery_get().map_err(error);
    #[cfg(not(target_os = "android"))]
    Ok(None)
}

#[tauri::command]
#[specta::specta]
pub async fn epub_android_recovery_ack_v1(report_id: String) -> Result<EpubRecoveryAckV1, IpcErrorV1> {
    if report_id.trim().is_empty() {
        return Err(error("VALIDATION_ERROR"));
    }
    #[cfg(target_os = "android")]
    return Ok(match crate::android_bridge::epub_recovery_ack(&report_id) {
        Ok(()) => EpubRecoveryAckV1 { ok: true, code: None },
        Err(code) => EpubRecoveryAckV1 {
            ok: false,
            code: Some(code.into()),
        },
    });
    #[cfg(not(target_os = "android"))]
    Ok(EpubRecoveryAckV1 {
        ok: false,
        code: Some("EPUB_RECOVERY_NOT_FOUND".into()),
    })
}
