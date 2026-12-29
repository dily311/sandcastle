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
    pub lan_peer_id: Option<String>,
    pub lan_target_key: Option<String>,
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
    pub lan_peer_id: Option<String>,
    pub lan_target_key: Option<String>,
    pass_ref: Option<String>,
    token_ref: Option<String>,
}
pub(crate) fn folder_key(path: &Path) -> String {
    let s = path.to_string_lossy();
    #[cfg(windows)]
    let s = s.to_lowercase();
    format!("folder:{}", sha(s.as_bytes()))
}
/// Stable LAN sync target key independent of host IP changes.
pub fn lan_peer_key(host_spki_sha256: &str, mailbox_id: &str) -> String {
    format!(
        "lan_peer:{}",
        sha(format!(
            "{}\0{}",
            host_spki_sha256.trim().to_ascii_lowercase(),
            mailbox_id.trim()
        )
        .as_bytes())
    )
}
fn valid_lan_target_key(key: &str) -> bool {
    key.strip_prefix("lan_peer:")
        .is_some_and(crate::blobs::valid_hash)
}
fn target_key(
    kind: &str,
    folder: Option<&str>,
    client: Option<&str>,
    hint: Option<&str>,
    lan_target_key: Option<&str>,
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
        "lan_peer" => lan_target_key.unwrap_or_default().to_owned(),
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
                    lan_peer_id: r.get("lan_peer_id")?,
                    lan_target_key: r.get("lan_target_key")?,
                    pass_ref: r.get("passphrase_secret_ref")?,
                    token_ref: r.get("drive_token_secret_ref")?,
                };
                cfg.target_key = target_key(
                    &cfg.target_kind,
                    cfg.folder_path.as_deref(),
                    cfg.drive_client_id.as_deref(),
                    cfg.drive_account_hint.as_deref(),
                    cfg.lan_target_key.as_deref(),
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
            || (self.target_kind == "lan_peer"
                && (self
                    .lan_peer_id
                    .as_deref()
                    .is_none_or(|s| s.trim().is_empty())
                    || !self
                        .lan_target_key
                        .as_deref()
                        .is_some_and(valid_lan_target_key)))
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
        let norm_opt = |opt: Option<String>| {
            opt.and_then(|s| {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_owned())
            })
        };
        let mut folder = old.folder_path.clone();
        let mut drive_client_id = old.drive_client_id.clone();
        let mut drive_account_hint = old.drive_account_hint.clone();
        let mut lan_peer_id = old.lan_peer_id.clone();
        let mut lan_target_key = old.lan_target_key.clone();

        match input.target_kind.as_str() {
            "folder" => {
                let raw = match input.folder_path.as_deref() {
                    Some(p) => p,
                    None => old.folder_path.as_deref().ok_or(INVALID)?,
                };
                let (_, canonical) = Directory::external(&self.data_dir, Path::new(raw), true)?;
                folder = Some(canonical.to_str().ok_or(INVALID)?.to_owned());
            }
            "google_drive" => {
                let cid = match input.drive_client_id {
                    Some(s) => norm_opt(Some(s)).ok_or(INVALID)?,
                    None => old.drive_client_id.clone().ok_or(INVALID)?,
                };
                drive_client_id = Some(cid);
                if input.drive_account_hint.is_some() {
                    drive_account_hint = norm_opt(input.drive_account_hint);
                }
            }
            "lan_peer" => {
                // The peer and its key name one target, so they change together.
                let (peer, lkey) = match (input.lan_peer_id, input.lan_target_key) {
                    (Some(p), Some(k)) => (
                        norm_opt(Some(p)).ok_or(INVALID)?,
                        norm_opt(Some(k)).ok_or(INVALID)?,
                    ),
                    (None, None) => (
                        old.lan_peer_id.clone().ok_or(INVALID)?,
                        old.lan_target_key.clone().ok_or(INVALID)?,
                    ),
                    _ => return Err(INVALID),
                };
                if !valid_lan_target_key(&lkey) {
                    return Err(INVALID);
                }
                lan_peer_id = Some(peer);
                lan_target_key = Some(lkey);
            }
            "none" => {}
            _ => return Err(INVALID),
        }
        let key = target_key(
            &input.target_kind,
            folder.as_deref(),
            drive_client_id.as_deref(),
            drive_account_hint.as_deref(),
            lan_target_key.as_deref(),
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
            if tx.execute("UPDATE sync_device_config SET target_kind=?,folder_path=?,drive_client_id=?,drive_account_hint=?,lan_peer_id=?,lan_target_key=?,passphrase_secret_ref=?,drive_token_secret_ref=?,config_generation=config_generation+1,updated_at=?,last_sync_status='idle',last_sync_at_ms=NULL,last_sync_error=NULL WHERE id=1 AND config_generation=? AND drive_token_secret_ref IS ?",params![input.target_kind,folder,drive_client_id,drive_account_hint,lan_peer_id,lan_target_key,pass_ref,token_ref,now_ms(),old.config_generation,old.token_ref])?!=1{return Err(CHANGED)}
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
                "deviceId":cfg.device_id,"targetKind":cfg.target_kind,"folderPath":cfg.folder_path,"driveClientId":cfg.drive_client_id,"driveAccountHint":cfg.drive_account_hint,"lanPeerId":cfg.lan_peer_id,"lanTargetKey":cfg.lan_target_key,"hasPassphrase":has_pass,"hasDriveToken":has_token,
                "keyFingerprint":r.get::<_,Option<String>>(3)?,"lastSyncAtMs":r.get::<_,Option<i64>>(0)?.map(|n|n.to_string()),"lastSyncStatus":r.get::<_,String>(1)?,"lastSyncError":r.get::<_,Option<String>>(2)?,"localBlobCount":r.get::<_,u32>(4)?,"unresolvedConflictCount":r.get::<_,u32>(5)?
            })))?)
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lan_peer_validation_and_target_switching_preserves_drive_and_folder_config() {
        let home = tempfile::tempdir().unwrap();
        let remote = tempfile::tempdir().unwrap();
        let ctx = Context {
            db: crate::test_db(home.path()),
            data_dir: home.path().into(),
            secrets: Arc::new(provider_core::InMemorySecretStore::default()),
        };

        // 1) Invalid lan_peer inputs are rejected.
        for bad in [
            Input {
                target_kind: "lan_peer".into(),
                lan_peer_id: None,
                lan_target_key: Some(lan_peer_key(&"a".repeat(64), "box-1")),
                ..Default::default()
            },
            Input {
                target_kind: "lan_peer".into(),
                lan_peer_id: Some("host-1".into()),
                lan_target_key: Some("not-a-valid-key".into()),
                ..Default::default()
            },
            Input {
                target_kind: "lan_peer".into(),
                lan_peer_id: Some("   ".into()),
                lan_target_key: Some(lan_peer_key(&"a".repeat(64), "box-1")),
                ..Default::default()
            },
        ] {
            assert_eq!(
                ctx.configure(bad).await.unwrap_err().code(),
                "VALIDATION_ERROR"
            );
        }

        // 2) Configure Google Drive with client id, hint, token, and passphrase.
        let drive_token = json!({
            "access_token": "tok",
            "refresh_token": "ref",
            "token_type": "Bearer",
            "expires_at_ms": 9_999_999_999_999i64
        })
        .to_string();
        ctx.configure(Input {
            target_kind: "google_drive".into(),
            drive_client_id: Some("cid-123".into()),
            drive_account_hint: Some("alice@example.com".into()),
            passphrase: Some("secret-pass".into()),
            drive_token_json: Some(drive_token),
            ..Default::default()
        })
        .await
        .unwrap();
        let drive_cfg = ctx.current().await.unwrap();
        let saved_token_ref = drive_cfg.token_ref.clone().unwrap();
        assert_eq!(drive_cfg.target_kind, "google_drive");

        // 3) Switch to folder -> Drive config and token ref are preserved.
        ctx.configure(Input {
            target_kind: "folder".into(),
            folder_path: Some(remote.path().to_str().unwrap().into()),
            ..Default::default()
        })
        .await
        .unwrap();
        let folder_cfg = ctx.current().await.unwrap();
        let canonical_folder = folder_cfg.folder_path.clone().unwrap();
        assert_eq!(folder_cfg.drive_client_id.as_deref(), Some("cid-123"));
        assert_eq!(
            folder_cfg.drive_account_hint.as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(
            folder_cfg.token_ref.as_deref(),
            Some(saved_token_ref.as_str())
        );

        // 4) Switch to lan_peer -> Drive AND folder config are preserved, key is IP-independent.
        let key1 = lan_peer_key(&"a".repeat(64), "mailbox-uuid-1");
        let key2 = lan_peer_key(&"A".repeat(64), "mailbox-uuid-1");
        assert_eq!(key1, key2);
        assert_ne!(key1, lan_peer_key(&"b".repeat(64), "mailbox-uuid-1"));
        assert_ne!(key1, lan_peer_key(&"a".repeat(64), "mailbox-uuid-2"));
        ctx.configure(Input {
            target_kind: "lan_peer".into(),
            lan_peer_id: Some("host-42".into()),
            lan_target_key: Some(key1.clone()),
            ..Default::default()
        })
        .await
        .unwrap();
        let lan_cfg = ctx.current().await.unwrap();
        lan_cfg.ensure_ready().unwrap();
        assert_eq!(lan_cfg.target_kind, "lan_peer");
        assert_eq!(lan_cfg.target_key, key1);
        assert_eq!(lan_cfg.lan_peer_id.as_deref(), Some("host-42"));
        assert_eq!(lan_cfg.lan_target_key.as_deref(), Some(key1.as_str()));
        assert_eq!(
            lan_cfg.folder_path.as_deref(),
            Some(canonical_folder.as_str())
        );
        assert_eq!(lan_cfg.drive_client_id.as_deref(), Some("cid-123"));
        assert_eq!(
            lan_cfg.drive_account_hint.as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(lan_cfg.token_ref.as_deref(), Some(saved_token_ref.as_str()));
        let status = ctx.status().await.unwrap();
        assert_eq!(status["targetKind"], "lan_peer");
        assert_eq!(status["lanPeerId"], "host-42");
        assert_eq!(status["lanTargetKey"], key1);
        assert_eq!(status["driveClientId"], "cid-123");
        assert_eq!(status["hasDriveToken"], true);

        // 5) Switch back to google_drive without re-sending credentials -> still ready!
        ctx.configure(Input {
            target_kind: "google_drive".into(),
            ..Default::default()
        })
        .await
        .unwrap();
        let back = ctx.current().await.unwrap();
        back.ensure_ready().unwrap();
        assert_eq!(back.target_kind, "google_drive");
        assert_eq!(back.drive_client_id.as_deref(), Some("cid-123"));
        assert_eq!(
            back.drive_account_hint.as_deref(),
            Some("alice@example.com")
        );
        assert_eq!(back.token_ref.as_deref(), Some(saved_token_ref.as_str()));
        assert_eq!(back.folder_path.as_deref(), Some(canonical_folder.as_str()));
        assert_eq!(back.lan_peer_id.as_deref(), Some("host-42"));
        assert_eq!(back.lan_target_key.as_deref(), Some(key1.as_str()));
    }
}
