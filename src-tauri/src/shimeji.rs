pub(crate) mod assets;
pub(crate) mod inbox;
mod overlay;
mod placement;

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
pub struct Service(tokio::sync::Mutex<Fleet>);
#[derive(Default)]
struct Runtime {
    settings: Settings,
    hidden: bool,
    revision: u32,
    drag: Option<(f64, f64)>,
    menu_side: Option<MenuSide>,
    area: Option<Area>,
    last_probe: Option<(std::time::Instant, Vec<bool>)>,
}

#[derive(Default)]
struct Fleet {
    initialized: bool,
    friends: BTreeMap<u8, Runtime>,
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
fn place(win: &WebviewWindow, a: &Area, s: &Settings, menu: bool, resize: bool) -> Result<Layout> {
    let layout = a.layout(&s.placement, s.scale, menu);
    let result = (|| {
        if resize {
            win.set_ignore_cursor_events(true).map_err(window_error)?;
            win.set_position(PhysicalPosition::new(a.left, a.top)).map_err(window_error)?;
            win.set_size(PhysicalSize::new(a.width, a.height)).map_err(window_error)?;
        }
        if !overlay::install(win, layout) {
            return Err(fail("SHIMEJI_WINDOW"));
        }
        if resize {
            win.set_ignore_cursor_events(s.click_through).map_err(window_error)?;
        }
        Ok(layout)
    })();
    if result.is_err() {
        // Never leave a work-area sized, unbounded input surface visible.
        let _ = win.set_ignore_cursor_events(true);
        let _ = win.hide();
    }
    result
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
        if !self.settings.enabled || self.hidden {
            return None;
        }
        self.area
            .as_ref()
            .map(|a| a.layout(&self.settings.placement, self.settings.scale, self.menu_side.is_some()))
    }
    fn reply(&self, handled: bool, turned: bool) -> ActionResult {
        ActionResult {
            handled,
            turned,
            layout: self.layout(),
        }
    }

    fn configure(&mut self, app: &AppHandle, slot: u8, s: &Settings) -> Result<()> {
        self.drag = None;
        self.menu_side = None;
        if !s.enabled {
            self.area = None;
            return close(app, slot);
        }
        let win = match app.get_webview_window(label(slot)?) {
            Some(w) => w,
            None => open(app, slot)?,
        };
        let a = monitor(&win, s)?;
        place(&win, &a, s, false, true)?;
        let _ = win.set_focusable(false);
        self.area = Some(a);
        win.set_always_on_top(s.always_on_top).map_err(window_error)?;
        win.set_ignore_cursor_events(s.click_through).map_err(window_error)?;
        win.show().map_err(window_error)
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
            .filter(|rt| rt.settings.enabled && !rt.settings.character_id.is_empty())
            .map(|rt| rt.settings.character_id.clone())
            .collect();
        state.notify.inbox.lock().unwrap_or_else(|e| e.into_inner()).select_many(active);
    }

    async fn initialize(&mut self, app: &AppHandle, state: &AppState) -> Result<()> {
        if self.initialized {
            return Ok(());
        }
        let path = state.app_data_dir.join(FILE);
        let friends = if path.exists() {
            decode_file(&fs::read(path).map_err(|_| fail("SHIMEJI_IO"))?)?
        } else {
            vec![]
        };
        for friend in friends {
            let mut rt = Runtime {
                settings: friend.settings,
                ..Default::default()
            };
            if rt.settings.enabled {
                let next = rt.settings.clone();
                // Keep the configuration/art even if this individual window cannot start.
                if assets::validate(state, &next).await.is_err() || rt.configure(app, friend.slot, &next).is_err() {
                    let _ = close(app, friend.slot);
                    rt.settings.enabled = false;
                }
            }
            self.friends.insert(friend.slot, rt);
        }
        self.initialized = true;
        self.sync_inbox(state);
        Ok(())
    }

    fn get(&self, slot: u8) -> Result<&Runtime> {
        self.friends.get(&slot).ok_or_else(|| fail("SHIMEJI_FRIEND_NOT_FOUND"))
    }
    fn get_mut(&mut self, slot: u8) -> Result<&mut Runtime> {
        self.friends.get_mut(&slot).ok_or_else(|| fail("SHIMEJI_FRIEND_NOT_FOUND"))
    }

