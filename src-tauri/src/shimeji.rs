pub(crate) mod assets;
pub(crate) mod inbox;
mod occlusion;
mod overlay;
mod physics;
mod placement;
#[cfg(windows)]
mod surfaces;

use ipc::{ShimejiMotionV1 as Motion, ShimejiPhysicsViewV1 as Physics};
use physics::{Body, Walk};
use std::time::{Duration, Instant};

use crate::{
    ipc::{
        self, ShimejiFriendV1 as Friend, ShimejiMenuSideV1 as MenuSide, ShimejiSettingsV1 as Settings, ShimejiWidgetActionResultV1 as ActionResult,
        ShimejiWidgetActionV1 as Action, ShimejiWidgetLayoutV1 as Layout, ShimejiWidgetViewV1 as View, SHIMEJI_WINDOWS,
    },
    AppState,
};
use placement::Area;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

type Result<T> = std::result::Result<T, ipc::IpcErrorV1>;
const FILE: &str = "shimeji_settings.json";
fn fail(code: &str) -> ipc::IpcErrorV1 {
    ipc::phase1_commands::error(code)
}
fn window_error<T>(_: T) -> ipc::IpcErrorV1 {
    fail("SHIMEJI_WINDOW")
}

#[derive(Default)]
pub struct Service {
    fleet: tokio::sync::Mutex<Fleet>,
    // Serialize settings writes while allowing every widget to keep ticking
    // during image validation, including a slow blob read.
    edits: tokio::sync::Mutex<()>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum HostState {
    #[default]
    Ready,
    Recovering {
        attempt: usize,
        retry_at: Instant,
    },
    UserHidden,
}

#[derive(Default)]
struct Runtime {
    settings: Settings,
    host: HostState,
    hwnd: Option<usize>,
    revision: u32,
    layout_seq: u32,
    body: Body,
    drag: Option<(f64, f64)>,
    menu_side: Option<MenuSide>,
    area: Option<Area>,
    last_probe: Option<(Instant, Vec<bool>)>,
}

#[derive(Default)]
struct Fleet {
    initialized: bool,
    friends: BTreeMap<u8, Runtime>,
    surfaces: surfaces::Cache,
}

#[derive(Serialize, Deserialize)]
struct FleetFile {
    version: u8,
    friends: Vec<Friend>,
}

fn label(slot: u8) -> Result<&'static str> {
    SHIMEJI_WINDOWS.get(usize::from(slot)).copied().ok_or_else(|| fail("SHIMEJI_FRIEND_NOT_FOUND"))
}

fn decode_file(bytes: &[u8]) -> Result<Vec<Friend>> {
    // Never rewrite unreadable or unknown-version user data as defaults.
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| fail("SHIMEJI_IO"))?;
    let friends = if value.get("version").is_some() {
        let file: FleetFile = serde_json::from_value(value).map_err(|_| fail("SHIMEJI_IO"))?;
        if file.version != 2 {
            return Err(fail("SHIMEJI_IO"));
        }
        file.friends
    } else {
        let legacy: Settings = serde_json::from_value(value).map_err(|_| fail("SHIMEJI_IO"))?;
        if serde_json::to_value(&legacy).map_err(|_| fail("SHIMEJI_IO"))? == serde_json::to_value(Settings::default()).map_err(|_| fail("SHIMEJI_IO"))? {
            vec![]
        } else {
            vec![Friend { slot: 0, settings: legacy }]
        }
    };
    let mut slots = std::collections::BTreeSet::new();
    let mut characters = std::collections::BTreeSet::new();
    for friend in &friends {
        if label(friend.slot).is_err()
            || !slots.insert(friend.slot)
            || (!friend.settings.character_id.is_empty() && !characters.insert(friend.settings.character_id.clone()))
        {
            return Err(fail("SHIMEJI_IO"));
        }
    }
    Ok(friends)
}

fn save(dir: &Path, friends: Vec<Friend>) -> Result<()> {
    use std::io::Write;
    let io = |_| fail("SHIMEJI_IO");
    let tmp = dir.join(format!("{FILE}.tmp"));
    if tmp.exists() {
        fs::remove_file(&tmp).map_err(io)?
    }
    let mut f = fs::File::create_new(&tmp).map_err(io)?;
    f.write_all(&serde_json::to_vec(&FleetFile { version: 2, friends }).map_err(|_| fail("SHIMEJI_IO"))?)
        .map_err(io)?;
    f.sync_all().map_err(io)?;
    drop(f);
    fs::rename(tmp, dir.join(FILE)).map_err(io)
}

fn area(m: tauri::Monitor) -> Area {
    let work = m.work_area();
    Area {
        key: m.name().cloned().unwrap_or_else(|| format!("{:?}", m.position())),
        left: work.position.x,
        top: work.position.y,
        width: work.size.width,
        height: work.size.height,
        dpi: m.scale_factor(),
    }
}

