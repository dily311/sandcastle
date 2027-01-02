//! Phase 6 IPC. Keep task specifications, credentials and internal archive
//! metadata on the Rust side of the frozen wire contract.
use super::{
    contract::{IpcErrorV1, TaskRecordV1},
    phase1_commands::{error, invalid, ready, required, track},
    phase6_contract::*,
};
use crate::{generation::sync_jobs, story_store::StoryStore, AppState};
use std::{
    path::Path,
    sync::{atomic::Ordering, Arc},
};
use story_core::{self as s, StoryCoreError::Domain, StoryTransaction as Tx};
use sync_core::{backup, blobs};
use task_core::{TaskManager, TaskStatus};
use tauri::State;

fn wire<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T, IpcErrorV1> {
    serde_json::from_value(value).map_err(|_| invalid())
}

/// Select a local filesystem directory without modifying sync or music state.
#[tauri::command]
#[specta::specta]
pub async fn sync_pick_folder_v1() -> Result<Option<String>, IpcErrorV1> {
    #[cfg(windows)]
    {
        crate::music_picker_win::pick(true)
            .await
            .map(|mut paths| paths.pop())
            .map_err(|_| error("SYNC_FOLDER_PICK_FAILED"))
    }
    #[cfg(not(windows))]
    {
        Err(error("SYNC_FOLDER_PICK_UNSUPPORTED"))
    }
}

#[tauri::command]
#[specta::specta]
pub async fn sync_get_status_v1(state: State<'_, AppState>) -> Result<SyncStatusV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    wire(store.sync_context().status().await.map_err(|e| track(&state, e))?)
}

pub(crate) async fn configure(store: &StoryStore, input: SyncConfigureInputV1) -> Result<SyncStatusV1, IpcErrorV1> {
    let store = store.operation().await;
    let lock = store.sync_run_lock.clone().try_lock_owned().map_err(|_| error("SYNC_IN_PROGRESS"))?;
    let input = sync_core::config::Input {
        target_kind: super::phase1_commands::encode(input.target_kind)?,
        folder_path: input.folder_path,
        drive_client_id: input.drive_client_id,
        drive_account_hint: input.drive_account_hint,
        lan_peer_id: input.lan_peer_id,
        lan_target_key: input.lan_target_key,
        passphrase: input.passphrase,
        drive_token_json: input.drive_token_json,
        clear_passphrase: input.clear_passphrase,
        clear_drive_token: input.clear_drive_token,
    };
    // Slot rotation must finish (including cleanup) even if IPC disconnects.
    tokio::spawn(async move {
        let _lock = lock;
        let context = store.sync_context();
        context.configure(input).await.map_err(|e| error(e.code()))?;
        wire(context.status().await.map_err(|e| error(e.code()))?)
    })
    .await
    .map_err(|_| error("STORY_STORE_UNAVAILABLE"))?
}

