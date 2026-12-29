//! Host LAN sync mailbox HTTP API (`/link/v1/sync/*`) and client `LanPeerTarget`.
//!
//! Host endpoints strictly delegate to `sync_core::target::FolderTarget` on a
//! blocking worker, preserving exact path confinement, object size limits, and
//! atomic non-replacing `put_bytes_if_absent` publish semantics.
use super::*;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Extension, Json, Router,
};
use link_core::{
    identity::decode_spki_hex,
    policy::check_transfer_access,
    protocol::{LanSyncEntry, LanSyncInfoResponse, LanSyncListResponse, LanSyncPutResponse},
};
use reqwest::Client;
use story_core::StoryCoreError::{self, Domain};
use sync_core::target::{FolderTarget, RemoteEntry, SyncTarget, MAX_OBJECT_BYTES};

const REMOTE_ERR: StoryCoreError = Domain("SYNC_REMOTE_ERROR");
const NOT_FOUND_ERR: StoryCoreError = Domain("SYNC_TARGET_NOT_FOUND");
const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const OBJECT_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) struct LanMailbox {
    pub(super) path: PathBuf,
    pub(super) target: Arc<FolderTarget>,
    write_lock: Arc<Mutex<()>>,
}

impl LanMailbox {
    pub(super) fn prepare(base_dir: &Path, data_dir: &Path) -> Result<Self> {
        let root = base_dir.join("device_link").join("sync_mailbox");
        fs::create_dir_all(&root)?;
        let canonical = fs::canonicalize(&root)?;
        let target = FolderTarget::open(data_dir, &canonical).map_err(|_| Error::Local("LINK_MAILBOX_UNSAFE"))?;
        Ok(Self {
            path: canonical,
            target: Arc::new(target),
            write_lock: Arc::new(Mutex::new(())),
        })
    }
}

pub(super) fn routes() -> Router<SharedHost> {
    Router::new()
        .route("/info", get(info))
        .route("/list", get(list))
        .route("/object", get(get_object).put(put_object).delete(delete_object))
        .layer(DefaultBodyLimit::max(MAX_OBJECT_BYTES))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListQuery {
    prefix: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ObjectQuery {
    name: String,
}

fn map_store_err(err: StoryCoreError) -> Error {
    match err {
        StoryCoreError::Io(ref io_err) if io_err.kind() == io::ErrorKind::NotFound => Error::Http(404),
        ref e if e.code() == "SYNC_TARGET_NOT_FOUND" => Error::Http(404),
        ref e if matches!(e.code(), "SYNC_UNSAFE_PATH" | "SYNC_BUNDLE_INVALID" | "VALIDATION_ERROR") => Error::Http(400),
        _ => Error::Http(500),
    }
}

async fn info(State(shared): State<SharedHost>) -> Result<Json<LanSyncInfoResponse>> {
    let host = lock_host(&shared)?;
    let host_spki_sha256 = identity::encode_spki_hex(&host.spki);
    let mailbox_id = host.state.mailbox_id.clone();
    let target_key = sync_core::config::lan_peer_key(&host_spki_sha256, &mailbox_id);
    Ok(Json(LanSyncInfoResponse {
        mailbox_id,
        host_spki_sha256,
        target_key,
    }))
}

async fn list(Extension(mailbox): Extension<Arc<LanMailbox>>, Query(q): Query<ListQuery>) -> Result<Json<LanSyncListResponse>> {
    sync_core::target::validate_prefix(&q.prefix).map_err(map_store_err)?;
    let target = mailbox.target.clone();
    let prefix = q.prefix;
    let entries = tokio::task::spawn_blocking(move || target.list_blocking(&prefix))
        .await
        .map_err(|_| Error::Http(500))?
        .map_err(map_store_err)?;
    Ok(Json(LanSyncListResponse {
        entries: entries
            .into_iter()
            .map(|e| LanSyncEntry {
                name: e.name,
                size: e.size,
                version_tag: e.version_tag,
            })
            .collect(),
    }))
}

async fn get_object(Extension(mailbox): Extension<Arc<LanMailbox>>, Query(q): Query<ObjectQuery>) -> Result<Response> {
    let cap = sync_core::target::limit(&q.name).map_err(map_store_err)?;
    let target = mailbox.target.clone();
    let name = q.name;
    let bytes = tokio::task::spawn_blocking(move || target.get_bytes_blocking(&name, cap))
        .await
        .map_err(|_| Error::Http(500))?
        .map_err(map_store_err)?;
    let tag = sync_core::sha(&bytes);
    let etag = HeaderValue::from_str(&format!("\"{tag}\"")).map_err(|_| Error::Http(500))?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
            (header::ETAG, etag),
        ],
        bytes,
    )
        .into_response())
}

