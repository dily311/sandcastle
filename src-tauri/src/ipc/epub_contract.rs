//! A book made from chosen chapters of one story. Numbers that can exceed
//! JavaScript's safe range travel as decimal strings.
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EpubCoverStatusV1 {
    Unchecked,
    Valid,
    Broken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EpubImageIssueReasonV1 {
    Missing,
    IntegrityMismatch,
    DecodeFailed,
    UnsupportedFormat,
    MemoryLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum EpubEntryKindV1 {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EpubBlockV1 {
    Narration { paragraphs: Vec<String> },
    Dialogue { speaker: String, paragraphs: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubPreviewChapterV1 {
    pub seq: String,
    pub title: String,
    pub prose_count: u32,
    pub image_count: u32,
    pub empty: bool,
    pub selected: bool,
    pub virtual_opening: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubImageRefV1 {
    pub index: u32,
    pub sha256: String,
    pub mime_type: String,
    pub status: EpubCoverStatusV1,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "code", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EpubWarningV1 {
    EmptyChapterOmitted { chapter_seq: String, title: String },
    BrokenImageSkipped { sha256: String, reason: EpubImageIssueReasonV1 },
    ImageConverted { sha256: String, from_mime: String, to_mime: String },
    LargeBookWarning { estimated_bytes: String },
    SanitizeBudgetExceeded { target: String, event_seq: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubImageIssueV1 {
    pub sha256: String,
    pub reason: EpubImageIssueReasonV1,
    pub source_seq: String,
    pub chapter_seq: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubImageConversionV1 {
    pub sha256: String,
    pub from_mime: String,
    pub to_mime: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubPreviewInputV1 {
    pub story_id: String,
    pub viewer_id: Option<String>,
    /// None selects every chapter.
    pub selected_chapter_seqs: Option<Vec<String>>,
    pub include_illustrations: bool,
    pub cover_sha256: Option<String>,
    pub title_override: Option<String>,
    pub author_override: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubPreviewV1 {
    pub preview_id: String,
    pub story_id: String,
    pub viewer_id: Option<String>,
    pub sanitized_title: String,
    pub sanitized_author: String,
    pub chapters: Vec<EpubPreviewChapterV1>,
    pub selected_chapter_count: u32,
    pub output_chapter_count: u32,
    pub total_entries: u32,
    pub sanitize_budget_dropped_count: u32,
    pub estimated_bytes: String,
    pub can_export: bool,
    pub block_reason: Option<String>,
    pub image_table: Vec<EpubImageRefV1>,
    pub warnings: Vec<EpubWarningV1>,
    pub broken_images: Vec<EpubImageIssueV1>,
    pub converted_images: Vec<EpubImageConversionV1>,
    pub cover_sha256: Option<String>,
    pub cover_status: EpubCoverStatusV1,
    pub visibility_epoch: Option<String>,
    pub restore_generation: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubExportInputV1 {
    pub preview_id: String,
    pub story_id: String,
    pub viewer_id: Option<String>,
    pub selected_chapter_seqs: Vec<String>,
    pub include_illustrations: bool,
    pub cover_sha256: Option<String>,
    pub title: String,
    pub author: String,
    pub acknowledged_broken_sha256s: Vec<String>,
    pub acknowledged_converted_sha256s: Vec<String>,
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EpubExportOutcomeV1 {
    Saved {
        path_or_uri: String,
    },
    SavedSyncWarning {
        path_or_uri: String,
    },
    SavedUncertainState {
        report_id: String,
        uri: Option<String>,
    },
    Cancelled {
        partial_uri: Option<String>,
        partial_deleted: bool,
        delete_error: Option<String>,
        recovery_persisted: bool,
    },
    Failed {
        code: String,
        uri: Option<String>,
        partial: bool,
        partial_deleted: bool,
        recovery_persisted: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubExportResultV1 {
    pub outcome: EpubExportOutcomeV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubCoverCandidateV1 {
    pub sha256: String,
    pub source_seq: String,
    pub chapter_seq: String,
    pub mime_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub is_story_cover: bool,
    pub status: EpubCoverStatusV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubCoversPageV1 {
    pub preview_id: String,
    pub items: Vec<EpubCoverCandidateV1>,
    pub next_cursor: Option<u32>,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubPreviewEntryV1 {
    pub seq: String,
    pub chapter_seq: String,
    pub kind: EpubEntryKindV1,
    pub blocks: Vec<EpubBlockV1>,
    /// Indexes into `EpubPreviewV1.imageTable`, at most 32.
    pub image_refs: Vec<u32>,
    pub omitted_placement_count: u32,
    pub omitted_block_count: u32,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubEntriesPageV1 {
    pub preview_id: String,
    pub items: Vec<EpubPreviewEntryV1>,
    pub next_cursor: Option<String>,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubAndroidRecoveryV1 {
    pub report_id: String,
    pub state: String,
    pub display_name: Option<String>,
    pub uri: Option<String>,
    pub outcome_code: String,
    pub partial_deleted: bool,
    pub auto_delete_blocked: bool,
    pub created_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubRecoveryAckV1 {
    pub ok: bool,
    pub code: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EpubCancelResultV1 {
    pub cancelled: bool,
    pub already_publishing: bool,
    pub already_finished: bool,
    pub already_cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct EpubProgressV1 {
    pub preview_id: String,
    pub phase: String,
    pub done: u32,
    pub total: u32,
}
