//! The database contains references to versioned OS secret slots only.
use crate::{crypto, fs_confined::Directory, sha, Result};
use provider_core::SecretStore;
use rusqlite::{params, OptionalExtension, Transaction};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use story_core::{
    new_id, now_ms,
    StoryCoreError::{self, Domain},
    StoryDbActor, INVALID,
};
use zeroize::Zeroizing;

pub(crate) const CHANGED: StoryCoreError = Domain("SYNC_CONFIG_CHANGED");
pub(crate) const NOT_CONFIGURED: StoryCoreError = Domain("SYNC_NOT_CONFIGURED");
const SECRET: StoryCoreError = Domain("STORY_STORE_UNAVAILABLE");
const REKEY: StoryCoreError = Domain("SYNC_REKEY_NOT_SUPPORTED");

#[derive(Clone)]
pub struct Context {
    pub db: StoryDbActor,
    pub data_dir: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    pub target_kind: String,
    pub folder_path: Option<String>,
    pub drive_client_id: Option<String>,
    pub drive_account_hint: Option<String>,
    pub passphrase: Option<String>,
    pub drive_token_json: Option<String>,
    pub clear_passphrase: Option<bool>,
    pub clear_drive_token: Option<bool>,
}
#[derive(Clone)]
pub struct Config {
    pub device_id: String,
    pub config_generation: i64,
    pub target_kind: String,
    pub target_key: String,
    pub(crate) folder_path: Option<String>,
    pub(crate) drive_client_id: Option<String>,
    drive_account_hint: Option<String>,
    pass_ref: Option<String>,
    token_ref: Option<String>,
}
pub(crate) fn folder_key(path: &Path) -> String {
    let s = path.to_string_lossy();
    #[cfg(windows)]
    let s = s.to_lowercase();
    format!("folder:{}", sha(s.as_bytes()))
}
fn target_key(
    kind: &str,
    folder: Option<&str>,
    client: Option<&str>,
    hint: Option<&str>,
) -> String {
    match kind {
        "folder" => folder_key(Path::new(folder.unwrap_or_default())),
        "google_drive" => format!(
            "google_drive:{}",
            sha(format!(
                "{}\0{}",
                client.unwrap_or_default(),
                hint.unwrap_or_default()
            )
            .as_bytes())
        ),
        _ => "none".into(),
    }
}
impl Config {
    pub fn load(tx: &Transaction) -> Result<Self> {
        Ok(
            tx.query_row("SELECT * FROM sync_device_config WHERE id=1", [], |r| {
                let mut cfg = Config {
                    device_id: r.get("device_id")?,
                    config_generation: r.get("config_generation")?,
                    target_kind: r.get("target_kind")?,
                    target_key: String::new(),
                    folder_path: r.get("folder_path")?,
                    drive_client_id: r.get("drive_client_id")?,
                    drive_account_hint: r.get("drive_account_hint")?,
                    pass_ref: r.get("passphrase_secret_ref")?,
                    token_ref: r.get("drive_token_secret_ref")?,
                };
                cfg.target_key = target_key(
                    &cfg.target_kind,
                    cfg.folder_path.as_deref(),
                    cfg.drive_client_id.as_deref(),
                    cfg.drive_account_hint.as_deref(),
                );
                Ok(cfg)
            })?,
        )
    }
    pub fn check(&self, tx: &Transaction) -> Result<()> {
        let live = Self::load(tx)?;
        if live.config_generation != self.config_generation || live.target_key != self.target_key {
            return Err(CHANGED);
        }
        Ok(())
    }
    pub fn ensure_ready(&self) -> Result<()> {
        if self.target_kind == "none"
            || (self.target_kind == "google_drive" && self.token_ref.is_none())
        {
            return Err(NOT_CONFIGURED);
        }
        if self.pass_ref.is_none() {
            return Err(Domain("SYNC_PASSPHRASE_REQUIRED"));
        }
        Ok(())
    }
}

// Ownership is moved into the actor's post-commit callback. A dropped
// caller therefore cannot delete a committed slot or retain a failed one.
struct Rotation {
    store: Arc<dyn SecretStore>,
    discard: Vec<String>,
    retired: Vec<String>,
}
impl Rotation {
    fn new(ctx: &Context) -> Self {
        Self {
            store: ctx.secrets.clone(),
            discard: vec![],
            retired: vec![],
        }
    }
    fn update(
        &mut self,
        old: Option<String>,
        value: Option<&str>,
        clear: bool,
    ) -> Result<Option<String>> {
        if value.is_none() && !clear {
            return Ok(old);
        }
        self.retired.extend(old);
        if let Some(value) = value {
            if clear || value.is_empty() {
                return Err(INVALID);
            }
            let id = new_id();
            self.discard.push(id.clone());
            self.store.set(&id, Some(value)).map_err(|_| SECRET)?;
            Ok(Some(id))
        } else {
            Ok(None)
        }
    }
    fn committed(mut self) {
        self.discard = std::mem::take(&mut self.retired)
    }
}
impl Drop for Rotation {
    fn drop(&mut self) {
        for id in &self.discard {
            let _ = self.store.set(id, None);
        }
    }
}

