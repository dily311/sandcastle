pub mod clock;
mod db;
mod fork;
mod read;
mod task;
mod usage;
mod write;

#[cfg(test)]
mod perf;

pub use clock::ClockMode;
pub use db::Store;
pub use read::Event;
pub use task::{Task, TaskState};
pub use usage::{BudgetLimits, ModelPrice, Spent, Tokens, Usage};
pub use write::NewEvent;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error(transparent)]
    Timestamp(#[from] chrono::ParseError),
    #[error("unsupported database version {0}")]
    Version(i64),
    #[error("invalid budget limit")]
    InvalidBudgetLimit,
    #[error("no such event on this story")]
    MissingEvent,
    #[error("a real-time clock cannot be advanced manually")]
    RealClock,
    #[error("next day is outside the supported date range")]
    DateOverflow,
}

#[cfg(test)]
mod fixture {
    use super::*;

    pub const NOW: &str = "2026-12-01T12:00:00Z";

    pub fn store() -> Result<Store> {
        let mut db = Store::in_memory()?;
        db.create_story("root", "Root", ClockMode::Manual, NOW)?;
        db.add_person("a", "persona", "Alice")?;
        db.add_person("b", "character", "Bob")?;
        Ok(db)
    }

    pub fn message<'a>(body: &'a str, audience: &'a [&'a str]) -> NewEvent<'a> {
        NewEvent::new(NOW, "scene", "message", body, audience)
    }
}
