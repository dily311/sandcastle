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

static PAGES: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());

/// The address `html` can be seen at, for a moment.
pub fn register(html: String) -> s::Result<String> {
    if html.len() > MOST_BYTES {
        return Err(s::StoryCoreError::Domain("PAGE_TOO_LARGE"));
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let mut pages = PAGES.lock().unwrap_or_else(PoisonError::into_inner);
    pages.push_back((id.clone(), html));
    if pages.len() > MOST_PAGES {
        pages.pop_front();
    }
    Ok(if cfg!(any(windows, target_os = "android")) {
        format!("http://{SCHEME}.localhost/{id}")
    } else {
        format!("{SCHEME}://localhost/{id}")
    })
}

/// Only the script of the app runs, and only pictures and sound come from outside.
fn policy(nonce: &str) -> String {
    let media = "https: data: blob:";
    format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src {media}; media-src {media}; font-src data:; connect-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'"
    )
}

pub fn answer(request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let id = request.uri().path().trim_start_matches('/');
    let pages = PAGES.lock().unwrap_or_else(PoisonError::into_inner);
    let html = pages.iter().find(|(known, _)| known == id).map(|(_, html)| html.clone());
    drop(pages);
    let ancestors = if cfg!(dev) {
        "http://localhost:1420 http://127.0.0.1:1420"
    } else {
        "tauri://localhost http://tauri.localhost https://tauri.localhost"
    };
    page(html, ancestors)
}
pub(crate) fn page(html: Option<String>, ancestors: &str) -> Response<Vec<u8>> {
    let status = if html.is_some() { StatusCode::OK } else { StatusCode::NOT_FOUND };
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><script nonce=\"{nonce}\">addEventListener(\"DOMContentLoaded\",()=>{HEIGHT})</script>{}",
        html.unwrap_or_default()
    );
    Response::builder()
        .status(status)
        .header("Content-Type", "text/html; charset=utf-8")
        .header(
            "Content-Security-Policy",
            format!("{}; sandbox allow-scripts; frame-ancestors {ancestors}", policy(&nonce)),
        )
        .header("X-Content-Type-Options", "nosniff")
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

        // Pages do not pile up.
        for _ in 0..MOST_PAGES {
            register("more".into()).unwrap();
        }
        assert_eq!(get(&url).0, StatusCode::NOT_FOUND);
        assert!(register("x".repeat(MOST_BYTES + 1)).is_err());
    }
}
