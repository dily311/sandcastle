#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod budget;
#[cfg(test)]
mod phase3_tests;
mod vertex;
mod wire;
pub use wire::*;
mod gemini_wire;
pub use vertex::*;
mod model;
mod planner;
mod secrets;
mod tokens;
pub use tokens::*;
mod media;
mod prices;
pub use budget::*;
pub use media::*;
pub use model::*;
pub use planner::*;
pub use prices::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
pub use secrets::*;
use uuid::Uuid;

pub const SCHEMA_V1_SQL: &str = include_str!("../0003_provider_meta_v1.sql");
pub const MODEL_PRICES_SQL: &str = include_str!("../0012_model_prices_v1.sql");
pub type Result<T> = std::result::Result<T, ProviderError>;
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("INVALID_USAGE")]
    InvalidUsage,
    #[error("MODEL_UNPRICED")]
    ModelUnpriced,
    #[error("SECRET_MISSING")]
    SecretMissing,
    #[error("PROVIDER_AUTH_FAILED")]
    Auth,
    #[error("PROVIDER_HTTP_ERROR")]
    Http,
    /// Not even connected, so nothing was sent.
    #[error("PROVIDER_UNREACHABLE")]
    Unreachable,
    #[error("PROVIDER_STREAM_ERROR")]
    Stream,
    #[error("TASK_CANCELLED")]
    Cancelled,
    #[error("SECRET_STORE_ERROR")]
    SecretStoreError,
    #[error("PROVIDER_PROFILE_NOT_FOUND")]
    ProfileNotFound,
    #[error("PROVIDER_MANUAL_ONLY")]
    ManualOnly,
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
    let mut data = db
        .query_row("SELECT * FROM provider_profiles WHERE id=?", [id], |r| {
            Ok((
                ProviderProfile {
                    id: r.get("id")?,
                    name: r.get("name")?,
                    provider_kind: r.get("provider_kind")?,
                    base_url: r.get("base_url")?,
                    default_model: r.get("default_model")?,
                    has_secret: false,
                    secret_bound_target: r.get("secret_bound_target")?,
                    max_context_tokens: r.get("max_context_tokens")?,
                    max_output_tokens: r.get("max_output_tokens")?,
                    enabled: r.get("enabled")?,
                    created_at_ms: r.get("created_at")?,
                    updated_at_ms: r.get("updated_at")?,
                    prices: Default::default(),
                },
                r.get::<_, Option<String>>("secret_ref")?,
            ))
        })
        .optional()?
        .ok_or(ProviderError::ProfileNotFound)?;
    data.0.prices = prices::saved(db, id)?;
    data.0.has_secret = data.1.is_some() && data.0.bound_target().is_ok();
    Ok(data)
}

fn profile(db: &Connection, _store: &dyn SecretStore, id: &str) -> Result<ProviderProfile> {
    Ok(profile_metadata(db, id)?.0)
}
fn canonical_base(kind: &str, base: &str) -> Result<String> {
    match kind {
        "fake" => Ok(String::new()),
        "vertex" => Ok(validate_location(base)?.into()),
        "openai" => validate_openai_base_url(base),
        "gemini" | "claude" | "novelai" if base.is_empty() => Ok(String::new()),
        _ => Err(ProviderError::Validation),
    }
}
impl ProviderProfile {
    fn bound_target(&self) -> Result<String> {
        let base = canonical_base(&self.provider_kind, &self.base_url)?;
        let target = self
            .secret_bound_target
            .as_deref()
            .ok_or(ProviderError::SecretMissing)?;
        let expected = format!("{}:{base}", self.provider_kind);
        if self.provider_kind == "vertex" {
            let loc = target
                .strip_prefix(&format!("{expected}:"))
                .filter(|s| !s.is_empty() && validate_location(s).is_ok())
                .ok_or(ProviderError::SecretMissing)?;
            Ok(loc.into())
        } else if target == expected && !base.starts_with("http://") {
            Ok(base)
        } else {
            Err(ProviderError::SecretMissing)
        }
    }
    pub fn pricing_target(&self) -> Result<String> {
        if self.secret_bound_target.is_some() && self.provider_kind == "vertex" {
            self.bound_target()
        } else {
            canonical_base(&self.provider_kind, &self.base_url)
        }
    }
    pub fn credential(&self, store: &dyn SecretStore, key: Option<&str>) -> Result<Secret> {
        self.bound_target()?;
        store
            .get(key.ok_or(ProviderError::SecretMissing)?)?
            .ok_or(ProviderError::SecretMissing)
    }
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
    let base = canonical_base(&x.provider_kind, x.base_url.as_deref().unwrap_or_default())?;
    let id = x.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let mut key = None;
    match profile_metadata(tx, &id) {
        Ok((old, old_key)) => {
            if old.provider_kind == x.provider_kind
                && canonical_base(&old.provider_kind, &old.base_url)
                    .as_ref()
                    .ok()
                    == Some(&base)
            {
                key = old_key
            } else if old.secret_bound_target.is_some() {
                return Err(ProviderError::Validation);
            }
        }
        Err(ProviderError::ProfileNotFound) => {}
        Err(e) => return Err(e),
    }
    tx.execute(
        "INSERT INTO provider_profiles(id, name, provider_kind, base_url, default_model, secret_ref,
                 max_context_tokens, max_output_tokens, enabled, created_at, updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?10)
             ON CONFLICT(id) DO UPDATE SET name=?2, provider_kind=?3, base_url=?4, default_model=?5, secret_ref=?6,
                 max_context_tokens=?7, max_output_tokens=?8, enabled=?9, updated_at=?10",
        params![
            id,
            x.name,
            x.provider_kind,
            base,
            x.default_model,
            key.unwrap_or_else(||Uuid::new_v4().to_string()),
            x.max_context_tokens,
            x.max_output_tokens,
            x.enabled,
            chrono::Utc::now().timestamp_millis(),
        ],
    )?;
    profile(tx, store, &id)
}

