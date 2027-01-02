use super::*;
use crate::ipc::phase1_commands::provider_error;
use provider_core as provider;
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
};
use story_core::{StoryCoreError::Domain, StoryTransaction};

const MISMATCH: story_core::StoryCoreError = Domain("LINK_SECRET_MISMATCH");
const GRANT_MS: i64 = 60_000;
const REQUEST_MS: i64 = 180_000;

#[derive(Clone)]
pub(super) struct Snapshot {
    profile: LinkSecretProfileV1,
    secret_ref: Option<String>,
}

// Nested under a single immutable (session, peer) pair. A pending request
// reserves an ID for polling but has no claim authority before local approval.
pub(super) struct Pending {
    id: String,
    entries: Vec<Snapshot>,
    stage: LinkSecretStageV1,
    pub(super) expires: i64,
    used: AtomicBool,
    incoming: Option<Vec<SecretEntry>>,
    /// The profiles a download asked keys for, so asking again after a lost connection finds this one.
    asked: Vec<String>,
}

impl Pending {
    pub(super) fn summary(&self) -> LinkPendingSecretsV1 {
        LinkPendingSecretsV1 {
            grant_id: self.id.clone(),
            stage: self.stage,
            profiles: self.entries.iter().map(|v| v.profile.clone()).collect(),
            expires_at_ms: self.expires.to_string(),
        }
    }
}

fn validate_ids<'a>(ids: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = HashSet::new();
    for id in ids {
        if id.is_empty() || !seen.insert(id) || seen.len() > 128 {
            return Err(INVALID);
        }
    }
    if seen.is_empty() {
        return Err(INVALID);
    }
    Ok(())
}

fn outgoing(tx: &StoryTransaction<'_>, store: &dyn SecretStore, id: &str, expected: Option<&Snapshot>) -> story_core::Result<(Snapshot, SecretEntry)> {
    let (p, key) = provider::profile_metadata(tx, id).map_err(provider_error)?;
    let target = provider::verified_bound_target(&p).map_err(provider_error)?;
    if expected.is_some_and(|e| e.secret_ref != key || e.profile.bound_target != target || e.profile.profile_id != p.id) {
        return Err(MISMATCH);
    }
    let secret = p.credential(store, key.as_deref()).map_err(provider_error)?;
    if provider::incoming_bound_target(&p, secret.expose()).map_err(provider_error)? != target {
        return Err(MISMATCH);
    }
    Ok((
        Snapshot {
            profile: LinkSecretProfileV1 {
                profile_id: p.id,
                name: p.name,
                bound_target: target.clone(),
            },
            secret_ref: key,
        },
        SecretEntry {
            profile_id: id.to_owned(),
            bound_target: target,
            secret: secret.expose().to_owned(),
        },
    ))
}

fn incoming(tx: &StoryTransaction<'_>, e: &SecretEntry) -> story_core::Result<Snapshot> {
    let (p, key) = provider::profile_metadata(tx, &e.profile_id).map_err(provider_error)?;
    let target = provider::incoming_bound_target(&p, &e.secret).map_err(provider_error)?;
    if p.id != e.profile_id || e.bound_target != target {
        return Err(MISMATCH);
    }
    Ok(Snapshot {
        profile: LinkSecretProfileV1 {
            profile_id: p.id,
            name: p.name,
            bound_target: target,
        },
        secret_ref: key,
    })
}

/// What this device held for a profile when it asked for keys. A key entered since is never replaced.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Held {
    profile_id: String,
    provider_kind: String,
    bound_target: Option<String>,
    secret_ref: Option<String>,
}
#[derive(Clone)]
pub(super) struct Asked {
    restore_generation: i64,
    profiles: Vec<Held>,
}
impl Asked {
    pub(super) fn ids(&self) -> Vec<String> {
        self.profiles.iter().map(|h| h.profile_id.clone()).collect()
    }
    pub(super) fn restored(restore_generation: i64, profiles: Vec<sync_core::backup::KeylessProfile>) -> Self {
        Self {
            restore_generation,
            profiles: profiles
                .into_iter()
                .map(|p| Held {
                    profile_id: p.profile_id,
                    provider_kind: p.provider_kind,
                    bound_target: p.bound_target,
                    secret_ref: None,
                })
                .collect(),
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }
}

fn held(tx: &StoryTransaction<'_>, id: &str) -> story_core::Result<Option<Held>> {
    use story_core::rusqlite::OptionalExtension;
    Ok(tx
        .query_row(
            "SELECT id,provider_kind,secret_bound_target,secret_ref FROM provider_profiles WHERE id=?",
            [id],
            |r| {
                Ok(Held {
                    profile_id: r.get(0)?,
                    provider_kind: r.get(1)?,
                    bound_target: r.get(2)?,
                    secret_ref: r.get(3)?,
                })
            },
        )
        .optional()?)
}

// set_secret writes a fresh UUID and retires the previous UUID. Delay
// retirement until SQLite commits, and discard staged keys on rollback.
struct Rotation {
    store: Arc<dyn SecretStore>,
    staged: Mutex<Vec<String>>,
    retired: Mutex<Vec<String>>,
}
impl SecretStore for Rotation {
    fn get(&self, key: &str) -> provider::Result<Option<provider::Secret>> {
        self.store.get(key)
    }
    fn set(&self, key: &str, value: Option<&str>) -> provider::Result<()> {
        if value.is_some() {
            guard(&self.staged).push(key.into());
            self.store.set(key, value)
        } else {
            guard(&self.retired).push(key.into());
            Ok(())
        }
    }
}
impl Drop for Rotation {
    fn drop(&mut self) {
        for id in guard(&self.staged).drain(..) {
            let _ = self.store.set(&id, None);
        }
    }
}

impl Session {
    pub(super) fn expire_pending(&self, time: i64) {
        let mut p = self.state();
        if p.pending.as_ref().is_some_and(|v| time >= v.expires) {
            p.pending = None;
        }
    }

