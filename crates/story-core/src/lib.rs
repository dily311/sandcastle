#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub const MEMORY_ASSISTANT_PROVENANCE_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 23,
    name: "0023_memory_assistant_provenance_v1",
    sql: include_str!("../0023_memory_assistant_provenance_v1.sql"),
};

pub fn memory_provenance_installed(tx: &Transaction<'_>) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT count(*)=2 FROM sqlite_master WHERE type='table'
         AND name IN ('memory_provenance_seal', 'memory_provenance_deps')",
        [],
        |r| r.get(0),
    )?)
}

pub const PENDING_IMAGE_RESULTS_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 22,
    name: "0022_pending_image_results_v1",
    sql: include_str!("../0022_pending_image_results_v1.sql"),
};

pub const SURFACES_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: true,
    id: 7,
    name: "0007_surfaces_schedule_v1",
    sql: include_str!("../0007_surfaces_schedule_v1.sql"),
};
mod sync;
pub use sync::*;
mod scripts;
pub use scripts::*;
mod visibility;
pub use visibility::*;
mod surfaces;
pub use surfaces::*;
mod actor;
mod domain;
pub mod extras;
mod host;
pub use host::*;
mod phone;
pub use phone::*;
mod pictures;
pub use pictures::*;
pub mod read_view;
pub use read_view::ReadAnnotation;
pub mod schedule;
pub use actor::*;
pub use domain::*;
pub use extras::*;
use rusqlite::Transaction;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_V1_SQL: &str = include_str!("../0001_story_v1.sql");
pub type Result<T> = std::result::Result<T, StoryCoreError>;

#[derive(Debug, thiserror::Error)]
pub enum StoryCoreError {
    #[error("Database schema {found} exceeds supported version {supported}")]
    SchemaTooNew { found: i64, supported: u32 },
    #[error("Migration integrity check failed")]
    MigrationIntegrityFailed,
    #[error("Database configuration check failed")]
    Configuration,
    #[error("Story database queue full")]
    QueueFull,
    #[error("Story database actor lost")]
    ActorLost,
    #[error("Store unavailable")]
    Unavailable,
    #[error("Database operation failed")]
    Sql(#[from] rusqlite::Error),
    #[error("Storage operation failed")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Domain(&'static str),
}

impl StoryCoreError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::SchemaTooNew { .. } => "STORY_DB_SCHEMA_TOO_NEW",
            Self::MigrationIntegrityFailed => "STORY_DB_MIGRATION_INTEGRITY_FAILED",
            Self::QueueFull => "STORY_DB_QUEUE_FULL",
            Self::ActorLost => "STORY_DB_ACTOR_LOST",
            Self::Unavailable => "STORY_STORE_UNAVAILABLE",
            Self::Sql(e)
                if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) =>
            {
                "VALIDATION_ERROR"
            }
            Self::Domain(code) => code,
            _ => "STORY_DB_ERROR",
        }
    }
}

pub const INVALID: StoryCoreError = StoryCoreError::Domain("VALIDATION_ERROR");
pub const EVENT_NOT_FOUND: StoryCoreError = StoryCoreError::Domain("EVENT_NOT_FOUND");
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub struct MutationContext<'a> {
    pub branch_id: &'a str,
    pub seq: i64,
    pub new_rev: i64,
    pub is_delete: bool,
}

mod memory_ops;
pub use memory_ops::*;
pub trait EventMutationHook: Send + Sync {
    /// An edit within the same event and audience. Return whether the matching
    /// after-hook is needed. Deletions and changes of audience always run both.
    fn before_body_edit(
        &self,
        tx: &Transaction<'_>,
        ctx: &MutationContext<'_>,
        old: &EventRecord,
        body: &str,
    ) -> Result<bool> {
        if old.body == body {
            return Ok(false);
        }
        self.before_event_mutated(tx, ctx)?;
        Ok(true)
    }
    fn after_event_mutated(&self, _tx: &Transaction<'_>, _ctx: &MutationContext<'_>) -> Result<()> {
        Ok(())
    }
    fn before_event_mutated(&self, tx: &Transaction<'_>, ctx: &MutationContext<'_>) -> Result<()>;
    /// The story's own events are gone and no surviving branch inherits from it.
    fn story_purged(&self, _tx: &Transaction<'_>, _story_id: &str) -> Result<()> {
        Ok(())
    }
    /// Returns how many notes up to `after_seq` ended with the chapter.
    fn chapter_split(
        &self,
        _tx: &Transaction<'_>,
        _story_id: &str,
        _after_seq: i64,
        _chapter_seq: i64,
    ) -> Result<u32> {
        Ok(0)
    }
}
mod model;
pub use model::*;
mod library;
pub use library::*;
mod events;
pub use events::*;

pub const GENERATION_MIGRATION: SchemaMigration = SchemaMigration {
    needs_fk_rebuild: false,
    id: 4,
    name: "0004_generation_v1",
    sql: include_str!("../0004_generation_v1.sql"),
};
pub use rusqlite::{self, Transaction as StoryTransaction};

mod generation;
pub use generation::*;
mod frontier;
pub use frontier::*;