/// What a paired app may change in the shared mailbox: the sync metadata only once, its own
/// device manifest only, and shared pieces only by adding them. Clearing is the host's.
enum Object {
    Meta,
    Device,
    Shared,
}
fn object(name: &str) -> Object {
    if name == sync_core::target::META {
        Object::Meta
    } else if name.starts_with("devices/") && name.ends_with(".scsync") {
        Object::Device
    } else {
        Object::Shared
    }
}

/// Device IDs name files, and Windows folders ignore letter case while Android's do not, so a
/// manifest is only ever named in lower case: its file and its owner are then one and the same.
/// A peer only ever takes a manifest nobody holds that is not there yet, and only by writing it.
async fn claim_device(shared: &SharedHost, mailbox: &LanMailbox, peer: &str, name: &str, writing: bool) -> Result<()> {
    let device = name
        .strip_prefix("devices/")
        .and_then(|n| n.strip_suffix(".scsync"))
        .filter(|id| !id.bytes().any(|b| b.is_ascii_uppercase()))
        .ok_or(Error::Http(403))?
        .to_owned();
    let target = mailbox.target.clone();
    let probe = name.to_owned();
    let present = tokio::task::spawn_blocking(move || target.has_device_blocking(&probe))
        .await
        .map_err(|_| Error::Http(500))?
        .map_err(map_store_err)?;
    let db = lock_host(shared)?.db.clone();
    let own = match db {
        Some(db) => db
            .execute_read(|tx| Ok(sync_core::config::Config::load(tx).ok().map(|c| c.device_id)))
            .await
            .map_err(|_| Error::Http(500))?,
        None => None,
    };
    if own.is_some_and(|own| own.eq_ignore_ascii_case(&device)) {
        return Err(Error::Http(403));
    }
    let mut host = lock_host(shared)?;
    let live: std::collections::HashSet<String> = host.state.peers.iter().map(|p| p.peer_id.clone()).collect();
    let owners: std::collections::BTreeSet<&String> = host
        .state
        .sync_devices
        .iter()
        .filter(|(id, owner)| id.eq_ignore_ascii_case(&device) && live.contains(*owner))
        .map(|(_, owner)| owner)
        .collect();
    match owners.into_iter().collect::<Vec<_>>()[..] {
        [owner] if owner == peer => return Ok(()),
        [_, ..] => return Err(Error::Http(403)),
        [] if !writing || present => return Err(Error::Http(403)),
        [] => {}
    }
    if host.state.sync_devices.values().any(|owner| owner == peer) {
        return Err(Error::Http(403));
    }
    let before = host.state.sync_devices.clone();
    host.state
        .sync_devices
        .retain(|id, owner| live.contains(owner) && !id.eq_ignore_ascii_case(&device));
    host.state.sync_devices.insert(device, peer.to_owned());
    if let Err(e) = save(&host.dir, STATE_FILE, &host.state) {
        host.state.sync_devices = before;
        return Err(e);
    }
    Ok(())
}