    fn queue(&self, entries: Vec<Snapshot>, incoming: Option<Vec<SecretEntry>>, mut asked: Vec<String>) -> Result<SecretsGrantSummary> {
        self.expire_pending(now());
        asked.sort();
        asked.dedup();
        let mut p = self.state();
        if p.stage != Stage::Committed || *self.stop.borrow() {
            return Err(CONFLICT);
        }
        if let Some(v) = &p.pending {
            let same = incoming.is_none() && v.incoming.is_none() && v.asked == asked && !v.used.load(Ordering::Acquire);
            if !same {
                return Err(CONFLICT);
            }
            return Ok(SecretsGrantSummary {
                grant_id: v.id.clone(),
                session_id: self.id.to_string(),
            });
        }
        let id = Uuid::new_v4().to_string();
        let (stage, ttl) = if incoming.is_some() {
            (LinkSecretStageV1::AwaitingHostSecretsApproval, GRANT_MS)
        } else {
            (LinkSecretStageV1::AwaitingHostGrantApproval, REQUEST_MS)
        };
        p.pending = Some(Pending {
            id: id.clone(),
            entries,
            stage,
            expires: now() + ttl,
            used: AtomicBool::new(false),
            incoming,
            asked,
        });
        Ok(SecretsGrantSummary {
            grant_id: id,
            session_id: self.id.to_string(),
        })
    }
}

impl Transfers {
    /// Notes what the asked profiles hold now, before the request leaves this device.
    pub(super) async fn ask(&self, ids: Vec<String>) -> Result<Asked> {
        validate_ids(ids.iter().map(String::as_str))?;
        Ok(self
            .store
            .db
            .execute_read(move |tx| {
                let mut profiles = Vec::new();
                for id in &ids {
                    profiles.extend(held(tx, id)?);
                }
                if profiles.is_empty() {
                    return Err(MISMATCH);
                }
                Ok(Asked {
                    restore_generation: story_core::current_restore_generation(tx)?,
                    profiles,
                })
            })
            .await?)
    }

    pub(super) async fn apply(&self, s: &Arc<Session>, entries: Vec<SecretEntry>, expected: Option<Vec<Snapshot>>, asked: Option<Asked>) -> Result<()> {
        validate_ids(entries.iter().map(|e| e.profile_id.as_str()))?;
        let store = self.store.operation().await;
        let auth = store.auth.clone();
        let rotation = Rotation {
            store: store.secrets.clone(),
            staged: Default::default(),
            retired: Default::default(),
        };
        let session = s.clone();
        store
            .db
            .execute_control_write_with_post_commit(
                move |tx| {
                    if !matches!(session.state().stage, Stage::Committed | Stage::Finalizing) || *session.stop.borrow() {
                        return Err(MISMATCH);
                    }
                    if let Some(asked) = &asked {
                        if story_core::current_restore_generation(tx)? != asked.restore_generation {
                            return Err(story_core::RESTORE_GENERATION_MISMATCH);
                        }
                    }
                    let mut kept = Vec::new();
                    for (i, e) in entries.iter().enumerate() {
                        if let Some(asked) = &asked {
                            let was = asked.profiles.iter().find(|h| h.profile_id == e.profile_id).ok_or(MISMATCH)?;
                            if held(tx, &e.profile_id)?.as_ref() != Some(was) {
                                continue;
                            }
                        }
                        let local = incoming(tx, e)?;
                        if expected.as_ref().is_some_and(|list| {
                            list.get(i)
                                .is_none_or(|old| old.secret_ref != local.secret_ref || old.profile.name != local.profile.name)
                        }) {
                            return Err(MISMATCH);
                        }
                        kept.push(e);
                    }
                    for e in kept {
                        provider::set_secret(tx, &rotation, &e.profile_id, Some(&e.secret)).map_err(provider_error)?;
                    }
                    Ok(rotation)
                },
                move |rotation| {
                    guard(&rotation.staged).clear();
                    for key in guard(&rotation.retired).drain(..) {
                        auth.clear(&key);
                        let _ = rotation.store.set(&key, None);
                    }
                },
            )
            .await?;
        Ok(())
    }

