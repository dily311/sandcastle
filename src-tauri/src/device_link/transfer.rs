#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod http;
mod remote;
mod secrets;
pub(super) use http::routes;

use super::*;
use crate::{
    ipc::{
        phase6_commands::{self, RestoreSource},
        BackupExportInputV1, BackupRestoreInputV1, BackupRestoreModeV1 as Mode,
    },
    story_store::StoryStore,
};
use link_core::protocol::{TransferDirection as Direction, TransferManifestSummary as Manifest, TransferStage as Stage, *};
use std::sync::MutexGuard;
use sync_core::fs_confined::{self, TransferDirectory, TransferPart};
use task_core::TaskManager;

const INVALID: Error = Error::Http(400);
const CONFLICT: Error = Error::Http(409);
const CHUNK: usize = 1024 * 1024;
const TTL: i64 = 24 * 60 * 60 * 1000;

impl From<story_core::StoryCoreError> for Error {
    fn from(e: story_core::StoryCoreError) -> Self {
        Self::Local(e.code())
    }
}

pub(crate) struct Transfers {
    store: StoryStore,
    engine: Arc<TaskManager>,
    inbox: Arc<TransferDirectory>,
    outbox: Arc<TransferDirectory>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

// File identifiers are always generated locally. A remote session ID only
// travels in the authenticated query, never in a local filesystem path.
struct Session {
    id: Uuid,
    local_host: bool,
    peer_id: String,
    peer_name: String,
    direction: Direction,
    expires: i64,
    dir: Arc<TransferDirectory>,
    // Finishing the archive closes concurrent readers without revoking
    // this session's separate, post-restore secret exchange.
    stream_stop: watch::Sender<bool>,
    stop: watch::Sender<bool>,
    progress: Mutex<Progress>,
    writer: Mutex<Option<TransferPart>>,
}

struct Progress {
    stage: Stage,
    manifest: Manifest,
    offset: u64,
    pass: String,
    remote_id: Option<String>,
    running: bool,
    error: Option<String>,
    pending: Option<secrets::Pending>,
    /// Set once the restore commits. Later steps only finish what follows it.
    restored: bool,
    /// The profiles that restore brought without a key, the only ones keys are fetched for unasked.
    keyless: Option<secrets::Asked>,
}

fn guard<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

impl DeviceLinkManager {
    pub(crate) fn init_transfers(&self, cache: &Path, store: StoryStore, engine: Arc<TaskManager>) -> Result<()> {
        let prepare = |inbox| -> Result<_> {
            let dir = TransferDirectory::prepare(&store.data_dir, cache, inbox)?;
            dir.cleanup_stale_transfer_files()?;
            Ok(Arc::new(dir))
        };
        let data_dir = store.data_dir.clone();
        let transfers = Arc::new(Transfers {
            inbox: prepare(true)?,
            outbox: prepare(false)?,
            store,
            engine,
            sessions: Default::default(),
        });
        let _ = self.init_mailbox(cache, &data_dir);
        let weak = Arc::downgrade(&transfers);
        self.transfers.set(transfers).map_err(|_| CONFLICT)?;
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                let Some(t) = weak.upgrade() else { break };
                t.expire(now());
            }
        });
        Ok(())
    }

    pub(crate) fn transfer(&self) -> Result<&Arc<Transfers>> {
        self.transfers.get().ok_or(Error::Local("LINK_TRANSFER_UNAVAILABLE"))
    }
}

impl Transfers {
    fn db_bytes(&self) -> Result<u64> {
        Ok(fs::metadata(self.store.data_dir.join("story.db"))?.len())
    }

    fn check_space(&self, len: u64) -> Result<()> {
        if !(20..=fs_confined::MAX_STREAMING_BACKUP_FILE_BYTES).contains(&len) {
            return Err(INVALID);
        }
        if self.inbox.available_bytes()? < len.saturating_mul(2).saturating_add(self.db_bytes()?) {
            return Err(Error::Local("LINK_DISK_FULL"));
        }
        Ok(())
    }

    fn create(&self, local_host: bool, peer_id: &str, peer_name: &str, direction: Direction) -> Result<Arc<Session>> {
        let mut all = guard(&self.sessions);
        if all.len() >= 256
            || all
                .values()
                .filter(|s| s.peer_id == peer_id && s.local_host == local_host && !s.terminal())
                .count()
                >= 4
        {
            return Err(Error::Http(429));
        }
        let receive = local_host == (direction == Direction::UploadToHost);
        let s = Arc::new(Session {
            id: Uuid::new_v4(),
            peer_id: peer_id.into(),
            peer_name: peer_name.into(),
            local_host,
            direction,
            expires: now() + TTL,
            dir: if receive { self.inbox.clone() } else { self.outbox.clone() },
            stream_stop: watch::channel(false).0,
            stop: watch::channel(false).0,
            writer: Default::default(),
            progress: Mutex::new(Progress {
                stage: Stage::Preparing,
                manifest: Manifest::default(),
                pass: String::new(),
                offset: 0,
                remote_id: None,
                running: false,
                error: None,
                pending: None,
                restored: false,
                keyless: None,
            }),
        });
        all.insert(s.id.to_string(), s.clone());
        Ok(s)
    }