async fn put_object(
    State(shared): State<SharedHost>,
    Extension(peer): Extension<PeerRecord>,
    Extension(mailbox): Extension<Arc<LanMailbox>>,
    Query(q): Query<ObjectQuery>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response> {
    let cap = sync_core::target::limit(&q.name).map_err(map_store_err)?;
    if body.len() > cap {
        return Err(Error::Http(413));
    }
    let if_none_match = match headers.get(header::IF_NONE_MATCH) {
        None => false,
        Some(_) if server::single(&headers, "if-none-match") == Some("*") => true,
        Some(_) => return Err(Error::Http(400)),
    };
    let shared_piece = match object(&q.name) {
        Object::Meta if !if_none_match => return Err(Error::Http(403)),
        Object::Meta => false,
        Object::Device => {
            claim_device(&shared, &mailbox, &peer.peer_id, &q.name, true).await?;
            false
        }
        Object::Shared => !if_none_match,
    };
    if shared_piece {
        return add_shared(&mailbox, q.name, body.to_vec()).await;
    }
    let target = mailbox.target.clone();
    let write_lock = mailbox.write_lock.clone();
    let name = q.name;
    let data = body.to_vec();
    if if_none_match {
        let published = tokio::task::spawn_blocking(move || {
            let _guard = write_lock.lock().unwrap_or_else(|e| e.into_inner());
            target.put_bytes_if_absent_blocking(&name, &data)
        })
        .await
        .map_err(|_| Error::Http(500))?
        .map_err(map_store_err)?;
        match published {
            Some(version_tag) => Ok(Json(LanSyncPutResponse { version_tag }).into_response()),
            None => Ok(StatusCode::CONFLICT.into_response()),
        }
    } else {
        let version_tag = tokio::task::spawn_blocking(move || {
            let _guard = write_lock.lock().unwrap_or_else(|e| e.into_inner());
            target.put_bytes_blocking(&name, &data)
        })
        .await
        .map_err(|_| Error::Http(500))?
        .map_err(map_store_err)?;
        Ok(Json(LanSyncPutResponse { version_tag }).into_response())
    }
}

/// Shared pieces are named by what they hold. One already there is kept, never replaced by other bytes.
async fn add_shared(mailbox: &LanMailbox, name: String, data: Vec<u8>) -> Result<Response> {
    let target = mailbox.target.clone();
    let write_lock = mailbox.write_lock.clone();
    let tag = tokio::task::spawn_blocking(move || {
        let _guard = write_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tag) = target.put_bytes_if_absent_blocking(&name, &data)? {
            return Ok(Some(tag));
        }
        if target.get_bytes_blocking(&name, data.len().saturating_add(1))? != data {
            return Ok(None);
        }
        Ok(target.list_blocking(&name)?.into_iter().next().map(|e| e.version_tag))
    })
    .await
    .map_err(|_| Error::Http(500))?
    .map_err(map_store_err)?;
    match tag {
        Some(version_tag) => Ok(Json(LanSyncPutResponse { version_tag }).into_response()),
        None => Ok(StatusCode::CONFLICT.into_response()),
    }
}