    pub(super) async fn export_keys(&self, ids: Vec<String>) -> Result<Vec<SecretEntry>> {
        validate_ids(ids.iter().map(String::as_str))?;
        let store = self.store.operation().await;
        Ok(store
            .db
            .execute_read(move |tx| {
                ids.into_iter()
                    .map(|id| outgoing(tx, store.secrets.as_ref(), &id, None).map(|pair| pair.1))
                    .collect()
            })
            .await?)
    }

    pub(super) async fn request(&self, peer: &PeerRecord, req: SecretsRequestBody) -> Result<SecretsGrantSummary> {
        let s = self.owned(peer, &req.session_id, Direction::DownloadToClient)?;
        if s.state().stage != Stage::Committed {
            return Err(CONFLICT);
        }
        validate_ids(req.profile_ids.iter().map(String::as_str))?;
        let asked = req.profile_ids.clone();
        let store = self.store.operation().await;
        let entries = store
            .db
            .execute_read(move |tx| {
                let mut list = Vec::new();
                for id in req.profile_ids {
                    match provider::profile_metadata(tx, &id) {
                        Ok((p, _)) if p.has_secret => list.push(outgoing(tx, store.secrets.as_ref(), &id, None)?.0),
                        Ok(_) | Err(provider::ProviderError::ProfileNotFound) => {}
                        Err(e) => return Err(provider_error(e)),
                    }
                }
                if list.is_empty() {
                    return Err(MISMATCH);
                }
                Ok(list)
            })
            .await?;
        s.queue(entries, None, asked)
    }

    pub(super) async fn upload_keys(&self, peer: &PeerRecord, body: SecretsUploadBody) -> Result<SecretsGrantSummary> {
        let s = self.owned(peer, &body.session_id, Direction::UploadToHost)?;
        if s.state().stage != Stage::Committed {
            return Err(CONFLICT);
        }
        validate_ids(body.entries.iter().map(|e| e.profile_id.as_str()))?;
        let store = self.store.operation().await;
        let (list, entries) = store
            .db
            .execute_read(move |tx| {
                let list = body.entries.iter().map(|e| incoming(tx, e)).collect::<story_core::Result<Vec<_>>>()?;
                Ok((list, body.entries))
            })
            .await?;
        s.queue(list, Some(entries), Vec::new())
    }

    fn grant(&self, id: &str) -> Result<Arc<Session>> {
        guard(&self.sessions)
            .values()
            .find(|s| s.local_host && s.expires > now() && s.state().pending.as_ref().is_some_and(|v| v.id == id))
            .cloned()
            .ok_or(Error::Http(404))
    }

    pub(crate) async fn decide_keys(&self, id: &str, upload: bool, approve: bool) -> Result<()> {
        let s = self.grant(id)?;
        let (entries, snapshot) = {
            let mut p = s.state();
            let v = p
                .pending
                .as_mut()
                .filter(|v| v.id == id && v.expires > now() && v.incoming.is_some() == upload && v.stage != LinkSecretStageV1::Granted)
                .ok_or(CONFLICT)?;
            if !approve {
                p.pending = None;
                return Ok(());
            }
            if !upload {
                v.stage = LinkSecretStageV1::Granted;
                v.expires = now() + GRANT_MS;
                return Ok(());
            }
            let v = p.pending.take().ok_or(CONFLICT)?;
            (v.incoming.ok_or(CONFLICT)?, v.entries)
        };
        self.apply(&s, entries, Some(snapshot), None).await
    }

    pub(super) async fn claim(&self, peer: &PeerRecord, req: SecretsClaimBody) -> Result<SecretsClaimResponse> {
        let s = self.grant(&req.grant_id)?;
        if peer.peer_id != s.peer_id || *s.stop.borrow() {
            return Err(Error::Http(403));
        }
        let grant = {
            let mut p = s.state();
            let v = p
                .pending
                .as_ref()
                .filter(|v| v.id == req.grant_id && v.expires > now() && v.incoming.is_none())
                .ok_or(Error::Http(403))?;
            if v.stage != LinkSecretStageV1::Granted {
                return Err(CONFLICT);
            }
            v.used
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .map_err(|_| Error::Http(403))?;
            p.pending.take().ok_or(CONFLICT)?
        };
        let store = self.store.operation().await;
        let entries = store
            .db
            .execute_read(move |tx| {
                grant
                    .entries
                    .iter()
                    .map(|e| outgoing(tx, store.secrets.as_ref(), &e.profile.profile_id, Some(e)).map(|v| v.1))
                    .collect()
            })
            .await
            .map_err(|_| Error::Http(403))?;
        if *s.stop.borrow() || now() >= grant.expires {
            return Err(Error::Http(403));
        }
        Ok(SecretsClaimResponse { entries })
    }
}
