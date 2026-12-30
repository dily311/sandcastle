mod client;
mod files;
#[cfg(test)]
mod lan_sync_tests;
pub(crate) mod lan_target;
mod mdns;
mod network;
#[cfg(test)]
mod remote_tests;
pub(crate) mod rpc;
mod server;
mod stream;
#[cfg(test)]
mod tests;
pub(crate) mod transfer;
mod web;

use std::{
    collections::HashMap,
    fs, io,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use link_core::{
    error::LinkError,
    identity::{self, LinkSecretStore},
    pairing::{MintedBrowserPeer, PairingManager},
    protocol::{LinkRole, PeerKind, PeerRecord, QrAppPayload},
};
use provider_core::SecretStore;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tokio::{net::TcpListener, sync::watch, task::JoinHandle};
use uuid::Uuid;

use crate::ipc::{link_contract::*, IpcErrorV1};
use network::{is_windows_public_network, list_local_interfaces};

pub(crate) const STATE_FILE: &str = "device_link_state.json";
pub(crate) const CLIENTS_FILE: &str = "device_link_clients.json";

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Core(#[from] LinkError),
    #[error("Device Link storage unavailable")]
    Storage(#[from] io::Error),
    #[error("Device Link HTTP {0}")]
    Http(u16),
    #[error("{0}")]
    Local(&'static str),
}

impl From<Error> for IpcErrorV1 {
    fn from(err: Error) -> Self {
        let code = match &err {
            Error::Core(e) => e.error_code(),
            Error::Storage(_) => "LINK_STORAGE_ERROR",
            Error::Http(401) => "LINK_UNAUTHORIZED",
            Error::Http(_) => "LINK_HTTP_ERROR",
            Error::Local(code) => code,
        };
        Self {
            code: code.into(),
            message: err.to_string(),
            retryable: false,
        }
    }
}

struct SecretStoreAdapter(Arc<dyn SecretStore>);

impl LinkSecretStore for SecretStoreAdapter {
    fn get(&self, key: &str) -> link_core::error::Result<Option<String>> {
        self.0
            .get(&identity::validate_uuid_key(key)?)
            .map(|v| v.map(|s| s.expose().to_owned()))
            .map_err(|_| LinkError::SecretStore("read failed".into()))
    }

    fn set(&self, key: &str, value: Option<&str>) -> link_core::error::Result<()> {
        self.0
            .set(&identity::validate_uuid_key(key)?, value)
            .map_err(|_| LinkError::SecretStore("write failed".into()))
    }
}

fn new_mailbox_id() -> String {
    Uuid::new_v4().to_string()
}

#[derive(Serialize, Deserialize, Clone)]
struct HostState {
    tls_key_secret_ref: String,
    #[serde(default = "new_mailbox_id")]
    mailbox_id: String,
    host_name: String,
    fixed_port: u16,
    fixed_view_port: u16,
    default_role: LinkRole,
    peers: Vec<PeerRecord>,
    last_bind_addrs: Vec<IpAddr>,
    /// The one sync device each paired app writes its manifest as, by device id.
    #[serde(default)]
    sync_devices: std::collections::BTreeMap<String, String>,
}

impl Default for HostState {
    fn default() -> Self {
        Self {
            tls_key_secret_ref: Uuid::new_v4().to_string(),
            mailbox_id: new_mailbox_id(),
            host_name: "Sandcastle".into(),
            fixed_port: 37912,
            fixed_view_port: 37913,
            default_role: LinkRole::Chat,
            peers: Vec::new(),
            last_bind_addrs: Vec::new(),
            sync_devices: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Clients {
    hosts: Vec<SavedRemoteHost>,
}

#[derive(Serialize, Deserialize, Clone)]
struct SavedRemoteHost {
    host_id: String,
    host_name: String,
    addresses: Vec<IpAddr>,
    port: u16,
    spki_sha256_hex: String,
    role: LinkRole,
    token_secret_ref: String,
    paired_at_ms: i64,
    last_connected_ms: i64,
}

impl From<SavedRemoteHost> for LinkRemoteHostV1 {
    fn from(host: SavedRemoteHost) -> Self {
        Self {
            host_id: host.host_id,
            host_name: host.host_name,
            addresses: strings(&host.addresses),
            port: host.port,
            spki_sha256_hex: host.spki_sha256_hex,
            role: host.role.into(),
            paired_at_ms: host.paired_at_ms.to_string(),
            last_connected_ms: host.last_connected_ms.to_string(),
        }
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn strings(ips: &[IpAddr]) -> Vec<String> {
    ips.iter().map(ToString::to_string).collect()
}

fn read<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> Result<T> {
    match fs::read(dir.join(name)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).map_err(io::Error::other)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

fn save(dir: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    let tmp = dir.join(format!("{name}.tmp"));
    let file = fs::File::create(&tmp)?;
    serde_json::to_writer(&file, value).map_err(io::Error::other)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, dir.join(name))?;
    Ok(())
}

struct BrowserPoll {
    id: String,
    secret_hash: String,
    expires: i64,
    decision: Decision,
}

enum Decision {
    Pending,
    Approved(MintedBrowserPeer),
    Rejected,
}

struct PeerSessionData {
    id: String,
    role: LinkRole,
    kind: PeerKind,
    files: Arc<files::Files>,
    progress: tokio::sync::broadcast::Sender<crate::ipc::ArchiveProgressV1>,
    limit: tokio::sync::Semaphore,
}
impl PeerSessionData {
    fn new(peer: &PeerRecord, staging: &Path) -> Arc<Self> {
        Arc::new(Self {
            id: peer.peer_id.clone(),
            role: link_core::policy::effective_role(peer.role, peer.kind),
            kind: peer.kind,
            files: Arc::new(files::Files::new(staging, &peer.peer_id)),
            progress: tokio::sync::broadcast::channel(128).0,
            limit: tokio::sync::Semaphore::new(8),
        })
    }
}
struct PeerSession {
    data: Arc<PeerSessionData>,
    cancel: watch::Sender<()>,
    csrf: Option<String>,
}

struct Host {
    app: Option<tauri::AppHandle>,
    staging: PathBuf,
    pages: web::Pages,
    db: Option<story_core::StoryDbActor>,
    events: stream::Events,
    transfers: Option<Arc<transfer::Transfers>>,
    mailbox: Option<Arc<lan_target::LanMailbox>>,
    dir: PathBuf,
    state: HostState,
    spki: [u8; 32],
    pairing: PairingManager,
    poll: Option<BrowserPoll>,
    sessions: HashMap<String, PeerSession>,
    stopped: bool,
}

impl Host {
    fn insert_peer(&mut self, peer: PeerRecord) -> Result<()> {
        self.state.peers.push(peer);
        if let Err(e) = save(&self.dir, STATE_FILE, &self.state) {
            self.state.peers.pop();
            return Err(e);
        }
        Ok(())
    }

    fn forget_peer(&mut self, id: &str) -> Result<()> {
        self.sessions.remove(id);
        self.pages.retain(|_, p| p.peer != id);
        if let Some(t) = &self.transfers {
            t.cancel_peer(true, Some(id));
        }
        self.state.peers.retain(|p| p.peer_id != id);
        self.state.sync_devices.retain(|_, owner| owner != id);
        save(&self.dir, STATE_FILE, &self.state)
    }

    fn cancel_pairing(&mut self) {
        self.pairing = PairingManager::new();
        self.poll = None;
    }
}

type SharedHost = Arc<Mutex<Host>>;

fn lock_host(host: &SharedHost) -> Result<std::sync::MutexGuard<'_, Host>> {
    let guard = host.lock().map_err(|_| Error::Local("LINK_HOST_UNAVAILABLE"))?;
    if guard.stopped {
        return Err(Error::Local("LINK_HOST_OFF"));
    }
    Ok(guard)
}

struct Running {
    host: SharedHost,
    shutdown: watch::Sender<()>,
    tasks: Vec<JoinHandle<()>>,
}

impl Running {
    fn signal_stop(&self) {
        if let Ok(mut host) = lock_host(&self.host) {
            host.stopped = true;
            if let Some(t) = &host.transfers {
                t.cancel_peer(true, None);
            }
            host.cancel_pairing();
            host.sessions.clear();
            host.pages.clear();
            host.app = None;
        }
        self.shutdown.send_replace(());
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

#[derive(Default)]
struct Control {
    remote: Option<client::RemoteStream>,
    running: Option<Running>,
    closed: bool,
}

impl Control {
    fn host(&self) -> Result<std::sync::MutexGuard<'_, Host>> {
        lock_host(&self.running.as_ref().ok_or(Error::Local("LINK_HOST_OFF"))?.host)
    }

    async fn stop(&mut self) {
        if let Some(mut running) = self.running.take() {
            running.signal_stop();
            let _ = tokio::time::timeout(Duration::from_secs(2), async {
                for task in running.tasks.drain(..) {
                    let _ = task.await;
                }
            })
            .await;
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DeviceLinkResetError {
    #[error("EPUB_WRITE_IN_PROGRESS")]
    EpubWriteInProgress,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// The manager owns the listeners. Router clones only hold the current host generation.
/// Serialize start/stop and local file changes, never hold this lock across client HTTP.
pub(crate) struct DeviceLinkManager {
    settings: Arc<crate::app_settings::AppSettingsService>,
    events: stream::Events,
    task_feed: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<crate::ipc::TaskEventV1>>,
    session_addresses: std::sync::Mutex<HashMap<String, IpAddr>>,
    db: std::sync::OnceLock<story_core::StoryDbActor>,
    transfers: std::sync::OnceLock<Arc<transfer::Transfers>>,
    mailbox: std::sync::OnceLock<Arc<lan_target::LanMailbox>>,
    dir: PathBuf,
    secrets: SecretStoreAdapter,
    control: tokio::sync::Mutex<Control>,
}

impl DeviceLinkManager {
    #[cfg(test)]
    pub(crate) fn new(dir: &Path, secrets: Arc<dyn SecretStore>) -> Self {
        Self::with_settings(dir, secrets, Arc::new(crate::app_settings::AppSettingsService::open(dir)))
    }
    pub(crate) fn with_settings(dir: &Path, secrets: Arc<dyn SecretStore>, settings: Arc<crate::app_settings::AppSettingsService>) -> Self {
        Self {
            settings,
            dir: dir.into(),
            events: tokio::sync::broadcast::channel(256).0,
            task_feed: Default::default(),
            session_addresses: Default::default(),
            db: Default::default(),
            transfers: Default::default(),
            mailbox: Default::default(),
            secrets: SecretStoreAdapter(secrets),
            control: Default::default(),
        }
    }

    fn load_or_persist_host_state(&self) -> Result<HostState> {
        let path = self.dir.join(STATE_FILE);
        let needs_persist = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes)
                .ok()
                .and_then(|v| v.get("mailbox_id").and_then(serde_json::Value::as_str).map(str::to_owned))
                .is_none_or(|s| s.trim().is_empty()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => true,
            Err(e) => return Err(e.into()),
        };
        let mut state: HostState = read(&self.dir, STATE_FILE)?;
        if state.mailbox_id.trim().is_empty() {
            state.mailbox_id = new_mailbox_id();
        }
        if needs_persist {
            save(&self.dir, STATE_FILE, &state)?;
        }
        Ok(state)
    }

    pub(crate) async fn discover_lan(&self) -> Vec<LinkDiscoveredHostV1> {
        mdns::discover_lan_hosts(Duration::from_millis(1200)).await
    }

    async fn control(&self) -> Result<tokio::sync::MutexGuard<'_, Control>> {
        let guard = self.control.lock().await;
        if guard.closed {
            return Err(Error::Local("LINK_SHUTTING_DOWN"));
        }
        Ok(guard)
    }

    pub(crate) async fn stop(&self) {
        self.control.lock().await.stop().await;
    }

    pub(crate) async fn shutdown(&self) {
        let mut control = self.control.lock().await;
        control.remote.take();
        control.closed = true;
        if let Some(t) = self.transfers.get() {
            t.cancel_peer(false, None);
        }
        control.stop().await;
    }

    pub(crate) async fn request_reset(&self) -> std::result::Result<(), DeviceLinkResetError> {
        let _reset_guard = self
            .settings
            .epub_settings_gate
            .try_write()
            .map_err(|_| DeviceLinkResetError::EpubWriteInProgress)?;
        let gate = &self.settings.android_write_gate;
        if gate.is_active() || gate.has_active_export() {
            return Err(DeviceLinkResetError::EpubWriteInProgress);
        }
        let mut control = self.control.lock().await;
        control.stop().await;
        if let Some(t) = self.transfers.get() {
            t.cancel_peer(false, None);
        }
        crate::data_reset::request(&self.dir)?;
        control.remote.take();
        control.closed = true;
        Ok(())
    }

    pub(crate) async fn start(&self, input: LinkStartHostV1, app: Option<tauri::AppHandle>) -> Result<()> {
        let ips = network::addresses(&input.bind_addrs)?;
        if input.fixed_port == 0
            || input.fixed_view_port == 0
            || input.fixed_port == input.fixed_view_port
            || input.host_name.trim().is_empty()
            || input.host_name.len() > 256
        {
            return Err(Error::Local("LINK_INVALID_INPUT"));
        }
        let mut control = self.control().await?;
        if control.running.is_some() {
            return Err(Error::Local("LINK_ALREADY_RUNNING"));
        }
        if ips.iter().any(|ip| !ip.is_loopback()) && tokio::task::spawn_blocking(is_windows_public_network).await.unwrap_or(true) {
            return Err(Error::Local("LINK_PUBLIC_NETWORK_BLOCKED"));
        }
        let mut listeners = Vec::new();
        for ip in &ips {
            for (port, view) in [(input.fixed_port, false), (input.fixed_view_port, true)] {
                listeners.push((TcpListener::bind((*ip, port)).await.map_err(|_| Error::Local("LINK_BIND_FAILED"))?, view));
            }
        }
        let mut state: HostState = read(&self.dir, STATE_FILE)?;
        if state.mailbox_id.trim().is_empty() {
            state.mailbox_id = new_mailbox_id();
        }
        state.host_name = input.host_name.trim().to_owned();
        state.fixed_port = input.fixed_port;
        state.fixed_view_port = input.fixed_view_port;
        state.default_role = input.default_role.into();
        state.last_bind_addrs = ips;
        identity::validate_uuid_key(&state.tls_key_secret_ref)?;
        // Record the reference before allocating a new slot so reset can recover it.
        save(&self.dir, STATE_FILE, &state)?;
        let id = identity::load_or_issue_host_identity(
            &self.secrets,
            Some(&state.tls_key_secret_ref),
            &state.host_name,
            &strings(&state.last_bind_addrs),
        )?;
        let tls = id.server_config()?;
        let mdns_ad = state.last_bind_addrs.iter().any(|ip| !ip.is_loopback()).then(|| mdns::MdnsAdvertisement {
            host_name: state.host_name.clone(),
            addresses: state.last_bind_addrs.clone(),
            port: state.fixed_port,
            spki_prefix: identity::encode_spki_hex(&id.spki_sha256).chars().take(16).collect(),
        });
        use tauri::Manager;
        let staging = match &app {
            Some(handle) => handle.path().app_cache_dir().map_err(|_| Error::Local("LINK_STORAGE_ERROR"))?,
            None => self.dir.clone(),
        }
        .join("staging");
        let host = Arc::new(Mutex::new(Host {
            app,
            staging,
            pages: Default::default(),
            db: self.db.get().cloned(),
            events: self.events.clone(),
            dir: self.dir.clone(),
            transfers: self.transfers.get().cloned(),
            mailbox: self.mailbox.get().cloned(),
            state,
            spki: id.spki_sha256,
            pairing: PairingManager::new(),
            poll: None,
            sessions: HashMap::new(),
            stopped: false,
        }));
        let (shutdown, _) = watch::channel(());
        let mut tasks: Vec<JoinHandle<()>> = listeners
            .into_iter()
            .map(|(tcp, view)| server::serve(tcp, view, tls.clone(), host.clone(), shutdown.subscribe()))
            .collect();
        if let Some(ad) = mdns_ad {
            tasks.push(mdns::spawn_responder(ad, shutdown.subscribe()));
        }
        control.running = Some(Running { host, shutdown, tasks });
        Ok(())
    }

    pub(crate) async fn status(&self) -> Result<LinkStatusV1> {
        let interfaces = tokio::task::spawn_blocking(list_local_interfaces)
            .await
            .map_err(|_| Error::Local("LINK_DISCOVERY_FAILED"))?;
        let control = self.control().await?;
        let (state, spki, pending) = if control.running.is_some() {
            let mut host = control.host()?;
            (
                host.state.clone(),
                Some(identity::encode_spki_hex(&host.spki)),
                host.pairing.pending_browser_approval(now()),
            )
        } else {
            (read(&self.dir, STATE_FILE)?, None, None)
        };
        let clients: Clients = read(&self.dir, CLIENTS_FILE)?;
        Ok(LinkStatusV1 {
            running: spki.is_some(),
            host_name: state.host_name,
            interfaces: strings(&interfaces),
            last_bind_addrs: strings(&state.last_bind_addrs),
            fixed_port: state.fixed_port,
            fixed_view_port: state.fixed_view_port,
            default_role: state.default_role.into(),
            spki_sha256: spki,
            peers: state
                .peers
                .into_iter()
                .map(|p| LinkPeerV1 {
                    peer_id: p.peer_id,
                    name: p.name,
                    kind: match p.kind {
                        PeerKind::App => LinkPeerKindV1::App,
                        PeerKind::Browser => LinkPeerKindV1::Browser,
                    },
                    role: p.role.into(),
                    created_at_ms: p.created_at_ms.to_string(),
                    last_seen_at_ms: p.last_seen_at_ms.to_string(),
                    user_agent: p.user_agent,
                    remote_ip: p.remote_ip,
                })
                .collect(),
            pending_browser: pending.map(|p| LinkBrowserApprovalV1 {
                request_id: p.request_id,
                client_name: p.client_name,
                user_agent: p.user_agent,
                remote_ip: p.remote_ip,
                expires_at_ms: p.expires_at_ms.to_string(),
            }),
            hosts: clients.hosts.into_iter().map(Into::into).collect(),
        })
    }

    pub(crate) async fn create_pairing(&self) -> Result<LinkPairingV1> {
        let control = self.control().await?;
        let mut host = control.host()?;
        host.cancel_pairing();
        let role = host.state.default_role;
        let count = host.state.peers.len();
        let info = host.pairing.start_session(role, count, now())?;
        let port = host.state.fixed_port;
        let qr_uri = QrAppPayload {
            host_name: host.state.host_name.clone(),
            addresses: strings(&host.state.last_bind_addrs),
            port,
            spki_sha256: identity::encode_spki_hex(&host.spki),
            pairing_id: info.pairing_id.clone(),
            app_qr_code: info.app_qr_code,
            default_role: role,
        }
        .to_uri()?;
        let browser_urls = host
            .state
            .last_bind_addrs
            .iter()
            .map(|ip| format!("https://{}/#p={}.{}", SocketAddr::new(*ip, port), info.pairing_id, info.browser_bootstrap_code))
            .collect();
        Ok(LinkPairingV1 {
            pairing_id: info.pairing_id,
            qr_uri,
            browser_urls,
            browser_code: info.browser_code,
            manual_spake2_code: info.manual_spake2_code,
            expires_at_ms: info.expires_at_ms.to_string(),
        })
    }

    pub(crate) async fn cancel_pairing(&self) -> Result<()> {
        self.control().await?.host()?.cancel_pairing();
        Ok(())
    }

    pub(crate) async fn decide_browser(&self, id: &str, approve: bool) -> Result<()> {
        let control = self.control().await?;
        let mut host = control.host()?;
        let count = host.state.peers.len();
        let Host { pairing, poll, .. } = &mut *host;
        let poll = poll
            .as_mut()
            .filter(|p| p.id == id && matches!(p.decision, Decision::Pending))
            .ok_or(LinkError::PendingApprovalNotFound)?;
        poll.decision = if approve {
            Decision::Approved(pairing.approve_browser_pairing(id, count, now())?)
        } else {
            pairing.reject_browser_pairing(id)?;
            Decision::Rejected
        };
        Ok(())
    }

    pub(crate) async fn revoke_peer(&self, id: &str) -> Result<()> {
        let control = self.control().await?;
        if control.running.is_some() {
            // Dropping the sole sender wakes every request subscribed for this peer.
            return control.host()?.forget_peer(id);
        }
        let mut offline: HostState = read(&self.dir, STATE_FILE)?;
        offline.peers.retain(|p| p.peer_id != id);
        offline.sync_devices.retain(|_, owner| owner != id);
        save(&self.dir, STATE_FILE, &offline)
    }
}
