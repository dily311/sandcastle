use super::*;
use link_core::{
    identity::{build_reqwest_client, decode_spki_hex, pinned_client_config},
    protocol::BrowserPairRequest,
};
use provider_core::InMemorySecretStore;
use reqwest::{Client, RequestBuilder, Response};
use serde_json::{json, Value};
use tempfile::TempDir;

pub(super) struct Fixture {
    pub(super) manager: DeviceLinkManager,
    secrets: Arc<InMemorySecretStore>,
    dir: TempDir,
    port: u16,
}

fn input(port: u16) -> LinkStartHostV1 {
    LinkStartHostV1 {
        host_name: "Desktop".into(),
        bind_addrs: vec!["127.0.0.1".into()],
        fixed_port: port,
        fixed_view_port: std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(),
        default_role: LinkRoleV1::Manage,
    }
}

impl Fixture {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Arc::new(InMemorySecretStore::default());
        let manager = DeviceLinkManager::new(dir.path(), secrets.clone());
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        manager.start(input(port), None).await.unwrap();
        Self { manager, secrets, dir, port }
    }

    async fn pairing(&self) -> (LinkPairingV1, QrAppPayload, Client) {
        let info = self.manager.create_pairing().await.unwrap();
        let qr = QrAppPayload::from_uri(&info.qr_uri).unwrap();
        let pin = decode_spki_hex(&qr.spki_sha256).unwrap();
        (info, qr, build_reqwest_client(pinned_client_config(pin).unwrap()).unwrap())
    }

    fn origin(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }

    fn url(&self, path: &str) -> String {
        format!("{}/link/v1/{path}", self.origin())
    }

    fn browser_post(&self, client: &Client, route: &str, data: &impl Serialize) -> RequestBuilder {
        client
            .post(self.url(route))
            .header("origin", self.origin())
            .header("sec-fetch-site", "same-origin")
            .json(data)
    }

    fn assert_private(&self, token: &str) {
        for name in [STATE_FILE, CLIENTS_FILE] {
            let path = self.dir.path().join(name);
            if path.exists() {
                assert!(!fs::read_to_string(path).unwrap().contains(token));
            }
        }
    }
}

fn browser_request(info: &LinkPairingV1) -> BrowserPairRequest {
    BrowserPairRequest {
        pairing_id: info.pairing_id.clone(),
        client_name: Some("Browser".into()),
        browser_bootstrap_code: info.browser_urls[0].rsplit_once('.').unwrap().1.to_owned(),
    }
}

async fn checked(request: RequestBuilder, status: u16) -> Response {
    let response = request.send().await.unwrap();
    assert_eq!(response.status().as_u16(), status);
    let headers = response.headers();
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(headers.keys().all(|name| !name.as_str().starts_with("access-control-")));
    response
}

#[tokio::test]
async fn qr_tls_ping_restart_revoke_and_forget() {
    let f = Fixture::new().await;
    let (info, qr, client) = f.pairing().await;
    let saved = f.manager.pair_with_qr(&info.qr_uri, "Phone".into()).await.unwrap();
    let id = saved.host_id;
    let ping = f.manager.ping_saved_host(&id).await.unwrap();
    assert_eq!(ping.peer_kind, LinkPeerKindV1::App);
    assert_eq!(ping.role, LinkRoleV1::Manage);
    assert_eq!(ping.spki_sha256, qr.spki_sha256);
    let clients: Clients = read(f.dir.path(), CLIENTS_FILE).unwrap();
    let key = &clients.hosts[0].token_secret_ref;
    assert!(Uuid::parse_str(key).is_ok());
    let secret = f.secrets.get(key).unwrap().unwrap();
    f.assert_private(secret.expose());
    let state: HostState = read(f.dir.path(), STATE_FILE).unwrap();
    f.assert_private(f.secrets.get(&state.tls_key_secret_ref).unwrap().unwrap().expose());
    checked(
        client
            .get(f.url("ping"))
            .header("cookie", format!("__Host-sc_link={}", secret.expose()))
            .header("sec-fetch-site", "same-origin"),
        401,
    )
    .await;
    f.manager.stop().await;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", f.port)).await.is_err());
    f.manager.start(input(f.port), None).await.unwrap();
    assert_eq!(f.manager.ping_saved_host(&id).await.unwrap().peer_id, ping.peer_id);
    let mut cancelled = f.manager.control().await.unwrap().host().unwrap().sessions[&ping.peer_id].cancel.subscribe();
    f.manager.revoke_peer(&ping.peer_id).await.unwrap();
    assert!(cancelled.changed().await.is_err());
    assert!(matches!(f.manager.ping_saved_host(&id).await, Err(Error::Http(401))));
    assert!(read::<HostState>(f.dir.path(), STATE_FILE).unwrap().peers.is_empty());
    f.manager.forget_host(&id).await.unwrap();
    assert!(!f.secrets.has(key).unwrap());
    assert!(read::<Clients>(f.dir.path(), CLIENTS_FILE).unwrap().hosts.is_empty());
}

#[tokio::test]
async fn manual_spake2_tls_ping_and_wrong_code() {
    let f = Fixture::new().await;
    let info = f.manager.create_pairing().await.unwrap();
    let manual = |code: &str| LinkManualPairV1 {
        address: "127.0.0.1".into(),
        port: f.port,
        pairing_id: info.pairing_id.clone(),
        client_name: "Phone".into(),
        code: code.into(),
    };
    let wrong = if info.manual_spake2_code == "000000" { "111111" } else { "000000" };
    assert!(matches!(
        f.manager.pair_manual_spake2(manual(wrong)).await,
        Err(Error::Core(LinkError::Spake2VerificationFailed))
    ));
    assert!(!f.dir.path().join(CLIENTS_FILE).exists());
    let saved = f.manager.pair_manual_spake2(manual(&info.manual_spake2_code)).await.unwrap();
    let ping = f.manager.ping_saved_host(&saved.host_id).await.unwrap();
    assert_eq!(ping.host_name, "Desktop");
    assert_eq!(ping.spki_sha256, saved.spki_sha256_hex);
    assert_eq!(ping.role, LinkRoleV1::Manage);
}

