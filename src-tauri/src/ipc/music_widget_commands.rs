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
    pub panel: Option<MusicWidgetPanelV1>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicWidgetRepeatV1 {
    Off,
    All,
    One,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicWidgetOrderV1 {
    None,
    Title,
    Artist,
    Added,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicWidgetSongOperationV1 {
    NewPlaylist,
    ArtReplace,
    ArtPlace,
    ArtReset,
    Reveal,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetSongContextV1 {
    pub memberships: Vec<u32>,
    pub reset_art: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetRowV1 {
    pub art: Option<String>,
    pub title: String,
    pub credits: String,
    pub selected: bool,
    pub can_play: bool,
    pub context: Option<MusicWidgetSongContextV1>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicWidgetPanelV1 {
    pub revision: String,
    pub listed: bool,
    pub shuffle: bool,
    pub repeat: MusicWidgetRepeatV1,
    pub volume: u8,
    pub muted: bool,
    pub order: MusicWidgetOrderV1,
    pub manual_active: bool,
    pub rows: Vec<MusicWidgetRowV1>,
    pub choices: Vec<String>,
    pub chosen: Option<u32>,
    pub playlists: Vec<String>,
    pub current: Option<MusicWidgetSongContextV1>,
}
const MAX_ROWS: usize = 250;
const MAX_LISTS: usize = 64;
impl MusicWidgetPanelV1 {
    fn sanitize(mut self) -> Option<Self> {
        if self.revision.is_empty() || self.revision.len() > 20 || !self.revision.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        self.rows.truncate(MAX_ROWS);
        self.choices.truncate(MAX_LISTS + 3);
        self.playlists.truncate(MAX_LISTS);
        self.choices.iter_mut().for_each(|s| *s = text(s));
        self.playlists.iter_mut().for_each(|s| *s = text(s));
        self.chosen = self.chosen.filter(|i| (*i as usize) < self.choices.len());
        self.volume = self.volume.min(100);
        let count = self.playlists.len();
        let sanitize_context = |context: &mut Option<MusicWidgetSongContextV1>| {
            if let Some(context) = context {
                context.memberships.truncate(MAX_LISTS);
                context.memberships.retain(|i| (*i as usize) < count);
            }
        };
        self.rows.iter_mut().for_each(|row| {
            row.art = row.art.take().filter(|art| art.len() <= 8192 && valid_art(art));
            row.title = text(&row.title);
            row.credits = text(&row.credits);
            sanitize_context(&mut row.context);
        });
        sanitize_context(&mut self.current);
        Some(self)
    }
    fn context(&self, row: i32) -> Option<&MusicWidgetSongContextV1> {
        if row == -1 {
            self.current.as_ref()
        } else {
            usize::try_from(row).ok().and_then(|i| self.rows.get(i)).and_then(|row| row.context.as_ref())
        }
    }
    fn allows(&self, action: &MusicWidgetActionV1) -> bool {
        match action {
            MusicWidgetActionV1::SetVolume { volume } => *volume <= 100,
            MusicWidgetActionV1::SetMuted { .. }
            | MusicWidgetActionV1::SetShuffle { .. }
            | MusicWidgetActionV1::SetRepeat { .. }
            | MusicWidgetActionV1::SetOrder { .. }
            | MusicWidgetActionV1::SetListed { .. }
            | MusicWidgetActionV1::AddFiles
            | MusicWidgetActionV1::Manage => true,
            MusicWidgetActionV1::VisibleRows { revision, indices } => {
                self.listed && revision == &self.revision && indices.len() <= 24 && indices.iter().all(|i| (*i as usize) < self.rows.len())
            }
            MusicWidgetActionV1::Stop => self.manual_active,
            MusicWidgetActionV1::ChooseQueue { revision, index } => revision == &self.revision && (*index as usize) < self.choices.len(),
            MusicWidgetActionV1::PlayRow { revision, index } => revision == &self.revision && self.rows.get(*index as usize).is_some_and(|row| row.can_play),
            MusicWidgetActionV1::AddToPlaylist { revision, row, playlist } => {
                revision == &self.revision
                    && (*playlist as usize) < self.playlists.len()
                    && self.context(*row).is_some_and(|context| !context.memberships.contains(playlist))
            }
            MusicWidgetActionV1::SongContext { revision, row, operation } => {
                revision == &self.revision
                    && self
                        .context(*row)
                        .is_some_and(|context| !matches!(operation, MusicWidgetSongOperationV1::ArtReset) || context.reset_art)
            }
            _ => false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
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
    Drag,
    SetMini {
        enabled: bool,
    },
    SetVolume {
        volume: u8,
    },
    SetMuted {
        muted: bool,
    },
    SetShuffle {
        enabled: bool,
    },
    SetRepeat {
        repeat: MusicWidgetRepeatV1,
    },
    SetOrder {
        order: MusicWidgetOrderV1,
    },
    VisibleRows {
        revision: String,
        indices: Vec<u32>,
    },
    SetListed {
        enabled: bool,
    },
    Stop,
    AddFiles,
    Manage,
    ChooseQueue {
        revision: String,
        index: u32,
    },
    PlayRow {
        revision: String,
        index: u32,
    },
    AddToPlaylist {
        revision: String,
        row: i32,
        playlist: u32,
    },
    SongContext {
        revision: String,
        row: i32,
        operation: MusicWidgetSongOperationV1,
    },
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
        self.panel = self.panel.and_then(MusicWidgetPanelV1::sanitize);
        Some(self)
    }
    fn allows(&self, action: &MusicWidgetActionV1) -> bool {
        match action {
            MusicWidgetActionV1::Play => self.can_play,
            MusicWidgetActionV1::Pause => self.can_pause,
            MusicWidgetActionV1::Previous | MusicWidgetActionV1::Next => self.can_skip,
            MusicWidgetActionV1::Seek { seconds } => self.can_seek && seconds.is_finite() && *seconds >= 0. && *seconds <= self.duration,
            MusicWidgetActionV1::Close => true,
            MusicWidgetActionV1::SetAlwaysOnTop { .. } | MusicWidgetActionV1::Drag => false,
            _ => self.panel.as_ref().is_some_and(|panel| panel.allows(action)),
        }
    }
}
#[derive(Default)]
struct Mailbox {
    generation: u64,
    ready: bool,
    shown: bool,
    listed: bool,
    mini: bool,
    latest: Option<(Instant, MusicWidgetSnapshotV1)>,
    request: Option<MusicWidgetRequestV1>,
}
impl Mailbox {
    fn close(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.ready = false;
        self.shown = false;
        self.listed = false;
        self.mini = false;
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
        if self.request.is_some() || !self.fresh(now).is_some_and(|view| view.epoch == request.epoch && view.allows(&request.action)) {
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
            .filter(|request| recent && self.fresh(now).is_some_and(|view| view.epoch == request.epoch && view.allows(&request.action)))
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
            .devtools(false)
            .title("Sandcastle Music")
            .inner_size(320., 500.)
            .resizable(false)
            .decorations(false)
            .transparent(true)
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
#[cfg(windows)]
fn snap_widget(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let Some(monitor) = window.current_monitor()? else { return Ok(()) };
    let area = monitor.work_area();
    let old = window.outer_position()?;
    let size = window.outer_size()?;
    let distance = (16. * window.scale_factor()?).round() as i32;
    let snap = |point: i32, origin: i32, room: u32| {
        let end = origin.saturating_add_unsigned(room);
        if point <= origin.saturating_add(distance) {
            origin
        } else if point >= end.saturating_sub(distance) {
            end
        } else {
            point
        }
    };
    let x = snap(old.x, area.position.x, area.size.width.saturating_sub(size.width));
    let y = snap(old.y, area.position.y, area.size.height.saturating_sub(size.height));
    if (old.x, old.y) != (x, y) {
        window.set_position(tauri::PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

#[cfg(windows)]
fn resize_widget(window: &tauri::WebviewWindow, listed: bool, mini: bool) -> tauri::Result<()> {
    let scale = window.scale_factor()?;
    let width = if mini {
        350.
    } else if listed {
        640.
    } else {
        320.
    };
    let width = (width * scale).round() as u32;
    let height = (if mini { 136. } else { 500. } * scale).round() as u32;
    if let Some(monitor) = window.current_monitor()? {
        let area = monitor.work_area();
        let width = width.min(area.size.width).max(1);
        let height = height.min(area.size.height).max(1);
        let old = window.outer_position()?;
        let old_size = window.inner_size()?;
        // The visible player stays where it was; its queue opens to the left.
        let x = (i64::from(old.x) + i64::from(old_size.width) - i64::from(width)).clamp(
            i64::from(area.position.x),
            i64::from(area.position.x) + i64::from(area.size.width.saturating_sub(width)),
        );
        let y = i64::from(old.y).clamp(
            i64::from(area.position.y),
            i64::from(area.position.y) + i64::from(area.size.height.saturating_sub(height)),
        );
        window.set_size(tauri::PhysicalSize::new(width, height))?;
        window.set_position(tauri::PhysicalPosition::new(x as i32, y as i32))?;
    } else {
        window.set_size(tauri::PhysicalSize::new(width, height))?;
    }
    Ok(())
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
    #[cfg(windows)]
    {
        let listed = state
            .fresh(Instant::now())
            .and_then(|view| view.panel.as_ref())
            .is_some_and(|panel| panel.listed);
        if state.listed != listed {
            if resize_widget(&window, listed, state.mini).is_err() {
                state.close();
                drop(state);
                let _ = window.destroy();
                return Err(error("MUSIC_WIDGET_WINDOW"));
            }
            state.listed = listed;
        }
    }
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
    if matches!(&request.action, MusicWidgetActionV1::Close) {
        destroy(&app);
        return Ok(true);
    }
    #[cfg(windows)]
    if let MusicWidgetActionV1::SetMini { enabled } = &request.action {
        let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
        let Some(window) = app.get_webview_window(LABEL) else { return Ok(false) };
        let mut state = mailbox.0.lock().unwrap_or_else(|e| e.into_inner());
        if !state.shown {
            return Ok(false);
        }
        resize_widget(&window, state.listed, *enabled).map_err(|_| error("MUSIC_WIDGET_WINDOW"))?;
        state.mini = *enabled;
        return Ok(true);
    }
    if matches!(&request.action, MusicWidgetActionV1::Drag) {
        // Native drag completion is followed by a debounced edge snap.
        #[cfg(windows)]
        {
            let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
            if !mailbox.0.lock().unwrap_or_else(|err| err.into_inner()).shown {
                return Ok(false);
            }
            let Some(window) = app.get_webview_window(LABEL) else { return Ok(false) };
            window.start_dragging().map_err(|_| error("MUSIC_WIDGET_WINDOW"))?;
            tauri::async_runtime::spawn(async move {
                // Wait for the native move loop to settle, including mixed-DPI transitions.
                let mut last = window.outer_position().ok();
                for _ in 0..120 {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let Ok(pos) = window.outer_position() else { return };
                    if Some(pos) == last {
                        let _ = snap_widget(&window);
                        break;
                    }
                    last = Some(pos);
                }
            });
            return Ok(true);
        }
        #[cfg(not(windows))]
        return Err(error("MUSIC_WIDGET_UNSUPPORTED"));
    }
    if let MusicWidgetActionV1::SetAlwaysOnTop { enabled } = &request.action {
        #[cfg(windows)]
        {
            let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
            let Some(window) = app.get_webview_window(LABEL) else { return Ok(false) };
            window.set_always_on_top(*enabled).map_err(|_| error("MUSIC_WIDGET_WINDOW"))?;
            mailbox.1.store(*enabled, Ordering::Relaxed);
            return Ok(true);
        }
        #[cfg(not(windows))]
        {
            let _ = enabled;
            return Err(error("MUSIC_WIDGET_UNSUPPORTED"));
        }
    }
    let mailbox = app.try_state::<MusicWidgetMailbox>().ok_or_else(|| error("MUSIC_WIDGET_UNSUPPORTED"))?;
    let needs_main = matches!(
        &request.action,
        MusicWidgetActionV1::AddFiles
            | MusicWidgetActionV1::Manage
            | MusicWidgetActionV1::SongContext {
                operation: MusicWidgetSongOperationV1::NewPlaylist | MusicWidgetSongOperationV1::ArtReplace | MusicWidgetSongOperationV1::ArtPlace,
                ..
            }
    );
    let accepted = {
        let mut state = mailbox.0.lock().unwrap_or_else(|err| err.into_inner());
        state.shown && state.accept(request, Instant::now())
    };
    if accepted {
        use tauri::Emitter;
        let _ = app.emit_to("main", "music-widget:request", ());
    }
    // Only explicitly requested parent dialogs or native file selection bring the parent forward.
    #[cfg(windows)]
    if accepted && needs_main {
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.unminimize();
            let _ = main.show();
            let _ = main.set_focus();
        }
    }
    #[cfg(not(windows))]
    let _ = needs_main;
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
            panel: None,
        }
    }
    fn request(epoch: &str, action: MusicWidgetActionV1) -> MusicWidgetRequestV1 {
        MusicWidgetRequestV1 { epoch: epoch.into(), action }
    }
    #[test]
    fn widget_queue_and_context_actions_require_fresh_bounded_indices() {
        let mut view = view();
        view.panel = Some(MusicWidgetPanelV1 {
            revision: "7".into(),
            listed: true,
            shuffle: false,
            repeat: MusicWidgetRepeatV1::Off,
            volume: 80,
            muted: false,
            order: MusicWidgetOrderV1::None,
            manual_active: true,
            rows: vec![MusicWidgetRowV1 {
                art: None,
                title: "synthetic".into(),
                credits: String::new(),
                selected: true,
                can_play: true,
                context: Some(MusicWidgetSongContextV1 {
                    memberships: vec![],
                    reset_art: false,
                }),
            }],
            choices: vec!["Local".into()],
            chosen: Some(0),
            playlists: vec!["Playlist".into()],
            current: None,
        });
        let view = view.sanitize().unwrap();
        assert!(view.allows(&MusicWidgetActionV1::PlayRow {
            revision: "7".into(),
            index: 0
        }));
        assert!(!view.allows(&MusicWidgetActionV1::PlayRow {
            revision: "6".into(),
            index: 0
        }));
        assert!(!view.allows(&MusicWidgetActionV1::PlayRow {
            revision: "7".into(),
            index: 500
        }));
        assert!(!view.allows(&MusicWidgetActionV1::SetVolume { volume: 101 }));
        assert!(view.allows(&MusicWidgetActionV1::SetVolume { volume: 20 }));
        assert!(view.allows(&MusicWidgetActionV1::Stop));
        assert!(view.allows(&MusicWidgetActionV1::AddToPlaylist {
            revision: "7".into(),
            row: 0,
            playlist: 0
        }));
        assert!(!view.allows(&MusicWidgetActionV1::SongContext {
            revision: "7".into(),
            row: 0,
            operation: MusicWidgetSongOperationV1::ArtReset
        }));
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