fn monitor(win: &WebviewWindow, s: &Settings) -> Result<Area> {
    let mut areas = Vec::new();
    if let Some(primary) = win.primary_monitor().map_err(window_error)? {
        areas.push(area(primary))
    }
    areas.extend(win.available_monitors().map_err(window_error)?.into_iter().map(area));
    placement::resolve(&areas, &s.placement).cloned().ok_or_else(|| fail("SHIMEJI_WINDOW"))
}

/// The host always covers its monitor's work area. The OS region must be
/// installed before input is enabled, and a failed resize/region hides it.
fn place(win: &WebviewWindow, a: &Area, through: bool, top: bool, layout: Layout, resize: bool) -> Result<()> {
    if !resize {
        return overlay::install(win, layout).then_some(()).ok_or_else(|| fail("SHIMEJI_WINDOW"));
    }
    // Tauri queues window mutations from async commands. Install the region and enable
    // input together on the owning thread, after sizing the transparent host.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let host = win.clone();
    let area = a.clone();
    win.run_on_main_thread(move || {
        let _ = tx.send(mount_region(&host, &area, through, top, layout));
    })
    .map_err(window_error)?;
    rx.recv_timeout(Duration::from_secs(3)).map_err(window_error)?
}

fn mount_region(win: &WebviewWindow, a: &Area, through: bool, top: bool, layout: Layout) -> Result<()> {
    overlay::guarded(
        true,
        || {
            win.set_ignore_cursor_events(true).map_err(window_error)?;
            win.set_position(PhysicalPosition::new(a.left, a.top)).map_err(window_error)?;
            win.set_size(PhysicalSize::new(a.width, a.height)).map_err(window_error)?;
            win.set_always_on_top(top).map_err(window_error)?;
            let _ = win.set_focusable(false);
            Ok(())
        },
        || overlay::install(win, layout).then_some(()).ok_or_else(|| fail("SHIMEJI_WINDOW")),
        || {
            win.set_ignore_cursor_events(through).map_err(window_error)?;
            if through {
                use windows::Win32::{
                    Foundation::{COLORREF, HWND},
                    UI::WindowsAndMessaging::{SetLayeredWindowAttributes, LWA_ALPHA},
                };
                let hwnd = win.hwnd().map_err(window_error)?;
                // SAFETY: this is our own layered companion window, on the UI thread.
                unsafe { SetLayeredWindowAttributes(HWND(hwnd.0), COLORREF(0), 255, LWA_ALPHA) }.map_err(window_error)?;
            }
            win.show().map_err(window_error)
        },
        || {
            let _ = win.set_ignore_cursor_events(true);
            let _ = win.hide();
        },
    )
}

fn open(app: &AppHandle, slot: u8) -> Result<WebviewWindow> {
    tauri::WebviewWindowBuilder::new(app, label(slot)?, tauri::WebviewUrl::App("shimeji.html".into()))
        .devtools(false)
        .transparent(true)
        .visible(false)
        .decorations(false)
        .shadow(false)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .resizable(false)
        .inner_size(160., 160.)
        .incognito(true)
        .disable_drag_drop_handler()
        .on_navigation(|url| url.path() == "/shimeji.html" && matches!(url.host_str(), Some("localhost" | "tauri.localhost")))
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()
        .map_err(window_error)
}

fn close(app: &AppHandle, slot: u8) -> Result<()> {
    if let Some(win) = app.get_webview_window(label(slot)?) {
        win.destroy().map_err(window_error)?
    }
    Ok(())
}

impl Runtime {
    fn layout(&self) -> Option<Layout> {
        self.area
            .as_ref()
            .map(|a| a.layout(&self.settings.placement, self.settings.scale, self.menu_side.is_some()))
    }

    fn physics(&self) -> Physics {
        Physics {
            motion: if self.drag.is_some() {
                Motion::Dragging
            } else if self.body.support.is_none() {
                Motion::Falling
            } else {
                Motion::Grounded
            },
            perched: self.drag.is_none() && self.body.perched(),
            layout_seq: self.layout_seq,
        }
    }

    fn reply(&self, handled: bool, turned: bool) -> ActionResult {
        ActionResult {
            handled,
            turned,
            physics: self.physics(),
            layout: if self.hwnd.is_some() { self.layout() } else { None },
        }
    }

    fn release(&mut self, now: Instant) -> Option<(f64, f64)> {
        let anchor = self.drag.take()?;
        self.body.release(now);
        Some(anchor)
    }

    fn backoff(&mut self, now: Instant, resize: bool) -> Instant {
        const DELAYS: [u64; 4] = [100, 250, 500, 1000];
        let attempt = match self.host {
            HostState::Recovering { attempt, .. } => (attempt + 1).min(DELAYS.len() - 1),
            _ => 0,
        };
        let retry_at = now + Duration::from_millis(DELAYS[attempt]);
        self.host = HostState::Recovering { attempt, retry_at };
        self.release(now);
        if resize {
            self.hwnd = None;
        }
        retry_at
    }

