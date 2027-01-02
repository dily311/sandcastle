//! Google Drive OAuth2 PKCE (S256) authorization & loopback callback flow.
//!
//! Desktop clients bind an ephemeral `127.0.0.1:0` loopback listener automatically;
//! mobile/Android clients may pass a custom `redirect_uri` and complete with the
//! deep-link `code` + `state`.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::RngCore;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
};
use zeroize::Zeroizing;

use crate::{
    config::{Context, Input},
    Result,
};

const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const DRIVE_APPDATA_SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const SESSION_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
pub struct OAuthStartOptions {
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: Option<String>,
    pub login_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthStartResult {
    pub session_id: String,
    pub auth_url: String,
    pub state: String,
    pub redirect_uri: String,
    pub loopback_active: bool,
}

#[derive(Debug, Clone)]
pub struct OAuthCompleteOptions {
    pub session_id: String,
    pub code: Option<String>,
    pub state: Option<String>,
    pub timeout_secs: Option<u32>,
    pub token_endpoint_override: Option<String>,
}

#[derive(Debug)]
struct LoopbackPayload {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

struct PendingSession {
    client_id: String,
    client_secret: Option<Zeroizing<String>>,
    code_verifier: Zeroizing<String>,
    state: String,
    redirect_uri: String,
    created_at: Instant,
    rx: Option<oneshot::Receiver<LoopbackPayload>>,
}

#[derive(Default)]
pub struct OAuthSessionManager {
    sessions: Mutex<HashMap<String, PendingSession>>,
}

fn random_urlsafe(byte_len: usize) -> String {
    let mut buf = vec![0u8; byte_len];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(&buf)
}

fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn parse_callback_request(req: &str) -> LoopbackPayload {
    let mut code = None;
    let mut state = None;
    let mut error = None;
    if let Some(first_line) = req.lines().next() {
        let mut parts = first_line.split_whitespace();
        let _method = parts.next();
        if let Some(target) = parts.next() {
            let full = format!("http://127.0.0.1{target}");
            if let Ok(url) = Url::parse(&full) {
                for (k, v) in url.query_pairs() {
                    match k.as_ref() {
                        "code" => code = Some(v.into_owned()),
                        "state" => state = Some(v.into_owned()),
                        "error" => error = Some(v.into_owned()),
                        _ => {}
                    }
                }
            }
        }
    }
    LoopbackPayload { code, state, error }
}

async fn run_loopback_once(listener: TcpListener, tx: oneshot::Sender<LoopbackPayload>) {
    let Ok(Ok((mut socket, _))) = tokio::time::timeout(SESSION_TTL, listener.accept()).await else {
        return;
    };
    let mut buf = [0u8; 8192];
    let n = match tokio::time::timeout(Duration::from_secs(5), socket.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let payload = parse_callback_request(&req);
    let ok = payload.code.is_some() && payload.error.is_none();
    let html = if ok {
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Sandcastle</title></head>\
         <body style=\"font-family:sans-serif;padding:2rem;text-align:center\">\
         <h2>Google Drive 연결 완료 / Connected</h2>\
         <p>이 창을 닫고 Sandcastle 앱으로 돌아가 주세요. You may close this tab.</p>\
         </body></html>"
    } else {
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Sandcastle</title></head>\
         <body style=\"font-family:sans-serif;padding:2rem;text-align:center\">\
         <h2>인증이 취소되었거나 실패했습니다 / Authorization Cancelled</h2>\
         <p>Sandcastle 앱으로 돌아가 다시 시도해 주세요.</p>\
         </body></html>"
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = socket.write_all(response.as_bytes()).await;
    let _ = socket.shutdown().await;
    let _ = tx.send(payload);
}

#[derive(Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    refresh_token: Option<String>,
}

impl OAuthSessionManager {
    fn gc_expired(&self) {
        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, s| s.created_at.elapsed() < SESSION_TTL);
    }

    pub async fn start(&self, opts: OAuthStartOptions) -> Result<OAuthStartResult> {
        self.gc_expired();
        let client_id = opts.client_id.trim().to_owned();
        if client_id.is_empty() {
            return Err(story_core::INVALID);
        }
        let code_verifier = Zeroizing::new(random_urlsafe(32));
        let challenge = pkce_challenge_s256(&code_verifier);
        let state = random_urlsafe(24);
        let session_id = uuid::Uuid::new_v4().to_string();

        let (redirect_uri, loopback_active, rx) = match opts
            .redirect_uri
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(custom) => (custom.to_owned(), false, None),
            None => {
                let listener = TcpListener::bind("127.0.0.1:0")
                    .await
                    .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_LOOPBACK_FAILED"))?;
                let port = listener
                    .local_addr()
                    .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_LOOPBACK_FAILED"))?
                    .port();
                let uri = format!("http://127.0.0.1:{port}/callback");
                let (tx, rx) = oneshot::channel();
                tokio::spawn(run_loopback_once(listener, tx));
                (uri, true, Some(rx))
            }
        };

        let mut url = Url::parse(GOOGLE_AUTH_ENDPOINT).map_err(|_| story_core::INVALID)?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("client_id", &client_id)
                .append_pair("redirect_uri", &redirect_uri)
                .append_pair("response_type", "code")
                .append_pair("scope", DRIVE_APPDATA_SCOPE)
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent")
                .append_pair("state", &state)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            if let Some(hint) = opts
                .login_hint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                q.append_pair("login_hint", hint);
            }
        }

