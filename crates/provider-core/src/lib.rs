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
pub const API_KEYS_SQL: &str = include_str!("../0024_provider_api_keys_v1.sql");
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

pub fn api_keys_table_installed(db: &Connection) -> Result<bool> {
    Ok(db
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='provider_api_keys'")?
        .exists([])?)
}

pub fn api_key_secret_ref(
    db: &Connection,
    profile_id: &str,
    key_id: &str,
) -> Result<Option<String>> {
    if !api_keys_table_installed(db)? {
        return Ok(None);
    }
    Ok(db
        .query_row(
            "SELECT secret_ref FROM provider_api_keys WHERE id = ?1 AND profile_id = ?2",
            params![key_id, profile_id],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn profile_secret_refs(db: &Connection, profile_id: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    if let Some(Some(r)) = db
        .query_row(
            "SELECT secret_ref FROM provider_profiles WHERE id = ?1",
            [profile_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
    {
        out.push(r);
    }
    if api_keys_table_installed(db)? {
        let mut stmt = db.prepare(
            "SELECT secret_ref FROM provider_api_keys WHERE profile_id = ?1 ORDER BY sort_order, created_at, id",
        )?;
        let rows = stmt.query_map([profile_id], |r| r.get::<_, String>(0))?;
        for r in rows {
            let val = r?;
            if !out.contains(&val) {
                out.push(val);
            }
        }
    }
    Ok(out)
}

fn load_api_keys(db: &Connection, profile_id: &str) -> Result<Vec<ProviderApiKey>> {
    if !api_keys_table_installed(db)? {
        return Ok(Vec::new());
    }
    let mut stmt = db.prepare(
        "SELECT id, profile_id, label, is_active, sort_order, created_at, updated_at
         FROM provider_api_keys
         WHERE profile_id = ?1
         ORDER BY sort_order, created_at, id",
    )?;
    let rows = stmt.query_map([profile_id], |r| {
        Ok(ProviderApiKey {
            id: r.get(0)?,
            profile_id: r.get(1)?,
            label: r.get(2)?,
            is_active: r.get::<_, i64>(3)? != 0,
            sort_order: r.get(4)?,
            created_at_ms: r.get(5)?,
            updated_at_ms: r.get(6)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(ProviderError::from)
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
                    api_keys: Vec::new(),
                    active_key_id: None,
                },
                r.get::<_, Option<String>>("secret_ref")?,
            ))
        })
        .optional()?
        .ok_or(ProviderError::ProfileNotFound)?;
    data.0.prices = prices::saved(db, id)?;
    data.0.has_secret = data.1.is_some() && data.0.bound_target().is_ok();
    data.0.api_keys = load_api_keys(db, id)?;
    data.0.active_key_id = data
        .0
        .api_keys
        .iter()
        .find(|k| k.is_active)
        .map(|k| k.id.clone());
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
            } else if old.secret_bound_target.is_some() || !old.api_keys.is_empty() {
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

fn sync_active_to_profile(db: &Connection, profile_id: &str, now: i64) -> Result<()> {
    let active: Option<(String, String)> = db
        .query_row(
            "SELECT secret_ref, secret_bound_target
             FROM provider_api_keys
             WHERE profile_id = ?1 AND is_active = 1",
            [profile_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match active {
        Some((secret_ref, bound_target)) => {
            db.execute(
                "UPDATE provider_profiles
                 SET secret_ref = ?1, secret_bound_target = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![secret_ref, bound_target, now, profile_id],
            )?;
        }
        None => {
            db.execute(
                "UPDATE provider_profiles
                 SET secret_ref = NULL, secret_bound_target = NULL, updated_at = ?1
                 WHERE id = ?2",
                params![now, profile_id],
            )?;
        }
    }
    Ok(())
}

fn next_key_sort_order(db: &Connection, profile_id: &str) -> Result<i64> {
    Ok(db.query_row(
        "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM provider_api_keys WHERE profile_id = ?1",
        [profile_id],
        |r| r.get(0),
    )?)
}

pub fn add_api_key(
    tx: &Transaction<'_>,
    store: &dyn SecretStore,
    profile_id: &str,
    label: &str,
    raw_secret: &str,
    activate: bool,
) -> Result<ProviderProfile> {
    if !api_keys_table_installed(tx)? {
        return Err(ProviderError::Validation);
    }
    let (p, _) = profile_metadata(tx, profile_id)?;
    let target = credential_target(&p, raw_secret)?;
    let make_active = activate || p.api_keys.is_empty() || p.active_key_id.is_none();
    let sort_order = next_key_sort_order(tx, profile_id)?;
    let key_id = Uuid::new_v4().to_string();
    let secret_ref = Uuid::new_v4().to_string();
    let now = chrono::Utc::now().timestamp_millis();
    store.set(&secret_ref, Some(raw_secret))?;
    let sql_res = (|| -> Result<()> {
        if make_active {
            tx.execute(
                "UPDATE provider_api_keys SET is_active = 0 WHERE profile_id = ?1 AND is_active = 1",
                [profile_id],
            )?;
        }
        tx.execute(
            "INSERT INTO provider_api_keys(
                id, profile_id, label, secret_ref, secret_bound_target, is_active, sort_order, created_at, updated_at
             ) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                key_id,
                profile_id,
                label.trim(),
                secret_ref,
                target,
                i64::from(make_active),
                sort_order,
                now,
            ],
        )?;
        sync_active_to_profile(tx, profile_id, now)
    })();
    if let Err(err) = sql_res {
        let _ = store.set(&secret_ref, None);
        return Err(err);
    }
    profile(tx, store, profile_id)
}

pub fn rename_api_key(
    tx: &Transaction<'_>,
    store: &dyn SecretStore,
    profile_id: &str,
    key_id: &str,
    label: &str,
) -> Result<ProviderProfile> {
    if !api_keys_table_installed(tx)? {
        return Err(ProviderError::Validation);
    }
    let _ = profile_metadata(tx, profile_id)?;
    let now = chrono::Utc::now().timestamp_millis();
    let changed = tx.execute(
        "UPDATE provider_api_keys SET label = ?1, updated_at = ?2 WHERE id = ?3 AND profile_id = ?4",
        params![label.trim(), now, key_id, profile_id],
    )?;
    if changed == 0 {
        return Err(ProviderError::Validation);
    }
    tx.execute(
        "UPDATE provider_profiles SET updated_at = ?1 WHERE id = ?2",
        params![now, profile_id],
    )?;
    profile(tx, store, profile_id)
}

pub fn select_api_key(
    tx: &Transaction<'_>,
    store: &dyn SecretStore,
    profile_id: &str,
    key_id: &str,
) -> Result<ProviderProfile> {
    if !api_keys_table_installed(tx)? {
        return Err(ProviderError::Validation);
    }
    let (mut p, _) = profile_metadata(tx, profile_id)?;
    let bound_target: String = tx
        .query_row(
            "SELECT secret_bound_target FROM provider_api_keys WHERE id = ?1 AND profile_id = ?2",
            params![key_id, profile_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(ProviderError::Validation)?;
    p.secret_bound_target = Some(bound_target);
    p.bound_target().map_err(|_| ProviderError::Validation)?;
    let now = chrono::Utc::now().timestamp_millis();
    tx.execute(
        "UPDATE provider_api_keys SET is_active = 0 WHERE profile_id = ?1 AND is_active = 1",
        [profile_id],
    )?;
    tx.execute(
        "UPDATE provider_api_keys SET is_active = 1, updated_at = ?1 WHERE id = ?2 AND profile_id = ?3",
        params![now, key_id, profile_id],
    )?;
    sync_active_to_profile(tx, profile_id, now)?;
    profile(tx, store, profile_id)
}

pub fn delete_api_key(
    tx: &Transaction<'_>,
    store: &dyn SecretStore,
    profile_id: &str,
    key_id: &str,
) -> Result<ProviderProfile> {
    if !api_keys_table_installed(tx)? {
        return Err(ProviderError::Validation);
    }
    let _ = profile_metadata(tx, profile_id)?;
    let (erased_ref, was_active): (String, bool) = tx
        .query_row(
            "SELECT secret_ref, is_active != 0 FROM provider_api_keys WHERE id = ?1 AND profile_id = ?2",
            params![key_id, profile_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(ProviderError::Validation)?;
    let now = chrono::Utc::now().timestamp_millis();
    tx.execute(
        "DELETE FROM provider_api_keys WHERE id = ?1 AND profile_id = ?2",
        params![key_id, profile_id],
    )?;
    if was_active {
        let next_id: Option<String> = tx
            .query_row(
                "SELECT id FROM provider_api_keys
                 WHERE profile_id = ?1
                 ORDER BY sort_order, created_at, id
                 LIMIT 1",
                [profile_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(next_id) = next_id {
            tx.execute(
                "UPDATE provider_api_keys SET is_active = 1, updated_at = ?1 WHERE id = ?2",
                params![now, next_id],
            )?;
        }
    }
    sync_active_to_profile(tx, profile_id, now)?;
    store.set(&erased_ref, None)?;
    profile(tx, store, profile_id)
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
    if !api_keys_table_installed(db)? {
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
        return Ok(secret.is_some());
    }

    let now = chrono::Utc::now().timestamp_millis();
    if let (Some(raw), Some(target)) = (secret, target) {
        let next = Uuid::new_v4().to_string();
        store.set(&next, Some(raw))?;
        let mut retired = Vec::new();
        if let Some(old) = key {
            retired.push(old);
        }
        db.execute_batch("SAVEPOINT sp_provider_set_secret")?;
        let sql_res = (|| -> Result<()> {
            let active: Option<(String, String)> = db
                .query_row(
                    "SELECT id, secret_ref FROM provider_api_keys WHERE profile_id = ?1 AND is_active = 1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((active_id, prev_ref)) = active {
                if !retired.contains(&prev_ref) {
                    retired.push(prev_ref);
                }
                db.execute(
                    "UPDATE provider_api_keys
                     SET secret_ref = ?1, secret_bound_target = ?2, updated_at = ?3
                     WHERE id = ?4",
                    params![next, target, now, active_id],
                )?;
            } else {
                let sort_order = next_key_sort_order(db, id)?;
                let key_id = Uuid::new_v4().to_string();
                db.execute(
                    "INSERT INTO provider_api_keys(
                        id, profile_id, label, secret_ref, secret_bound_target, is_active, sort_order, created_at, updated_at
                     ) VALUES(?1, ?2, '', ?3, ?4, 1, ?5, ?6, ?6)",
                    params![key_id, id, next, target, sort_order, now],
                )?;
            }
            sync_active_to_profile(db, id, now)
        })();
        match sql_res {
            Ok(()) => {
                db.execute_batch("RELEASE SAVEPOINT sp_provider_set_secret")?;
            }
            Err(err) => {
                let _ = db.execute_batch(
                    "ROLLBACK TO SAVEPOINT sp_provider_set_secret; RELEASE SAVEPOINT sp_provider_set_secret;",
                );
                let _ = store.set(&next, None);
                return Err(err);
            }
        }
        for old in retired {
            if old != next {
                store.set(&old, None)?;
            }
        }
        Ok(true)
    } else {
        let old_refs = profile_secret_refs(db, id)?;
        db.execute_batch("SAVEPOINT sp_provider_set_secret")?;
        let sql_res = (|| -> Result<()> {
            db.execute("DELETE FROM provider_api_keys WHERE profile_id = ?1", [id])?;
            sync_active_to_profile(db, id, now)
        })();
        match sql_res {
            Ok(()) => {
                db.execute_batch("RELEASE SAVEPOINT sp_provider_set_secret")?;
            }
            Err(err) => {
                let _ = db.execute_batch(
                    "ROLLBACK TO SAVEPOINT sp_provider_set_secret; RELEASE SAVEPOINT sp_provider_set_secret;",
                );
                return Err(err);
            }
        }
        for old in old_refs {
            store.set(&old, None)?;
        }
        Ok(false)
    }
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
    let (_p, _) = profile_metadata(tx, id)?;
    let old_refs = profile_secret_refs(tx, id)?;
    if api_keys_table_installed(tx)? {
        tx.execute("DELETE FROM provider_api_keys WHERE profile_id = ?1", [id])?;
    }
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
    for old in old_refs {
        store.set(&old, None)?;
    }
    Ok(result)
}