impl Context {
    pub async fn current(&self) -> Result<Config> {
        self.db.execute_read(Config::load).await
    }
    fn secret(&self, id: Option<&str>) -> Result<Option<Zeroizing<String>>> {
        let Some(id) = id else { return Ok(None) };
        Ok(self
            .secrets
            .get(id)
            .map_err(|_| SECRET)?
            .map(|s| Zeroizing::new(s.expose().to_owned())))
    }
    pub(crate) fn passphrase(&self, cfg: &Config) -> Result<Zeroizing<String>> {
        self.secret(cfg.pass_ref.as_deref())?
            .ok_or(Domain("SYNC_PASSPHRASE_REQUIRED"))
    }
    pub(crate) async fn token(&self) -> Result<(String, Zeroizing<String>)> {
        let id = self.current().await?.token_ref.ok_or(NOT_CONFIGURED)?;
        let value = self.secret(Some(&id))?.ok_or(NOT_CONFIGURED)?;
        Ok((id, value))
    }
    pub(crate) async fn refresh_token(&self, old: String, token: &str) -> Result<()> {
        let mut slots = Rotation::new(self);
        let id = slots.update(Some(old.clone()), Some(token), false)?;
        self.db.execute_control_write_with_post_commit(move|tx|{
            if tx.execute("UPDATE sync_device_config SET drive_token_secret_ref=?, updated_at=? WHERE id=1 AND drive_token_secret_ref=?",params![id,now_ms(),old])?!=1{return Err(CHANGED)}
            Ok(())
        },move|_|slots.committed()).await
    }
    pub async fn configure(&self, mut input: Input) -> Result<()> {
        let old = self.current().await?;
        let pass = input.passphrase.take().map(Zeroizing::new);
        let token = input.drive_token_json.take().map(Zeroizing::new);
        if let Some(token) = &token {
            crate::target::validate_token(token)?;
        }
        let folder = match input.target_kind.as_str() {
            "folder" => {
                let path = Path::new(input.folder_path.as_deref().ok_or(INVALID)?);
                let (_, canonical) = Directory::external(&self.data_dir, path, true)?;
                Some(canonical.to_str().ok_or(INVALID)?.to_owned())
            }
            "google_drive"
                if input
                    .drive_client_id
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()) =>
            {
                None
            }
            "none" => None,
            _ => return Err(INVALID),
        };
        let key = target_key(
            &input.target_kind,
            folder.as_deref(),
            input.drive_client_id.as_deref(),
            input.drive_account_hint.as_deref(),
        );
        let pin=self.db.execute_read(move|tx|Ok(tx.query_row("SELECT kdf_salt_b64,key_fingerprint FROM sync_target_state WHERE target_key=?",[key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?)).await?;
        if let Some((salt, fp)) = pin {
            if input.clear_passphrase == Some(true) {
                return Err(REKEY);
            }
            let candidate = match pass.as_ref() {
                Some(p) => p.clone(),
                None => self.passphrase(&old)?,
            };
            let keys = crypto::sync_keys(
                candidate,
                salt,
                crypto::MEMORY,
                crypto::ITERATIONS,
                crypto::PARALLELISM,
            )
            .await?;
            if keys.fingerprint != fp {
                return Err(REKEY);
            }
        }
        let mut slots = Rotation::new(self);
        let pass_ref = slots.update(
            old.pass_ref,
            pass.as_ref().map(|s| s.as_str()),
            input.clear_passphrase == Some(true),
        )?;
        let token_ref = slots.update(
            old.token_ref.clone(),
            token.as_ref().map(|s| s.as_str()),
            input.clear_drive_token == Some(true),
        )?;
        self.db.execute_control_write_with_post_commit(move|tx|{
            if tx.execute("UPDATE sync_device_config SET target_kind=?,folder_path=?,drive_client_id=?,drive_account_hint=?,passphrase_secret_ref=?,drive_token_secret_ref=?,config_generation=config_generation+1,updated_at=?,last_sync_status='idle',last_sync_at_ms=NULL,last_sync_error=NULL WHERE id=1 AND config_generation=? AND drive_token_secret_ref IS ?",params![input.target_kind,folder,input.drive_client_id,input.drive_account_hint,pass_ref,token_ref,now_ms(),old.config_generation,old.token_ref])?!=1{return Err(CHANGED)}
            Ok(())
        },move|_|slots.committed()).await
    }
    pub async fn status(&self) -> Result<Value> {
        let cfg = self.current().await?;
        let has_pass = self.secret(cfg.pass_ref.as_deref())?.is_some();
        let has_token = self.secret(cfg.token_ref.as_deref())?.is_some();
        self.db.execute_read(move|tx|{
            cfg.check(tx)?;
            Ok(tx.query_row("SELECT last_sync_at_ms,last_sync_status,last_sync_error,(SELECT key_fingerprint FROM sync_target_state WHERE target_key=?),(SELECT count(*) FROM sync_blobs),(SELECT count(*) FROM sync_merge_records WHERE resolved=0) FROM sync_device_config WHERE id=1",[&cfg.target_key],|r|Ok(json!({
                "deviceId":cfg.device_id,"targetKind":cfg.target_kind,"folderPath":cfg.folder_path,"driveClientId":cfg.drive_client_id,"driveAccountHint":cfg.drive_account_hint,"hasPassphrase":has_pass,"hasDriveToken":has_token,
                "keyFingerprint":r.get::<_,Option<String>>(3)?,"lastSyncAtMs":r.get::<_,Option<i64>>(0)?.map(|n|n.to_string()),"lastSyncStatus":r.get::<_,String>(1)?,"lastSyncError":r.get::<_,Option<String>>(2)?,"localBlobCount":r.get::<_,u32>(4)?,"unresolvedConflictCount":r.get::<_,u32>(5)?
            })))?)
        }).await
    }
}
