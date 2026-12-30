//! Isolated YouTube player. Never register this page as a Tauri scheme.
use crate::{
    app_settings::{AppSettingsPatchV1, AppSettingsService, AppSettingsV1},
    lifecycle::LifecycleController,
    music::Result,
};
use tokio::sync::Mutex;

pub const PLAYER: &str = include_str!("yt_player.js");
const FORBIDDEN: &str = "MUSIC_EMBED_DISABLED";

#[derive(Default)]
pub struct YtBridgeServer {
    running: Mutex<Option<Session>>,
}
struct Session {
    #[cfg(not(target_os = "android"))]
    url: String,
    #[cfg(not(target_os = "android"))]
    stop: tokio::sync::watch::Sender<bool>,
    #[cfg(not(target_os = "android"))]
    task: tokio::task::JoinHandle<()>,
}
impl YtBridgeServer {
    fn authorize(settings: &AppSettingsService, lifecycle: &LifecycleController) -> Result<()> {
        if !settings.get().music.allow_youtube_embed || lifecycle.is_draining_or_authorized() {
            return Err(FORBIDDEN);
        }
        Ok(())
    }
    pub async fn update(&self, settings: &AppSettingsService, patch: AppSettingsPatchV1) -> Result<AppSettingsV1> {
        let mut running = self.running.lock().await;
        let revoke = patch.music.as_ref().is_some_and(|m| !m.allow_youtube_embed);
        let saved = settings.update(patch).map_err(|e| match e {
            crate::app_settings::AppSettingsError::EpubWriteInProgress => "EPUB_WRITE_IN_PROGRESS",
            crate::app_settings::AppSettingsError::Io(_) => "APP_SETTINGS_IO_ERROR",
        })?;
        if revoke {
            Self::stop(&mut running).await;
        }
        Ok(saved)
    }
    pub async fn shutdown(&self) {
        let mut running = self.running.lock().await;
        Self::stop(&mut running).await;
    }
    async fn stop(running: &mut Option<Session>) {
        #[cfg(not(target_os = "android"))]
        if let Some(mut session) = running.take() {
            let _ = session.stop.send(true);
            if tokio::time::timeout(std::time::Duration::from_millis(500), &mut session.task).await.is_err() {
                session.task.abort();
            }
        }
        #[cfg(target_os = "android")]
        {
            running.take();
            let _ = crate::android_bridge::youtube("close", serde_json::Value::Null);
        }
    }
    pub async fn control(&self, state: &crate::AppState, cmd: &str, input: serde_json::Value) -> Result<()> {
        let _guard = self.running.lock().await;
        if cmd != "close" {
            Self::authorize(&state.settings, &state.lifecycle)?;
        }
        #[cfg(target_os = "android")]
        return crate::android_bridge::youtube(cmd, input);
        #[cfg(not(target_os = "android"))]
        {
            let _ = input;
            if cmd == "close" {
                Ok(())
            } else {
                Err("MUSIC_PLATFORM_UNSUPPORTED")
            }
        }
    }
    pub async fn url(&self, settings: &AppSettingsService, lifecycle: &LifecycleController, parent: &str) -> Result<String> {
        let mut running = self.running.lock().await;
        Self::authorize(settings, lifecycle)?;
        if !crate::music_protocol::allowed(parent, cfg!(dev), true) {
            return Err(FORBIDDEN);
        }
        #[cfg(target_os = "android")]
        {
            let _ = &mut running;
            Err("MUSIC_PLATFORM_UNSUPPORTED")
        }
        #[cfg(not(target_os = "android"))]
        {
            if let Some(session) = running.as_ref() {
                return Ok(session.url.clone());
            }
            let session = desktop::start(parent).await?;
            let url = session.url.clone();
            *running = Some(session);
            if let Err(err) = Self::authorize(settings, lifecycle) {
                Self::stop(&mut running).await;
                return Err(err);
            }
            Ok(url)
        }
    }
}

#[cfg(not(target_os = "android"))]
mod desktop {
    use super::*;
    use crate::music;
    use axum::{
        http::{StatusCode, Uri},
        response::{Html, IntoResponse, Response},
        routing::get,
        Router,
    };
    use tokio::{net::TcpListener, sync::watch};

