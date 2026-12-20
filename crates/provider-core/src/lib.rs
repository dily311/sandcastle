#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod budget;
mod vertex;
pub use vertex::*;
mod model;
mod planner;
mod secrets;
pub use budget::*;
pub use model::*;
pub use planner::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
pub use secrets::*;
use uuid::Uuid;

pub const SCHEMA_V1_SQL: &str = include_str!("../0003_provider_meta_v1.sql");
pub type Result<T> = std::result::Result<T, ProviderError>;
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("MODEL_UNPRICED")]
    ModelUnpriced,
    #[error("SECRET_MISSING")]
    SecretMissing,
    #[error("PROVIDER_AUTH_FAILED")]
    Auth,
    #[error("PROVIDER_HTTP_ERROR")]
    Http,
    #[error("PROVIDER_STREAM_ERROR")]
    Stream,
    #[error("TASK_CANCELLED")]
    Cancelled,
    #[error("SECRET_STORE_ERROR")]
    SecretStoreError,
    #[error("PROVIDER_PROFILE_NOT_FOUND")]
    ProfileNotFound,
    #[error("PAID_CALL_DISABLED")]
    PaidCallDisabled,
    #[error("BUDGET_EXCEEDED")]
    BudgetExceeded,
    #[error("CONTEXT_LIMIT_EXCEEDED")]
    ContextLimitExceeded {
        mandatory: u64,
        pinned: u32,
        available: u32,
    },
    #[error("VALIDATION_ERROR")]
    Validation,
    #[error("Provider database operation failed")]
    Sql(#[from] rusqlite::Error),
}

pub fn profile_metadata(db: &Connection, id: &str) -> Result<(ProviderProfile, Option<String>)> {
    let data = db
        .query_row("SELECT * FROM provider_profiles WHERE id=?", [id], |r| {
            Ok((
                ProviderProfile {
                    id: r.get("id")?,
                    name: r.get("name")?,
                    provider_kind: r.get("provider_kind")?,
                    base_url: r.get("base_url")?,
                    default_model: r.get("default_model")?,
                    has_secret: false,
                    max_context_tokens: r.get("max_context_tokens")?,
                    max_output_tokens: r.get("max_output_tokens")?,
                    enabled: r.get("enabled")?,
                    created_at_ms: r.get("created_at")?,
                    updated_at_ms: r.get("updated_at")?,
                },
                r.get::<_, Option<String>>("secret_ref")?,
            ))
        })
        .optional()?
        .ok_or(ProviderError::ProfileNotFound)?;
    Ok(data)
}

fn profile(db: &Connection, store: &dyn SecretStore, id: &str) -> Result<ProviderProfile> {
    let (mut result, key) = profile_metadata(db, id)?;
    if let Some(key) = key {
        result.has_secret = store.has(&key)?;
    }
    Ok(result)
}

pub fn list_profiles(db: &Connection, store: &dyn SecretStore) -> Result<Vec<ProviderProfile>> {
    let mut stmt = db.prepare("SELECT id FROM provider_profiles ORDER BY created_at,id")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    rows.map(|id| profile(db, store, &id?)).collect()
}

pub fn upsert_profile(
    tx: &Transaction<'_>,
    store: &dyn SecretStore,
    x: UpsertProviderProfileInput,
) -> Result<ProviderProfile> {
    if x.provider_kind == "vertex" {
        validate_location(x.base_url.as_deref().unwrap_or_default())?;
    }
    let id = x.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    tx.execute(
        "INSERT INTO provider_profiles(id, name, provider_kind, base_url, default_model, secret_ref,
                 max_context_tokens, max_output_tokens, enabled, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)
             ON CONFLICT(id) DO UPDATE SET name=?2, provider_kind=?3, base_url=?4, default_model=?5,
                 max_context_tokens=?7, max_output_tokens=?8, enabled=?9, updated_at=?10",
        params![
            id,
            x.name,
            x.provider_kind,
            x.base_url.unwrap_or_default(),
            x.default_model,
            Uuid::new_v4().to_string(),
            x.max_context_tokens,
            x.max_output_tokens,
            x.enabled,
            chrono::Utc::now().timestamp_millis(),
        ],
    )?;
    profile(tx, store, &id)
}

pub fn set_secret(
    db: &Connection,
    store: &dyn SecretStore,
    id: &str,
    value: Option<&str>,
) -> Result<bool> {
    let key: String = db
        .query_row(
            "SELECT secret_ref FROM provider_profiles WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(ProviderError::ProfileNotFound)?;
    let secret = value.filter(|s| !s.trim().is_empty());
    store.set(&key, secret)?;
    Ok(secret.is_some())
}