    fn retry(&mut self, app: &AppHandle, slot: u8, resize: bool) {
        let retry_at = self.backoff(Instant::now(), resize);
        let app = app.clone();
        // Hidden WebViews can suspend timers. Never depend on another IPC to retry.
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep_until(retry_at.into()).await;
            let service = app.state::<Service>();
            let mut fleet = service.fleet.lock().await;
            let Ok(rt) = fleet.get_mut(slot) else { return };
            if matches!(rt.host, HostState::Recovering { retry_at: due, .. } if due == retry_at) {
                rt.mount(&app, slot);
                fleet.sync_surfaces();
                fleet.sync_inbox(&app.state::<AppState>());
            }
        });
    }

    fn mount(&mut self, app: &AppHandle, slot: u8) {
        let result = (|| -> Result<()> {
            let win = match app.get_webview_window(label(slot)?) {
                Some(w) => w,
                None => open(app, slot)?,
            };
            let (a, hwnd) = match (monitor(&win, &self.settings), win.hwnd()) {
                (Ok(a), Ok(hwnd)) => (a, hwnd.0 as usize),
                _ => {
                    if self.hwnd.is_none() {
                        let _ = win.set_ignore_cursor_events(true);
                        let _ = win.hide();
                    }
                    return Err(fail("SHIMEJI_WINDOW"));
                }
            };
            let resize = self.hwnd != Some(hwnd) || self.area.as_ref() != Some(&a);
            let layout = a.layout(&self.settings.placement, self.settings.scale, false);
            if place(&win, &a, self.settings.click_through, self.settings.always_on_top, layout, resize).is_err() {
                if resize {
                    self.hwnd = None;
                }
                return Err(fail("SHIMEJI_WINDOW"));
            }
            let _ = win.set_focusable(false);
            self.mounted(a, hwnd, layout, resize);
            Ok(())
        })();
        if result.is_err() {
            self.retry(app, slot, self.hwnd.is_none());
        }
    }

    fn mounted(&mut self, a: Area, hwnd: usize, layout: Layout, resize: bool) {
        if resize || self.layout() != Some(layout) {
            self.layout_seq = self.layout_seq.wrapping_add(1);
        }
        if resize {
            self.body = Body::at(&a, &self.settings.placement, self.settings.scale);
        }
        self.menu_side = None;
        self.area = Some(a);
        self.hwnd = Some(hwnd);
        self.host = HostState::Ready;
    }

    // Stage the body and layout together. Nothing becomes observable until
    // Windows accepts the matching region, including after a monitor change.
    fn commit(&mut self, a: Area, body: Body, menu: bool, install: impl FnOnce(&Area, Layout, bool) -> Result<()>) -> Result<()> {
        let scale = self.settings.scale;
        let placement = a.relative(body.x.round() as i32, body.y.round() as i32, scale);
        let layout = a.layout(&placement, scale, menu);
        let resize = self.area.as_ref() != Some(&a);
        if resize || self.layout() != Some(layout) {
            install(&a, layout, resize)?;
            self.layout_seq = self.layout_seq.wrapping_add(1);
        }
        self.menu_side = layout.menu_side;
        self.settings.placement = placement;
        self.area = Some(a);
        self.body = body;
        Ok(())
    }

    fn update(&mut self, app: &AppHandle, slot: u8, win: &WebviewWindow, a: Area, body: Body, menu: bool) -> bool {
        let resize = self.area.as_ref() != Some(&a);
        let through = self.settings.click_through;
        let top = self.settings.always_on_top;
        if self
            .commit(a, body, menu, |a, layout, resize| place(win, a, through, top, layout, resize))
            .is_err()
        {
            self.retry(app, slot, resize);
            return false;
        }
        true
    }

    fn accepts(&self, action: &Action) -> bool {
        self.settings.enabled
            && self.host == HostState::Ready
            && self.hwnd.is_some()
            && (!self.settings.click_through || matches!(action, Action::Step { .. } | Action::Tick { .. } | Action::CancelDrag))
    }
}

impl Fleet {
    fn list(&self) -> Vec<Friend> {
        self.friends
            .iter()
            .map(|(&slot, rt)| Friend {
                slot,
                settings: rt.settings.clone(),
            })
            .collect()
    }

    fn sync_inbox(&self, state: &AppState) {
        let active = self
            .friends
            .values()
            .filter(|rt| rt.hwnd.is_some() && !rt.settings.character_id.is_empty())
            .map(|rt| rt.settings.character_id.clone())
            .collect();
        state.notify.inbox.lock().unwrap_or_else(|e| e.into_inner()).select_many(active);
    }

    fn sync_surfaces(&mut self) {
        self.surfaces.sync(self.friends.values().filter_map(|rt| rt.hwnd).collect());
    }

    fn get(&self, slot: u8) -> Result<&Runtime> {
        self.friends.get(&slot).ok_or_else(|| fail("SHIMEJI_FRIEND_NOT_FOUND"))
    }
    fn get_mut(&mut self, slot: u8) -> Result<&mut Runtime> {
        self.friends.get_mut(&slot).ok_or_else(|| fail("SHIMEJI_FRIEND_NOT_FOUND"))
    }

