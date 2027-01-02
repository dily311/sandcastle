#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertShortTermNoteInput {
    pub story_id: String,
    pub kind: String,
    pub note_key: String,
    pub body: String,
    pub origin_seq: Option<i64>,
    pub witness_ids: Option<Vec<String>>,
    pub pinned: Option<bool>,
}

#[derive(serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct ShortTermNote {
    pub id: String,
    pub story_id: String,
    pub kind: String,
    pub note_key: String,
    pub body: String,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub origin_seq: i64,
    pub created_rev: i64,
    pub witness_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertWorldFactInput {
    pub story_id: String,
    pub kind: String,
    pub fact_key: String,
    pub title: String,
    pub detail: String,
    pub status: Option<String>,
    pub origin_seq: Option<i64>,
    pub story_date: Option<String>,
    pub volatile: Option<bool>,
    pub witness_ids: Option<Vec<String>>,
}

#[derive(Default, serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct WorldFact {
    pub id: String,
    pub story_id: String,
    pub kind: String,
    pub fact_key: String,
    pub title: String,
    pub status: String,
    pub detail: String,
    pub origin_seq: i64,
    pub created_rev: i64,
    pub story_date: String,
    pub volatile: bool,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
    pub witness_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertBeliefInput {
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    pub detail: String,
    pub source_kind: String,
    pub origin_fact_id: Option<String>,
    pub origin_seq: Option<i64>,
    pub is_private: bool,
}

#[derive(Default, serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct CharacterBelief {
    pub id: String,
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub value: String,
    pub detail: String,
    pub source_kind: String,
    pub origin_fact_id: Option<String>,
    pub origin_seq: i64,
    pub created_rev: i64,
    pub is_private: bool,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(serde::Serialize, Debug, Default, Clone, PartialEq, Eq)]
pub struct CharacterMemory {
    pub id: String,
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub origin_seq: i64,
    pub created_rev: i64,
    pub story_date: String,
    pub is_private: bool,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(serde::Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SharedBeliefProjection {
    pub topic_key: String,
    pub value: String,
    pub speaker_ids: Vec<String>,
}
