use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use link_core::{
    identity::{build_reqwest_client, decode_spki_hex, pinned_client_config, probing_client_config},
    pairing::Spake2ClientRound1,
    protocol::{PairQrRequest, PairQrResponse, SpakeFinishRequest, SpakeStartRequest, SpakeStartResponse},
};
use reqwest::{Client, RequestBuilder};
use tokio::{net::TcpStream, time::timeout};
use tokio_rustls::TlsConnector;

const TIMEOUT: Duration = Duration::from_secs(10);
const UNREACHABLE: Error = Error::Local("LINK_UNREACHABLE");
const INVALID: Error = Error::Local("LINK_INVALID_RESPONSE");

pub(super) fn pinned(pin: [u8; 32]) -> Result<Client> {
    Ok(build_reqwest_client(pinned_client_config(pin)?)?)
}

// Try another advertised address only if the connection was never established.
// Never replay a request once any bytes may have reached the server.
pub(super) async fn request<T: DeserializeOwned>(ips: &[IpAddr], port: u16, build: impl Fn(String) -> RequestBuilder) -> Result<(IpAddr, T)> {
    if port == 0 || ips.is_empty() || ips.len() > 32 {
        return Err(Error::Local("LINK_INVALID_ADDRESS"));
    }
    for ip in ips {
        let url = format!("https://{}/link/v1", SocketAddr::new(*ip, port));
        let mut response = match build(url).timeout(TIMEOUT).send().await {
            Ok(response) => response,
            Err(e) if e.is_connect() => continue,
            Err(_) => return Err(UNREACHABLE),
        };
        if !response.status().is_success() {
            return Err(Error::Http(response.status().as_u16()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| UNREACHABLE)? {
            if bytes.len() + chunk.len() > 16384 {
                return Err(INVALID);
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok((*ip, serde_json::from_slice(&bytes).map_err(|_| INVALID)?));
    }
    Err(UNREACHABLE)
}

fn observed(slot: &Mutex<Option<[u8; 32]>>) -> Result<[u8; 32]> {
    slot.lock().ok().and_then(|v| *v).ok_or(Error::Local("LINK_MISSING_SPKI"))
}

async fn round_one(ip: IpAddr, input: &LinkManualPairV1) -> Result<([u8; 32], SpakeFinishRequest, LinkRole)> {
    // link-core needs the observed SPKI before constructing the SPAKE2 state.
    // Probe with TLS only, then independently check the actual round-one connection.
    let slot = Arc::new(Mutex::new(None));
    let connector = TlsConnector::from(Arc::new(probing_client_config(slot.clone())?));
    timeout(TIMEOUT, async {
        let tcp = TcpStream::connect((ip, input.port)).await?;
        connector.connect(ip.into(), tcp).await
    })
    .await
    .map_err(|_| UNREACHABLE)?
    .map_err(|_| UNREACHABLE)?;
    let pin = observed(&slot)?;
    let (round, msg) = Spake2ClientRound1::start(&input.code, pin);
    let body = SpakeStartRequest {
        pairing_id: input.pairing_id.clone(),
        client_name: input.client_name.clone(),
        client_spake_msg: B64.encode(msg),
    };
    let actual = Arc::new(Mutex::new(None));
    let probe = build_reqwest_client(probing_client_config(actual.clone())?)?;
    let (_, out): (_, SpakeStartResponse) = request(&[ip], input.port, |url| probe.post(format!("{url}/pair/start")).json(&body)).await?;
    if observed(&actual)? != pin {
        return Err(LinkError::Spake2VerificationFailed.into());
    }
    let server_msg = B64.decode(out.server_spake_msg).map_err(|_| INVALID)?;
    let host_mac = identity::decode_spki_base64url(&out.host_mac)?;
    let mac = round.finish_and_verify(&server_msg, &host_mac, &input.pairing_id, &out.attempt_id, out.role)?;
    Ok((
        pin,
        SpakeFinishRequest {
            pairing_id: input.pairing_id.clone(),
            attempt_id: out.attempt_id,
            client_mac: B64.encode(mac),
        },
        out.role,
    ))
}

impl DeviceLinkManager {
    pub(crate) async fn pair_with_qr(&self, uri: &str, client_name: String) -> Result<LinkRemoteHostV1> {
        let qr = QrAppPayload::from_uri(uri)?;
        let mut ips = network::addresses(&qr.addresses)?;
        let pin = decode_spki_hex(&qr.spki_sha256)?;
        let client = pinned(pin)?;
        let body = PairQrRequest {
            pairing_id: qr.pairing_id,
            app_qr_code: qr.app_qr_code,
            client_name,
        };
        let (ip, response) = request(&ips, qr.port, |url| client.post(format!("{url}/pair")).json(&body)).await?;
        ips.sort_by_key(|addr| *addr != ip);
        self.save_remote(ips, qr.port, pin, qr.default_role, response).await
    }

    pub(crate) async fn pair_manual_spake2(&self, input: LinkManualPairV1) -> Result<LinkRemoteHostV1> {
        if input.port == 0 || input.code.len() != 6 || !input.code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Local("LINK_INVALID_INPUT"));
        }
        let ips = network::addresses(std::slice::from_ref(&input.address))?;
        let (pin, body, role) = round_one(ips[0], &input).await?;
        let client = pinned(pin)?;
        let (_, response) = request(&ips, input.port, |url| client.post(format!("{url}/pair/finish")).json(&body)).await?;
        self.save_remote(ips, input.port, pin, role, response).await
    }

    async fn save_remote(&self, addresses: Vec<IpAddr>, port: u16, pin: [u8; 32], role: LinkRole, response: PairQrResponse) -> Result<LinkRemoteHostV1> {
        if decode_spki_hex(&response.spki_sha256)? != pin || response.role != role || B64.decode(&response.link_token).map_err(|_| INVALID)?.len() != 32 {
            return Err(INVALID);
        }
        let _guard = self.control().await?;
        let mut clients: Clients = read(&self.dir, CLIENTS_FILE)?;
        let key = Uuid::new_v4().to_string();
        let time = now();
        let host = SavedRemoteHost {
            host_id: Uuid::new_v4().to_string(),
            host_name: response.host_name,
            addresses,
            port,
            spki_sha256_hex: identity::encode_spki_hex(&pin),
            role,
            token_secret_ref: key.clone(),
            paired_at_ms: time,
            last_connected_ms: time,
        };
        self.secrets.set(&key, Some(&response.link_token))?;
        clients.hosts.push(host.clone());
        if let Err(e) = save(&self.dir, CLIENTS_FILE, &clients) {
            self.secrets.set(&key, None)?;
            return Err(e);
        }
        Ok(host.into())
    }

    pub(crate) async fn forget_host(&self, id: &str) -> Result<()> {
        let mut guard = self.control().await?;
        if guard.remote.as_ref().is_some_and(|r| r.id == id) {
            guard.remote.take();
        }
        let mut clients: Clients = read(&self.dir, CLIENTS_FILE)?;
        if let Some(i) = clients.hosts.iter().position(|h| h.host_id == id) {
            let host = clients.hosts.remove(i);
            if let Some(t) = self.transfers.get() {
                t.cancel_peer(false, Some(id));
            }
            self.secrets.set(&host.token_secret_ref, None)?;
            save(&self.dir, CLIENTS_FILE, &clients)?;
        }
        Ok(())
    }

    /// Re-points a saved host at new addresses (DHCP change, Tailscale) without
    /// touching its SPKI pin or token, so no re-pairing is needed.
    pub(crate) async fn update_host_addresses(&self, input: LinkUpdateHostAddressesV1) -> Result<LinkRemoteHostV1> {
        let addresses = network::saved_host_addresses(&input.addresses)?;
        if input.port == Some(0) {
            return Err(Error::Local("LINK_INVALID_INPUT"));
        }
        let _guard = self.control().await?;
        let mut clients: Clients = read(&self.dir, CLIENTS_FILE)?;
        let host = clients
            .hosts
            .iter_mut()
            .find(|h| h.host_id == input.host_id)
            .ok_or(Error::Local("LINK_HOST_NOT_FOUND"))?;
        host.addresses = addresses;
        if let Some(port) = input.port {
            host.port = port;
        }
        let updated = host.clone();
        save(&self.dir, CLIENTS_FILE, &clients)?;
        Ok(updated.into())
    }

    pub(super) async fn credentials(&self, id: &str) -> Result<(SavedRemoteHost, String)> {
        let (host, token) = {
            let _guard = self.control().await?;
            let clients: Clients = read(&self.dir, CLIENTS_FILE)?;
            let host = clients.hosts.into_iter().find(|h| h.host_id == id).ok_or(Error::Local("LINK_HOST_NOT_FOUND"))?;
            let token = self.secrets.get(&host.token_secret_ref)?.ok_or(Error::Local("LINK_TOKEN_MISSING"))?;
            (host, token)
        };
        Ok((host, token))
    }

    async fn ping_at(host: &SavedRemoteHost, token: &str, ips: &[IpAddr], port: u16) -> Result<LinkPingV1> {
        let client = pinned(decode_spki_hex(&host.spki_sha256_hex)?)?;
        let (_, ping): (_, LinkPingV1) = request(ips, port, |url| client.get(format!("{url}/ping")).bearer_auth(token)).await?;
        if ping.spki_sha256 != host.spki_sha256_hex || ping.peer_kind != LinkPeerKindV1::App || ping.role != host.role.into() {
            return Err(INVALID);
        }
        Ok(ping)
    }

    /// Whether the saved host answers at this one address and port. The saved addresses are not tried.
    pub(crate) async fn probe_host_address(&self, id: &str, address: &str, port: u16) -> Result<LinkPingV1> {
        let ips = network::saved_host_addresses(&[address.to_owned()])?;
        if ips.len() != 1 || port == 0 {
            return Err(Error::Local("LINK_INVALID_INPUT"));
        }
        let (host, token) = self.credentials(id).await?;
        Self::ping_at(&host, &token, &ips, port).await
    }

    pub(crate) async fn ping_saved_host(&self, id: &str) -> Result<LinkPingV1> {
        let (host, token) = self.credentials(id).await?;
        let ips = network::addresses(&strings(&host.addresses))?;
        let ping = Self::ping_at(&host, &token, &ips, host.port).await?;
        let _guard = self.control().await?;
        let mut clients: Clients = read(&self.dir, CLIENTS_FILE)?;
        let current = clients.hosts.iter_mut().find(|h| h.host_id == id).ok_or(Error::Local("LINK_HOST_NOT_FOUND"))?;
        current.last_connected_ms = now();
        save(&self.dir, CLIENTS_FILE, &clients)?;
        Ok(ping)
    }
}

pub(super) struct RemoteStream {
    id: String,
    task: JoinHandle<()>,
}
impl Drop for RemoteStream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn ambiguous() -> IpcErrorV1 {
    Error::Local("LINK_AMBIGUOUS").into()
}

impl DeviceLinkManager {
    pub(crate) async fn bootstrap_host(&self, id: &str) -> Result<LinkBootstrapV1> {
        let (host, token) = self.credentials(id).await?;
        let client = pinned(decode_spki_hex(&host.spki_sha256_hex)?)?;
        let (working, body): (_, link_core::protocol::BootstrapResponse) =
            request(&host.addresses, host.port, |url| client.get(format!("{url}/bootstrap")).bearer_auth(&token)).await?;
        if body.peer_kind != PeerKind::App || body.role != host.role {
            return Err(INVALID);
        }
        if let Ok(mut held) = self.session_addresses.lock() {
            held.insert(id.to_owned(), working);
        }
        Ok(LinkBootstrapV1 {
            story_database_id: body.story_database_id,
            host_device_id: body.host_device_id,
            host_name: body.host_name,
            role: body.role.into(),
            peer_kind: LinkPeerKindV1::App,
            restore_generation: body.restore_generation.to_string(),
            visibility_epoch: body.visibility_epoch.to_string(),
            view_port: body.view_port,
        })
    }

    async fn remote_request(&self, id: &str, cmd: Option<(&str, &str)>) -> Result<RequestBuilder> {
        let (host, token) = self.credentials(id).await?;
        // The session stays on the address whose pinned TLS answered. A failed write is never sent elsewhere.
        let working = self.session_addresses.lock().ok().and_then(|p| p.get(id).copied());
        let ip = working.iter().chain(&host.addresses).find(|ip| host.addresses.contains(ip)).ok_or(INVALID)?;
        let url = format!("https://{}/link/v1", SocketAddr::new(*ip, host.port));
        let client = pinned(decode_spki_hex(&host.spki_sha256_hex)?)?;
        let builder = if let Some((cmd, args)) = cmd {
            if !link_core::policy::check_command_access(host.role, PeerKind::App, cmd) {
                return Err(Error::Local("LINK_FORBIDDEN"));
            }
            client
                .post(format!("{url}/rpc/{cmd}"))
                .header("content-type", "application/json")
                .body(args.to_owned())
                .timeout(Duration::from_secs(120))
        } else {
            client.get(format!("{url}/events"))
        };
        Ok(builder.bearer_auth(token))
    }

    pub(crate) async fn rpc_call(&self, id: &str, cmd: &str, args: &str) -> rpc::Reply {
        let builder = self.remote_request(id, Some((cmd, args))).await?;
        // A connect error precedes dispatch. Anything else (including a lost
        // success body) leaves the outcome unknown. Never replay the POST.
        let response = builder
            .send()
            .await
            .map_err(|e| if e.is_connect() && !e.is_timeout() { UNREACHABLE.into() } else { ambiguous() })?;
        if response.status().is_success() {
            response.json().await.map_err(|_| ambiguous())
        } else {
            Err(response.json::<IpcErrorV1>().await.unwrap_or_else(|_| ambiguous()))
        }
    }

    /// Each connection emits under its own `link://remote/<connection>/` names, so a closed one is never heard again.
    pub(crate) async fn connect_remote(&self, app: tauri::AppHandle, id: String) -> Result<String> {
        use tauri::Emitter;
        let request = self.remote_request(&id, None).await?;
        let response = timeout(TIMEOUT, request.send()).await.map_err(|_| UNREACHABLE)?.map_err(|_| UNREACHABLE)?;
        if !response.status().is_success() {
            return Err(Error::Http(response.status().as_u16()));
        }
        let mut control = self.control().await?;
        if !read::<Clients>(&self.dir, CLIENTS_FILE)?.hosts.iter().any(|h| h.host_id == id) {
            return Err(Error::Local("LINK_HOST_NOT_FOUND"));
        }
        control.remote.take();
        let connection = Uuid::new_v4().simple().to_string();
        let prefix = format!("link://remote/{connection}");
        let task = tokio::spawn(async move {
            consume(response, |name, data| {
                let _ = app.emit(&format!("{prefix}/{name}"), data);
            })
            .await;
            let _ = app.emit(&format!("{prefix}/disconnected"), ());
        });
        control.remote = Some(RemoteStream { id, task });
        Ok(connection)
    }

    pub(crate) async fn disconnect_remote(&self) {
        self.control.lock().await.remote.take();
    }
}

pub(super) async fn consume(mut response: reqwest::Response, mut emit: impl FnMut(&str, serde_json::Value)) {
    let mut buffer = Vec::new();
    while let Ok(Ok(Some(chunk))) = timeout(Duration::from_secs(45), response.chunk()).await {
        for byte in chunk {
            if byte == b'\r' {
                continue;
            }
            buffer.push(byte);
            if buffer.len() > 2 * 1024 * 1024 {
                return;
            }
            if !buffer.ends_with(b"\n\n") {
                continue;
            }
            let Ok(frame) = std::str::from_utf8(&buffer) else { return };
            let field = |key: &str| frame.lines().find_map(|line| line.strip_prefix(key)).map(str::trim);
            let name = match field("event:") {
                Some("task_event") => "task-event",
                Some("story_changed" | "visibility_changed" | "restore_changed") => "story-event",
                Some("archive_progress") => "archive-progress",
                Some("heartbeat") => {
                    buffer.clear();
                    continue;
                }
                _ => return,
            };
            let Some(data) = field("data:").and_then(|s| serde_json::from_str(s).ok()) else {
                return;
            };
            emit(name, data);
            buffer.clear();
        }
    }
}