    fn session(&self, id: &str) -> Result<Arc<Session>> {
        guard(&self.sessions).get(id).filter(|s| s.expires > now()).cloned().ok_or(Error::Http(404))
    }

    fn owned(&self, peer: &PeerRecord, id: &str, direction: Direction) -> Result<Arc<Session>> {
        let s = self.session(id)?;
        if !s.local_host || s.peer_id != peer.peer_id || s.direction != direction {
            return Err(Error::Http(403));
        }
        Ok(s)
    }

    fn expire(&self, time: i64) {
        guard(&self.sessions).retain(|_, s| {
            s.expire_pending(time);
            if time < s.expires {
                return true;
            }
            s.cancel().is_err()
        });
    }

    pub(super) fn cancel_peer(&self, host: bool, id: Option<&str>) {
        for s in guard(&self.sessions)
            .values()
            .filter(|s| s.local_host == host && id.is_none_or(|id| s.peer_id == id))
        {
            let _ = s.cancel();
        }
    }

    pub(crate) fn status(&self) -> Vec<LinkTransferV1> {
        self.expire(now());
        guard(&self.sessions)
            .values()
            .map(|s| {
                let p = s.state();
                let m = &p.manifest;
                LinkTransferV1 {
                    session_id: s.id.to_string(),
                    peer_id: s.peer_id.clone(),
                    peer_name: s.peer_name.clone(),
                    local_host: s.local_host,
                    direction: s.direction.into(),
                    stage: p.stage.into(),
                    committed_offset: p.offset.to_string(),
                    byte_len: m.byte_len.to_string(),
                    archive_sha256: m.archive_sha256.clone(),
                    host_db_bytes: m.host_db_bytes.to_string(),
                    stories: m.stories,
                    people: m.people,
                    events: m.events,
                    libraries: m.libraries,
                    blobs: m.blobs,
                    pending_secrets: p.pending.as_ref().map(|v| v.summary()),
                    error: p.error.clone(),
                    restored: p.restored,
                }
            })
            .collect()
    }

    async fn export(&self, s: &Session) -> Result<TransferSessionResponse> {
        let pass = link_core::pairing::generate_random_token().to_string();
        let out = phase6_commands::export(
            &self.store,
            BackupExportInputV1 {
                dest_path: s.path()?,
                passphrase: Some(pass.clone()),
            },
        )
        .await?;
        if !out.encrypted {
            return Err(INVALID);
        }
        let manifest = Manifest {
            stories: out.stories_count,
            people: out.people_count,
            events: out.events_count,
            libraries: out.library_items_count,
            blobs: out.blobs_count,
            byte_len: out.byte_len.parse().map_err(|_| INVALID)?,
            archive_sha256: out.archive_sha256,
            host_db_bytes: self.db_bytes()?,
        };
        let mut p = s.state();
        if p.stage != Stage::Preparing {
            drop(p);
            s.cleanup();
            return Err(CONFLICT);
        }
        p.manifest = manifest.clone();
        p.pass = pass.clone();
        p.stage = Stage::Receiving;
        Ok(TransferSessionResponse {
            session_id: s.id.to_string(),
            manifest,
            passphrase: pass,
        })
    }

    async fn restore(&self, s: &Session, mode: Mode, confirmed: bool, finalizing: bool) -> Result<()> {
        let source = {
            let mut p = s.state();
            if p.stage != Stage::Approved {
                return Err(CONFLICT);
            }
            p.stage = Stage::Restoring;
            RestoreSource(
                BackupRestoreInputV1 {
                    source_path: s.path()?,
                    passphrase: Some(p.pass.clone()),
                    mode,
                    confirm_replace: Some(confirmed),
                },
                Some(p.manifest.archive_sha256.clone()),
            )
        };
        let (out, keyless) = phase6_commands::restore_keyless(&self.store, &self.engine, source).await?;
        let generation = out.restore_generation.as_deref().and_then(|g| g.parse().ok()).ok_or(INVALID)?;
        {
            let mut p = s.state();
            p.restored = true;
            p.keyless = Some(secrets::Asked::restored(generation, keyless));
            p.stage = if finalizing { Stage::Finalizing } else { Stage::Committed };
        }
        s.cleanup();
        Ok(())
    }

    pub(crate) fn decide_restore(self: &Arc<Self>, id: &str, mode: Option<Mode>, confirmed: bool) -> Result<()> {
        let s = self.session(id)?;
        let mut p = s.state();
        if !s.local_host || s.direction != Direction::UploadToHost || p.stage != Stage::AwaitingHostApproval {
            return Err(CONFLICT);
        }
        let Some(mode) = mode else {
            p.stage = Stage::Cancelled;
            drop(p);
            return s.cancel();
        };
        check_mode(mode, confirmed)?;
        // Session identity, peer and digest are immutable after publish.
        p.stage = Stage::Approved;
        drop(p);
        let service = self.clone();
        tokio::spawn(async move {
            if let Err(e) = service.restore(&s, mode, confirmed, false).await {
                s.fail(e)
            }
        });
        Ok(())
    }
}

