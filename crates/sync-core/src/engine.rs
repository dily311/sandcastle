//! Stage transfers without holding the task finalization lock. The only DB
//! changes before Prepared::apply are local export bookkeeping, authenticated
//! key pins, transfer evidence, generation reservations and peer watermarks.
use crate::{
    blobs::{self, Blob, ANCESTRY, INTEGRITY},
    config::{Config, Context, CHANGED, NOT_CONFIGURED},
    crypto::{self, Keys, Kind, OVERHEAD},
    invalid, merge, sha,
    target::{
        self, FolderTarget, GoogleDriveTarget, RemoteEntry, SyncTarget, CONFLICT,
        MAX_BUNDLE_JSON_BYTES, META, REMOTE,
    },
    Result,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    future::Future,
};
use story_core::{
    new_id, now_ms,
    StoryCoreError::{self, Domain},
};
mod handshake;
mod pull;
mod push;
#[cfg(test)]
mod tests;

pub const MAX_REMOTE_DEVICES_PER_RUN: usize = 64;
pub const MAX_RUN_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_RUN_BLOB_COUNT: usize = 1000;
pub const MAX_RUN_BLOB_BYTES: usize = 128 * 1024 * 1024;
const CONTINUE: StoryCoreError = Domain("SYNC_QUOTA_CONTINUE");
const MISSING: StoryCoreError = Domain("SYNC_MISSING_BLOB");

