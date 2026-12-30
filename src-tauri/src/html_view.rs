//! Pages that show pictures and sound from outside.
//!
//! A `srcdoc` frame inherits the policy of the app window, which lets nothing in from outside.
//! These pages come from an address of their own, so only their own answer allows HTTPS media.
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use story_core as s;
use tauri::http::{Request, Response, StatusCode};

pub const SCHEME: &str = "htmlview";
/// A page is asked for right after it is registered.
const MOST_PAGES: usize = 64;
const MOST_BYTES: usize = 2 * 1024 * 1024;
/// The app cannot look inside such a page, so the page tells how tall it is.
const HEIGHT: &str = r#"(()=>{const tell=()=>parent.postMessage({height:Math.ceil(document.body.getBoundingClientRect().height)},"*");new ResizeObserver(tell).observe(document.body);addEventListener("load",tell);addEventListener("click",e=>e.target.closest?.("a")&&e.preventDefault(),true);tell()})()"#;

/// Scripts that came with a page have no way out: no network, no other frame, and no peers.
const ALONE: &str =
    r#"for(const k of["RTCPeerConnection","webkitRTCPeerConnection","RTCDataChannel"])try{Object.defineProperty(window,k,{value:undefined})}catch{}"#;

#[derive(Clone)]
pub(crate) struct Page {
    pub html: String,
    /// Its own scripts run. Then pictures come from outside only when the person lets them everywhere,
    /// because asking for one can tell something.
    pub scripts: Option<Scripts>,
}
#[derive(Clone, Copy)]
pub(crate) struct Scripts {
    pub outside: bool,
}

static PAGES: Mutex<VecDeque<(String, Page)>> = Mutex::new(VecDeque::new());

/// The address `html` can be seen at, for a moment.
pub fn register(html: String) -> s::Result<String> {
    keep(Page { html, scripts: None })
}
/// What the app puts into its window reaches every frame inside it, with the key to its commands.
/// WebView2 hears only the top page, so on Windows the key opens nothing. An old Android WebView
/// tells no frame from another, so there these scripts stay off.
pub fn register_scripts(html: String, outside: bool) -> s::Result<String> {
    if cfg!(target_os = "android") {
        return Err(s::StoryCoreError::Domain("PAGE_SCRIPTS_OFF"));
    }
    keep(Page {
        html,
        scripts: Some(Scripts { outside }),
    })
}
fn keep(page: Page) -> s::Result<String> {
    if page.html.len() > MOST_BYTES {
        return Err(s::StoryCoreError::Domain("PAGE_TOO_LARGE"));
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let mut pages = PAGES.lock().unwrap_or_else(PoisonError::into_inner);
    pages.push_back((id.clone(), page));
    if pages.len() > MOST_PAGES {
        pages.pop_front();
    }
    Ok(if cfg!(any(windows, target_os = "android")) {
        format!("http://{SCHEME}.localhost/{id}")
    } else {
        format!("{SCHEME}://localhost/{id}")
    })
}

/// Without `scripts` only the script of the app runs, and only pictures and sound come from outside.
fn policy(nonce: &str, scripts: Option<Scripts>) -> String {
    let media = match scripts {
        Some(Scripts { outside: false }) => "data: blob:",
        _ => "https: data: blob:",
    };
    let script = match scripts {
        Some(_) => "'unsafe-inline'".to_owned(),
        None => format!("'nonce-{nonce}'"),
    };
    format!(
        "default-src 'none'; script-src {script}; style-src 'unsafe-inline'; img-src {media}; media-src {media}; font-src data:; connect-src 'none'; frame-src 'none'; worker-src 'none'; form-action 'none'; base-uri 'none'"
    )
}

pub fn answer(request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let id = request.uri().path().trim_start_matches('/');
    let pages = PAGES.lock().unwrap_or_else(PoisonError::into_inner);
    let found = pages.iter().find(|(known, _)| known == id).map(|(_, page)| page.clone());
    drop(pages);
    let ancestors = if cfg!(dev) {
        "http://localhost:1420 http://127.0.0.1:1420"
    } else {
        "tauri://localhost http://tauri.localhost https://tauri.localhost"
    };
    page(found, ancestors)
}
pub(crate) fn page(found: Option<Page>, ancestors: &str) -> Response<Vec<u8>> {
    let status = if found.is_some() { StatusCode::OK } else { StatusCode::NOT_FOUND };
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let (html, scripts) = found.map_or_else(Default::default, |p| (p.html, p.scripts));
    let alone = if scripts.is_some() { ALONE } else { "" };
    let body =
        format!("<!doctype html><meta charset=\"utf-8\"><script nonce=\"{nonce}\">{alone}addEventListener(\"DOMContentLoaded\",()=>{HEIGHT})</script>{html}");
    Response::builder()
        .status(status)
        .header("Content-Type", "text/html; charset=utf-8")
        .header(
            "Content-Security-Policy",
            format!("{}; sandbox allow-scripts; frame-ancestors {ancestors}", policy(&nonce, scripts)),
        )
        .header("X-Content-Type-Options", "nosniff")
        .header("X-DNS-Prefetch-Control", "off")
        .header("Referrer-Policy", "no-referrer")
        .header("Cache-Control", "no-store")
        .body(body.into_bytes())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &str) -> (StatusCode, String, String) {
        let response = answer(&Request::builder().uri(url).body(vec![]).unwrap());
        let header = |name: &str| response.headers()[name].to_str().unwrap().to_owned();
        assert_eq!(header("Referrer-Policy"), "no-referrer");
        let policy = header("Content-Security-Policy");
        (response.status(), policy, String::from_utf8(response.into_body()).unwrap())
    }

    #[test]
    fn only_media_come_in_and_only_our_script_runs() {
        let url = register("<img src=\"https://a.test/x.png\"><script>alert(1)</script>".into()).unwrap();
        let (status, policy, body) = get(&url);
        assert_eq!(status, StatusCode::OK);
        assert!(policy.contains("sandbox allow-scripts; frame-ancestors "));
        assert!(body.contains("https://a.test/x.png"));
        let part = |name: &str| policy.split("; ").find(|p| p.starts_with(name)).unwrap().to_owned();
        for name in ["img-src", "media-src"] {
            assert!(part(name).contains("https:") && !part(name).contains("http:"));
        }
        for name in ["style-src", "font-src", "script-src", "connect-src", "default-src"] {
            assert!(!part(name).contains("https:"));
        }
        let nonce = part("script-src").split('\'').nth(1).unwrap().replace("nonce-", "");
        assert_eq!(body.matches(&nonce).count(), 1);
        assert_ne!(get(&url).1, policy, "a nonce is used once");

        // Its own scripts run where they were let in, and still nothing leaves the frame.
        for (outside, media) in [(false, "img-src data: blob:"), (true, "img-src https: data: blob:")] {
            let url = register_scripts("<script>alert(1)</script>".into(), outside).unwrap();
            let (_, policy, body) = get(&url);
            assert!(policy.contains("script-src 'unsafe-inline';") && !policy.contains("nonce-") && !policy.contains("unsafe-eval"));
            assert!(policy.contains(&format!("{media};")) && policy.contains("connect-src 'none'; frame-src 'none'; worker-src 'none'; form-action 'none'"));
            assert!(policy.contains("sandbox allow-scripts; frame-ancestors ") && body.contains("RTCPeerConnection"));
        }

        // Pages do not pile up.
        for _ in 0..MOST_PAGES {
            register("more".into()).unwrap();
        }
        assert_eq!(get(&url).0, StatusCode::NOT_FOUND);
        assert!(register("x".repeat(MOST_BYTES + 1)).is_err());
    }
}