#[tokio::test]
async fn browser_bootstrap_is_not_an_app_credential() {
    let f = Fixture::new().await;
    let (info, qr, client) = f.pairing().await;
    let code = browser_request(&info).browser_bootstrap_code;
    let body = json!({"pairingId": qr.pairing_id, "appQrCode": code, "clientName":"Phone"});
    checked(client.post(f.url("pair")).json(&body), 403).await;
    let body = json!({"pairingId": qr.pairing_id, "clientSpakeMsg": code, "clientName":"Phone"});
    checked(client.post(f.url("pair/start")).json(&body), 401).await;
    assert!(read::<HostState>(f.dir.path(), STATE_FILE).unwrap().peers.is_empty());
}

#[tokio::test]
async fn browser_approval_cookie_csrf_origin_host_and_no_cors() {
    let f = Fixture::new().await;
    let (info, _, client) = f.pairing().await;
    let request = browser_request(&info);
    checked(
        client
            .post(f.url("browser/pair"))
            .header("sec-fetch-site", "same-origin")
            .header("origin", "https://evil.test")
            .json(&request),
        403,
    )
    .await;
    let pending: Value = checked(f.browser_post(&client, "browser/pair", &request).header("user-agent", "Mobile"), 200)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(pending["status"], "pending_host_approval");
    let approval = f.manager.status().await.unwrap().pending_browser.unwrap();
    assert_eq!(pending["requestId"], approval.request_id);
    assert_eq!(approval.user_agent, "Mobile");
    assert_eq!(approval.remote_ip, "127.0.0.1");
    let poll = json!({"requestId":approval.request_id, "pollSecret":pending["pollSecret"]});
    let polled = checked(f.browser_post(&client, "browser/poll", &poll), 200).await;
    assert!(polled.headers().get("set-cookie").is_none());
    f.manager.decide_browser(&approval.request_id, true).await.unwrap();
    checked(
        f.browser_post(&client, "browser/poll", &json!({"requestId":approval.request_id, "pollSecret":"bad"})),
        401,
    )
    .await;
    let approved = checked(f.browser_post(&client, "browser/poll", &poll), 200).await;
    let header = approved.headers()["set-cookie"].to_str().unwrap().to_owned();
    let cookie = header.strip_suffix("; Secure; HttpOnly; SameSite=Strict; Path=/").unwrap();
    let token = cookie.strip_prefix("__Host-sc_link=").unwrap();
    let body: Value = approved.json().await.unwrap();
    assert_eq!(body["status"], "approved");
    let csrf = body["csrfToken"].as_str().unwrap();
    assert!(!csrf.is_empty());
    for value in [token, csrf, poll["pollSecret"].as_str().unwrap()] {
        f.assert_private(value);
    }
    checked(f.browser_post(&client, "browser/poll", &poll), 401).await;
    let get = |path: &str| client.get(f.url(path)).header("cookie", cookie).header("sec-fetch-site", "same-origin");
    let ping: LinkPingV1 = checked(get("ping"), 200).await.json().await.unwrap();
    assert_eq!(ping.peer_kind, LinkPeerKindV1::Browser);
    assert_eq!(ping.role, LinkRoleV1::Chat);
    let refreshed: Value = checked(get("browser/csrf"), 200).await.json().await.unwrap();
    assert_eq!(refreshed["csrfToken"], csrf);
    checked(get("ping").header("host", "evil.test"), 403).await;
    checked(client.get(f.url("ping")).header("cookie", cookie).header("sec-fetch-site", "cross-site"), 403).await;
    checked(client.get(f.url("browser/csrf")).header("cookie", cookie), 403).await;
    checked(client.get(f.url("ping")).bearer_auth(token), 401).await;
    checked(
        client.request(reqwest::Method::OPTIONS, f.url("ping")).header("origin", "https://evil.test"),
        403,
    )
    .await;
    f.manager.revoke_peer(&ping.peer_id).await.unwrap();
    checked(get("browser/csrf"), 401).await;
}

#[tokio::test]
async fn reset_stops_host_and_prevents_late_writes() {
    let f = Fixture::new().await;
    let (info, _, _) = f.pairing().await;
    let saved = f.manager.pair_with_qr(&info.qr_uri, "Local".into()).await.unwrap();
    let state: HostState = read(f.dir.path(), STATE_FILE).unwrap();
    let clients: Clients = read(f.dir.path(), CLIENTS_FILE).unwrap();
    f.manager.request_reset().await.unwrap();
    assert!(f.manager.start(input(f.port), None).await.is_err());
    assert!(f.manager.ping_saved_host(&saved.host_id).await.is_err());
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", f.port)).await.is_err());
    crate::data_reset::run_pending(f.dir.path(), f.secrets.as_ref()).unwrap();
    for key in [&state.tls_key_secret_ref, &clients.hosts[0].token_secret_ref] {
        assert!(!f.secrets.has(key).unwrap());
    }
    for name in [STATE_FILE, CLIENTS_FILE] {
        assert!(!f.dir.path().join(name).exists());
    }
}