    fn apply(&mut self, app: &AppHandle, state: &AppState, slot: u8, next: Settings) -> Result<()> {
        let (old, hidden) = {
            let rt = self.get(slot)?;
            (rt.settings.clone(), rt.hidden)
        };
        let result = self.get_mut(slot)?.configure(app, slot, &next);
        if result.is_ok() {
            self.get_mut(slot)?.settings = next;
        }
        let result = result.and_then(|_| save(&state.app_data_dir, self.list()));
        if let Err(error) = result {
            let rt = self.get_mut(slot)?;
            rt.settings = old.clone();
            if hidden || rt.configure(app, slot, &old).is_err() {
                let _ = close(app, slot);
            }
            return Err(error);
        }
        let rt = self.get_mut(slot)?;
        rt.hidden = false;
        rt.last_probe = None;
        rt.revision = rt.revision.wrapping_add(1);
        self.sync_inbox(state);
        Ok(())
    }

    async fn add(&mut self, state: &AppState, character_id: String) -> Result<()> {
        if !character_id.is_empty() {
            assets::validate_character(state, &character_id).await?;
            if self.friends.values().any(|rt| rt.settings.character_id == character_id) {
                return Err(fail("SHIMEJI_DUPLICATE_FRIEND"));
            }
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
            let old = rt.settings.clone();
            if !rt.hidden {
                let _ = rt.configure(app, slot, &old);
            }
            self.friends.insert(slot, rt);
            return Err(error);
        }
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

pub async fn edit(app: &AppHandle, state: &AppState, edit: Edit) -> Result<Vec<Friend>> {
    ipc::phase1_commands::ready(state)?;
    let service = app.state::<Service>();
    let mut fleet = service.0.lock().await;
    fleet.initialize(app, state).await?;
    let primary = matches!(&edit, Edit::Primary(_));
    match edit {
        Edit::Load => {}
        Edit::Add(character) => fleet.add(state, character).await?,
        Edit::Remove(slot) => fleet.remove(app, state, slot)?,
        Edit::Save(slot, next) => {
            let mut next = *next;
            let old = &fleet.get(slot)?.settings;
            // Optional association; changing it never changes the slot or artwork.
            if next.character_id != old.character_id && !next.character_id.is_empty() {
                if fleet.friends.values().any(|rt| rt.settings.character_id == next.character_id) {
                    return Err(fail("SHIMEJI_DUPLICATE_FRIEND"));
                }
                assets::validate_character(state, &next.character_id).await?;
            }
            next.placement = old.placement.clone();
            assets::validate(state, &next).await?;
            fleet.apply(app, state, slot, next)?;
        }
        Edit::Recover(slot) | Edit::Primary(slot) => {
            let mut next = fleet.get(slot)?.settings.clone();
            if primary {
                next.placement = Default::default();
            } else {
                next.click_through = false;
            }
            if next.enabled {
                assets::validate(state, &next).await?;
            }
            fleet.apply(app, state, slot, next)?;
        }
    }
    Ok(fleet.list())
}

pub async fn envelope(app: &AppHandle, state: &AppState, slot: u8, character: &str) -> Result<Vec<ipc::NotifyOpenPayloadV1>> {
    let service = app.state::<Service>();
    let fleet = service.0.lock().await;
    let Ok(rt) = fleet.get(slot) else { return Ok(vec![]) };
    if !rt.settings.enabled || character.is_empty() || rt.settings.character_id != character {
        return Ok(vec![]);
    }
    Ok(inbox::targets(state, character).await)
}

pub async fn asset(app: &AppHandle, state: &AppState, slot: u8, id: ipc::ShimejiAssetRefV1) -> Result<ipc::ShimejiAssetInfoV1> {
    let service = app.state::<Service>();
    let fleet = service.0.lock().await;
    if !assets::configured(&fleet.get(slot)?.settings, &id) {
        return Err(fail(assets::INVALID));
    }
    assets::read(state, id).await
}

pub async fn view(app: &AppHandle, state: &AppState, slot: u8) -> Result<View> {
    let service = app.state::<Service>();
    let mut fleet = service.0.lock().await;
    let rt = fleet.get_mut(slot)?;
    let win = app.get_webview_window(label(slot)?).ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
    let a = monitor(&win, &rt.settings)?;
    if rt.drag.is_none() && rt.area.as_ref() != Some(&a) {
        if let Err(error) = place(&win, &a, &rt.settings, false, true) {
            rt.hidden = true;
            return Err(error);
        }
        rt.menu_side = None;
        let _ = win.set_focusable(false);
        rt.area = Some(a);
    }
    if rt.last_probe.as_ref().is_none_or(|(last, _)| last.elapsed().as_secs() >= 10) {
        let files = assets::present(&state.app_data_dir, &rt.settings);
        if rt.last_probe.as_ref().is_some_and(|(_, old)| *old != files) {
            rt.revision = rt.revision.wrapping_add(1);
            let _ = app.emit_to("main", "shimeji:assets", slot);
        }
        rt.last_probe = Some((std::time::Instant::now(), files));
    }
    let s = &rt.settings;
    Ok(View {
        layout: rt.layout().ok_or_else(|| fail("SHIMEJI_WINDOW"))?,
        menu_side: rt.menu_side,
        sprites: s.sprites.clone(),
        scale: s.scale,
        reduced_motion: s.reduced_motion,
        has_envelope: !s.character_id.is_empty() && !inbox::targets(state, &s.character_id).await.is_empty(),
        hidden: rt.hidden,
        language: state.settings.get().language,
        revision: rt.revision,
    })
}

pub async fn action(app: &AppHandle, state: &AppState, slot: u8, action: Action) -> Result<ActionResult> {
    let service = app.state::<Service>();
    let mut fleet = service.0.lock().await;
    let rt = fleet.get_mut(slot)?;
    let win = app.get_webview_window(label(slot)?).ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
    if !rt.settings.enabled || rt.hidden || (rt.settings.click_through && !matches!(action, Action::Step { .. })) {
        return Ok(rt.reply(false, false));
    }
    match action {
        Action::OpenMenu => {
            if rt.drag.is_some() {
                return Ok(rt.reply(false, false));
            }
            if rt.menu_side.is_none() {
                let a = rt.area.clone().ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
                let layout = match place(&win, &a, &rt.settings, true, false) {
                    Ok(layout) => layout,
                    Err(error) => {
                        rt.hidden = true;
                        return Err(error);
                    }
                };
                rt.menu_side = layout.menu_side;
                // Only explicit interaction temporarily focuses our own menu for Escape/blur.
                if win.set_focusable(true).is_ok() {
                    let _ = win.set_focus();
                }
            }
        }
        Action::CloseMenu => {
            if rt.menu_side.is_some() {
                let a = rt.area.clone().ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
                if let Err(error) = place(&win, &a, &rt.settings, false, false) {
                    rt.hidden = true;
                    return Err(error);
                }
                rt.menu_side = None;
                let _ = win.set_focusable(false);
            }
        }
        Action::Step { delta } => {
            if rt.settings.reduced_motion || rt.drag.is_some() || rt.menu_side.is_some() {
                return Ok(rt.reply(false, false));
            }
            let a = rt.area.clone().ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
            let scale = rt.settings.scale;
            let before = a.layout(&rt.settings.placement, scale, false);
            let turn = a.step(&mut rt.settings.placement, scale, delta);
            // Sub-pixel steps do not need to rebuild the native region.
            if before != a.layout(&rt.settings.placement, scale, false) {
                if let Err(error) = place(&win, &a, &rt.settings, false, false) {
                    rt.hidden = true;
                    return Err(error);
                }
            }
            return Ok(rt.reply(true, turn));
        }
        Action::DragStart => {
            if rt.menu_side.is_some() {
                return Ok(rt.reply(false, false));
            }
            // Relative to the sprite, not the work-area-sized window.
            let cursor = win.cursor_position().map_err(window_error)?;
            let a = rt.area.as_ref().ok_or_else(|| fail("SHIMEJI_WINDOW"))?;
            let scale = rt.settings.scale;
            let (x, y) = a.position(&rt.settings.placement, scale);
            let size = f64::from(a.size(scale).max(1));
            rt.drag = Some((
                ((cursor.x - f64::from(x)) / size).clamp(0., 1.),
                ((cursor.y - f64::from(y)) / size).clamp(0., 1.),
            ));
        }
        Action::DragMove | Action::Drop => {
            if rt.menu_side.is_some() {
                return Ok(rt.reply(false, false));
            }
            if let Some((dx, dy)) = rt.drag {
                // Cursor coordinates are read only during our explicit pointer-captured drag.
                let cursor = win.cursor_position().map_err(window_error)?;
                let Some(m) = win.monitor_from_point(cursor.x, cursor.y).map_err(window_error)? else {
                    rt.drag = None;
                    return Ok(rt.reply(false, false));
                };
                let a = area(m);
                let scale = rt.settings.scale;
                let side = a.size(scale) as f64;
                rt.settings.placement = a.relative((cursor.x - dx * side).round() as i32, (cursor.y - dy * side).round() as i32, scale);
                let resize = rt.area.as_ref() != Some(&a);
                if let Err(error) = place(&win, &a, &rt.settings, false, resize) {
                    rt.hidden = true;
                    return Err(error);
                }
                rt.area = Some(a);
                if matches!(action, Action::Drop) {
                    rt.drag = None;
                    save(&state.app_data_dir, fleet.list())?
                }
            }
        }
        Action::ClickEnvelope => {
            if rt.settings.character_id.is_empty() {
                return Ok(rt.reply(false, false));
            }
            let rooms = inbox::targets(state, &rt.settings.character_id).await;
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
        }
        Action::HideTemporarily => {
            close(app, slot)?;
            rt.hidden = true;
            rt.menu_side = None;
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