    fn apply(&mut self, app: &AppHandle, state: &AppState, slot: u8, next: Settings) -> Result<()> {
        let rt = self.get_mut(slot)?;
        let old = std::mem::replace(&mut rt.settings, next);
        if let Err(error) = save(&state.app_data_dir, self.list()) {
            self.get_mut(slot)?.settings = old;
            return Err(error);
        }
        if !self.get(slot)?.settings.enabled {
            if let Err(error) = close(app, slot) {
                self.get_mut(slot)?.settings = old;
                save(&state.app_data_dir, self.list())?;
                return Err(error);
            }
        }
        let rt = self.get_mut(slot)?;
        rt.drag = None;
        rt.menu_side = None;
        rt.host = HostState::Ready;
        rt.hwnd = None;
        rt.last_probe = None;
        rt.revision = rt.revision.wrapping_add(1);
        if rt.settings.enabled {
            rt.mount(app, slot);
        } else {
            rt.area = None;
        }
        self.sync_surfaces();
        self.sync_inbox(state);
        Ok(())
    }

    fn add(&mut self, state: &AppState, character_id: String) -> Result<()> {
        if !character_id.is_empty() && self.friends.values().any(|rt| rt.settings.character_id == character_id) {
            return Err(fail("SHIMEJI_DUPLICATE_FRIEND"));
        }
        let slot = (0..SHIMEJI_WINDOWS.len() as u8)
            .find(|slot| !self.friends.contains_key(slot))
            .ok_or_else(|| fail("SHIMEJI_FRIEND_LIMIT"))?;
        let mut settings = Settings {
            character_id,
            ..Default::default()
        };
        // First show of each friend starts at a different position, then its own drag is retained.
        settings.placement.rel_x = 1.0 - f64::from(slot) * 0.2;
        self.friends.insert(
            slot,
            Runtime {
                settings,
                ..Default::default()
            },
        );
        if let Err(error) = save(&state.app_data_dir, self.list()) {
            self.friends.remove(&slot);
            return Err(error);
        }
        Ok(())
    }

    fn remove(&mut self, app: &AppHandle, state: &AppState, slot: u8) -> Result<()> {
        self.get(slot)?;
        close(app, slot)?;
        let Some(mut rt) = self.friends.remove(&slot) else {
            return Err(fail("SHIMEJI_FRIEND_NOT_FOUND"));
        };
        if let Err(error) = save(&state.app_data_dir, self.list()) {
            if rt.hwnd.take().is_some() {
                rt.mount(app, slot);
            }
            self.friends.insert(slot, rt);
            self.sync_surfaces();
            return Err(error);
        }
        self.sync_surfaces();
        self.sync_inbox(state);
        Ok(())
    }
}

pub enum Edit {
    Load,
    Add(String),
    Save(u8, Box<Settings>),
    Remove(u8),
    Recover(u8),
    Primary(u8),
}

async fn initialize(service: &Service, app: &AppHandle, state: &AppState) -> Result<()> {
    if service.fleet.lock().await.initialized {
        return Ok(());
    }
    let path = state.app_data_dir.join(FILE);
    let friends = if path.exists() {
        decode_file(&fs::read(path).map_err(|_| fail("SHIMEJI_IO"))?)?
    } else {
        vec![]
    };
    let mut startup = Vec::new();
    for friend in friends {
        let valid = friend.settings.enabled && assets::validate(state, &friend.settings).await.is_ok();
        startup.push((friend, valid));
    }
    let mut fleet = service.fleet.lock().await;
    for (friend, valid) in startup {
        // Invalid or missing art prevents mounting, never edits the saved preference.
        let mut rt = Runtime {
            settings: friend.settings,
            ..Default::default()
        };
        if valid {
            rt.mount(app, friend.slot);
        }
        fleet.friends.insert(friend.slot, rt);
    }
    fleet.initialized = true;
    fleet.sync_surfaces();
    fleet.sync_inbox(state);
    Ok(())
}

pub async fn edit(app: &AppHandle, state: &AppState, edit: Edit) -> Result<Vec<Friend>> {
    ipc::phase1_commands::ready(state)?;
    let service = app.state::<Service>();
    let _writer = service.edits.lock().await;
    initialize(&service, app, state).await?;
    let primary = matches!(edit, Edit::Primary(_));
    match edit {
        Edit::Load => {}
        Edit::Add(character) => {
            if !character.is_empty() {
                assets::validate_character(state, &character).await?;
            }
            service.fleet.lock().await.add(state, character)?;
        }
        Edit::Remove(slot) => service.fleet.lock().await.remove(app, state, slot)?,
        Edit::Save(slot, next) => {
            let mut next = *next;
            let changed = {
                let fleet = service.fleet.lock().await;
                let old = &fleet.get(slot)?.settings;
                next.placement = old.placement.clone();
                let changed = next.character_id != old.character_id && !next.character_id.is_empty();
                if changed && fleet.friends.values().any(|rt| rt.settings.character_id == next.character_id) {
                    return Err(fail("SHIMEJI_DUPLICATE_FRIEND"));
                }
                changed
            };
            if changed && !next.enabled {
                assets::validate_character(state, &next.character_id).await?;
            }
            assets::validate(state, &next).await?;
            let mut fleet = service.fleet.lock().await;
            next.placement = fleet.get(slot)?.settings.placement.clone();
            fleet.apply(app, state, slot, next)?;
        }
        Edit::Recover(slot) | Edit::Primary(slot) => {
            let mut next = service.fleet.lock().await.get(slot)?.settings.clone();
            if primary {
                next.placement = Default::default();
            } else {
                next.click_through = false;
            }
            if next.enabled {
                assets::validate(state, &next).await?;
            }
            let mut fleet = service.fleet.lock().await;
            if !primary {
                next.placement = fleet.get(slot)?.settings.placement.clone();
            }
            fleet.apply(app, state, slot, next)?;
        }
    }
    let list = service.fleet.lock().await.list();
    Ok(list)
}

