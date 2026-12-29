use super::*;
use axum::{
    extract::{connect_info::Connected, ConnectInfo, DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    serve::{IncomingStream, Listener},
    Extension, Json, Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use link_core::{
    pairing::{generate_random_token, sha256_token_hex, verify_token_hash, BrowserBootstrapInput, MintedAppPeer},
    protocol::{
        BrowserPairRequest, BrowserPairResponse, BrowserPairStatus, LinkErrorBody, PairQrRequest, PairQrResponse, SpakeFinishRequest, SpakeStartRequest,
        SpakeStartResponse,
    },
};
use tokio::{net::TcpStream, task::JoinSet, time::timeout};
use tokio_rustls::{server::TlsStream, TlsAcceptor};

struct TlsListener {
    tcp: TcpListener,
    tls: TlsAcceptor,
    handshakes: JoinSet<Option<(TlsStream<TcpStream>, SocketAddr)>>,
}

impl Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            tokio::select! {
                Some(result) = self.handshakes.join_next(), if !self.handshakes.is_empty() => {
                    if let Ok(Some(conn)) = result {
                        return conn;
                    }
                }
                (stream, addr) = Listener::accept(&mut self.tcp), if self.handshakes.len() < 32 => {
                    let tls = self.tls.clone();
                    self.handshakes.spawn(async move {
                        let stream = timeout(Duration::from_secs(5), tls.accept(stream)).await.ok()?.ok()?;
                        Some((stream, addr))
                    });
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.tcp.local_addr()
    }
}

#[derive(Clone)]
struct Remote(IpAddr);

impl Connected<IncomingStream<'_, TlsListener>> for Remote {
    fn connect_info(stream: IncomingStream<'_, TlsListener>) -> Self {
        Self(stream.remote_addr().ip())
    }
}

pub(super) fn serve(tcp: TcpListener, view: bool, config: Arc<rustls::ServerConfig>, host: SharedHost, mut stop: watch::Receiver<()>) -> JoinHandle<()> {
    let listener = TlsListener {
        tcp,
        tls: TlsAcceptor::from(config),
        handshakes: JoinSet::new(),
    };
    let app = if view { web::router(host) } else { router(host) }.into_make_service_with_connect_info::<Remote>();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = stop.changed().await;
            })
            .await;
    })
}

fn router(host: SharedHost) -> Router {
    let app_pair = Router::new()
        .route("/link/v1/pair", post(pair_qr))
        .route("/link/v1/pair/start", post(start))
        .route("/link/v1/pair/finish", post(finish))
        .route_layer(middleware::from_fn(native_only));
    let browser = Router::new()
        .route("/link/v1/browser/csrf", get(csrf))
        .route("/link/v1/browser/logout", post(browser_logout))
        .route_layer(middleware::from_fn_with_state(host.clone(), browser_auth));
    let bootstrap = Router::new()
        .route("/link/v1/browser/pair", post(browser_pair))
        .route("/link/v1/browser/poll", post(browser_poll))
        .route_layer(middleware::from_fn(same_origin));
    Router::new()
        .route("/link/v1/ping", get(ping))
        .route_layer(middleware::from_fn_with_state(host.clone(), ping_auth))
        .merge(app_pair)
        .merge(browser)
        .merge(bootstrap)
        .layer(DefaultBodyLimit::max(8192))
        .nest(
            "/link/v1/transfer",
            transfer::routes().route_layer(middleware::from_fn_with_state(host.clone(), transfer_auth)),
        )
        .nest(
            "/link/v1/sync",
            lan_target::routes().route_layer(middleware::from_fn_with_state(host.clone(), sync_auth)),
        )
        .merge(
            Router::new()
                .route("/link/v1/rpc/{command}", post(remote_rpc))
                .route("/link/v1/bootstrap", get(remote_bootstrap))
                .route("/link/v1/events", get(remote_events).post(remote_events))
                .route_layer(middleware::from_fn_with_state(host.clone(), remote_auth)),
        )
        .fallback(get(web::spa))
        .layer(middleware::from_fn_with_state(host.clone(), security))
        .with_state(host)
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Error::Core(err) => (
                StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                Json(LinkErrorBody::from(&err)),
            )
                .into_response(),
            Error::Http(status) => StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR).into_response(),
            _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