fn check_mode(mode: Mode, confirmed: bool) -> Result<()> {
    if mode == Mode::Replace && !confirmed {
        return Err(Error::Local("LINK_CONFIRM_REPLACE"));
    }
    Ok(())
}

impl Session {
    fn state(&self) -> MutexGuard<'_, Progress> {
        guard(&self.progress)
    }
    fn terminal(&self) -> bool {
        matches!(self.state().stage, Stage::Cancelled | Stage::Failed | Stage::Committed)
    }
    fn path(&self) -> Result<String> {
        self.dir.path(self.id).into_os_string().into_string().map_err(|_| INVALID)
    }
    fn offset(&self) -> OffsetResponse {
        let p = self.state();
        OffsetResponse {
            committed_offset: p.offset,
            expected_len: p.manifest.byte_len,
            stage: p.stage,
        }
    }
    fn cleanup(&self) {
        self.stream_stop.send_replace(true);
        self.state().pass = String::new();
        // A writer may be hashing a large archive. Do not block the async
        // runtime on that lock. The worker also checks cancellation at publish.
        if let Ok(mut writer) = self.writer.try_lock() {
            writer.take();
        }
        if self.dir.remove(self.id).is_err() && self.dir.path(self.id).exists() {
            let dir = self.dir.clone();
            let id = self.id;
            tokio::spawn(async move {
                for _ in 0..20 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if dir.remove(id).is_ok() || !dir.path(id).exists() {
                        break;
                    }
                }
            });
        }
    }
    fn cancel(&self) -> Result<()> {
        let mut p = self.state();
        if (self.local_host == (self.direction == Direction::UploadToHost)) && matches!(p.stage, Stage::Restoring | Stage::Approved) {
            return Err(CONFLICT);
        }
        if !matches!(p.stage, Stage::Committed | Stage::Failed) {
            p.stage = Stage::Cancelled;
        }
        p.pending = None;
        self.stop.send_replace(true);
        drop(p);
        self.cleanup();
        Ok(())
    }
    fn fail(&self, e: Error) {
        let mut p = self.state();
        if p.stage == Stage::Cancelled {
            return;
        }
        p.error = Some(e.to_string());
        if p.stage != Stage::Committed {
            p.stage = Stage::Failed;
        }
        drop(p);
        self.cleanup();
    }

    fn receive(&self, t: &Transfers, manifest: Manifest, pass: String, remote: Option<String>) -> Result<()> {
        t.check_space(manifest.byte_len)?;
        if manifest.archive_sha256.len() != 64 || !manifest.archive_sha256.bytes().all(|c| c.is_ascii_hexdigit()) || pass.trim().is_empty() || pass.len() > 256
        {
            return Err(INVALID);
        }
        let mut file = guard(&self.writer);
        let mut p = self.state();
        if p.stage != Stage::Preparing {
            return Err(CONFLICT);
        }
        *file = Some(self.dir.start(self.id)?);
        p.manifest = manifest;
        p.pass = pass;
        p.remote_id = remote;
        p.stage = Stage::Receiving;
        Ok(())
    }

    async fn append(self: &Arc<Self>, offset: u64, bytes: axum::body::Bytes, reset: bool) -> Result<OffsetResponse> {
        let s = self.clone();
        tokio::task::spawn_blocking(move || {
            let mut slot = guard(&s.writer);
            let file = slot.as_mut().ok_or(CONFLICT)?;
            let manifest = {
                let mut p = s.state();
                if p.stage != Stage::Receiving || (!reset && p.offset != offset) || offset.saturating_add(bytes.len() as u64) > p.manifest.byte_len {
                    return Err(CONFLICT);
                }
                if reset {
                    file.reset()?;
                    p.offset = 0;
                }
                p.manifest.clone()
            };
            if let Err(e) = file.append(offset, &bytes) {
                drop(slot);
                s.fail(e.into());
                return Err(Error::Http(500));
            }
            let end = file.offset();
            let published = if end == manifest.byte_len {
                Some(slot.take().ok_or(CONFLICT)?.publish(end, &manifest.archive_sha256))
            } else {
                None
            };
            let mut p = s.state();
            drop(slot);
            if p.stage != Stage::Receiving {
                drop(p);
                s.cleanup();
                return Err(CONFLICT);
            }
            p.offset = end;
            if let Some(result) = published {
                let m = match result {
                    Ok(m) => m,
                    Err(e) => {
                        drop(p);
                        s.fail(e.into());
                        return Err(INVALID);
                    }
                };
                p.manifest.stories = m.stories_count;
                p.manifest.people = m.people_count;
                p.manifest.events = m.events_count;
                p.manifest.libraries = m.library_items_count;
                p.manifest.blobs = m.blobs_count;
                p.stage = Stage::Verified;
                if s.local_host {
                    p.stage = Stage::AwaitingHostApproval;
                }
            }
            Ok(OffsetResponse {
                committed_offset: end,
                expected_len: manifest.byte_len,
                stage: p.stage,
            })
        })
        .await
        .map_err(|_| Error::Local("LINK_WORKER_FAILED"))?
    }
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod transfer_tests;
