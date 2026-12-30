use serde::{Deserialize, Serialize};
use specta::Type;

use super::{
    phase1_contract::PersonKindV1,
    phase3_contract::{LibraryKindV1, LibraryScopeV1},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ListSortV1 {
    Name,
    /// By when it was last changed.
    Recent,
    Created,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PageAskV1 {
    pub query: String,
    pub sort: ListSortV1,
    pub descending: bool,
    /// `next` of the page before. None starts at the top.
    pub cursor: Option<String>,
    /// 200 at most.
    pub limit: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PeopleFilterV1 {
    pub kind: Option<PersonKindV1>,
    pub favorite: bool,
    pub tag: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PersonRowV1 {
    pub id: String,
    pub kind: PersonKindV1,
    pub name: String,
    /// The first words of the description.
    pub intro: String,
    pub tags: Vec<String>,
    pub avatar_blob_sha256: Option<String>,
    pub favorite: bool,
    pub updated_at_ms: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PeoplePageV1 {
    pub items: Vec<PersonRowV1>,
    pub next: Option<String>,
    /// All of the kind that was asked for.
    pub total: u32,
    /// Those that fit what was looked for.
    pub matched: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFilterV1 {
    pub kind: Option<LibraryKindV1>,
    pub scope: Option<LibraryScopeV1>,
    pub scope_id: Option<String>,
    pub enabled: Option<bool>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryRowV1 {
    pub id: String,
    pub kind: LibraryKindV1,
    pub name: String,
    pub scope: LibraryScopeV1,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    /// How many prompts, entries, rules, or pictures it holds.
    pub entries: u32,
    pub updated_at_ms: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPageV1 {
    pub items: Vec<LibraryRowV1>,
    pub next: Option<String>,
    pub total: u32,
    pub matched: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryFilterV1 {
    pub persona_id: Option<String>,
    /// Stories someone is in.
    pub person_id: Option<String>,
    pub folder: Option<String>,
    /// Only stories that have branches.
    pub branched: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryRowV1 {
    pub id: String,
    pub title: String,
    pub persona_id: Option<String>,
    pub cast_ids: Vec<String>,
    pub cover_blob_sha256: Option<String>,
    pub folder: Option<String>,
    pub pinned: bool,
    pub branches: u32,
    pub last_words: String,
    pub updated_at_ms: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryPageV1 {
    pub items: Vec<StoryRowV1>,
    pub next: Option<String>,
    pub total: u32,
    pub matched: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutlineInputV1 {
    pub story_id: String,
    /// Entries of this chapter alone. None is all of them.
    pub chapter_seq: Option<String>,
    /// `next` of the page before.
    pub after_seq: Option<String>,
    /// 0 gives the chapters and their counts alone. 500 at most.
    pub limit: u32,
    pub query: String,
    /// Nothing but these entries.
    pub only_seqs: Option<Vec<String>>,
    /// These fit whatever their words are, such as entries whose bookmark has the words.
    pub hit_seqs: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutlineChapterV1 {
    /// The chapter's own event, or "0" for what came before the first chapter.
    pub seq: String,
    pub title: String,
    /// The number of its first entry.
    pub first: u32,
    pub entries: u32,
    pub matched: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutlineEntryV1 {
    pub number: u32,
    pub seq: String,
    pub channel: String,
    pub words: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutlineV1 {
    pub chapters: Vec<OutlineChapterV1>,
    pub entries: Vec<OutlineEntryV1>,
    pub next: Option<String>,
    pub total: u32,
    pub matched: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryPictureV1 {
    pub source_seq: Option<String>,
    pub source_chapter_seq: Option<String>,
    pub seq: String,
    pub at_ms: String,
    pub sha256: String,
    pub channel: String,
    pub chapter_seq: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryPicturesV1 {
    /// Newest first.
    pub items: Vec<StoryPictureV1>,
    pub next: Option<String>,
    pub total: u32,
}