        let session = PendingSession {
            client_id,
            client_secret: opts
                .client_secret
                .filter(|s| !s.trim().is_empty())
                .map(Zeroizing::new),
            code_verifier,
            state: state.clone(),
            redirect_uri: redirect_uri.clone(),
            created_at: Instant::now(),
            rx,
        };
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session_id.clone(), session);

        Ok(OAuthStartResult {
            session_id,
            auth_url: url.into(),
            state,
            redirect_uri,
            loopback_active,
        })
    }

    pub async fn complete(
        &self,
        ctx: &Context,
        opts: OAuthCompleteOptions,
    ) -> Result<serde_json::Value> {
        self.gc_expired();
        let session = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(opts.session_id.trim())
            .ok_or(story_core::StoryCoreError::Domain(
                "OAUTH_SESSION_NOT_FOUND",
            ))?;

        let (code, returned_state) = match opts
            .code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(manual_code) => (manual_code.to_owned(), opts.state.unwrap_or_default()),
            None => {
                let rx = session
                    .rx
                    .ok_or(story_core::StoryCoreError::Domain("OAUTH_CODE_REQUIRED"))?;
                let timeout =
                    Duration::from_secs(u64::from(opts.timeout_secs.unwrap_or(120).clamp(5, 300)));
                let payload = tokio::time::timeout(timeout, rx)
                    .await
                    .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_TIMEOUT"))?
                    .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_CANCELLED"))?;
                if payload.error.is_some() {
                    return Err(story_core::StoryCoreError::Domain("OAUTH_DENIED"));
                }
                let c = payload
                    .code
                    .ok_or(story_core::StoryCoreError::Domain("OAUTH_CODE_REQUIRED"))?;
                (c, payload.state.unwrap_or_default())
            }
        };

        if !constant_time_eq(returned_state.as_bytes(), session.state.as_bytes()) {
            return Err(story_core::StoryCoreError::Domain("OAUTH_STATE_MISMATCH"));
        }

        let endpoint = opts
            .token_endpoint_override
            .as_deref()
            .unwrap_or(GOOGLE_TOKEN_ENDPOINT);
        let mut form: Vec<(&str, &str)> = vec![
            ("code", &code),
            ("client_id", &session.client_id),
            ("redirect_uri", &session.redirect_uri),
            ("grant_type", "authorization_code"),
            ("code_verifier", &session.code_verifier),
        ];
        if let Some(ref secret) = session.client_secret {
            form.push(("client_secret", secret.as_str()));
        }

        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_EXCHANGE_FAILED"))?;
        let resp = client
            .post(endpoint)
            .form(&form)
            .send()
            .await
            .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_EXCHANGE_FAILED"))?;
        if !resp.status().is_success() {
            return Err(story_core::StoryCoreError::Domain("OAUTH_EXCHANGE_FAILED"));
        }
        let body: TokenEndpointResponse = resp
            .json()
            .await
            .map_err(|_| story_core::StoryCoreError::Domain("OAUTH_EXCHANGE_FAILED"))?;
        if body.access_token.trim().is_empty() {
            return Err(story_core::StoryCoreError::Domain("OAUTH_EXCHANGE_FAILED"));
        }

        let token_json = serde_json::json!({
            "access_token": body.access_token,
            "refresh_token": body.refresh_token,
            "client_secret": session.client_secret.as_ref().map(|s| s.as_str()),
        })
        .to_string();

        ctx.configure(Input {
            target_kind: "google_drive".into(),
            folder_path: None,
            drive_client_id: Some(session.client_id),
            drive_account_hint: None,
            lan_peer_id: None,
            lan_target_key: None,
            passphrase: None,
            drive_token_json: Some(token_json),
            clear_passphrase: None,
            clear_drive_token: None,
        })
        .await?;
        ctx.status().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_core::InMemorySecretStore;
    use std::sync::Arc;

    #[tokio::test]
    async fn oauth_pkce_loopback_and_mock_token_exchange_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::test_db(dir.path());
        let secrets = Arc::new(InMemorySecretStore::default());
        let ctx = Context {
            db,
            data_dir: dir.path().to_path_buf(),
            secrets,
        };
        let mgr = OAuthSessionManager::default();

        // Start a mock token endpoint on localhost
        let token_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let token_port = token_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut sock, _) = token_listener.accept().await.unwrap();
            let mut buf = [0u8; 4096];
            let n = sock.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.contains("code=test-auth-code"));
            assert!(req.contains("code_verifier="));
            let body = r#"{"access_token":"ya29.mock-access","refresh_token":"1//mock-refresh"}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
        });

        let started = mgr
            .start(OAuthStartOptions {
                client_id: "test-client-id.apps.googleusercontent.com".into(),
                client_secret: Some("test-secret".into()),
                redirect_uri: None,
                login_hint: Some("user@example.com".into()),
            })
            .await
            .unwrap();
        assert!(started.loopback_active);
        assert!(started.auth_url.contains("code_challenge_method=S256"));
        assert!(started.auth_url.contains("drive.appdata"));

        // Simulate browser redirecting back to the ephemeral loopback listener
        let cb_url = format!(
            "{}?code=test-auth-code&state={}",
            started.redirect_uri, started.state
        );
        let resp = Client::new().get(&cb_url).send().await.unwrap();
        assert!(resp.status().is_success());

        let status = mgr
            .complete(
                &ctx,
                OAuthCompleteOptions {
                    session_id: started.session_id,
                    code: None,
                    state: None,
                    timeout_secs: Some(10),
                    token_endpoint_override: Some(format!("http://127.0.0.1:{token_port}/token")),
                },
            )
            .await
            .unwrap();
        assert_eq!(status["targetKind"], "google_drive");
        assert_eq!(status["hasDriveToken"], true);
    }
}