pub(super) fn single<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn allowed_host(host: &SharedHost, headers: &HeaderMap) -> bool {
    let Some(authority) = single(headers, "host") else { return false };
    lock_host(host).is_ok_and(|h| {
        h.state.last_bind_addrs.iter().any(|ip| {
            let addr = SocketAddr::new(*ip, h.state.fixed_port);
            let bound = addr.to_string();
            authority == bound || (addr.port() == 443 && bound.strip_suffix(":443") == Some(authority))
        })
    })
}

async fn security(State(host): State<SharedHost>, req: Request, next: Next) -> Response {
    let rpc = req.uri().path().starts_with("/link/v1/rpc/");
    let mut response = if !allowed_host(&host, req.headers()) {
        failure(403, rpc::denied())
    } else {
        let seconds = if req.uri().path().starts_with("/link/v1/transfer/") || req.uri().path().starts_with("/link/v1/sync/") {
            1800
        } else if rpc {
            120
        } else {
            15
        };
        timeout(Duration::from_secs(seconds), next.run(req))
            .await
            .unwrap_or_else(|_| failure(408, Error::Local(if rpc { "LINK_AMBIGUOUS" } else { "LINK_TIMEOUT" }).into()))
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response
}

fn native(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::ORIGIN) && !headers.contains_key("sec-fetch-site") && !headers.contains_key(header::COOKIE)
}