async fn delete_object(
    State(shared): State<SharedHost>,
    Extension(peer): Extension<PeerRecord>,
    Extension(mailbox): Extension<Arc<LanMailbox>>,
    Query(q): Query<ObjectQuery>,
) -> Result<StatusCode> {
    sync_core::target::limit(&q.name).map_err(map_store_err)?;
    match object(&q.name) {
        Object::Device => claim_device(&shared, &mailbox, &peer.peer_id, &q.name, false).await?,
        Object::Meta | Object::Shared => return Err(Error::Http(403)),
    }
    let target = mailbox.target.clone();
    let write_lock = mailbox.write_lock.clone();
    let name = q.name;
    tokio::task::spawn_blocking(move || {
        let _guard = write_lock.lock().unwrap_or_else(|e| e.into_inner());
        target.delete_blocking(&name)
    })
    .await
    .map_err(|_| Error::Http(500))?
    .map_err(map_store_err)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Client `SyncTarget` communicating with a paired host's `/link/v1/sync/*` endpoints
/// over SPKI-pinned TLS 1.3 (`retry::never()`, `https_only`, no redirects, no proxy).
pub(crate) struct LanPeerTarget {
    client: Client,
    addresses: Vec<IpAddr>,
    port: u16,
    token: String,
    target_key: String,
    preferred: Mutex<Option<IpAddr>>,
}

impl LanPeerTarget {
    fn candidate_ips(&self) -> Vec<IpAddr> {
        let pref = self.preferred.lock().ok().and_then(|g| *g);
        let mut ips = self.addresses.clone();
        if let Some(ip) = pref {
            ips.sort_by_key(|a| *a != ip);
        }
        ips
    }

    fn note_connected(&self, ip: IpAddr) {
        if let Ok(mut pref) = self.preferred.lock() {
            *pref = Some(ip);
        }
    }

    async fn send(&self, timeout_dur: Duration, build: impl Fn(&Client, String) -> reqwest::RequestBuilder) -> sync_core::Result<reqwest::Response> {
        let ips = self.candidate_ips();
        if self.port == 0 || ips.is_empty() {
            return Err(REMOTE_ERR);
        }
        for ip in ips {
            let base = format!("https://{}/link/v1/sync", SocketAddr::new(ip, self.port));
            let resp = match build(&self.client, base).bearer_auth(&self.token).timeout(timeout_dur).send().await {
                Ok(r) => r,
                Err(e) if e.is_connect() => continue,
                Err(_) => return Err(REMOTE_ERR),
            };
            self.note_connected(ip);
            return Ok(resp);
        }
        Err(REMOTE_ERR)
    }
}

#[async_trait::async_trait]
impl SyncTarget for LanPeerTarget {
    fn kind(&self) -> &'static str {
        "lan_peer"
    }

    fn target_key(&self) -> String {
        self.target_key.clone()
    }

    async fn list(&self, prefix: &str) -> sync_core::Result<Vec<RemoteEntry>> {
        sync_core::target::validate_prefix(prefix)?;
        let resp = self
            .send(LIST_TIMEOUT, |c, base| c.get(format!("{base}/list")).query(&[("prefix", prefix)]))
            .await?;
        if !resp.status().is_success() {
            return Err(REMOTE_ERR);
        }
        let body: LanSyncListResponse = resp.json().await.map_err(|_| REMOTE_ERR)?;
        Ok(body
            .entries
            .into_iter()
            .map(|e| RemoteEntry {
                name: e.name,
                size: e.size,
                version_tag: e.version_tag,
                created_time: None,
                remote_id: None,
            })
            .collect())
    }

    async fn get_bytes(&self, name: &str, max_bytes: usize) -> sync_core::Result<Vec<u8>> {
        let cap = sync_core::target::limit(name)?.min(max_bytes);
        let mut resp = self
            .send(OBJECT_TIMEOUT, |c, base| c.get(format!("{base}/object")).query(&[("name", name)]))
            .await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(NOT_FOUND_ERR);
        }
        if !resp.status().is_success() {
            return Err(REMOTE_ERR);
        }
        let etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().trim_matches('"').to_owned());
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| REMOTE_ERR)? {
            if bytes.len().saturating_add(chunk.len()) > cap {
                return Err(sync_core::invalid());
            }
            bytes.extend_from_slice(&chunk);
        }
        if let Some(expected) = etag {
            if sync_core::sha(&bytes) != expected {
                return Err(REMOTE_ERR);
            }
        }
        Ok(bytes)
    }

    async fn put_bytes(&self, name: &str, data: &[u8]) -> sync_core::Result<String> {
        if data.len() > sync_core::target::limit(name)? {
            return Err(sync_core::invalid());
        }
        let payload = Bytes::copy_from_slice(data);
        let resp = self
            .send(OBJECT_TIMEOUT, |c, base| {
                c.put(format!("{base}/object"))
                    .query(&[("name", name)])
                    .header("content-type", "application/octet-stream")
                    .body(payload.clone())
            })
            .await?;
        if !resp.status().is_success() {
            return Err(REMOTE_ERR);
        }
        let out: LanSyncPutResponse = resp.json().await.map_err(|_| REMOTE_ERR)?;
        Ok(out.version_tag)
    }

    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> sync_core::Result<Option<String>> {
        if data.len() > sync_core::target::limit(name)? {
            return Err(sync_core::invalid());
        }
        let payload = Bytes::copy_from_slice(data);
        let resp = self
            .send(OBJECT_TIMEOUT, |c, base| {
                c.put(format!("{base}/object"))
                    .query(&[("name", name)])
                    .header("content-type", "application/octet-stream")
                    .header("if-none-match", "*")
                    .body(payload.clone())
            })
            .await?;
        if resp.status() == reqwest::StatusCode::CONFLICT {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(REMOTE_ERR);
        }
        let out: LanSyncPutResponse = resp.json().await.map_err(|_| REMOTE_ERR)?;
        Ok(Some(out.version_tag))
    }

    async fn delete(&self, name: &str) -> sync_core::Result<()> {
        sync_core::target::limit(name)?;
        if name.starts_with("pieces/") || name.starts_with("blobs/") {
            return Ok(());
        }
        let resp = self
            .send(LIST_TIMEOUT, |c, base| c.delete(format!("{base}/object")).query(&[("name", name)]))
            .await?;
        if resp.status().is_success() || resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(());
        }
        Err(REMOTE_ERR)
    }
}