    fn page(parent: &str) -> Response {
        let nonce = music::token();
        let policy=format!("default-src 'none'; script-src 'nonce-{nonce}' https://www.youtube.com https://s.ytimg.com; frame-src https://www.youtube-nocookie.com https://www.youtube.com; frame-ancestors {parent}; style-src 'nonce-{nonce}'; connect-src 'self'; base-uri 'none'; form-action 'none'");
        let html = format!(
            r#"<!doctype html><meta charset="utf-8"><style nonce="{nonce}">html,body,#player{{margin:0;width:100%;height:100%;overflow:hidden}}</style><div id="player"></div><script nonce="{nonce}">const expectedParentOrigin="{parent}";{PLAYER}</script>"#
        );
        (
            [
                ("Content-Security-Policy", policy.as_str()),
                ("Referrer-Policy", "strict-origin-when-cross-origin"),
                ("X-Content-Type-Options", "nosniff"),
                ("Cache-Control", "no-store"),
            ],
            Html(html),
        )
            .into_response()
    }

    pub(super) async fn start(parent: &str) -> Result<Session> {
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|_| "MUSIC_BRIDGE_IO")?;
        let addr = listener.local_addr().map_err(|_| "MUSIC_BRIDGE_IO")?;
        let path = format!("/p/{}", music::token());
        let url = format!("http://{addr}{path}#{}", music::token());
        let parent = parent.to_owned();
        let (stop, mut exit) = watch::channel(false);
        let signal = exit.clone();
        let app = Router::new().route(
            &path,
            get(move |uri: Uri| {
                let mut signal = signal.clone();
                let parent = parent.clone();
                async move {
                    if *signal.borrow() {
                        return StatusCode::GONE.into_response();
                    }
                    match uri.query() {
                        None => page(&parent),
                        // A loaded iframe must also tear down when the listener closes.
                        Some("watch") => {
                            let _ = signal.changed().await;
                            StatusCode::NO_CONTENT.into_response()
                        }
                        _ => StatusCode::NOT_FOUND.into_response(),
                    }
                }
            }),
        );
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = exit.changed().await;
                })
                .await;
        });
        Ok(Session { url, stop, task })
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn consent_session_nonce_revocation_and_draining() {
        let tmp = tempfile::tempdir().unwrap();
        let settings = AppSettingsService::open(tmp.path());
        let lifecycle = LifecycleController::new(Default::default());
        let server = YtBridgeServer::default();
        let url = || server.url(&settings, &lifecycle, "http://tauri.localhost");
        let consent = |allow| {
            server.update(
                &settings,
                AppSettingsPatchV1 {
                    music: Some(crate::app_settings::MusicSettingsV1 {
                        allow_youtube_embed: allow,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
        };
        assert!(url().await.is_err());
        consent(true).await.unwrap();
        let (a, b) = tokio::join!(url(), url());
        let first = a.unwrap();
        assert_eq!(first, b.unwrap());
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let bad = format!("{}/p/bad", first.split("/p/").next().unwrap());
        assert_eq!(client.get(bad).send().await.unwrap().status(), 404);
        let get = || client.get(&first).send();
        let response = get().await.unwrap();
        assert_eq!(response.status(), 200);
        let headers = response.headers();
        assert_eq!(headers["referrer-policy"], "strict-origin-when-cross-origin");
        let policy = headers["content-security-policy"].to_str().unwrap().to_owned();
        assert!(
            policy.contains("script-src 'nonce-")
                && policy.contains("frame-ancestors http://tauri.localhost")
                && policy.contains("https://www.youtube-nocookie.com")
        );
        assert_ne!(get().await.unwrap().headers()["content-security-policy"], policy);
        let body = response.text().await.unwrap();
        for check in [
            "e.origin === expectedParentOrigin",
            "e.source === window.parent",
            "d.token !== token",
            "d.playGen !== playGen",
            "d.playGen <= playGen",
        ] {
            assert!(body.contains(check));
        }
        consent(false).await.unwrap();
        assert!(get().await.is_err());
        assert!(url().await.is_err());
        consent(true).await.unwrap();
        assert_ne!(first, url().await.unwrap());
        lifecycle.try_begin_draining();
        assert!(url().await.is_err());
        tokio::time::timeout(std::time::Duration::from_secs(1), server.shutdown()).await.unwrap();
        assert!(server.running.lock().await.is_none());
    }
}