#[tauri::command]
#[specta::specta]
pub async fn sync_configure_v1(state: State<'_, AppState>, input: SyncConfigureInputV1) -> Result<SyncStatusV1, IpcErrorV1> {
    configure(ready(&state)?, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn sync_start_v1(state: State<'_, AppState>, input: SyncStartInputV1) -> Result<TaskRecordV1, IpcErrorV1> {
    let store = ready(&state)?;
    let task = sync_jobs::admit(store, &super::require_engine(&state)?, input).await?;
    let mut response = super::convert::from_task(task);
    response.visibility_epoch = Some(store.refresh_visibility_epoch().await.to_string());
    Ok(response)
}

pub(crate) fn conflicts(tx: &Tx<'_>, story: Option<String>, unresolved: bool, id: Option<&str>) -> s::Result<Vec<SyncMergeRecordV1>> {
    let mut stmt = tx.prepare(
        "SELECT id,sync_run_id,kind,story_id,fork_story_id,CAST(fork_seq AS TEXT),remote_device_id,event_uid,
                details_json,resolved,CAST(resolved_at AS TEXT),CAST(created_at AS TEXT),
                EXISTS(SELECT 1 FROM event e WHERE e.story_id=m.story_id AND e.seq=m.fork_seq AND m.event_uid IN (e.uid,e.origin_uid))
         FROM sync_merge_records m WHERE (?1 IS NULL OR story_id=?1 OR fork_story_id=?1)
         AND (NOT ?2 OR resolved=0) AND (?3 IS NULL OR id=?3) ORDER BY created_at DESC,id",
    )?;
    let mut rows = stmt.query((story, unresolved, id))?;
    let mut records = Vec::new();
    while let Some(r) = rows.next()? {
        records.push(SyncMergeRecordV1 {
            id: r.get(0)?,
            sync_run_id: r.get(1)?,
            kind: serde_json::from_value(serde_json::Value::String(r.get(2)?)).map_err(|_| s::INVALID)?,
            story_id: r.get(3)?,
            fork_story_id: r.get(4)?,
            fork_seq: r.get(5)?,
            remote_device_id: r.get(6)?,
            event_uid: r.get(7)?,
            details_json: r.get(8)?,
            resolved: r.get(9)?,
            resolved_at: r.get(10)?,
            created_at: r.get(11)?,
            original_is_theirs: r.get(12)?,
        })
    }
    Ok(records)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_list_conflicts_v1(state: State<'_, AppState>, input: SyncListConflictsInputV1) -> Result<Vec<SyncMergeRecordV1>, IpcErrorV1> {
    let story = input.story_id.map(required).transpose()?;
    ready(&state)?
        .db
        .execute_read(move |tx| conflicts(tx, story, input.unresolved_only.unwrap_or(false), None))
        .await
        .map_err(|e| track(&state, e))
}

pub(crate) fn resolve(tx: &Tx<'_>, id: String, action: SyncConflictActionV1) -> s::Result<SyncMergeRecordV1> {
    let mut record = conflicts(tx, None, false, Some(&id))?.pop().ok_or(Domain("SYNC_CONFLICT_NOT_FOUND"))?;
    if record.resolved {
        return Ok(record);
    }
    if action != SyncConflictActionV1::MarkResolved {
        let fork = record.fork_story_id.as_deref().filter(|fork| *fork != record.story_id).ok_or(s::INVALID)?;
        let keeps_original = action == SyncConflictActionV1::KeepOriginalSoftDeleteFork;
        let (kept, gone) = if keeps_original {
            (record.story_id.as_str(), fork)
        } else {
            (fork, record.story_id.as_str())
        };
        s::story(tx, kept)?;
        if !keeps_original {
            s::move_phone(tx, gone, kept)?;
        }
        s::soft_delete(tx, "story", gone)?;
    }
    let now = s::now_ms();
    tx.execute("UPDATE sync_merge_records SET resolved=1,resolved_at=? WHERE id=?", (now, id))?;
    record.resolved = true;
    record.resolved_at = Some(now.to_string());
    Ok(record)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_resolve_conflict_v1(state: State<'_, AppState>, input: SyncResolveConflictInputV1) -> Result<SyncMergeRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let id = required(input.conflict_id)?;
    store
        .db
        .execute_write(move |tx| resolve(tx, id, input.action))
        .await
        .map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn blob_put_v1(state: State<'_, AppState>, input: BlobPutInputV1) -> Result<BlobRecordV1, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let fence = super::fence(input.expected_visibility_epoch, input.expected_restore_generation)?;
    let scope = input.scope.unwrap_or(BlobScopeInputV1::Global);
    let dir = store.data_dir.clone();
    let blob = tokio::task::spawn_blocking(move || blobs::Blob::stage_base64(&dir, &input.mime_type, &input.data_b64))
        .await
        .map_err(|_| error("STORY_STORE_UNAVAILABLE"))?
        .map_err(|e| track(&state, e))?;
    store
        .db
        .execute_write(move |tx| {
            fence.check(tx)?;
            check_blob_scope(tx, &scope)?;
            blob.register(tx)?;
            let (kind, story, channel, audience) = blob_scope_parts(&scope);
            s::record_blob_scope(tx, &blob.sha256, kind, story, channel, audience)?;
            Ok(blob_record(blob.registered(tx)?))
        })
        .await
        .map_err(|e| track(&state, e))
}

fn blob_record(blob: blobs::Blob) -> BlobRecordV1 {
    BlobRecordV1 {
        in_trash: blob.in_trash,
        sha256: blob.sha256,
        mime_type: blob.mime_type,
        byte_len: blob.byte_len as u32,
        created_at: blob.created_at.to_string(),
    }
}

fn blob_scope_parts(scope: &BlobScopeInputV1) -> (&'static str, Option<&str>, Option<&str>, &[String]) {
    match scope {
        BlobScopeInputV1::Global => ("global", None, None, &[]),
        BlobScopeInputV1::StoryPublic { story_id } => ("story_public", Some(story_id), None, &[]),
        BlobScopeInputV1::Audience {
            story_id,
            channel,
            audience_ids,
        } => ("audience", Some(story_id), Some(channel), audience_ids),
    }
}

/// A story picture is for a story that is there, and a room picture for a room the person as played now is in.
fn check_blob_scope(tx: &Tx<'_>, scope: &BlobScopeInputV1) -> s::Result<()> {
    match scope {
        BlobScopeInputV1::Global => Ok(()),
        BlobScopeInputV1::StoryPublic { story_id } => s::story(tx, story_id).map(drop),
        BlobScopeInputV1::Audience {
            story_id,
            channel,
            audience_ids,
        } => {
            if !s::is_private_channel(channel) {
                return Err(s::INVALID);
            }
            s::authorize_write_audience(tx, story_id, channel, None, audience_ids)
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn blob_get_v1(state: State<'_, AppState>, input: BlobGetInputV1) -> Result<BlobDataV1, IpcErrorV1> {
    read_blob(ready(&state)?, input, false).await.map_err(|e| track(&state, e))
}

#[tauri::command]
#[specta::specta]
pub async fn blob_thumbnail_v1(state: State<'_, AppState>, input: BlobGetInputV1) -> Result<BlobDataV1, IpcErrorV1> {
    read_blob(ready(&state)?, input, true).await.map_err(|e| track(&state, e))
}

fn authorize_blob(tx: &Tx<'_>, input: &BlobGetInputV1) -> s::Result<()> {
    s::authorize_blob_read(tx, &input.sha256, input.story_id.as_deref(), input.channel.as_deref(), None)
}
pub(crate) async fn read_blob(store: &StoryStore, input: BlobGetInputV1, thumbnail: bool) -> s::Result<BlobDataV1> {
    use crate::image_pipeline;
    use base64::Engine;
    use s::rusqlite::OptionalExtension;
    if !blobs::valid_hash(&input.sha256) {
        return Err(Domain("BLOB_INVALID_HASH"));
    }
    let store = store.operation().await;
    let req = input.clone();
    let epochs = store.blob_grant_epoch.clone();
    let (fence, epoch, mime, len) = store
        .db
        .execute_read(move |tx| {
            let fence = s::VisibilityFence::capture(tx)?;
            let epoch = epochs.load(Ordering::SeqCst);
            authorize_blob(tx, &req)?;
            let (mime, len) = tx
                .query_row("SELECT mime_type,byte_len FROM sync_blobs WHERE sha256=?", [req.sha256], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
                })
                .optional()?
                .ok_or(Domain("BLOB_NOT_FOUND"))?;
            Ok((fence, epoch, mime, len))
        })
        .await?;
    let budget = if thumbnail {
        if !mime.starts_with("image/") {
            return Err(Domain("BLOB_NOT_FOUND"));
        }
        Some(image_pipeline::acquire(len.into(), true).await.map_err(|_| Domain("EPUB_IO_ERROR"))?)
    } else {
        None
    };
    let dir = store.data_dir.clone();
    let sha = input.sha256.clone();
    #[cfg(test)]
    let checkpoint = store.gate.checkpoint.clone();
    let data = tokio::task::spawn_blocking(move || {
        let _budget = budget;
        let raw = blobs::read_exact_registered(&dir, &sha, len.into()).map_err(|e| match e {
            blobs::BlobReadError::Missing => Domain("BLOB_NOT_FOUND"),
            blobs::BlobReadError::IntegrityMismatch => Domain("BLOB_CORRUPTED"),
            _ => Domain("EPUB_IO_ERROR"),
        })?;
        #[cfg(test)]
        let on_read = || {
            if let Some(check) = checkpoint {
                check(if thumbnail { "thumbnail_decoded" } else { "blob_read" });
            }
        };
        let (bytes, mime_type) = match &_budget {
            Some(budget) => (
                image_pipeline::thumbnail(
                    raw,
                    budget,
                    #[cfg(test)]
                    on_read,
                )
                .map_err(|_| Domain("BLOB_CORRUPTED"))?,
                "image/png".into(),
            ),
            None => {
                #[cfg(test)]
                on_read();
                (raw, mime)
            }
        };
        Ok::<_, s::StoryCoreError>(BlobDataV1 {
            sha256: sha,
            mime_type,
            byte_len: bytes.len() as u32,
            data_b64: base64::engine::general_purpose::STANDARD.encode(&bytes),
        })
    })
    .await
    .map_err(|_| Domain("EPUB_IO_ERROR"))??;
    let epochs = store.blob_grant_epoch.clone();
    store
        .db
        .execute_read(move |tx| {
            fence.check(tx)?;
            authorize_blob(tx, &input)?;
            if epochs.load(Ordering::SeqCst) != epoch
                && !tx
                    .prepare_cached("SELECT 1 FROM sync_blobs WHERE sha256=? AND byte_len=?")?
                    .exists((input.sha256, len))?
            {
                return Err(Domain("BLOB_NOT_FOUND"));
            }
            Ok(())
        })
        .await?;
    Ok(data)
}

#[tauri::command]
#[specta::specta]
pub async fn blob_list_images_v1(state: State<'_, AppState>) -> Result<Vec<BlobRecordV1>, IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let protected = state.music.get().map(|music| music.protected_blobs()).unwrap_or_default();
    store
        .db
        .execute_read(blobs::list_global_images)
        .await
        .map(|images| {
            images
                .into_iter()
                .map(|mut image| {
                    image.in_trash &= !protected.contains(&image.sha256);
                    blob_record(image)
                })
                .collect()
        })
        .map_err(|e| track(&state, e))
}

/// Deletes a picture that nothing uses, for good.
#[tauri::command]
#[specta::specta]
pub async fn blob_delete_v1(state: State<'_, AppState>, sha256: String) -> Result<(), IpcErrorV1> {
    let store = ready(&state)?.operation().await;
    let sha = required(sha256)?;
    let hash = sha.clone();
    store
        .db
        .execute_write(move |tx| s::delete_blob(tx, &hash))
        .await
        .map_err(|e| track(&state, e))?;
    let dir = store.data_dir.clone();
    // It is forgotten already. A file that will not go is only room that is not freed.
    if let Ok(Err(err)) = tokio::task::spawn_blocking(move || blobs::discard(&dir, &sha)).await {
        state.lifecycle.logger.warn("blobs", format!("a deleted picture left its file behind: {err}"));
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> s::Result<T> + Send + 'static) -> s::Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|_| Domain("BACKUP_INVALID"))?
}

pub(crate) async fn export(store: &StoryStore, input: BackupExportInputV1) -> s::Result<BackupExportResultV1> {
    let store = store.operation().await;
    let dir = store.data_dir.clone();
    let (snapshot, blobs_lost) = store
        .db
        .execute_control_write(move |tx| {
            let missing = backup::missing_blobs(tx, &dir)?;
            Ok((backup::snapshot(tx, &dir, &missing)?, missing.len() as u32))
        })
        .await?;
    blocking(move || {
        let out = backup::export(snapshot, &store.data_dir, Path::new(&input.dest_path), input.passphrase.as_deref())?;
        let m = out.manifest;
        Ok(BackupExportResultV1 {
            path: input.dest_path,
            archive_sha256: out.archive_sha256,
            byte_len: out.byte_len.to_string(),
            encrypted: m.encrypted,
            schema_version: m.schema_version,
            people_count: m.people_count,
            stories_count: m.stories_count,
            events_count: m.events_count,
            library_items_count: m.library_items_count,
            memory_items_count: m.memory_items_count,
            blobs_count: m.blobs_count,
            blobs_lost,
            used_percent: out.used_percent,
            exported_at_ms: m.exported_at_ms.to_string(),
        })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn backup_export_v1(state: State<'_, AppState>, input: BackupExportInputV1) -> Result<BackupExportResultV1, IpcErrorV1> {
    export(ready(&state)?, input).await.map_err(|e| track(&state, e))
}

async fn read_archive(store: &StoryStore, path: String, pass: Option<String>) -> s::Result<backup::Archive> {
    let dir = store.data_dir.clone();
    blocking(move || backup::read(&dir, Path::new(&path), pass.as_deref())).await
}

#[tauri::command]
#[specta::specta]
pub async fn backup_inspect_v1(state: State<'_, AppState>, input: BackupInspectInputV1) -> Result<BackupManifestV1, IpcErrorV1> {
    let m = read_archive(ready(&state)?, input.source_path, input.passphrase)
        .await
        .map_err(|e| track(&state, e))?
        .manifest;
    Ok(BackupManifestV1 {
        format_version: m.format_version,
        schema_version: m.schema_version,
        database_id: m.database_id,
        device_id: m.device_id,
        encrypted: m.encrypted,
        key_fingerprint: m.key_fingerprint,
        payload_sha256: m.payload_sha256,
        people_count: m.people_count,
        stories_count: m.stories_count,
        events_count: m.events_count,
        library_items_count: m.library_items_count,
        memory_items_count: m.memory_items_count,
        blobs_count: m.blobs_count,
        exported_at_ms: m.exported_at_ms.to_string(),
        valid: true,
    })
}

const BUSY: s::StoryCoreError = Domain("RESTORE_BLOCKED_ACTIVE_TASKS");

// The network cannot opt into the general backup reader or supply a path.
pub(crate) struct RestoreSource(pub BackupRestoreInputV1, pub Option<String>);

impl From<BackupRestoreInputV1> for RestoreSource {
    fn from(input: BackupRestoreInputV1) -> Self {
        Self(input, None)
    }
}

fn provider_secret_refs(tx: &s::StoryTransaction<'_>) -> s::Result<Vec<String>> {
    let sql = if provider_core::api_keys_table_installed(tx).unwrap_or(false) {
        "SELECT secret_ref FROM provider_profiles WHERE secret_ref IS NOT NULL
         UNION SELECT secret_ref FROM provider_api_keys WHERE secret_ref IS NOT NULL"
    } else {
        "SELECT secret_ref FROM provider_profiles WHERE secret_ref IS NOT NULL"
    };
    let mut stmt = tx.prepare(sql)?;
    let refs = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(refs)
}

pub(crate) async fn restore(store: &StoryStore, mgr: &TaskManager, source: impl Into<RestoreSource>) -> s::Result<BackupRestoreResultV1> {
    Ok(restore_keyless(store, mgr, source).await?.0)
}

/// Also hands back the profiles the restore brought without a key, read in its own transaction.
pub(crate) async fn restore_keyless(
    store: &StoryStore,
    mgr: &TaskManager,
    source: impl Into<RestoreSource>,
) -> s::Result<(BackupRestoreResultV1, Vec<backup::KeylessProfile>)> {
    let RestoreSource(input, transfer_sha) = source.into();
    let mode = input.mode;
    if mode == BackupRestoreModeV1::Replace && input.confirm_replace != Some(true) {
        return Err(s::INVALID);
    }
    let archive = if let Some(sha) = transfer_sha {
        let dir = store.data_dir.clone();
        blocking(move || backup::read_transfer(&dir, Path::new(&input.source_path), input.passphrase.as_deref(), &sha)).await?
    } else {
        read_archive(store, input.source_path, input.passphrase).await?
    };
    let store = match mode {
        BackupRestoreModeV1::Merge => store.operation().await,
        BackupRestoreModeV1::Replace => {
            let exclusive = store.gate.lock.clone().try_write_owned().map_err(|_| BUSY)?;
            let stats = mgr.health_stats_sync();
            if stats.active_workers != 0
                || stats.pending_count != 0
                || stats.leaked_workers != 0
                || mgr
                    .snapshot()
                    .await
                    .map_err(|_| Domain("TASK_ENGINE_UNAVAILABLE"))?
                    .tasks
                    .iter()
                    .any(|t| matches!(t.status, TaskStatus::Pending | TaskStatus::Running))
            {
                return Err(BUSY);
            }
            let mut scoped = store.clone();
            scoped.db = store.db.with_guard(Arc::new(exclusive));
            scoped
        }
    };
    let path = store
        .data_dir
        .join("backups")
        .join(format!("story-pre-restore-{}-{}.db", s::now_ms(), s::new_id()));
    #[cfg(test)]
    if let Some(check) = &store.gate.checkpoint {
        check("before_vacuum");
    }
    store.db.vacuum_into(path.clone()).await?;
    let linked = store.db.execute_read(provider_secret_refs).await?;
    let noted_dir = store.data_dir.clone();
    blocking(move || crate::data_reset::note_orphans(&noted_dir, linked).map_err(Into::into)).await?;
    let dir = store.data_dir.clone();
    let fence = store.db.clone();
    let archive = blocking(move || {
        let _fence = fence;
        archive.stage(&dir)?;
        Ok(archive)
    })
    .await?;
    let out = match mode {
        BackupRestoreModeV1::Merge => {
            #[cfg(test)]
            if let Some(check) = &store.gate.checkpoint {
                check("after_staging");
            }
            store
                .db
                .execute_write(move |tx| {
                    let out = backup::merge(tx, archive)?;
                    s::bump_visibility_epoch(tx)?;
                    Ok(out)
                })
                .await?
        }
        BackupRestoreModeV1::Replace => {
            let generation = store.gate.generation.clone();
            let auth = store.auth.clone();
            store
                .db
                .execute_control_write_with_post_commit(
                    move |tx| {
                        let out = backup::replace(tx, archive)?;
                        s::bump_visibility_epoch(tx)?;
                        Ok(out)
                    },
                    move |out| {
                        generation.store(out.generation, Ordering::SeqCst);
                        auth.clear_all();
                    },
                )
                .await?
        }
    };
    let in_use = store.db.execute_read(provider_secret_refs).await?.into_iter().collect();
    let (dir, secrets, auth) = (store.data_dir.clone(), store.secrets.clone(), store.auth.clone());
    // The restore stands either way. A slot left behind stays noted for the next try or reset.
    let _ = blocking(move || {
        for key in crate::data_reset::erase_orphans(&dir, secrets.as_ref(), &in_use)? {
            auth.clear(&key);
        }
        Ok(())
    })
    .await;
    let epoch = store.refresh_visibility_epoch().await;
    let result = BackupRestoreResultV1 {
        visibility_epoch: Some(epoch.to_string()),
        restore_generation: Some(out.generation.to_string()),
        mode,
        pre_restore_backup_path: path.to_string_lossy().into_owned(),
        people_restored: out.people_restored,
        stories_restored: out.stories_restored,
        events_restored: out.events_restored,
        library_items_restored: out.library_items_restored,
        memory_items_restored: out.memory_items_restored,
        blobs_restored: out.blobs_restored,
        auto_forks_created: out.auto_forks_created,
        restored_at_ms: s::now_ms().to_string(),
    };
    Ok((result, out.keyless_profiles))
}

#[tauri::command]
#[specta::specta]
pub async fn backup_restore_v1(state: State<'_, AppState>, input: BackupRestoreInputV1) -> Result<BackupRestoreResultV1, IpcErrorV1> {
    let mgr = super::require_engine(&state)?;
    restore(ready(&state)?, &mgr, input).await.map_err(|e| track(&state, e))
}
