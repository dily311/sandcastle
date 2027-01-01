//! The detached music view is a small, in-memory mailbox, never a second player.
use super::{contract::IpcErrorV1, phase1_commands::error};
use crate::AppState;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, State};

const LABEL: &str = "music-widget";
const TTL: Duration = Duration::from_secs(3);
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicWidgetStatusV1 {
    Idle,
    Playing,
    Paused,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetSnapshotV1 {
    pub epoch: String,
    pub title: String,
    pub artist: String,
    pub status: MusicWidgetStatusV1,
    pub position: f64,
    pub duration: f64,
    pub can_play: bool,
    pub can_pause: bool,
    pub can_skip: bool,
    pub can_seek: bool,
    pub art: Option<String>,
    pub theme: String,
    pub language: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MusicWidgetActionV1 {
    Play,
    Pause,
    Previous,
    Next,
    Seek {
        seconds: f64,
    },
    Close,
    /// A window-local operation, never forwarded to the main player.
    SetAlwaysOnTop {
        enabled: bool,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetRequestV1 {
    pub epoch: String,
    pub action: MusicWidgetActionV1,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetExchangeV1 {
    pub open: bool,
    pub request: Option<MusicWidgetRequestV1>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetViewV1 {
    pub snapshot: Option<MusicWidgetSnapshotV1>,
    pub always_on_top: bool,
}

fn bounded(n: f64) -> f64 {
    if n.is_finite() {
        n.clamp(0., 86400.)
    } else {
        0.
    }
}
fn text(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(120)
        .collect()
}
fn valid_art(s: &str) -> bool {
    s.len() <= 128 * 1024
        && s.strip_prefix("data:image/jpeg;base64,")
            .is_some_and(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')))
}
fn widget_theme(s: &str) -> &str {
    match s {
        "butter" | "butter-dark" | "white" | "white-dark" | "swiss" | "watercolor" | "wave" | "wave-dark" | "bloom" | "bloom-dark" | "garden"
        | "garden-dark" | "ticket" | "ticket-dark" | "dither-cloud" | "pixel-dusk" | "pixel-dungeon" | "terminal" | "kakao" | "kakao-dark" => s,
        _ if s.ends_with("-dark") => "butter-dark",
        _ => "butter",
    }
}
impl MusicWidgetSnapshotV1 {
    fn sanitize(mut self) -> Option<Self> {
        if self.epoch.is_empty() || self.epoch.len() > 20 || !self.epoch.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        self.title = text(&self.title);
        self.artist = text(&self.artist);
        self.duration = bounded(self.duration);
        self.position = bounded(self.position).min(self.duration);
        self.art = self.art.filter(|s| valid_art(s));
        self.theme = widget_theme(&self.theme).into();
        self.language = if self.language == "en" { "en" } else { "ko" }.into();
        Some(self)
    }
    fn allows(&self, action: MusicWidgetActionV1) -> bool {
        match action {
            MusicWidgetActionV1::Play => self.can_play,
            MusicWidgetActionV1::Pause => self.can_pause,
            MusicWidgetActionV1::Previous | MusicWidgetActionV1::Next => self.can_skip,
            MusicWidgetActionV1::Seek { seconds } => self.can_seek && seconds.is_finite() && seconds >= 0. && seconds <= self.duration,
            MusicWidgetActionV1::Close => true,
            MusicWidgetActionV1::SetAlwaysOnTop { .. } => false,
        }
    }
}
#[derive(Default)]
struct Mailbox {
    generation: u64,
    ready: bool,
    shown: bool,
    latest: Option<(Instant, MusicWidgetSnapshotV1)>,
    request: Option<MusicWidgetRequestV1>,
}
impl Mailbox {
    fn close(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.ready = false;
        self.shown = false;
        self.request = None;
        self.latest = None;
    }
    #[cfg(any(windows, test))]
    fn begin(&mut self, snapshot: Option<MusicWidgetSnapshotV1>, now: Instant) -> u64 {
        self.close();
        self.latest = snapshot.and_then(MusicWidgetSnapshotV1::sanitize).map(|view| (now, view));
        self.generation
    }
    #[cfg(any(windows, test))]
    fn finish(&mut self, generation: u64) -> bool {
        if self.generation != generation {
            return false;
        }
        self.ready = true;
        true
    }
    fn fresh(&self, now: Instant) -> Option<&MusicWidgetSnapshotV1> {
        self.latest
            .as_ref()
            .filter(|(at, _)| now.saturating_duration_since(*at) < TTL)
            .map(|(_, view)| view)
    }
    fn accept(&mut self, request: MusicWidgetRequestV1, now: Instant) -> bool {
        if self.request.is_some() || !self.fresh(now).is_some_and(|view| view.epoch == request.epoch && view.allows(request.action)) {
            return false;
        }
        self.request = Some(request);
        true
    }
    fn exchange(&mut self, snapshot: MusicWidgetSnapshotV1, now: Instant) -> Option<MusicWidgetRequestV1> {
        let recent = self.fresh(now).is_some();
        self.latest = snapshot.sanitize().map(|view| (now, view));
        self.request
            .take()
            .filter(|request| recent && self.fresh(now).is_some_and(|view| view.epoch == request.epoch && view.allows(request.action)))
    }
}
#[derive(Default)]
pub(crate) struct MusicWidgetMailbox(Mutex<Mailbox>, AtomicBool);
impl MusicWidgetMailbox {
    fn always_on_top(&self) -> bool {
        self.1.load(Ordering::Relaxed)
    }
}
fn clear(app: &AppHandle) {
    if let Some(mailbox) = app.try_state::<MusicWidgetMailbox>() {
        mailbox.0.lock().unwrap_or_else(|err| err.into_inner()).close();
    }
}
pub(crate) fn destroy(app: &AppHandle) {
    clear(app);
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.destroy();
    }
}
#[tauri::command]
#[specta::specta]
pub async fn music_widget_set_open_v1(
    app: AppHandle,
    state: State<'_, AppState>,
    open: bool,
    snapshot: Option<MusicWidgetSnapshotV1>,
) -> Result<bool, IpcErrorV1> {
    #[cfg(windows)]
    {
        if !open {
            destroy(&app);
            return Ok(false);
        }
        super::phase1_commands::ready(&state)?;
        if state.lifecycle.is_draining_or_authorized() {
            return Ok(false);
        }
        let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
        let generation = mailbox.0.lock().unwrap_or_else(|err| err.into_inner()).begin(snapshot, Instant::now());
        if let Some(window) = app.get_webview_window(LABEL) {
            if window.hide().is_err() {
                destroy(&app);
                return Err(error("MUSIC_WIDGET_WINDOW"));
            }
            let ready = mailbox.0.lock().unwrap_or_else(|err| err.into_inner()).finish(generation);
            if !ready {
                let _ = window.destroy();
            }
            return Ok(ready);
        }
        let pinned = mailbox.always_on_top();
        let built = tauri::WebviewWindowBuilder::new(&app, LABEL, tauri::WebviewUrl::App("music-widget.html".into()))
            .title("Sandcastle Music")
            .inner_size(320., 500.)
            .resizable(false)
            .visible(false)
            .always_on_top(pinned)
            .incognito(true)
            .disable_drag_drop_handler()
            .on_navigation(|url| {
                url.path() == "/music-widget.html"
                    && ((url.scheme() == "http" && url.host_str() == Some("tauri.localhost") && url.port().is_none())
                        || (url.scheme() == "tauri" && url.host_str() == Some("localhost") && url.port().is_none())
                        || (cfg!(debug_assertions) && url.scheme() == "http" && url.host_str() == Some("localhost") && url.port() == Some(1420)))
            })
            .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
            .build();
        let window = match built {
            Ok(window) => window,
            Err(_) => {
                clear(&app);
                return Err(error("MUSIC_WIDGET_WINDOW"));
            }
        };
        // Only the host's next exchange may show the hidden window. Its persona and
        // lifecycle are checked again after construction; a concurrent close invalidates this generation.
        let ready = mailbox.0.lock().unwrap_or_else(|err| err.into_inner()).finish(generation);
        if !ready {
            let _ = window.destroy();
        }
        Ok(ready)
    }
    #[cfg(not(windows))]
    {
        let _ = (app, state, open, snapshot);
        Err(error("MUSIC_WIDGET_UNSUPPORTED"))
    }
}
#[tauri::command]
#[specta::specta]
pub async fn music_widget_exchange_v1(app: AppHandle, snapshot: MusicWidgetSnapshotV1) -> Result<MusicWidgetExchangeV1, IpcErrorV1> {
    let Some(window) = app.get_webview_window(LABEL) else {
        clear(&app);
        return Ok(MusicWidgetExchangeV1 { open: false, request: None });
    };
    let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
    let mut state = mailbox.0.lock().unwrap_or_else(|err| err.into_inner());
    if !state.ready {
        return Ok(MusicWidgetExchangeV1 { open: false, request: None });
    }
    let request = state.exchange(snapshot, Instant::now());
    if !state.shown {
        if window.show().is_err() || window.set_focus().is_err() {
            state.close();
            drop(state);
            let _ = window.destroy();
            return Err(error("MUSIC_WIDGET_WINDOW"));
        }
        state.shown = true;
    }
    Ok(MusicWidgetExchangeV1 { open: true, request })
}
#[tauri::command]
#[specta::specta]
pub async fn music_widget_poll_v1(app: AppHandle) -> Result<MusicWidgetViewV1, IpcErrorV1> {
    let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
    let view = mailbox.0.lock().unwrap_or_else(|err| err.into_inner()).fresh(Instant::now()).cloned();
    Ok(MusicWidgetViewV1 {
        snapshot: view,
        always_on_top: mailbox.always_on_top(),
    })
}
#[tauri::command]
#[specta::specta]
pub async fn music_widget_action_v1(app: AppHandle, request: MusicWidgetRequestV1) -> Result<bool, IpcErrorV1> {
    if matches!(request.action, MusicWidgetActionV1::Close) {
        destroy(&app);
        return Ok(true);
    }
    if let MusicWidgetActionV1::SetAlwaysOnTop { enabled } = request.action {
        #[cfg(windows)]
        {
            let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
            let Some(window) = app.get_webview_window(LABEL) else { return Ok(false) };
            window.set_always_on_top(enabled).map_err(|_| error("MUSIC_WIDGET_WINDOW"))?;
            mailbox.1.store(enabled, Ordering::Relaxed);
            return Ok(true);
        }
        #[cfg(not(windows))]
        {
            let _ = enabled;
            return Err(error("MUSIC_WIDGET_UNSUPPORTED"));
        }
    }
    let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
    let mut state = mailbox.0.lock().unwrap_or_else(|err| err.into_inner());
    let accepted = state.shown && state.accept(request, Instant::now());
    Ok(accepted)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn view() -> MusicWidgetSnapshotV1 {
        MusicWidgetSnapshotV1 {
            epoch: "42".into(),
            title: "synthetic".into(),
            artist: String::new(),
            status: MusicWidgetStatusV1::Paused,
            position: 0.,
            duration: 45.,
            can_play: true,
            can_pause: false,
            can_skip: false,
            can_seek: true,
            art: None,
            theme: "butter".into(),
            language: "ko".into(),
        }
    }
    fn request(epoch: &str, action: MusicWidgetActionV1) -> MusicWidgetRequestV1 {
        MusicWidgetRequestV1 { epoch: epoch.into(), action }
    }
    #[test]
    fn opening_seed_is_fresh_before_any_exchange_and_clears_previous_request() {
        let mut m = Mailbox::default();
        let now = Instant::now();
        let initial = m.begin(Some(view()), now);
        assert!(m.finish(initial));
        assert_eq!(m.fresh(now).unwrap().title, "synthetic");
        assert!(m.accept(request("42", MusicWidgetActionV1::Play), now));
        let mut next = view();
        next.epoch = "43".into();
        next.title = "new synthetic".into();
        next.art = Some("file:///private.jpg".into());
        next.theme = "untrusted-css".into();
        let next_generation = m.begin(Some(next), now + TTL);
        assert!(m.finish(next_generation));
        let published = m.fresh(now + TTL).unwrap();
        assert_eq!(published.title, "new synthetic");
        assert!(published.art.is_none());
        assert_eq!(published.theme, "butter");
        assert!(m.request.is_none());
        assert!(!m.accept(request("42", MusicWidgetActionV1::Play), now + TTL));
    }

    #[test]
    fn close_invalidates_pending_open_and_prevents_stale_publish() {
        let mut m = Mailbox::default();
        let now = Instant::now();
        let stale = m.begin(Some(view()), now);
        assert!(!m.ready);
        m.close();
        assert!(!m.finish(stale));
        assert!(!m.ready);
        assert!(!m.shown);
        assert!(m.fresh(now).is_none());
        let fresh = m.begin(Some(view()), now);
        assert_ne!(fresh, stale);
        assert!(!m.finish(stale));
        assert!(m.finish(fresh));
        assert!(m.ready);
        assert!(!m.shown);
    }
    #[test]
    fn mailbox_rejects_stale_unbounded_and_duplicate_actions() {
        let mut m = Mailbox::default();
        let now = Instant::now();
        assert!(m.exchange(view(), now).is_none());
        assert!(!m.accept(request("43", MusicWidgetActionV1::Play), now));
        assert!(!m.accept(request("42", MusicWidgetActionV1::Seek { seconds: 46. }), now));
        assert!(!m.accept(request("42", MusicWidgetActionV1::SetAlwaysOnTop { enabled: true }), now));
        assert!(m.accept(request("42", MusicWidgetActionV1::Play), now));
        assert!(!m.accept(request("42", MusicWidgetActionV1::Play), now));
        assert!(m.exchange(view(), now + TTL).is_none());
        assert!(m.fresh(now + TTL + TTL).is_none());
    }

    #[test]
    fn pin_preference_survives_mailbox_clear_without_a_player_request() {
        let state = MusicWidgetMailbox::default();
        assert!(!state.always_on_top());
        state.1.store(true, Ordering::Relaxed);
        state.0.lock().unwrap().close();
        assert!(state.always_on_top());
        assert!(state.0.lock().unwrap().request.is_none());
    }

    #[test]
    fn mailbox_hands_off_one_valid_request_and_keeps_metadata_bounded() {
        let mut m = Mailbox::default();
        let now = Instant::now();
        let mut snapshot = view();
        snapshot.title = format!("{}\n", "x".repeat(200));
        snapshot.position = 100.;
        snapshot.artist = "\u{202e}plain".into();
        assert!(m.exchange(snapshot, now).is_none());
        let published = m.fresh(now).unwrap();
        assert_eq!(published.title.len(), 120);
        assert_eq!(published.position, published.duration);
        assert_eq!(published.artist, "plain");
        assert!(m.accept(request("42", MusicWidgetActionV1::Play), now));
        assert!(matches!(m.exchange(view(), now).unwrap().action, MusicWidgetActionV1::Play));
        assert!(m.exchange(view(), now).is_none());
        let mut invalid = view();
        invalid.epoch = "invalid".into();
        assert!(m.exchange(invalid, now).is_none());
        assert!(m.fresh(now).is_none());
    }
}