async fn native_only(req: Request, next: Next) -> Response {
    if !native(req.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

fn is_same_origin(req: &Request) -> bool {
    let h = req.headers();
    let Some(host) = single(h, "host") else { return false };
    single(h, "sec-fetch-site") == Some("same-origin")
        && !h.contains_key(header::AUTHORIZATION)
        && (if req.method() == Method::POST || h.contains_key(header::ORIGIN) {
            single(h, "origin") == Some(format!("https://{host}").as_str())
        } else {
            true
        })
}

async fn same_origin(req: Request, next: Next) -> Response {
    if !is_same_origin(&req) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(req).await
}

async fn ping_auth(state: State<SharedHost>, req: Request, next: Next) -> Result<Response> {
    if req.headers().contains_key(header::AUTHORIZATION) || !req.headers().contains_key(header::COOKIE) {
        app_auth(state, req, next).await
    } else {
        browser_auth(state, req, next).await
    }
}

async fn app_auth(State(host): State<SharedHost>, req: Request, next: Next) -> Result<Response> {
    if !native(req.headers()) {
        return Err(Error::Http(403));
    }
    let token = single(req.headers(), "authorization")
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(Error::Http(401))?;
    let auth = authenticate(&host, PeerKind::App, token, None)?;
    authorized(auth, req, next).await
}

async fn transfer_auth(State(host): State<SharedHost>, mut req: Request, next: Next) -> Result<Response> {
    if !native(req.headers()) {
        return Err(Error::Http(403));
    }
    let token = single(req.headers(), "authorization")
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(Error::Http(401))?;
    let auth = authenticate(&host, PeerKind::App, token, None)?;
    if !link_core::policy::check_transfer_access(auth.peer.role, auth.peer.kind) {
        return Err(Error::Http(403));
    }
    let transfers = lock_host(&host)?.transfers.clone().ok_or(Error::Http(503))?;
    req.extensions_mut().insert(transfers);
    req.extensions_mut().insert(auth.peer.clone());
    authorized(auth, req, next).await
}

async fn sync_auth(State(host): State<SharedHost>, mut req: Request, next: Next) -> Result<Response> {
    if !native(req.headers()) {
        return Err(Error::Http(403));
    }
    let token = single(req.headers(), "authorization")
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(Error::Http(401))?;
    let auth = authenticate(&host, PeerKind::App, token, None)?;
    if !link_core::policy::check_transfer_access(auth.peer.role, auth.peer.kind) {
        return Err(Error::Http(403));
    }
    let mailbox = lock_host(&host)?.mailbox.clone().ok_or(Error::Http(503))?;
    req.extensions_mut().insert(mailbox);
    req.extensions_mut().insert(auth.peer.clone());
    authorized(auth, req, next).await
}

async fn browser_auth(State(host): State<SharedHost>, req: Request, next: Next) -> Result<Response> {
    let auth = browser_session(&host, &req)?;
    authorized(auth, req, next).await
}

fn browser_session(host: &SharedHost, req: &Request) -> Result<Auth> {
    if !is_same_origin(req) {
        return Err(Error::Http(403));
    }
    let mut cookies = single(req.headers(), "cookie")
        .unwrap_or_default()
        .split(';')
        .filter_map(|s| s.trim().strip_prefix("__Host-sc_link="));
    let token = cookies.next().filter(|_| cookies.next().is_none()).ok_or(Error::Http(401))?;
    let csrf = if req.method() == Method::POST || req.uri().path() == "/link/v1/events" {
        if single(req.headers(), "origin") != single(req.headers(), "host").map(|h| format!("https://{h}")).as_deref() {
            return Err(Error::Http(403));
        }
        Some(single(req.headers(), "x-sandcastle-link").ok_or(Error::Http(403))?)
    } else {
        None
    };
    authenticate(host, PeerKind::Browser, token, csrf)
}

#[derive(Clone)]
struct Auth {
    data: Arc<PeerSessionData>,
    peer: PeerRecord,
    csrf: Option<String>,
    cancelled: watch::Receiver<()>,
}

fn authenticate(shared: &SharedHost, kind: PeerKind, token: &str, csrf: Option<&str>) -> Result<Auth> {
    let mut host = lock_host(shared)?;
    let mut found = None;
    for (i, peer) in host.state.peers.iter().enumerate() {
        if verify_token_hash(token, &peer.token_sha256_hex) && peer.kind == kind {
            found = Some(i);
        }
    }
    let index = found.ok_or(Error::Http(401))?;
    let mut peer = host.state.peers[index].clone();
    if kind == PeerKind::Browser {
        peer.role = LinkRole::Chat;
    }
    let staging = host.staging.clone();
    let session = host.sessions.entry(peer.peer_id.clone()).or_insert_with(|| PeerSession {
        data: PeerSessionData::new(&peer, &staging),
        cancel: watch::channel(()).0,
        csrf: (kind == PeerKind::Browser).then(|| generate_random_token().to_string()),
    });
    if let Some(submitted) = csrf {
        if !session
            .csrf
            .as_ref()
            .is_some_and(|expected| verify_token_hash(submitted, &sha256_token_hex(expected)))
        {
            return Err(Error::Http(403));
        }
    }
    let auth = Auth {
        data: session.data.clone(),
        peer,
        csrf: session.csrf.clone(),
        cancelled: session.cancel.subscribe(),
    };
    let time = now();
    if time.saturating_sub(auth.peer.last_seen_at_ms) >= 60_000 {
        host.state.peers[index].last_seen_at_ms = time;
        save(&host.dir, STATE_FILE, &host.state)?;
    }
    Ok(auth)
}

async fn authorized(auth: Auth, mut req: Request, next: Next) -> Result<Response> {
    let mut cancelled = auth.cancelled.clone();
    req.extensions_mut().insert(auth);
    tokio::select! {
        biased;
        _ = cancelled.changed() => Err(Error::Http(401)),
        response = next.run(req) => Ok(response),
    }
}

async fn ping(State(shared): State<SharedHost>, Extension(auth): Extension<Auth>) -> Result<Json<LinkPingV1>> {
    let host = lock_host(&shared)?;
    Ok(Json(LinkPingV1 {
        host_name: host.state.host_name.clone(),
        spki_sha256: identity::encode_spki_hex(&host.spki),
        peer_id: auth.peer.peer_id,
        role: auth.peer.role.into(),
        peer_kind: match auth.peer.kind {
            PeerKind::Browser => LinkPeerKindV1::Browser,
            PeerKind::App => LinkPeerKindV1::App,
        },
    }))
}

async fn csrf(Extension(auth): Extension<Auth>) -> Result<Json<serde_json::Value>> {
    Ok(Json(serde_json::json!({"csrfToken": auth.csrf.ok_or(Error::Http(401))?})))
}

/// Ends this browser for good: the host forgets it and the cookie is cleared, so a reload asks again.
async fn browser_logout(State(shared): State<SharedHost>, Extension(auth): Extension<Auth>) -> Result<Response> {
    lock_host(&shared)?.forget_peer(&auth.peer.peer_id)?;
    let cleared = HeaderValue::from_static("__Host-sc_link=; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0");
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cleared)]).into_response())
}

