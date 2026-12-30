use super::*;
use crate::ipc::phase1_commands::error;
use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use server::single;
use std::time::Instant;

pub(super) type Pages = HashMap<String, Page>;
pub(super) struct Page {
    pub peer: String,
    html: String,
    expires: Instant,
    ancestor: String,
}

fn authority(host: &Host, requested: &str, view: bool) -> Option<(String, String)> {
    let main = host.state.fixed_port;
    let other = host.state.fixed_view_port;
    let ip = host.state.last_bind_addrs.iter().find(|ip| {
        let port = if view { other } else { main };
        let bound = SocketAddr::new(**ip, port).to_string();
        requested == bound || (port == 443 && bound.strip_suffix(":443") == Some(requested))
    })?;
    Some((
        format!("https://{}", SocketAddr::new(*ip, main)),
        format!("https://{}", SocketAddr::new(*ip, other)),
    ))
}

pub(super) fn register(shared: &SharedHost, peer: &PeerSessionData, requested: &str, html: String) -> rpc::Reply<String> {
    let mut host = lock_host(shared)?;
    let (ancestor, origin) = authority(&host, requested, false).ok_or_else(rpc::denied)?;
    if peer.kind != PeerKind::Browser || !host.sessions.contains_key(&peer.id) {
        return Err(rpc::denied());
    }
    let now = Instant::now();
    host.pages.retain(|_, page| page.expires > now);
    let own = host.pages.values().filter(|p| p.peer == peer.id);
    if own.clone().count() >= 32 || own.map(|p| p.html.len()).sum::<usize>() + html.len() > 2 * 1024 * 1024 {
        return Err(error("LINK_VIEW_LIMIT"));
    }
    let id = Uuid::new_v4().simple().to_string();
    host.pages.insert(
        id.clone(),
        Page {
            peer: peer.id.clone(),
            html,
            ancestor,
            expires: now + Duration::from_secs(90),
        },
    );
    Ok(format!("{origin}/{id}"))
}

pub(super) fn router(host: SharedHost) -> Router {
    Router::new().fallback(get(view)).with_state(host)
}

async fn view(State(shared): State<SharedHost>, mut req: Request) -> Response {
    req.headers_mut().remove(header::COOKIE);
    let Ok(mut host) = lock_host(&shared) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some((ancestor, _)) = authority(&host, single(req.headers(), "host").unwrap_or_default(), true) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    host.pages.retain(|_, p| p.expires > Instant::now());
    let html = host
        .pages
        .get(req.uri().path().trim_start_matches('/'))
        .filter(|p| p.ancestor == ancestor)
        .map(|p| p.html.clone());
    drop(host);
    crate::html_view::page(html.map(|html| crate::html_view::Page { html, scripts: None }), &ancestor).map(axum::body::Body::from)
}

#[cfg(dev)]
fn asset(_app: Option<tauri::AppHandle>, name: &str) -> Option<(Vec<u8>, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dist").canonicalize().ok()?;
    let path = root.join(name).canonicalize().ok()?;
    if !path.starts_with(root) {
        return None;
    }
    let mime = match path.extension()?.to_str()? {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "json" => "application/json",
        _ => "application/octet-stream",
    };
    Some((fs::read(path).ok()?, mime.into()))
}
#[cfg(not(dev))]
fn asset(app: Option<tauri::AppHandle>, name: &str) -> Option<(Vec<u8>, String)> {
    let asset = app?.asset_resolver().get(name.to_owned())?;
    Some((asset.bytes, asset.mime_type))
}

const LINK_META: &str = r#"<meta name="sandcastle-link" content="v1">"#;

fn inject_link_meta(html: &str) -> String {
    if html.contains("<head>") {
        html.replacen("<head>", &format!("<head>{LINK_META}"), 1)
    } else {
        format!("{LINK_META}{html}")
    }
}

pub(super) async fn spa(State(shared): State<SharedHost>, req: Request) -> Response {
    let headers = req.headers();
    if single(headers, "sec-fetch-site") == Some("cross-site") && single(headers, "sec-fetch-mode") != Some("navigate") {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (app, view) = {
        let Ok(host) = lock_host(&shared) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let Some((_, view)) = authority(&host, single(headers, "host").unwrap_or_default(), false) else {
            return StatusCode::FORBIDDEN.into_response();
        };
        (host.app.clone(), view)
    };
    let name = match req.uri().path() {
        "/" | "/index.html" => "index.html",
        path if path.starts_with("/assets/") && !path.contains("..") && !path.contains(['\\', '%', ':']) => &path[1..],
        _ => return StatusCode::NOT_FOUND.into_response(),
    }
    .to_owned();
    let index = name == "index.html";
    let Ok(Some((mut body, mime))) = tokio::task::spawn_blocking(move || asset(app, &name)).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if index {
        let Ok(html) = String::from_utf8(body) else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        body = inject_link_meta(&html).into_bytes();
    }
    let csp=format!("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data: blob:; connect-src 'self'; frame-src {view}; frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'none'");
    ([(header::CONTENT_TYPE, mime), (header::CONTENT_SECURITY_POLICY, csp)], body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_meta_is_injected_with_or_without_head() {
        assert_eq!(inject_link_meta(""), LINK_META);
        assert_eq!(
            inject_link_meta("<!doctype html><html><head><title>x</title></head></html>"),
            format!("<!doctype html><html><head>{LINK_META}<title>x</title></head></html>")
        );
    }
}