pub async fn envelope(app: &AppHandle, state: &AppState, slot: u8, character: &str) -> Result<Vec<ipc::NotifyOpenPayloadV1>> {
    let service = app.state::<Service>();
    let fleet = service.fleet.lock().await;
    let Ok(rt) = fleet.get(slot) else { return Ok(vec![]) };
    if !rt.settings.enabled || character.is_empty() || rt.settings.character_id != character {
        return Ok(vec![]);
    }
    drop(fleet);
    Ok(inbox::targets(state, character).await)
}

pub async fn asset(app: &AppHandle, state: &AppState, slot: u8, id: ipc::ShimejiAssetRefV1) -> Result<ipc::ShimejiAssetInfoV1> {
    let service = app.state::<Service>();
    let fleet = service.fleet.lock().await;
    if !assets::configured(&fleet.get(slot)?.settings, &id) {
        return Err(fail(assets::INVALID));
    }
    drop(fleet);
    let item = assets::read(state, id).await?;
    if !assets::configured(&service.fleet.lock().await.get(slot)?.settings, &item.asset) {
        return Err(fail(assets::INVALID));
    }
    Ok(item)
}

pub async fn view(app: &AppHandle, state: &AppState, slot: u8) -> Result<View> {
    let service = app.state::<Service>();
    let (character, probe) = {
        let fleet = service.fleet.lock().await;
        let rt = fleet.get(slot)?;
        let probe = rt.last_probe.as_ref().is_none_or(|(last, _)| last.elapsed().as_secs() >= 10);
        (rt.settings.character_id.clone(), probe.then(|| (rt.revision, rt.settings.clone())))
    };
    let files = probe.map(|(revision, s)| (revision, assets::present(&state.app_data_dir, &s)));
    let envelope = !character.is_empty() && !inbox::targets(state, &character).await.is_empty();
    let mut fleet = service.fleet.lock().await;
    let rt = fleet.get_mut(slot)?;
    if rt.host == HostState::Ready && rt.hwnd.is_some() && rt.drag.is_none() {
        match app.get_webview_window(label(slot)?) {
            Some(win) => match monitor(&win, &rt.settings) {
                Ok(a) if rt.area.as_ref() != Some(&a) => {
                    let body = Body::at(&a, &rt.settings.placement, rt.settings.scale);
                    rt.update(app, slot, &win, a, body, false);
                }
                Err(_) => rt.retry(app, slot, false),
                _ => {}
            },
            None => rt.retry(app, slot, true),
        }
    }
    if let Some((_, files)) = files.filter(|(rev, _)| *rev == rt.revision) {
        if rt.last_probe.as_ref().is_some_and(|(_, old)| *old != files) {
            rt.revision = rt.revision.wrapping_add(1);
            let _ = app.emit_to("main", "shimeji:assets", slot);
        }
        rt.last_probe = Some((Instant::now(), files));
    }
    let s = &rt.settings;
    // A newly created hidden WebView may poll before its first successful mount.
    let layout = rt.layout().unwrap_or_else(|| {
        Area {
            key: String::new(),
            left: 0,
            top: 0,
            width: 320,
            height: 320,
            dpi: 1.,
        }
        .layout(&s.placement, s.scale, false)
    });
    Ok(View {
        layout,
        physics: rt.physics(),
        menu_side: rt.menu_side,
        sprites: s.sprites.clone(),
        scale: s.scale,
        reduced_motion: s.reduced_motion,
        has_envelope: envelope && s.character_id == character,
        hidden: rt.hwnd.is_none(),
        language: state.settings.get().language,
        revision: rt.revision,
    })
}