impl DeviceLinkManager {
    pub(crate) fn init_mailbox(&self, base_dir: &Path, data_dir: &Path) -> Result<()> {
        if self.mailbox.get().is_some() {
            return Ok(());
        }
        let mailbox = Arc::new(LanMailbox::prepare(base_dir, data_dir)?);
        let _ = self.mailbox.set(mailbox);
        Ok(())
    }

    pub(crate) async fn host_mailbox_info(&self) -> Result<LinkHostMailboxV1> {
        let mailbox = self.mailbox.get().ok_or(Error::Local("LINK_MAILBOX_UNAVAILABLE"))?;
        let control = self.control().await?;
        let mailbox_id = if control.running.is_some() {
            control.host()?.state.mailbox_id.clone()
        } else {
            let state = self.load_or_persist_host_state()?;
            state.mailbox_id
        };
        let mailbox_path = mailbox.path.to_str().ok_or(Error::Local("LINK_MAILBOX_UNAVAILABLE"))?.to_owned();
        Ok(LinkHostMailboxV1 { mailbox_path, mailbox_id })
    }

    pub(crate) async fn lan_sync_info(&self, host_id: &str) -> Result<LinkLanSyncInfoV1> {
        let (host, token) = self.credentials(host_id).await?;
        if !check_transfer_access(host.role, PeerKind::App) {
            return Err(Error::Local("LINK_FORBIDDEN"));
        }
        let ips = network::addresses(&strings(&host.addresses))?;
        let client = client::pinned(decode_spki_hex(&host.spki_sha256_hex)?)?;
        let (_, info): (_, LanSyncInfoResponse) = client::request(&ips, host.port, |url| client.get(format!("{url}/sync/info")).bearer_auth(&token)).await?;
        let expected_key = sync_core::config::lan_peer_key(&host.spki_sha256_hex, &info.mailbox_id);
        if info.host_spki_sha256 != host.spki_sha256_hex || info.target_key != expected_key || info.mailbox_id.trim().is_empty() {
            return Err(Error::Local("LINK_INVALID_RESPONSE"));
        }
        Ok(LinkLanSyncInfoV1 {
            mailbox_id: info.mailbox_id,
            host_spki_sha256: info.host_spki_sha256,
            target_key: info.target_key,
        })
    }

    /// The key is worked out again from the pinned host and the mailbox it serves now.
    pub(crate) async fn lan_peer_target(&self, host_id: &str, target_key: &str) -> Result<LanPeerTarget> {
        let live = self.lan_sync_info(host_id).await?;
        let (host, token) = self.credentials(host_id).await?;
        if !check_transfer_access(host.role, PeerKind::App) {
            return Err(Error::Local("LINK_FORBIDDEN"));
        }
        if sync_core::config::lan_peer_key(&host.spki_sha256_hex, &live.mailbox_id) != target_key {
            return Err(Error::Local("SYNC_CONFIG_CHANGED"));
        }
        let ips = network::addresses(&strings(&host.addresses))?;
        let client = client::pinned(decode_spki_hex(&host.spki_sha256_hex)?)?;
        Ok(LanPeerTarget {
            client,
            addresses: ips,
            port: host.port,
            token,
            target_key: target_key.to_owned(),
            preferred: Mutex::new(None),
        })
    }
}