fn app_credentials(host: &mut Host, minted: MintedAppPeer) -> Result<Json<PairQrResponse>> {
    let response = PairQrResponse {
        peer_id: minted.peer.peer_id.clone(),
        role: minted.peer.role,
        link_token: minted.link_token.to_string(),
        host_name: host.state.host_name.clone(),
        spki_sha256: identity::encode_spki_hex(&host.spki),
    };
    host.insert_peer(minted.peer)?;
    Ok(Json(response))
}

async fn pair_qr(State(shared): State<SharedHost>, Json(data): Json<PairQrRequest>) -> Result<Json<PairQrResponse>> {
    let mut host = lock_host(&shared)?;
    let count = host.state.peers.len();
    let minted = host
        .pairing
        .redeem_app_qr(&data.pairing_id, &data.app_qr_code, &data.client_name, count, now())?;
    app_credentials(&mut host, minted)
}

async fn start(State(shared): State<SharedHost>, Json(data): Json<SpakeStartRequest>) -> Result<Json<SpakeStartResponse>> {
    let msg = B64.decode(data.client_spake_msg).map_err(|_| LinkError::Spake2VerificationFailed)?;
    let mut host = lock_host(&shared)?;
    let count = host.state.peers.len();
    let spki = host.spki;
    let out = host.pairing.start_spake2(&data.pairing_id, &data.client_name, &msg, &spki, count, now())?;
    Ok(Json(SpakeStartResponse {
        attempt_id: out.attempt_id,
        server_spake_msg: B64.encode(out.server_spake_msg),
        host_mac: B64.encode(out.host_mac),
        role: out.role,
    }))
}

// The finish and QR response schemas are identical.
async fn finish(State(shared): State<SharedHost>, Json(data): Json<SpakeFinishRequest>) -> Result<Json<PairQrResponse>> {
    let mac = identity::decode_spki_base64url(&data.client_mac).map_err(|_| LinkError::Spake2VerificationFailed)?;
    let mut host = lock_host(&shared)?;
    let count = host.state.peers.len();
    let minted = host.pairing.finish_spake2(&data.pairing_id, &data.attempt_id, &mac, count, now())?;
    app_credentials(&mut host, minted)
}