pub async fn action(app: &AppHandle, state: &AppState, slot: u8, action: Action) -> Result<ActionResult> {
    let service = app.state::<Service>();
    let _writer = if matches!(action, Action::SetScale { .. } | Action::Disable | Action::SetClickThrough) {
        Some(service.edits.lock().await)
    } else {
        None
    };
    let mut fleet = service.fleet.lock().await;
    let now = Instant::now();
    // Always consume the drag before even looking up a window or cursor.
    let released = if matches!(action, Action::Drop | Action::CancelDrag) {
        let anchor = fleet.get_mut(slot)?.release(now);
        if anchor.is_some() {
            fleet.surfaces.refresh();
        }
        if matches!(action, Action::CancelDrag) || anchor.is_none() {
            return Ok(fleet.get(slot)?.reply(anchor.is_some(), false));
        }
        anchor
    } else {
        None
    };
    let Fleet { friends, surfaces, .. } = &mut *fleet;
    let rt = friends.get_mut(&slot).ok_or_else(|| fail("SHIMEJI_FRIEND_NOT_FOUND"))?;
    if !rt.accepts(&action) {
        return Ok(rt.reply(false, false));
    }
    let Some(win) = app.get_webview_window(label(slot)?) else {
        rt.retry(app, slot, true);
        return Ok(rt.reply(false, false));
    };
    let Some(a) = rt.area.clone() else { return Ok(rt.reply(false, false)) };
    let scale = rt.settings.scale;
    let reduced = rt.settings.reduced_motion;
    match action {
        Action::OpenMenu | Action::CloseMenu => {
            if rt.drag.is_some() {
                return Ok(rt.reply(false, false));
            }
            let open = matches!(action, Action::OpenMenu);
            if open != rt.menu_side.is_some() {
                let mut body = rt.body;
                body.last_tick = None;
                if !rt.update(app, slot, &win, a, body, open) {
                    return Ok(rt.reply(false, false));
                }
                if win.set_focusable(open).is_ok() && open {
                    let _ = win.set_focus();
                }
            }
        }
        Action::Step { .. } | Action::Tick { .. } => {
            if rt.drag.is_some() || rt.menu_side.is_some() {
                return Ok(rt.reply(false, false));
            }
            let walk = match action {
                Action::Step { delta } if !reduced => Walk::Legacy(delta),
                Action::Tick { intent } => Walk::Intent(intent),
                _ => return Ok(rt.reply(false, false)),
            };
            let mut body = rt.body;
            let out = body.tick(&a, scale, &surfaces.snapshot(now), now, walk, reduced);
            if out.lost || out.turned {
                surfaces.refresh();
            }
            let ok = rt.update(app, slot, &win, a, body, false);
            return Ok(rt.reply(ok, ok && out.turned));
        }
        Action::DragStart => {
            if rt.menu_side.is_some() {
                return Ok(rt.reply(false, false));
            }
            let cursor = win.cursor_position().map_err(window_error)?;
            let (x, y) = a.position(&rt.settings.placement, scale);
            let size = f64::from(a.size(scale).max(1));
            rt.drag = Some((
                ((cursor.x - f64::from(x)) / size).clamp(0., 1.),
                ((cursor.y - f64::from(y)) / size).clamp(0., 1.),
            ));
            surfaces.refresh();
        }
        Action::DragMove | Action::Drop => {
            let Some((dx, dy)) = released.or(rt.drag) else {
                return Ok(rt.reply(false, false));
            };
            let cursor = win.cursor_position().map_err(window_error)?;
            let Some(m) = win.monitor_from_point(cursor.x, cursor.y).map_err(window_error)? else {
                rt.release(now);
                return Ok(rt.reply(false, false));
            };
            let a = area(m);
            let size = f64::from(a.size(scale));
            let pos = a.relative((cursor.x - dx * size).round() as i32, (cursor.y - dy * size).round() as i32, scale);
            let mut body = Body::at(&a, &pos, scale);
            if released.is_some() {
                body.release(now);
                if reduced {
                    body.tick(&a, scale, &surfaces.snapshot(now), now, Walk::Intent(ipc::ShimejiIntentV1::Rest), true);
                }
            }
            if !rt.update(app, slot, &win, a, body, false) {
                return Ok(rt.reply(false, false));
            }
            if released.is_some() {
                save(&state.app_data_dir, fleet.list())?;
            }
        }
        Action::ToggleMusicWidget => {
            app.emit_to("main", "shimeji:music-widget-toggle", ()).map_err(window_error)?;
        }
        Action::ClickEnvelope => {
            if rt.settings.character_id.is_empty() {
                return Ok(rt.reply(false, false));
            }
            let character = rt.settings.character_id.clone();
            drop(fleet);
            let rooms = inbox::targets(state, &character).await;
            let fleet = service.fleet.lock().await;
            let rt = fleet.get(slot)?;
            if rt.settings.character_id != character || !rt.accepts(&action) {
                return Ok(rt.reply(false, false));
            }
            if !rooms.is_empty() {
                let main = app.get_webview_window("main").ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
                main.unminimize().map_err(window_error)?;
                main.set_focus().map_err(window_error)?;
                let open = ipc::NotifyOpenPayloadV1 {
                    story_id: None,
                    channel: Some(format!("shimeji:open:{slot}:{}", rt.settings.character_id)),
                };
                app.emit_to("main", crate::notify::OPEN_EVENT, open).map_err(window_error)?;
            }
            return Ok(rt.reply(true, false));
        }
        Action::HideTemporarily => {
            close(app, slot)?;
            rt.host = HostState::UserHidden;
            rt.drag = None;
            rt.hwnd = None;
            rt.menu_side = None;
            fleet.sync_surfaces();
        }
        _ => {
            let mut next = rt.settings.clone();
            match action {
                Action::SetScale { scale } if [0.75, 1., 1.25, 1.5].contains(&scale) => next.scale = scale,
                Action::SetClickThrough => next.click_through = true,
                Action::Disable => next.enabled = false,
                _ => return Err(fail(assets::INVALID)),
            }
            fleet.apply(app, state, slot, next)?;
            let _ = app.emit_to("main", "shimeji:changed", slot);
        }
    }
    Ok(fleet.get(slot)?.reply(true, false))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{ShimejiAssetRefV1 as Asset, ShimejiFrameV1};

    fn runtime() -> Runtime {
        let a = Area {
            key: "desktop".into(),
            left: -800,
            top: 0,
            width: 800,
            height: 600,
            dpi: 1.,
        };
        let settings = Settings {
            enabled: true,
            click_through: true,
            ..Default::default()
        };
        Runtime {
            body: Body::at(&a, &settings.placement, 1.),
            area: Some(a),
            settings,
            hwnd: Some(77),
            ..Default::default()
        }
    }

    #[test]
    fn drop_releases_even_if_placement_fails() {
        let mut rt = runtime();
        rt.drag = Some((0.1, 0.4));
        rt.body.vy = 330.;
        assert_eq!(rt.physics().motion, Motion::Dragging);
        let before = rt.layout();
        assert!(rt.release(Instant::now()).is_some());
        let mut next = rt.body;
        next.y -= 10.;
        assert!(rt.commit(rt.area.clone().unwrap(), next, false, |_, _, _| Err(window_error(()))).is_err());
        assert!(rt.drag.is_none());
        assert_eq!(rt.body.vy, 0.);
        assert_eq!(rt.physics().motion, Motion::Falling);
        assert_eq!(rt.layout(), before);
        assert_eq!(rt.layout_seq, 0);
    }

    #[test]
    fn recovery_delays_are_bounded_and_preserve_installed_region() {
        let mut rt = runtime();
        let previous = rt.reply(true, false).layout;
        let now = Instant::now();
        for ms in [100, 250, 500, 1000, 1000] {
            assert_eq!(rt.backoff(now, false), now + Duration::from_millis(ms));
            assert!(matches!(rt.host, HostState::Recovering { .. }));
            assert_eq!(rt.reply(false, false).layout, previous);
        }
        rt.mounted(rt.area.clone().unwrap(), 77, previous.unwrap(), false);
        assert_eq!(rt.host, HostState::Ready);
        assert_eq!(rt.layout_seq, 0);
        assert!(rt.accepts(&Action::Step { delta: 1. }));
        rt.backoff(now, true);
        assert!(rt.reply(false, false).layout.is_none());
        assert_eq!(rt.layout(), previous);
    }

    #[test]
    fn four_bodies_commit_independently_and_motion_never_reloads_assets() {
        let mut fleet = Fleet::default();
        for slot in 0..4 {
            fleet.friends.insert(slot, runtime());
        }
        for slot in 0..4 {
            let rt = fleet.get_mut(slot).unwrap();
            let mut b = rt.body;
            b.x -= f64::from(slot);
            rt.commit(rt.area.clone().unwrap(), b, false, |_, _, _| Ok(())).unwrap();
            rt.commit(rt.area.clone().unwrap(), b, false, |_, _, _| panic!("unnecessary install")).unwrap();
        }
        for slot in 0..4 {
            let rt = fleet.get(slot).unwrap();
            assert_eq!(rt.layout().unwrap().sprite.left, 640 - u32::from(slot));
            assert_eq!(rt.layout_seq, u32::from(slot != 0));
            assert_eq!(rt.revision, 0);
        }
    }

    #[test]
    fn startup_failure_does_not_disable_friend_when_saving_another() {
        let mut fleet = Fleet::default();
        let mut first = runtime();
        first.backoff(Instant::now(), true);
        fleet.friends.insert(0, first);
        fleet.friends.insert(1, runtime());
        fleet.get_mut(1).unwrap().settings.scale = 1.5;
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), fleet.list()).unwrap();
        let friends = decode_file(&fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert!(friends[0].settings.enabled);
        assert_eq!(friends[1].settings.scale, 1.5);
    }

    #[test]
    fn click_through_permits_legacy_step_tick_and_cancel_only() {
        let rt = runtime();
        for json in [
            r#"{"kind":"step","delta":1.5}"#,
            r#"{"kind":"tick","intent":"rest"}"#,
            r#"{"kind":"cancelDrag"}"#,
        ] {
            assert!(rt.accepts(&serde_json::from_str(json).unwrap()));
        }
        assert!(!rt.accepts(&Action::OpenMenu));
        assert!(!rt.accepts(&Action::DragStart));
        let mut reply = serde_json::to_value(rt.reply(true, false)).unwrap();
        assert_eq!(reply["physics"], serde_json::json!({"motion":"grounded","perched":false,"layoutSeq":0}));
        reply.as_object_mut().unwrap().remove("physics");
        assert_eq!(serde_json::from_value::<ActionResult>(reply).unwrap().physics, Physics::default());
    }

    fn config(id: &str, scale: f64, sha: &str) -> Settings {
        let mut settings = Settings {
            enabled: true,
            character_id: id.into(),
            scale,
            click_through: true,
            reduced_motion: true,
            ..Default::default()
        };
        settings.placement.monitor_key = "synthetic-monitor".into();
        settings.placement.rel_x = 0.13;
        settings.placement.rel_y = 0.72;
        settings.sprites.still = Some(Asset::BlobRef { sha256: sha.into() });
        settings.sprites.walk.frames.push(ShimejiFrameV1 {
            asset: Asset::ManagedFile {
                sha256: sha.into(),
                ext: "png".into(),
            },
            duration_ms: Some(100),
        });
        settings
    }

    #[test]
    fn legacy_profile_roundtrips_without_losing_any_setting_or_art() {
        let legacy = config("legacy-id", 1.25, &"a".repeat(64));
        let migrated = decode_file(&serde_json::to_vec(&legacy).unwrap()).unwrap();
        assert_eq!(migrated.len(), 1);
        assert_eq!(migrated[0].slot, 0);
        assert_eq!(serde_json::to_value(&migrated[0].settings).unwrap(), serde_json::to_value(&legacy).unwrap());
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), migrated).unwrap();
        let restored = decode_file(&fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(serde_json::to_value(&restored[0].settings).unwrap(), serde_json::to_value(&legacy).unwrap());
        assert!(decode_file(&serde_json::to_vec(&Settings::default()).unwrap()).unwrap().is_empty());
        let mut unassigned = config("", 1.25, &"b".repeat(64));
        unassigned.enabled = false;
        let migrated = decode_file(&serde_json::to_vec(&unassigned).unwrap()).unwrap();
        assert_eq!(migrated.len(), 1);
        save(dir.path(), migrated).unwrap();
        let restored = decode_file(&fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&restored[0].settings).unwrap(), serde_json::to_value(&unassigned).unwrap());
    }

    #[test]
    fn fleet_rejects_duplicate_slots_characters_unknown_versions_and_outside_labels() {
        let a = Friend {
            slot: 0,
            settings: config("a", 1.0, &"a".repeat(64)),
        };
        let b = Friend {
            slot: 1,
            settings: config("b", 1.25, &"b".repeat(64)),
        };
        let file = |version, friends| serde_json::to_vec(&FleetFile { version, friends }).unwrap();
        assert_eq!(decode_file(&file(2, vec![a.clone(), b.clone()])).unwrap().len(), 2);
        assert!(decode_file(&file(3, vec![a.clone()])).is_err());
        assert!(decode_file(&file(2, vec![a.clone(), Friend { slot: 0, ..b.clone() }])).is_err());
        assert!(decode_file(&file(2, vec![a.clone(), Friend { slot: 2, ..a.clone() }])).is_err());
        assert!(decode_file(&file(2, vec![Friend { slot: 4, ..a }])).is_err());
        assert!(label(4).is_err());
    }

    #[test]
    fn standalone_friends_are_saved_and_restored_independently_with_existing_links() {
        let dir = tempfile::tempdir().unwrap();
        let friends = vec![
            Friend {
                slot: 0,
                settings: config("", 1.0, &"a".repeat(64)),
            },
            Friend {
                slot: 1,
                settings: config("", 1.25, &"b".repeat(64)),
            },
            Friend {
                slot: 2,
                settings: config("legacy", 1.5, &"c".repeat(64)),
            },
        ];
        save(dir.path(), friends.clone()).unwrap();
        let restored = decode_file(&fs::read(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(restored).unwrap(), serde_json::to_value(friends).unwrap());
    }

    #[test]
    fn distinct_runtime_slots_keep_independent_settings_and_asset_scope() {
        let a = config("a", 1.0, &"a".repeat(64));
        let b = config("b", 1.25, &"b".repeat(64));
        let asset_a = a.sprites.still.clone().unwrap();
        let asset_b = b.sprites.still.clone().unwrap();
        let mut fleet = Fleet::default();
        fleet.friends.insert(
            0,
            Runtime {
                settings: a,
                ..Default::default()
            },
        );
        fleet.friends.insert(
            1,
            Runtime {
                settings: b,
                ..Default::default()
            },
        );
        assert!(assets::configured(&fleet.get(0).unwrap().settings, &asset_a));
        assert!(!assets::configured(&fleet.get(0).unwrap().settings, &asset_b));
        assert!(assets::configured(&fleet.get(1).unwrap().settings, &asset_b));
        assert!(!assets::configured(&fleet.get(1).unwrap().settings, &asset_a));
        let first = fleet.get_mut(0).unwrap();
        first.settings.enabled = false;
        first.settings.placement.rel_x = 0.95;
        let second = fleet.get(1).unwrap();
        assert!(second.settings.enabled);
        assert_eq!(second.settings.placement.rel_x, 0.13);
        assert_eq!(second.settings.scale, 1.25);
    }
}
