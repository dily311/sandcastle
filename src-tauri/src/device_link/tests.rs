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
        pairing_id: Some(info.pairing_id.clone()),
        client_name: Some("Browser".into()),
        code: info.browser_urls[0].rsplit_once('.').unwrap().1.to_owned(),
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
    let code = browser_request(&info).code;
    let body = json!({"pairingId": qr.pairing_id, "appQrCode": code, "clientName":"Phone"});
    checked(client.post(f.url("pair")).json(&body), 401).await;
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

fn short_code_request(code: &str) -> Value {
    json!({"code": code, "clientName": "Desktop Firefox"})
}

fn wrong_short_code(info: &LinkPairingV1) -> String {
    (0..10)
        .map(|d| d.to_string().repeat(6))
        .find(|c| *c != info.browser_code && *c != info.manual_spake2_code)
        .unwrap()
}

#[tokio::test]
async fn browser_six_digit_code_without_pairing_id_reaches_cookie_and_csrf() {
    let f = Fixture::new().await;
    let (info, _, client) = f.pairing().await;
    assert_eq!(info.browser_code.len(), 6);
    assert!(info.browser_urls.iter().all(|url| !url.contains(&format!(".{}", info.browser_code))));
    let request = short_code_request(&info.browser_code);
    checked(
        client
            .post(f.url("browser/pair"))
            .header("origin", "https://evil.test")
            .header("sec-fetch-site", "same-origin")
            .json(&request),
        403,
    )
    .await;
    checked(
        client
            .post(f.url("browser/pair"))
            .header("origin", f.origin())
            .header("sec-fetch-site", "cross-site")
            .json(&request),
        403,
    )
    .await;
    let pending: Value = checked(f.browser_post(&client, "browser/pair", &request).header("user-agent", "Desktop UA"), 200)
        .await
        .json()
        .await
        .unwrap();
    let approval = f.manager.status().await.unwrap().pending_browser.unwrap();
    assert_eq!(pending["requestId"], approval.request_id);
    assert_eq!((approval.user_agent.as_str(), approval.remote_ip.as_str()), ("Desktop UA", "127.0.0.1"));
    assert_eq!(approval.client_name, "Desktop Firefox");
    f.manager.decide_browser(&approval.request_id, true).await.unwrap();
    let poll = json!({"requestId": approval.request_id, "pollSecret": pending["pollSecret"]});
    let approved = checked(f.browser_post(&client, "browser/poll", &poll), 200).await;
    let header = approved.headers()["set-cookie"].to_str().unwrap().to_owned();
    let cookie = header.strip_suffix("; Secure; HttpOnly; SameSite=Strict; Path=/").unwrap().to_owned();
    let body: Value = approved.json().await.unwrap();
    let csrf = body["csrfToken"].as_str().unwrap().to_owned();
    let get = |path: &str| client.get(f.url(path)).header("cookie", &cookie).header("sec-fetch-site", "same-origin");
    let ping: LinkPingV1 = checked(get("ping"), 200).await.json().await.unwrap();
    assert_eq!((ping.peer_kind, ping.role), (LinkPeerKindV1::Browser, LinkRoleV1::Chat));
    let refreshed: Value = checked(get("browser/csrf"), 200).await.json().await.unwrap();
    assert_eq!(refreshed["csrfToken"], csrf);
}

#[tokio::test]
async fn wrong_browser_six_digit_codes_lock_only_the_short_code() {
    let f = Fixture::new().await;
    let (info, _, client) = f.pairing().await;
    let wrong = short_code_request(&wrong_short_code(&info));
    for _ in 0..link_core::pairing::MAX_SHORT_CODE_ATTEMPTS_PER_IP {
        checked(f.browser_post(&client, "browser/pair", &wrong), 401).await;
    }
    checked(f.browser_post(&client, "browser/pair", &short_code_request(&info.browser_code)), 429).await;
    assert!(f.manager.status().await.unwrap().pending_browser.is_none());
    f.manager.pair_with_qr(&info.qr_uri, "Phone".into()).await.unwrap();
}

