use crate::ipc::{ShimejiMenuSideV1 as MenuSide, ShimejiPlacementV1 as Placement};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Area {
    pub key: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MenuBounds {
    pub side: MenuSide,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// Add only a horizontal panel, keeping the sprite's physical origin and size.
    /// A genuinely tiny work area falls back to an explicitly dismissible overlay.
    pub fn menu_bounds(&self, p: &Placement, scale: f64) -> MenuBounds {
        let size = self.size(scale);
        let (x, y) = self.position(p, scale);
        let left = (i64::from(x) - i64::from(self.left)).max(0) as u32;
        let right = self.width.saturating_sub(left).saturating_sub(size);
        let desired = (176.0 * self.dpi).round() as u32;
        let minimum = (110.0 * self.dpi).round() as u32;
        let (side, room) = if right >= left { (MenuSide::Right, right) } else { (MenuSide::Left, left) };
        let extra = room.min(desired);
        if extra == 0 || extra < minimum {
            return MenuBounds {
                side: MenuSide::Overlay,
                x,
                y,
                width: size,
                height: size,
            };
        }
        MenuBounds {
            side,
            x: if side == MenuSide::Left { x.saturating_sub(extra as i32) } else { x },
            y,
            width: size + extra,
            height: size,
        }
    }

    pub fn size(&self, scale: f64) -> u32 {
        ((160.0 * scale * self.dpi).round() as u32).min(self.width).min(self.height)
    }
    pub fn position(&self, p: &Placement, scale: f64) -> (i32, i32) {
        let size = self.size(scale);
        (
            self.left + ((self.width - size) as f64 * p.rel_x.clamp(0., 1.)).round() as i32,
            self.top + ((self.height - size) as f64 * p.rel_y.clamp(0., 1.)).round() as i32,
        )
    }
    pub fn relative(&self, x: i32, y: i32, scale: f64) -> Placement {
        let size = self.size(scale);
        Placement {
            monitor_key: self.key.clone(),
            rel_x: ((x - self.left) as f64 / (self.width - size).max(1) as f64).clamp(0., 1.),
            rel_y: ((y - self.top) as f64 / (self.height - size).max(1) as f64).clamp(0., 1.),
        }
    }
    pub fn step(&self, p: &mut Placement, scale: f64, delta: f64) -> bool {
        let distance = delta.clamp(-12., 12.) * self.dpi;
        p.rel_x = (p.rel_x + distance / (self.width - self.size(scale)).max(1) as f64).clamp(0., 1.);
        p.rel_x == 0. || p.rel_x == 1.
    }
}

pub(super) fn resolve<'a>(areas: &'a [Area], p: &Placement) -> Option<&'a Area> {
    areas.iter().find(|a| a.key == p.monitor_key).or_else(|| areas.first())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_keeps_the_sprite_at_each_edge_and_clips_nothing_to_another_monitor() {
        let a = Area {
            key: "secondary".into(),
            left: -1920,
            top: -120,
            width: 1920,
            height: 1000,
            dpi: 1.5,
        };
        for scale in [0.75, 1.0, 1.25, 1.5] {
            let size = a.size(scale);
            for (rel_x, side) in [(0.0, MenuSide::Right), (1.0, MenuSide::Left)] {
                let p = Placement {
                    rel_x,
                    rel_y: 1.0,
                    monitor_key: a.key.clone(),
                };
                let (x, y) = a.position(&p, scale);
                let menu = a.menu_bounds(&p, scale);
                assert_eq!(menu.side, side);
                assert_eq!(menu.y, y);
                assert_eq!(menu.height, size);
                assert_eq!(
                    if side == MenuSide::Left {
                        menu.x + (menu.width - size) as i32
                    } else {
                        menu.x
                    },
                    x
                );
                assert!(menu.x >= a.left && menu.x + menu.width as i32 <= a.left + a.width as i32);
            }
        }
        let tiny = Area {
            width: 150,
            height: 150,
            dpi: 1.0,
            ..a
        };
        let p = Placement::default();
        let menu = tiny.menu_bounds(&p, 0.75);
        assert_eq!(menu.side, MenuSide::Overlay);
        assert_eq!(menu.width, tiny.size(0.75));
    }

    #[test]
    fn work_area_in_physical_pixels_preserves_logical_size_and_relative_position() {
        let primary = Area {
            key: "a".into(),
            left: 0,
            top: 0,
            width: 1920,
            height: 1040,
            dpi: 1.,
        };
        let left = Area {
            key: "b".into(),
            left: -1920,
            top: -120,
            width: 1920,
            height: 1000,
            dpi: 1.5,
        };
        let mut p = left.relative(-10, 900, 1.);
        assert_eq!(left.position(&p, 1.), (-240, 640));
        assert!(left.step(&mut p, 1., 3.));
        let shifted = Area {
            left: -1880,
            width: 1880,
            dpi: 1.,
            ..left.clone()
        };
        assert_eq!(shifted.position(&p, 1.), (-160, 720));
        let monitors = [primary, shifted];
        assert_eq!(resolve(&monitors, &p).unwrap().key, "b");
        assert_eq!(resolve(&monitors[..1], &p).unwrap().position(&p, 1.), (1760, 880));
        assert_eq!(left.position(&left.relative(-3000, -3000, 1.), 1.), (-1920, -120));
    }
}
