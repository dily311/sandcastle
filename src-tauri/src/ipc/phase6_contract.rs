//! Frozen Phase 6 v1 IPC wire contract (E2EE sync, blobs, unified backup/restore).
//!
//! All 64-bit timestamps, sequence numbers, and file byte lengths crossing JS use
//! decimal `String` encoding matching Phases 0-5; bounded counts (`<= 100_000`)
//! and single-blob byte lengths (`<= 16 MiB`) use `u32`.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncTargetKindV1 {
    None,
    Folder,
    GoogleDrive,
    LanPeer,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncRunModeV1 {
    Full,
    PushOnly,
    PullOnly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncMergeKindV1 {
    AutoFork,
    EventEditConflict,
    EntityLwwResolved,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictActionV1 {
    MarkResolved,
    KeepOriginalSoftDeleteFork,
    KeepForkSoftDeleteOriginal,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupRestoreModeV1 {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusV1 {
    pub device_id: String,
    pub target_kind: SyncTargetKindV1,
    pub folder_path: Option<String>,
    pub drive_client_id: Option<String>,
    pub drive_account_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lan_peer_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lan_target_key: Option<String>,
    pub has_passphrase: bool,
    pub has_drive_token: bool,
    pub key_fingerprint: Option<String>,
    /// Decimal i64 Unix epoch milliseconds.
    pub last_sync_at_ms: Option<String>,
    pub last_sync_status: String,
    pub last_sync_error: Option<String>,
    pub local_blob_count: u32,
    pub unresolved_conflict_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfigureInputV1 {
    pub target_kind: SyncTargetKindV1,
    pub folder_path: Option<String>,
    pub drive_client_id: Option<String>,
    pub drive_account_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lan_peer_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lan_target_key: Option<String>,
    /// Optional E2EE passphrase (stored ONLY in OS SecretStore; omitted = keep existing).
    pub passphrase: Option<String>,
    /// Optional Google Drive OAuth token JSON (stored ONLY in OS SecretStore; omitted = keep existing).
    pub drive_token_json: Option<String>,
    pub clear_passphrase: Option<bool>,
    pub clear_drive_token: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncStartInputV1 {
    pub request_id: String,
    pub mode: SyncRunModeV1,
    /// Must be explicitly `Some(true)` to initialize an empty remote target's `meta/sync_meta.json`.
    pub allow_initialize_remote: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunOutcomePayloadV1 {
    /// Epoch committed by this merge. Older receipts predate epoch tracking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_epoch: Option<String>,
    pub sync_run_id: String,
    pub target_kind: SyncTargetKindV1,
    pub mode: SyncRunModeV1,
    pub pushed_bundle_sha256: Option<String>,
    /// Pieces of the state that differed from what the other side had.
    #[serde(default)]
    pub pieces_sent: u32,
    #[serde(default)]
    pub pieces_received: u32,
    pub blobs_uploaded: u32,
    pub blobs_downloaded: u32,
    /// Files that were gone or broken here and came back from the remote.
    #[serde(default)]
    pub blobs_restored: u32,
    /// Files that are gone here and on the remote. The rest was synced without them.
    #[serde(default)]
    pub blobs_lost: u32,
    pub bundles_applied: u32,
    pub idempotent_skips: u32,
    pub events_merged: u32,
    pub auto_forks_created: u32,
    pub edit_conflicts_recorded: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub completed_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncListConflictsInputV1 {
    pub story_id: Option<String>,
    pub unresolved_only: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeRecordV1 {
    pub id: String,
    pub sync_run_id: String,
    pub kind: SyncMergeKindV1,
    pub story_id: String,
    pub fork_story_id: Option<String>,
    /// Decimal i64 sequence number when applicable.
    pub fork_seq: Option<String>,
    pub remote_device_id: String,
    pub event_uid: Option<String>,
    /// The story kept its place with what the other device wrote. What this one wrote is in the branch.
    pub original_is_theirs: bool,
    pub details_json: String,
    pub resolved: bool,
    /// Decimal i64 Unix epoch milliseconds.
    pub resolved_at: Option<String>,
    /// Decimal i64 Unix epoch milliseconds.
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncResolveConflictInputV1 {
    pub conflict_id: String,
    pub action: SyncConflictActionV1,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobPutInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    pub mime_type: String,
    pub data_b64: String,
    /// Who may see the picture. Without it, anyone: the shared gallery.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<BlobScopeInputV1>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BlobScopeInputV1 {
    Global,
    #[serde(rename_all = "camelCase")]
    StoryPublic {
        story_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Audience {
        story_id: String,
        channel: String,
        audience_ids: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobRecordV1 {
    #[serde(default)]
    pub in_trash: bool,
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobGetInputV1 {
    pub sha256: String,
    /// The story and room the picture is shown in. A picture of a room is only given there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobDataV1 {
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: u32,
    pub data_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportInputV1 {
    pub dest_path: String,
    /// Optional passphrase for E2EE XChaCha20-Poly1305 encryption of the backup file.
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportResultV1 {
    pub path: String,
    pub archive_sha256: String,
    /// Decimal u64 archive byte length.
    pub byte_len: String,
    pub encrypted: bool,
    pub schema_version: u32,
    pub people_count: u32,
    pub stories_count: u32,
    pub events_count: u32,
    pub library_items_count: u32,
    pub memory_items_count: u32,
    pub blobs_count: u32,
    /// Pictures whose files are gone. Everything else was saved.
    #[serde(default)]
    pub blobs_lost: u32,
    /// How much of what a backup can hold is used, in percent.
    pub used_percent: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub exported_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupInspectInputV1 {
    pub source_path: String,
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifestV1 {
    pub format_version: u32,
    pub schema_version: u32,
    pub database_id: String,
    pub device_id: String,
    pub encrypted: bool,
    pub key_fingerprint: Option<String>,
    pub payload_sha256: String,
    pub people_count: u32,
    pub stories_count: u32,
    pub events_count: u32,
    pub library_items_count: u32,
    pub memory_items_count: u32,
    pub blobs_count: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub exported_at_ms: String,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreInputV1 {
    pub source_path: String,
    pub passphrase: Option<String>,
    pub mode: BackupRestoreModeV1,
    pub confirm_replace: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreResultV1 {
    pub mode: BackupRestoreModeV1,
    pub pre_restore_backup_path: String,
    pub people_restored: u32,
    pub stories_restored: u32,
    pub events_restored: u32,
    pub library_items_restored: u32,
    pub memory_items_restored: u32,
    pub blobs_restored: u32,
    pub auto_forks_created: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub restored_at_ms: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_generation: Option<String>,
}