/// Return the complete, validated stored binding, including the credential's
/// location when a Vertex profile uses a different default location.
pub fn verified_bound_target(profile: &ProviderProfile) -> Result<String> {
    profile.bound_target()?;
    profile
        .secret_bound_target
        .clone()
        .ok_or(ProviderError::SecretMissing)
}

fn credential_target(p: &ProviderProfile, raw: &str) -> Result<String> {
    let base = canonical_base(&p.provider_kind, &p.base_url)?;
    if raw.trim().is_empty() || base.starts_with("http://") {
        return Err(ProviderError::Validation);
    }
    Ok(if p.provider_kind == "vertex" {
        let cred = VertexCredential::parse(raw, &base)?;
        format!("vertex:{base}:{}", cred.location())
    } else {
        format!("{}:{base}", p.provider_kind)
    })
}

/// Backups strip both secret columns. Reconstruct the prospective binding
/// from local metadata and reject attempts to replace a different binding.
pub fn incoming_bound_target(p: &ProviderProfile, raw: &str) -> Result<String> {
    let target = credential_target(p, raw)?;
    if p.secret_bound_target.is_some() && verified_bound_target(p)? != target {
        return Err(ProviderError::Validation);
    }
    Ok(target)
}

pub fn set_secret(
    db: &Connection,
    store: &dyn SecretStore,
    id: &str,
    value: Option<&str>,
) -> Result<bool> {
    let (p, key) = profile_metadata(db, id)?;
    let secret = value.filter(|v| !v.trim().is_empty());
    let target = secret.map(|raw| credential_target(&p, raw)).transpose()?;
    let next = Uuid::new_v4().to_string();
    // Stage under a fresh reference. A failed SQLite transaction cannot authorize the new value.
    if secret.is_some() {
        store.set(&next, secret)?;
    }
    db.execute(
        "UPDATE provider_profiles SET secret_bound_target=?,secret_ref=?,updated_at=? WHERE id=?",
        params![target, next, chrono::Utc::now().timestamp_millis(), id],
    )?;
    if let Some(old) = key {
        store.set(&old, None)?;
    }
    Ok(secret.is_some())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteProfileResult {
    pub deleted: bool,
    pub disabled_due_to_history: bool,
}

pub fn delete_profile(
    tx: &Transaction<'_>,
    store: &dyn SecretStore,
    id: &str,
) -> Result<DeleteProfileResult> {
    let (_p, key) = profile_metadata(tx, id)?;
    let mut referenced = tx
        .prepare("SELECT 1 FROM budget_ledger WHERE profile_id = ?1")?
        .exists([id])?;
    if !referenced
        && tx
            .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='scheduled_events'")?
            .exists([])?
    {
        referenced = tx
            .prepare("SELECT 1 FROM scheduled_events WHERE profile_id = ?1")?
            .exists([id])?;
    }
    let result = if referenced {
        tx.execute(
            "UPDATE provider_profiles
             SET enabled = 0, secret_ref = NULL, secret_bound_target = NULL, updated_at = ?2
             WHERE id = ?1",
            params![id, chrono::Utc::now().timestamp_millis()],
        )?;
        DeleteProfileResult {
            deleted: false,
            disabled_due_to_history: true,
        }
    } else {
        tx.execute("DELETE FROM provider_profiles WHERE id = ?1", [id])?;
        DeleteProfileResult {
            deleted: true,
            disabled_due_to_history: false,
        }
    };
    if let Some(old) = key {
        store.set(&old, None)?;
    }
    Ok(result)
}