async fn browser_pair(
    State(shared): State<SharedHost>,
    ConnectInfo(remote): ConnectInfo<Remote>,
    headers: HeaderMap,
    Json(data): Json<BrowserPairRequest>,
) -> Result<Json<serde_json::Value>> {
    let mut host = lock_host(&shared)?;
    let count = host.state.peers.len();
    let input = BrowserBootstrapInput {
        pairing_id: data.pairing_id.as_deref(),
        code: &data.code,
        client_name: data.client_name.as_deref(),
        user_agent: single(&headers, "user-agent").unwrap_or_default(),
        remote_ip: &remote.0.to_string(),
    };
    let pending = host.pairing.start_browser_bootstrap(input, count, now())?;
    let secret = generate_random_token();
    host.poll = Some(BrowserPoll {
        id: pending.request_id.clone(),
        secret_hash: sha256_token_hex(&secret),
        expires: pending.expires_at_ms,
        decision: Decision::Pending,
    });
    Ok(Json(serde_json::json!({
        "requestId": pending.request_id, "pollSecret": secret.as_str(), "status": BrowserPairStatus::PendingHostApproval,
        "expiresAtMs": pending.expires_at_ms,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PollRequest {
    request_id: String,
    poll_secret: String,
}

async fn browser_poll(State(shared): State<SharedHost>, Json(data): Json<PollRequest>) -> Result<Response> {
    let mut host = lock_host(&shared)?;
    let poll = host
        .poll
        .as_ref()
        .filter(|p| p.id == data.request_id && verify_token_hash(&data.poll_secret, &p.secret_hash))
        .ok_or(Error::Http(401))?;
    let mut body = BrowserPairResponse {
        request_id: data.request_id,
        expires_at_ms: poll.expires,
        status: BrowserPairStatus::PendingHostApproval,
        csrf_token: None,
    };
    if now() >= poll.expires {
        host.cancel_pairing();
        body.status = BrowserPairStatus::Expired;
    } else if !matches!(poll.decision, Decision::Pending) {
        let poll = host.poll.take().ok_or(Error::Http(401))?;
        if let Decision::Approved(minted) = poll.decision {
            let cookie = format!("__Host-sc_link={}; Secure; HttpOnly; SameSite=Strict; Path=/", minted.cookie_token.as_str());
            let id = minted.peer.peer_id.clone();
            body.csrf_token = Some(minted.csrf_token.to_string());
            body.status = BrowserPairStatus::Approved;
            let data = PeerSessionData::new(&minted.peer, &host.staging);
            host.insert_peer(minted.peer)?;
            host.sessions.insert(
                id,
                PeerSession {
                    data,
                    cancel: watch::channel(()).0,
                    csrf: body.csrf_token.clone(),
                },
            );
            return Ok(([(header::SET_COOKIE, cookie)], Json(body)).into_response());
        }
        body.status = BrowserPairStatus::Rejected;
    }
    Ok(Json(body).into_response())
}

fn failure(status: u16, err: IpcErrorV1) -> Response {
    (StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), Json(err)).into_response()
}

async fn remote_auth(state: State<SharedHost>, req: Request, next: Next) -> Response {
    match ping_auth(state, req, next).await {
        Ok(response) => response,
        Err(e) => failure(
            match e {
                Error::Http(n) => n,
                _ => 503,
            },
            e.into(),
        ),
    }
}

async fn remote_rpc(
    State(host): State<SharedHost>,
    Extension(auth): Extension<Auth>,
    axum::extract::Path(cmd): axum::extract::Path<String>,
    req: Request,
) -> Response {
    let Ok(_permit) = auth.data.limit.try_acquire() else {
        return failure(429, Error::Local("LINK_BUSY").into());
    };
    if !single(req.headers(), "content-type")
        .and_then(|s| s.split(';').next())
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/json"))
    {
        return failure(415, Error::Local("LINK_JSON_REQUIRED").into());
    }
    let authority = single(req.headers(), "host").unwrap_or_default().to_owned();
    let Ok(body) = axum::body::to_bytes(req.into_body(), 2 * 1024 * 1024).await else {
        return failure(413, Error::Local("LINK_BODY_LIMIT").into());
    };
    let Ok(args) = serde_json::from_slice(&body) else {
        return failure(400, crate::ipc::phase1_commands::invalid());
    };
    match rpc::execute(&host, &auth.data, &authority, &cmd, args).await {
        Ok(mut data) => {
            if auth.peer.role != LinkRole::Manage {
                rpc::redact(&mut data)
            }
            Json(data).into_response()
        }
        Err(mut e) => {
            if auth.peer.role != LinkRole::Manage {
                e.message = e.code.clone();
            }
            failure(if e.code == "LINK_FORBIDDEN" { 403 } else { 400 }, e)
        }
    }
}

async fn remote_events(State(host): State<SharedHost>, Extension(auth): Extension<Auth>) -> Response {
    if auth.peer.role == LinkRole::TransferOnly {
        return failure(403, rpc::denied());
    }
    let Ok(host) = lock_host(&host) else {
        return failure(503, Error::Local("LINK_HOST_OFF").into());
    };
    stream::Subscription::new(&host.events, &auth.data, auth.cancelled).response()
}

async fn remote_bootstrap(State(shared): State<SharedHost>, Extension(auth): Extension<Auth>) -> Response {
    if auth.peer.role == LinkRole::TransferOnly {
        return failure(403, rpc::denied());
    }
    let (db, host_name, view_port) = {
        let Ok(host) = lock_host(&shared) else {
            return failure(503, Error::Local("LINK_HOST_OFF").into());
        };
        (host.db.clone(), host.state.host_name.clone(), host.state.fixed_view_port)
    };
    let unavailable = || failure(503, Error::Local("STORY_STORE_UNAVAILABLE").into());
    let Some(db) = db else { return unavailable() };
    let result = db
        .execute_read(move |tx| {
            let (story_database_id, host_device_id) = tx.query_row(
                "SELECT database_id,device_id FROM story_meta,sync_device_config WHERE story_meta.id=1 AND sync_device_config.id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(link_core::protocol::BootstrapResponse {
                story_database_id,
                host_device_id,
                host_name,
                view_port,
                role: auth.peer.role,
                peer_kind: auth.peer.kind,
                restore_generation: story_core::current_restore_generation(tx)? as u64,
                visibility_epoch: story_core::current_visibility_epoch(tx)? as u64,
            })
        })
        .await;
    match result {
        Ok(data) => Json(data).into_response(),
        Err(_) => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn browser_post_requires_both_origin_and_session_csrf() {
        let f = super::super::tests::Fixture::new().await;
        let control = f.manager.control().await.unwrap();
        let shared = &control.running.as_ref().unwrap().host;
        let token = generate_random_token();
        let peer = PeerRecord {
            peer_id: "browser".into(),
            name: "Browser".into(),
            kind: PeerKind::Browser,
            role: LinkRole::Manage,
            token_sha256_hex: sha256_token_hex(&token),
            created_at_ms: now(),
            last_seen_at_ms: now(),
            user_agent: None,
            remote_ip: None,
        };
        lock_host(shared).unwrap().insert_peer(peer).unwrap();
        let session = authenticate(shared, PeerKind::Browser, &token, None).unwrap();
        assert_eq!(session.peer.role, LinkRole::Chat);
        let csrf = session.csrf.unwrap();
        let post = |origin: &str, submitted: Option<&str>| {
            let mut request = axum::http::Request::post("/")
                .header("host", "127.0.0.1")
                .header("origin", origin)
                .header("sec-fetch-site", "same-origin")
                .header("cookie", format!("__Host-sc_link={}", token.as_str()));
            if let Some(value) = submitted {
                request = request.header("x-sandcastle-link", value);
            }
            browser_session(shared, &request.body(axum::body::Body::empty()).unwrap())
        };
        assert!(matches!(post("https://127.0.0.1", None), Err(Error::Http(403))));
        assert!(matches!(post("https://127.0.0.1", Some("invalid")), Err(Error::Http(403))));
        assert!(matches!(post("https://evil.test", Some(&csrf)), Err(Error::Http(403))));
        assert!(post("https://127.0.0.1", Some(&csrf)).is_ok());
    }
}
