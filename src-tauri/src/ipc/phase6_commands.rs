//! Phase 6 Stage A frozen command stubs (implemented in Stage B by Backend track).

use tauri::State;

use crate::{
    ipc::{
        contract::{IpcErrorV1, TaskRecordV1},
        phase6_contract::*,
    },
    AppState,
};

fn not_implemented(cmd: &str) -> IpcErrorV1 {
    IpcErrorV1 {
        code: "STORY_STORE_UNAVAILABLE".to_owned(),
        message: format!("{cmd} is frozen in Stage A and pending Stage B implementation"),
        retryable: false,
    }
}

#[tauri::command]
#[specta::specta]
pub async fn sync_get_status_v1(_state: State<'_, AppState>) -> Result<SyncStatusV1, IpcErrorV1> {
    Err(not_implemented("sync_get_status_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn sync_configure_v1(
    _state: State<'_, AppState>,
    _input: SyncConfigureInputV1,
) -> Result<SyncStatusV1, IpcErrorV1> {
    Err(not_implemented("sync_configure_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn sync_start_v1(
    _state: State<'_, AppState>,
    _input: SyncStartInputV1,
) -> Result<TaskRecordV1, IpcErrorV1> {
    Err(not_implemented("sync_start_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn sync_list_conflicts_v1(
    _state: State<'_, AppState>,
    _input: SyncListConflictsInputV1,
) -> Result<Vec<SyncMergeRecordV1>, IpcErrorV1> {
    Err(not_implemented("sync_list_conflicts_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn sync_resolve_conflict_v1(
    _state: State<'_, AppState>,
    _input: SyncResolveConflictInputV1,
) -> Result<SyncMergeRecordV1, IpcErrorV1> {
    Err(not_implemented("sync_resolve_conflict_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn blob_put_v1(
    _state: State<'_, AppState>,
    _input: BlobPutInputV1,
) -> Result<BlobRecordV1, IpcErrorV1> {
    Err(not_implemented("blob_put_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn blob_get_v1(
    _state: State<'_, AppState>,
    _input: BlobGetInputV1,
) -> Result<BlobDataV1, IpcErrorV1> {
    Err(not_implemented("blob_get_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn backup_export_v1(
    _state: State<'_, AppState>,
    _input: BackupExportInputV1,
) -> Result<BackupExportResultV1, IpcErrorV1> {
    Err(not_implemented("backup_export_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn backup_inspect_v1(
    _state: State<'_, AppState>,
    _input: BackupInspectInputV1,
) -> Result<BackupManifestV1, IpcErrorV1> {
    Err(not_implemented("backup_inspect_v1"))
}

#[tauri::command]
#[specta::specta]
pub async fn backup_restore_v1(
    _state: State<'_, AppState>,
    _input: BackupRestoreInputV1,
) -> Result<BackupRestoreResultV1, IpcErrorV1> {
    Err(not_implemented("backup_restore_v1"))
}
