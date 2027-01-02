//! Files too large for one IPC message: `.charx`, SillyTavern user folders, and image packs.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::ipc::phase3_contract::{LibraryItemV1, TavernImportConflictV1};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TavernArchiveKindV1 {
    Charx,
    UserFolder,
}

/// A source row needing a decision before the archive may write anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchiveCollisionV1 {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub matches: Vec<TavernImportConflictV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchivePreviewV1 {
    /// SHA-256 of the staged archive bytes, not its host file path.
    pub fingerprint: String,
    pub collisions: Vec<TavernArchiveCollisionV1>,
    pub folders: std::collections::BTreeMap<String, u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TavernArchiveActionV1 {
    AddNew,
    Skip,
    Overwrite,
    Reuse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchiveDecisionV1 {
    pub key: String,
    pub action: TavernArchiveActionV1,
    pub target: Option<TavernImportConflictV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchiveCheckedInputV1 {
    pub source_path: String,
    pub fingerprint: String,
    pub decisions: Vec<TavernArchiveDecisionV1>,
}

/// Counts of one import or export. `warnings` names what was left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchiveCountsV1 {
    pub characters: u32,
    pub personas: u32,
    pub images: u32,
    pub chats: u32,
    pub lorebooks: u32,
    pub presets: u32,
    pub regex_sets: u32,
    pub quick_replies: u32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchiveImportResultV1 {
    pub kind: TavernArchiveKindV1,
    pub created_person_ids: Vec<String>,
    pub created_regex_item_ids: Vec<String>,
    pub created_story_ids: Vec<String>,
    pub counts: TavernArchiveCountsV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernArchiveExportInputV1 {
    pub dest_path: String,
    /// One character as `.charx`. Without it, everything as a SillyTavern `default-user` ZIP.
    pub person_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AssetTargetKindV1 {
    Person,
    Story,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AssetImportZipInputV1 {
    pub target_kind: AssetTargetKindV1,
    pub target_id: String,
    pub source_path: String,
    /// Drops the current expressions first. Otherwise same labels are replaced and others stay.
    pub replace_all: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AssetImportZipResultV1 {
    /// Labels in archive order.
    pub labels: Vec<String>,
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FileStageInputV1 {
    pub file_name: String,
    pub data_base64: String,
    /// Path from an earlier call, to continue a file sent in pieces.
    pub append_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FilePieceV1 {
    pub data_base64: String,
    /// Where the next piece starts. Absent after the last one.
    pub next_offset: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveProgressV1 {
    pub path: String,
    pub done: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StickerPackImportInputV1 {
    /// Adds to this pack. `name` and `character_id` are only read for a new one.
    pub pack_id: Option<String>,
    pub name: String,
    pub character_id: Option<String>,
    /// Images, or ZIPs of images.
    pub source_paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StickerPackImportResultV1 {
    pub pack: LibraryItemV1,
    pub skipped: Vec<String>,
}
