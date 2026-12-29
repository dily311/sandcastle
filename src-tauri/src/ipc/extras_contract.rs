//! IPC contract types for extended v3 backend features:
//! - Global cross-story search
//! - Trash listing, restore, and 30-day permanent purge
//! - SillyTavern character/lorebook/bundle export
//! - Direct multi-bot cast management
//! - Structured SNS feed posts, comments, and reactions
//! - Persisted chapter markers & idempotent auto-splitting

use serde::{Deserialize, Serialize};
use specta::Type;

use super::phase1_contract::{EventRecordV1, PersonKindV1};

// ---------------------------------------------------------------------------
// 1. Global Cross-Story Search
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSearchInputV1 {
    pub query: String,
    pub viewer_ids: Vec<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSearchHitV1 {
    pub story_id: String,
    pub story_title: String,
    pub event: EventRecordV1,
}

// ---------------------------------------------------------------------------
// 2. Trash Listing, Restore & 30-Day Permanent Purge
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrashEntityKindV1 {
    Story,
    Person,
    LibraryItem,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrashItemV1 {
    pub entity_kind: TrashEntityKindV1,
    pub id: String,
    pub label: String,
    pub deleted_at_ms: String,
    pub purge_after_ms: String,
    pub expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrashKeyV1 {
    pub entity_kind: TrashEntityKindV1,
    pub id: String,
}

/// `all` empties the trash regardless of the retention period.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "scope", rename_all = "camelCase")]
pub enum TrashPurgeInputV1 {
    Items {
        items: Vec<TrashKeyV1>,
    },
    #[serde(rename_all = "camelCase")]
    Expired {
        retention_days: Option<u32>,
    },
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrashPurgeResultV1 {
    pub purged_stories: u32,
    pub purged_people: u32,
    pub purged_library_items: u32,
    pub scrubbed_referenced_people: u32,
    pub skipped: u32,
}

// ---------------------------------------------------------------------------
// 3. SillyTavern Character / Lorebook / Bundle Export
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TavernExportFormatV1 {
    JsonV2,
    JsonV3,
    PngV2,
    PngV3,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernExportCharacterInputV1 {
    pub person_id: String,
    pub format: TavernExportFormatV1,
    pub base_png_base64: Option<String>,
    pub include_character_library: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernExportBundleInputV1 {
    pub person_id: String,
    pub lorebook_ids: Vec<String>,
    pub include_character_library: Option<bool>,
    pub include_png: Option<bool>,
    pub base_png_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernExportResultV1 {
    pub file_name: String,
    pub mime_type: String,
    pub payload_base64: String,
    pub size_bytes: u32,
}

// ---------------------------------------------------------------------------
// 4. Direct Multi-Bot Cast (`story_cast`) Management
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CastMemberV1 {
    pub person_id: String,
    pub name: String,
    pub kind: PersonKindV1,
    pub added_at_ms: String,
}

// ---------------------------------------------------------------------------
// 5. Structured SNS Feed (`feed` / `board:*`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsCreatePostInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub body: String,
    pub tags: Option<Vec<String>>,
    pub repost_of_seq: Option<String>,
    pub at_ms: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsCreateCommentInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub parent_event_seq: String,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub body: String,
    pub at_ms: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsReactInputV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
    pub story_id: String,
    pub post_seq: String,
    pub actor_id: String,
    pub reaction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsListFeedInputV1 {
    pub story_id: String,
    pub channel: String,
    pub viewer_ids: Vec<String>,
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsReactionBucketV1 {
    pub reaction: String,
    pub actor_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsCommentV1 {
    pub event: EventRecordV1,
    pub parent_event_seq: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SnsFeedPostV1 {
    pub event: EventRecordV1,
    pub tags: Vec<String>,
    pub repost_of_seq: Option<String>,
    pub reactions: Vec<SnsReactionBucketV1>,
    pub comments: Vec<SnsCommentV1>,
}

// ---------------------------------------------------------------------------
// 6. Persisted Chapters & Idempotent Auto-Splitting
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterMarkerV1 {
    pub seq: String,
    pub uid: String,
    pub title: String,
    pub after_seq: String,
    pub at_ms: String,
    pub auto_generated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterSplitInputV1 {
    pub story_id: String,
    pub after_seq: String,
    pub title: String,
    pub audience_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterSplitResultV1 {
    pub chapter: ChapterMarkerV1,
    pub expired_short_term_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterRenameInputV1 {
    pub story_id: String,
    pub chapter_seq: String,
    pub new_title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterDeleteInputV1 {
    pub story_id: String,
    pub chapter_seq: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterAutoSplitInputV1 {
    pub story_id: String,
    pub viewer_ids: Vec<String>,
    pub gap_hours: Option<u32>,
    pub max_events_per_chapter: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_visibility_epoch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_restore_generation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterAutoSplitResultV1 {
    pub chapters: Vec<ChapterMarkerV1>,
    pub expired_short_term_count: u32,
}

/// Entries are numbered as the reader meets them, without the notes a story keeps about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryLengthV1 {
    pub story_id: String,
    pub entries: u32,
    /// The number of the entry a branch left its parent at.
    pub forked_at: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryPreviewV1 {
    pub story_id: String,
    /// The last words of the scene that the persona saw, without markup. Empty for a new story.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryCastV1 {
    pub story_id: String,
    /// Characters in the order they joined, without the persona.
    pub person_ids: Vec<String>,
}
