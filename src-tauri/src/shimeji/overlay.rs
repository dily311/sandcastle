//! Restrict the HWND of our own transparent work-area host to its sprite/menu.
//! Unlike HTTRANSPARENT, an OS window region does not depend on another window's
//! message thread. No input hooks, cursor polling, or forwarding to other apps.
use crate::ipc::{ShimejiWidgetLayoutV1 as Layout, ShimejiWidgetRectV1 as Rect};
use tauri::WebviewWindow;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, HRGN, RGN_OR},
};

struct Region(HRGN);

/// Resize/mount starts with input disabled. An incremental SetWindowRgn
/// failure leaves the previous region owned by Windows, so keep it visible.
pub(super) fn guarded<T, E>(
    resize: bool,
    prepare: impl FnOnce() -> Result<(), E>,
    install: impl FnOnce() -> Result<T, E>,
    enable: impl FnOnce() -> Result<(), E>,
    hide: impl FnOnce(),
) -> Result<T, E> {
    if !resize {
        return install();
    }
    let result = prepare().and_then(|()| install()).and_then(|value| enable().map(|()| value));
    if result.is_err() {
        hide();
    }
    result
}
impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns an allocated GDI region until SetWindowRgn
        // succeeds, at which point ownership moves to Windows and it is forgotten.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
fn from_rect(r: Rect, w: u32, h: u32) -> Option<Region> {
    if r.width == 0 || r.height == 0 || r.left.checked_add(r.width)? > w || r.top.checked_add(r.height)? > h {
        return None;
    }
    let x = i32::try_from(r.left).ok()?;
    let y = i32::try_from(r.top).ok()?;
    let right = i32::try_from(r.left + r.width).ok()?;
    let bottom = i32::try_from(r.top + r.height).ok()?;
    // SAFETY: all values are nonnegative and bounded by this host's work area.
    let raw = unsafe { CreateRectRgn(x, y, right, bottom) };
    if raw.is_invalid() {
        None
    } else {
        Some(Region(raw))
    }
}
fn region(layout: Layout) -> Option<Region> {
    // Fail closed if a malformed or degenerate layout could cover the work area.
    if layout.width < 2 || layout.height < 2 || layout.sprite.width > layout.width / 2 || layout.sprite.height > layout.height / 2 {
        return None;
    }
    let shape = from_rect(layout.sprite, layout.width, layout.height)?;
    if let Some(menu) = layout.menu {
        // Region may never be the entire host, even for malformed configuration.
        let sprite_area = u64::from(layout.sprite.width) * u64::from(layout.sprite.height);
        let menu_area = u64::from(menu.width) * u64::from(menu.height);
        if sprite_area.saturating_add(menu_area) >= u64::from(layout.width) * u64::from(layout.height) {
            return None;
        }
        let menu_shape = from_rect(menu, layout.width, layout.height)?;
        // SAFETY: both handles are alive and belong to our own allocated regions.
        if unsafe { CombineRgn(Some(shape.0), Some(shape.0), Some(menu_shape.0), RGN_OR) }.0 == 0 {
            return None;
        }
    }
    Some(shape)
}
pub(super) fn install(win: &WebviewWindow, layout: Layout) -> bool {
    let Ok(hwnd) = win.hwnd() else { return false };
    let Some(shape) = region(layout) else { return false };
    // SAFETY: the HWND is the widget label already authorized by its command
    // guard. A successful call transfers the GDI handle to Windows.
    let result = unsafe { SetWindowRgn(HWND(hwnd.0), Some(shape.0), true) };
    if result == 0 {
        return false;
    }
    std::mem::forget(shape);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::ShimejiMenuSideV1;
    use windows::Win32::Graphics::Gdi::PtInRegion;

    #[test]
    fn mount_fails_closed_and_incremental_failure_keeps_old_region() {
        use std::cell::RefCell;
        for resize in [true, false] {
            let calls = RefCell::new(Vec::new());
            let result = guarded(
                resize,
                || {
                    calls.borrow_mut().push("ignore");
                    Ok(())
                },
                || {
                    calls.borrow_mut().push("install");
                    Err::<(), _>(())
                },
                || {
                    calls.borrow_mut().push("enable");
                    Ok(())
                },
                || calls.borrow_mut().push("hide"),
            );
            assert!(result.is_err());
            if resize {
                assert_eq!(*calls.borrow(), ["ignore", "install", "hide"]);
            } else {
                assert_eq!(*calls.borrow(), ["install"]);
            }
        }
    }

    #[test]
    fn region_contains_only_companion_and_its_menu_not_the_work_area() {
        let layout = Layout {
            width: 1920,
            height: 1080,
            sprite: Rect {
                left: 1700,
                top: 880,
                width: 160,
                height: 160,
            },
            menu: Some(Rect {
                left: 1520,
                top: 850,
                width: 176,
                height: 184,
            }),
            menu_side: Some(ShimejiMenuSideV1::Left),
        };
        let region = region(layout).unwrap();
        // SAFETY: the test hits only our in-memory GDI region, no real windows or user inputs.
        unsafe {
            assert!(PtInRegion(region.0, 1750, 950).as_bool());
            assert!(PtInRegion(region.0, 1550, 950).as_bool());
            assert!(!PtInRegion(region.0, 10, 10).as_bool());
            assert!(!PtInRegion(region.0, 1698, 950).as_bool()); // gap
            assert!(!PtInRegion(region.0, 1900, 950).as_bool());
        }
        assert!(super::region(Layout {
            sprite: Rect {
                width: 1920,
                height: 1080,
                left: 0,
                top: 0
            },
            ..layout
        })
        .is_none());
        assert!(super::region(Layout {
            menu: Some(Rect {
                width: 1920,
                height: 1080,
                left: 0,
                top: 0
            }),
            ..layout
        })
        .is_none());
    }
}