#[tokio::test]
async fn browser_six_digit_code_is_not_an_app_credential() {
    let f = Fixture::new().await;
    let (info, qr, client) = f.pairing().await;
    let body = json!({"pairingId": qr.pairing_id, "appQrCode": info.browser_code, "clientName": "Phone"});
    checked(client.post(f.url("pair")).json(&body), 401).await;
    let manual = LinkManualPairV1 {
        address: "127.0.0.1".into(),
        port: f.port,
        pairing_id: info.pairing_id.clone(),
        client_name: "Phone".into(),
        code: info.browser_code.clone(),
    };
    assert!(matches!(
        f.manager.pair_manual_spake2(manual).await,
        Err(Error::Core(LinkError::Spake2VerificationFailed))
    ));
    assert!(read::<HostState>(f.dir.path(), STATE_FILE).unwrap().peers.is_empty());
    assert!(!f.dir.path().join(CLIENTS_FILE).exists());
}

#[tokio::test]
async fn updating_saved_host_addresses_keeps_pin_and_token_without_repairing() {
    let f = Fixture::new().await;
    let (info, _, _) = f.pairing().await;
    let saved = f.manager.pair_with_qr(&info.qr_uri, "Phone".into()).await.unwrap();
    let before: Clients = read(f.dir.path(), CLIENTS_FILE).unwrap();
    let update = |addresses: &[&str], port: Option<u16>| LinkUpdateHostAddressesV1 {
        host_id: saved.host_id.clone(),
        addresses: addresses.iter().map(|s| (*s).to_owned()).collect(),
        port,
    };

    let probe = |address: &'static str, port: u16| f.manager.probe_host_address(&saved.host_id, address, port);
    assert_eq!(probe("127.0.0.1", f.port).await.unwrap().spki_sha256, saved.spki_sha256_hex);
    assert!(probe("127.0.0.1", f.port + 1).await.is_err());
    for (address, port) in [("evil.test", f.port), ("8.8.8.8", f.port), ("127.0.0.1", 0), ("", f.port)] {
        assert!(probe(address, port).await.is_err(), "{address} {port}");
    }
    assert_eq!(read::<Clients>(f.dir.path(), CLIENTS_FILE).unwrap().hosts[0].port, before.hosts[0].port);

    let stale = f.manager.update_host_addresses(update(&["10.255.255.1"], Some(f.port + 1))).await.unwrap();
    assert!(probe("127.0.0.1", f.port + 1).await.is_err(), "a probe never falls back to the saved addresses");
    assert_eq!((stale.addresses.as_slice(), stale.port), (["10.255.255.1".to_owned()].as_slice(), f.port + 1));
    assert!(f.manager.ping_saved_host(&saved.host_id).await.is_err());

    let moved = f
        .manager
        .update_host_addresses(update(&[" 127.0.0.1 ", "100.100.1.2", "127.0.0.1"], Some(f.port)))
        .await
        .unwrap();
    assert_eq!(moved.addresses, ["127.0.0.1", "100.100.1.2"]);
    let ping = f.manager.ping_saved_host(&saved.host_id).await.unwrap();
    assert_eq!(ping.spki_sha256, saved.spki_sha256_hex);

    let kept = f.manager.update_host_addresses(update(&["100.100.1.2", "127.0.0.1"], None)).await.unwrap();
    assert_eq!(kept.port, f.port);
    let after: Clients = read(f.dir.path(), CLIENTS_FILE).unwrap();
    assert_eq!(after.hosts[0].spki_sha256_hex, before.hosts[0].spki_sha256_hex);
    assert_eq!(after.hosts[0].token_secret_ref, before.hosts[0].token_secret_ref);
    assert!(f.secrets.has(&after.hosts[0].token_secret_ref).unwrap());

    for (addresses, port) in [
        (&[][..], None),
        (&["https://127.0.0.1"][..], None),
        (&["127.0.0.1/admin"][..], None),
        (&["127.0.0.1:37912"][..], None),
        (&["evil.test"][..], None),
        (&["8.8.8.8"][..], None),
        (&["127.0.0.1\u{0}"][..], None),
        (&["127.0.0.1"][..], Some(0)),
    ] {
        assert!(
            f.manager.update_host_addresses(update(addresses, port)).await.is_err(),
            "{addresses:?} {port:?}"
        );
    }
    let mut missing = update(&["127.0.0.1"], None);
    missing.host_id = "missing".into();
    assert!(matches!(
        f.manager.update_host_addresses(missing).await,
        Err(Error::Local("LINK_HOST_NOT_FOUND"))
    ));
    let unchanged: Clients = read(f.dir.path(), CLIENTS_FILE).unwrap();
    assert_eq!(strings(&unchanged.hosts[0].addresses), ["100.100.1.2", "127.0.0.1"]);
}
