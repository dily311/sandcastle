#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatePersonInput {
    pub id: Option<String>,
    pub kind: String,
    pub name: String,
    pub card_json: Option<String>,
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRecord {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub card_json: String,
    pub meta_json: String,
    pub deleted_at_ms: Option<i64>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryClockSnapshot {
    pub story_id: String,
    pub driver: String,
    pub stored_clock_at_ms: i64,
    pub effective_clock_at_ms: i64,
    pub anchor_real_at_ms: Option<i64>,
    pub paused: bool,
    pub story_cap_hours: Option<u32>,
    pub cap_exceeded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateStoryInput {
    pub id: Option<String>,
    pub title: String,
    pub persona_id: Option<String>,
    pub clock_driver: String,
    pub initial_clock_at_ms: i64,
    pub clock_cap_hours: Option<u32>,
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoryRecord {
    pub id: String,
    pub title: String,
    pub parent_id: Option<String>,
    pub fork_seq: Option<i64>,
    pub fork_revision: Option<i64>,
    pub persona_id: Option<String>,
    pub clock: StoryClockSnapshot,
    pub cache_epoch: i64,
    pub meta_json: String,
    pub deleted_at_ms: Option<i64>,
    pub purged: bool,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppendEventInput {
    pub story_id: String,
    pub uid: Option<String>,
    pub channel: String,
    pub kind: String,
    pub actor_id: Option<String>,
    pub place: Option<String>,
    pub body: String,
    pub audience_ids: Vec<String>,
    pub at_ms: Option<i64>,
    pub meta_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRecord {
    pub story_id: String,
    pub owner_story_id: String,
    pub seq: i64,
    pub uid: String,
    pub origin_uid: Option<String>,
    pub at_ms: i64,
    pub real_at_ms: i64,
    pub channel: String,
    pub kind: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub place: Option<String>,
    pub body: String,
    pub audience_ids: Vec<String>,
    pub meta_json: String,
    pub deleted: bool,
    pub purged: bool,
    pub rev: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoryTimeline {
    pub story: StoryRecord,
    pub database_id: String,
    pub revision: i64,
    pub events: Vec<EventRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetClockInput {
    pub story_id: String,
    pub driver: Option<String>,
    pub clock_at_ms: Option<i64>,
    pub paused: Option<bool>,
    pub story_cap_hours: Option<u32>,
    pub clear_story_cap: Option<bool>,
}
