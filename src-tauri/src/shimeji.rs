pub(crate) mod assets;
pub(crate) mod inbox;
mod placement;

use crate::{
    ipc::{self, ShimejiSettingsV1 as Settings, ShimejiWidgetActionV1 as Action, ShimejiWidgetViewV1 as View},
    AppState,
};
use placement::Area;
use std::{fs, path::Path};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

type Result<T> = std::result::Result<T, ipc::IpcErrorV1>;
const LABEL: &str = "shimeji-widget";
const FILE: &str = "shimeji_settings.json";
fn fail(code: &str) -> ipc::IpcErrorV1 {
    ipc::phase1_commands::error(code)
}
fn window_error<T>(_: T) -> ipc::IpcErrorV1 {
    fail("SHIMEJI_WINDOW")
}

#[derive(Default)]
pub struct Service(tokio::sync::Mutex<Runtime>);
#[derive(Default)]
struct Runtime {
    settings: Settings,
    initialized: bool,
    hidden: bool,
    revision: u32,
    drag: Option<(f64, f64)>,
    area: Option<Area>,
    last_probe: Option<(std::time::Instant, Vec<bool>)>,
}

fn save(dir: &Path, s: &Settings) -> Result<()> {
    use std::io::Write;
    let io = |_| fail("SHIMEJI_IO");
    let tmp = dir.join(format!("{FILE}.tmp"));
    if tmp.exists() {
        fs::remove_file(&tmp).map_err(io)?
    }
    let mut f = fs::File::create_new(&tmp).map_err(io)?;
    f.write_all(&serde_json::to_vec(s).map_err(|_| fail("SHIMEJI_IO"))?).map_err(io)?;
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

fn place(win: &WebviewWindow, a: &Area, s: &Settings, resize: bool) -> Result<()> {
    let (x, y) = a.position(&s.placement, s.scale);
    win.set_position(PhysicalPosition::new(x, y)).map_err(window_error)?;
    if resize {
        let side = a.size(s.scale);
        win.set_size(PhysicalSize::new(side, side)).map_err(window_error)?;
    }
    Ok(())
}

fn open(app: &AppHandle) -> Result<WebviewWindow> {
    tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("shimeji.html".into()))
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

fn close(app: &AppHandle) -> Result<()> {
    if let Some(win) = app.get_webview_window(LABEL) {
        win.destroy().map_err(window_error)?
    }
    Ok(())
}

impl Runtime {
    fn configure(&mut self, app: &AppHandle, s: &Settings) -> Result<()> {
        self.drag = None;
        if !s.enabled {
            self.area = None;
            return close(app);
        }
        let win = match app.get_webview_window(LABEL) {
            Some(w) => w,
            None => open(app)?,
        };
        let a = monitor(&win, s)?;
        place(&win, &a, s, true)?;
        self.area = Some(a);
        win.set_always_on_top(s.always_on_top).map_err(window_error)?;
        win.set_ignore_cursor_events(s.click_through).map_err(window_error)?;
        win.show().map_err(window_error)
    }

    fn apply(&mut self, app: &AppHandle, state: &AppState, s: Settings) -> Result<Settings> {
        let result = self.configure(app, &s).and_then(|_| save(&state.app_data_dir, &s));
        if let Err(e) = result {
            let old = self.settings.clone();
            if self.hidden || self.configure(app, &old).is_err() {
                let _ = close(app);
            }
            return Err(e);
        }
        state
            .notify
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .select(s.enabled.then(|| s.character_id.clone()));
        self.last_probe = None;
        self.settings = s.clone();
        self.hidden = false;
        self.revision = self.revision.wrapping_add(1);
        Ok(s)
    }
}

pub enum Edit {
    Load,
    Save(Box<Settings>),
    Recover,
    Primary,
}

pub async fn edit(app: &AppHandle, state: &AppState, edit: Edit) -> Result<Settings> {
    ipc::phase1_commands::ready(state)?;
    let service = app.state::<Service>();
    let mut rt = service.0.lock().await;
    if !rt.initialized {
        let path = state.app_data_dir.join(FILE);
        if path.exists() {
            rt.settings = serde_json::from_slice(&fs::read(path).map_err(|_| fail("SHIMEJI_IO"))?).map_err(|_| fail("SHIMEJI_IO"))?;
        }
        rt.initialized = true;
        if matches!(edit, Edit::Load) && rt.settings.enabled {
            let s = rt.settings.clone();
            rt.settings.enabled = false;
            assets::validate(state, &s).await?;
            return rt.apply(app, state, s);
        }
    }
    let mut s = rt.settings.clone();
    match edit {
        Edit::Load => return Ok(s),
        Edit::Save(next) => {
            s = *next;
            // A draft in the editor must not overwrite a more recent drag.
            s.placement = rt.settings.placement.clone();
        }
        Edit::Recover => s.click_through = false,
        Edit::Primary => s.placement = Default::default(),
    }
    if s.enabled {
        assets::validate(state, &s).await?
    }
    rt.apply(app, state, s)
}

pub async fn asset(app: &AppHandle, state: &AppState, id: ipc::ShimejiAssetRefV1) -> Result<ipc::ShimejiAssetInfoV1> {
    let service = app.state::<Service>();
    let rt = service.0.lock().await;
    if !assets::configured(&rt.settings, &id) {
        return Err(fail(assets::INVALID));
    }
    assets::read(state, id).await
}

pub async fn view(app: &AppHandle, state: &AppState) -> Result<View> {
    let service = app.state::<Service>();
    let mut rt = service.0.lock().await;
    let win = app.get_webview_window(LABEL).ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
    let a = monitor(&win, &rt.settings)?;
    if rt.drag.is_none() && rt.area.as_ref() != Some(&a) {
        place(&win, &a, &rt.settings, true)?;
        rt.area = Some(a);
    }
    if rt.last_probe.as_ref().is_none_or(|(last, _)| last.elapsed().as_secs() >= 10) {
        let files = assets::present(&state.app_data_dir, &rt.settings);
        if rt.last_probe.as_ref().is_some_and(|(_, old)| *old != files) {
            rt.revision = rt.revision.wrapping_add(1);
            let _ = app.emit_to("main", "shimeji:assets", ());
        }
        rt.last_probe = Some((std::time::Instant::now(), files));
    }
    let s = &rt.settings;
    Ok(View {
        sprites: s.sprites.clone(),
        scale: s.scale,
        reduced_motion: s.reduced_motion,
        has_envelope: !inbox::targets(state).await.is_empty(),
        hidden: rt.hidden,
        language: state.settings.get().language,
        revision: rt.revision,
    })
}

pub async fn action(app: &AppHandle, state: &AppState, action: Action) -> Result<bool> {
    let service = app.state::<Service>();
    let mut rt = service.0.lock().await;
    let win = app.get_webview_window(LABEL).ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
    if !rt.settings.enabled || rt.hidden || (rt.settings.click_through && !matches!(action, Action::Step { .. })) {
        return Ok(false);
    }
    match action {
        Action::Step { delta } => {
            if rt.settings.reduced_motion || rt.drag.is_some() {
                return Ok(false);
            }
            let a = rt.area.clone().ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
            let scale = rt.settings.scale;
            let turn = a.step(&mut rt.settings.placement, scale, delta);
            place(&win, &a, &rt.settings, false)?;
            return Ok(turn);
        }
        Action::DragStart => {
            let cursor = win.cursor_position().map_err(window_error)?;
            let pos = win.outer_position().map_err(window_error)?;
            let size = win.outer_size().map_err(window_error)?;
            rt.drag = Some((
                (cursor.x - pos.x as f64) / size.width.max(1) as f64,
                (cursor.y - pos.y as f64) / size.height.max(1) as f64,
            ));
        }
        Action::DragMove | Action::Drop => {
            if let Some((dx, dy)) = rt.drag {
                let cursor = win.cursor_position().map_err(window_error)?;
                let Some(m) = win.monitor_from_point(cursor.x, cursor.y).map_err(window_error)? else {
                    rt.drag = None;
                    return Ok(false);
                };
                let a = area(m);
                let scale = rt.settings.scale;
                let side = a.size(scale) as f64;
                rt.settings.placement = a.relative((cursor.x - dx * side).round() as i32, (cursor.y - dy * side).round() as i32, scale);
                place(&win, &a, &rt.settings, rt.area.as_ref() != Some(&a))?;
                rt.area = Some(a);
                if matches!(action, Action::Drop) {
                    rt.drag = None;
                    save(&state.app_data_dir, &rt.settings)?
                }
            }
        }
        Action::ClickEnvelope => {
            let rooms = inbox::targets(state).await;
            if !rooms.is_empty() {
                let main = app.get_webview_window("main").ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
                main.unminimize().map_err(window_error)?;
                main.set_focus().map_err(window_error)?;
                // Main resolves this signal against the live unread set, without
                // passing any room identifiers to the companion.
                let open = ipc::NotifyOpenPayloadV1 {
                    story_id: None,
                    channel: Some("shimeji:open".into()),
                };
                app.emit_to("main", crate::notify::OPEN_EVENT, open).map_err(window_error)?;
            }
        }
        Action::HideTemporarily => {
            close(app)?;
            rt.hidden = true;
        }
        _ => {
            let mut next = rt.settings.clone();
            match action {
                Action::SetScale { scale } if [0.75, 1., 1.25, 1.5].contains(&scale) => next.scale = scale,
                Action::SetClickThrough => next.click_through = true,
                Action::Disable => next.enabled = false,
                _ => return Err(fail(assets::INVALID)),
            }
            rt.apply(app, state, next)?;
            let _ = app.emit_to("main", "shimeji:changed", ());
        }
    }
    Ok(false)
}
