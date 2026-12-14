mod activity;
mod assets;
pub mod cache_epoch;
pub mod clock;
mod db;
mod fork;
mod greeting;
mod library;
mod memory;
mod memory_hierarchy;
mod memory_v2;
mod read;
mod scene;
mod settings;
mod story_settings;
mod task;
mod thread;
mod trash;
mod usage;
mod write;

#[cfg(test)]
mod cow_tests;
#[cfg(test)]
mod perf;

pub use activity::{AiCallLog, TaskHistoryItem};
pub use assets::ImageAsset;
pub use cache_epoch::{
    prefix_hash_bytes, should_roll_zone1_compression, CacheDiagnosticsRecord, CacheEpochState, CompressionPolicy, DEFAULT_COMPRESS_CONTEXT_RATIO,
    DEFAULT_COMPRESS_TOKEN_THRESHOLD, DEFAULT_COMPRESS_TURN_THRESHOLD,
};
pub use clock::{ClockDriver, ClockGap, StoryClock};
pub use db::Store;
pub use library::{LibraryItem, Person};
pub use memory::{Chapter, Diary, DiaryBundle, DiaryBundleSource, MemoryBlock, MemoryRow, OpenItem, RecallHit, UsedMemory};
pub use memory_hierarchy::{ArcBlock, HistoryEntry, MemoryArc, NewArcBlock};
pub use memory_v2::{CharacterBelief, CharacterMemory, Episode, MemoryOp, ShortTermNote, ThreeLayerPrompt, WorldFact};
pub use read::{Bookmark, Event, Page};
pub use scene::{Branch, StoryInfo};
pub use settings::{PluginSetting, ProviderProfile};
pub use story_settings::{BrokenRef, SceneDefaults, StorySettings, StorySettingsPatch};
pub use task::{RunBy, Task, TaskState};
pub use thread::ThreadState;
pub use trash::TrashEntry;
pub use usage::{BudgetLimits, ModelPrice, Spent, Tokens, Usage};
pub use write::NewEvent;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Timestamp(#[from] chrono::ParseError),
    #[error("unsupported database version {0}")]
    Version(i64),
    #[error("invalid budget limit")]
    InvalidBudgetLimit,
    #[error("unknown plugin")]
    UnknownPlugin,
    #[error("provider profile metadata cannot contain secrets")]
    SecretInProfile,
    #[error("invalid scene participant or missing host/persona")]
    InvalidPresence,
    #[error("unknown or deleted story")]
    MissingStory,
    #[error("unknown or invalid {0}")]
    InvalidSetting(&'static str),
    #[error("story title cannot be empty")]
    EmptyTitle,
    #[error("no such event on this story")]
    MissingEvent,
    #[error("a real-time clock cannot be advanced manually")]
    RealClock,
    #[error("next day is outside the supported date range")]
    DateOverflow,
    #[error("database lock was poisoned")]
    LockPoisoned,
    #[error("context limit exceeded: mandatory prompt ({used} tokens) exceeds available budget ({available} tokens)")]
    ContextLimitExceeded { used: u32, available: u32 },
    #[error("per-turn AI call cap exceeded for {kind} (max {limit} per turn)")]
    TurnCallLimitExceeded { kind: String, limit: u32 },
}

#[cfg(test)]
mod fixture {
    use super::*;

    pub const NOW: &str = "2026-12-01T12:00:00Z";

    pub fn store() -> Result<Store> {
        let mut db = Store::in_memory()?;
        db.create_story("root", "Root", ClockDriver::Manual, NOW)?;
        db.add_person("a", "persona", "Alice")?;
        db.add_person("b", "character", "Bob")?;
        Ok(db)
    }

    pub fn message<'a>(body: &'a str, audience: &'a [&'a str]) -> NewEvent<'a> {
        NewEvent::new(NOW, "scene", "message", body, audience)
    }
}