#[derive(Default)]
struct Usage {
    bundle_bytes: usize,
    blob_count: usize,
    blob_bytes: usize,
}
impl Usage {
    fn bundle(&mut self, bytes: usize) -> Result<()> {
        self.bundle_bytes = self
            .bundle_bytes
            .checked_add(bytes)
            .filter(|n| *n <= MAX_RUN_BUNDLE_BYTES)
            .ok_or_else(invalid)?;
        Ok(())
    }
    fn blob(&mut self, len: usize) -> Result<()> {
        self.blob_count = self
            .blob_count
            .checked_add(1)
            .filter(|n| *n <= MAX_RUN_BLOB_COUNT)
            .ok_or(CONTINUE)?;
        self.blob_bytes = self
            .blob_bytes
            .checked_add(len)
            .filter(|n| *n <= MAX_RUN_BLOB_BYTES)
            .ok_or(CONTINUE)?;
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncBundleV1 {
    pub format_version: u16,
    pub device_id: String,
    pub device_generation: u64,
    pub key_generation_id: String,
    pub key_fingerprint: String,
    pub exported_at_ms: i64,
    pub logical_digest: String,
    pub required_blobs: Vec<Blob>,
    #[serde(flatten)]
    pub domain: merge::Domain,
}
impl SyncBundleV1 {
    fn digest(&self) -> Result<String> {
        Ok(sha(&serde_json::to_vec(&(
            &self.required_blobs,
            &self.domain,
        ))
        .map_err(|_| invalid())?))
    }
}
struct Staged {
    bundle: SyncBundleV1,
    hash: String,
    skip: bool,
}
pub struct Prepared {
    cfg: Config,
    mode: String,
    pushed: Option<String>,
    uploaded: u32,
    downloaded: u32,
    restored: u32,
    lost: u32,
    staged: Vec<Staged>,
}
impl Prepared {
    pub fn apply(self, tx: &Transaction, run_id: &str) -> Result<Value> {
        self.cfg.check(tx)?;
        let mut quota = merge::Quota::default();
        let (mut applied, mut skips, mut events, mut forks, mut edits) =
            (0u32, 0u32, 0u32, 0u32, 0u32);
        for staged in self
            .staged
            .iter()
            .filter(|s| s.skip)
            .chain(self.staged.iter().filter(|s| !s.skip))
        {
            let bundle = &staged.bundle;
            let skip = pull::watermark(tx, &self.cfg.target_key, bundle)?;
            let stats = if staged.skip {
                if !skip {
                    return Err(CHANGED);
                }
                skips += 1;
                merge::Stats::default()
            } else {
                for blob in &bundle.required_blobs {
                    blob.register(tx)?
                }
                applied += 1;
                merge::apply(tx, &bundle.domain, &bundle.device_id, run_id, &mut quota)?
            };
            events += stats.events;
            forks += stats.forks;
            edits += stats.conflicts;
            tx.execute("INSERT INTO sync_applied_bundles(target_key,key_generation_id,remote_device_id,applied_generation,applied_logical_digest,applied_bundle_sha256,remote_exported_at_ms,events_merged,forks_created,conflicts_recorded,applied_at)
                VALUES(?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(target_key,key_generation_id,remote_device_id) DO UPDATE SET
                applied_generation=excluded.applied_generation,applied_logical_digest=excluded.applied_logical_digest,
                applied_bundle_sha256=excluded.applied_bundle_sha256,remote_exported_at_ms=excluded.remote_exported_at_ms,
                events_merged=excluded.events_merged,forks_created=excluded.forks_created,conflicts_recorded=excluded.conflicts_recorded,applied_at=excluded.applied_at",
                params![self.cfg.target_key,bundle.key_generation_id,bundle.device_id,bundle.device_generation as i64,bundle.logical_digest,staged.hash,bundle.exported_at_ms,stats.events,stats.forks,stats.conflicts,now_ms()])?;
        }
        let now = now_ms();
        let status = if forks > 0 || edits > 0 {
            "conflict_forked"
        } else {
            "ok"
        };
        tx.execute("UPDATE sync_device_config SET last_sync_at_ms=?1,last_sync_status=?2,last_sync_error=NULL,updated_at=?1 WHERE id=1",(now,status))?;
        Ok(
            json!({"syncRunId":run_id,"targetKind":self.cfg.target_kind,"mode":self.mode,
            "pushedBundleSha256":self.pushed,"blobsUploaded":self.uploaded,"blobsDownloaded":self.downloaded,"blobsRestored":self.restored,"blobsLost":self.lost,
            "bundlesApplied":applied,"idempotentSkips":skips,"eventsMerged":events,"autoForksCreated":forks,
            "editConflictsRecorded":edits,"completedAtMs":now.to_string()}),
        )
    }
}

struct Pin {
    generation: String,
    version: String,
    keys: Keys,
}
struct Run<'a> {
    ctx: &'a Context,
    target: &'a dyn SyncTarget,
    pin: Pin,
    usage: Usage,
    prepared: Prepared,
}
impl Run<'_> {
    fn aad(&self, kind: &str, name: &str) -> String {
        format!("sandcastle-e2ee-v1:1:{kind}:{name}:{}", self.pin.generation)
    }
    async fn barrier(&self) -> Result<()> {
        let entries = self.target.list(META).await?;
        if entries.len() != 1 || entries[0].version_tag != self.pin.version {
            return Err(CONFLICT);
        }
        Ok(())
    }
}
async fn read_entry(target: &dyn SyncTarget, entry: &RemoteEntry, max: usize) -> Result<Vec<u8>> {
    if entry.size > max as u64 {
        return Err(invalid());
    }
    let bytes = match entry.remote_id.as_deref() {
        Some(id) => target.get_bytes_by_id(&entry.name, id, max).await?,
        None => target.get_bytes(&entry.name, max).await?,
    };
    if entry.size != bytes.len() as u64
        || bytes.len() > max
        || (target.kind() == "folder" && sha(&bytes) != entry.version_tag)
    {
        return Err(REMOTE);
    }
    Ok(bytes)
}
async fn authorize(f: &mut Option<impl Future<Output = Result<()>>>) -> Result<()> {
    if let Some(auth) = f.take() {
        auth.await?
    }
    Ok(())
}
pub async fn prepare(
    ctx: &Context,
    cfg: &Config,
    mode: &str,
    initialize: bool,
    auth: impl Future<Output = Result<()>>,
) -> Result<Prepared> {
    let check = cfg.clone();
    ctx.db.execute_read(move |tx| check.check(tx)).await?;
    cfg.ensure_ready()?;
    let target: Box<dyn SyncTarget> = match cfg.target_kind.as_str() {
        "folder" => Box::new(FolderTarget::new(
            &ctx.data_dir,
            std::path::Path::new(cfg.folder_path.as_deref().ok_or(NOT_CONFIGURED)?),
        )?),
        "google_drive" => Box::new(GoogleDriveTarget::new(ctx, cfg)?),
        _ => return Err(NOT_CONFIGURED),
    };
    prepare_with_target(ctx, cfg, &*target, mode, initialize, auth).await
}
pub async fn prepare_with_target(
    ctx: &Context,
    cfg: &Config,
    target: &dyn SyncTarget,
    mode: &str,
    initialize: bool,
    auth: impl Future<Output = Result<()>>,
) -> Result<Prepared> {
    if !matches!(mode, "full" | "push_only" | "pull_only") {
        return Err(story_core::INVALID);
    }
    let check = cfg.clone();
    ctx.db.execute_read(move |tx| check.check(tx)).await?;
    if target.target_key() != cfg.target_key || target.kind() != cfg.target_kind {
        return Err(CHANGED);
    }
    let mut auth = Some(auth);
    let pin = handshake::open(ctx, cfg, target, initialize, &mut auth).await?;
    let prepared = Prepared {
        cfg: cfg.clone(),
        mode: mode.to_string(),
        pushed: None,
        uploaded: 0,
        downloaded: 0,
        restored: 0,
        lost: 0,
        staged: vec![],
    };
    let mut run = Run {
        ctx,
        target,
        pin,
        prepared,
        usage: Usage::default(),
    };
    if mode != "pull_only" {
        run.push(&mut auth).await?
    }
    if mode != "push_only" {
        run.pull().await?
    }
    Ok(run.prepared)
}
