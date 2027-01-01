use crate::ipc::{ShimejiMenuSideV1 as MenuSide, ShimejiPlacementV1 as Placement, ShimejiWidgetLayoutV1 as Layout, ShimejiWidgetRectV1 as Rect};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Area {
    pub key: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub dpi: f64,
}

impl Area {
    /// Constant host work area; only the sprite and optional menu are drawn and hit.
    pub fn layout(&self, p: &Placement, scale: f64, menu_open: bool) -> Layout {
        let size = self.size(scale);
        let (x, y) = self.position(p, scale);
        let sprite = Rect {
            left: (i64::from(x) - i64::from(self.left)).max(0) as u32,
            top: (i64::from(y) - i64::from(self.top)).max(0) as u32,
            width: size,
            height: size,
        };
        let mut result = Layout {
            width: self.width,
            height: self.height,
            sprite,
            menu: None,
            menu_side: None,
        };
        if !menu_open || size == 0 {
            return result;
        }
        let gap = (4.0 * self.dpi).round().max(1.) as u32;
        let wanted_w = (176.0 * self.dpi).round().max(1.) as u32;
        let wanted_h = (184.0 * self.dpi).round().max(1.) as u32;
        let minimum = (110.0 * self.dpi).round().max(1.) as u32;
        let left = sprite.left;
        let right = self.width.saturating_sub(sprite.left + size);
        let top = sprite.top;
        let bottom = self.height.saturating_sub(sprite.top + size);
        let (side, room) = if right >= left { (MenuSide::Right, right) } else { (MenuSide::Left, left) };
        let (side, rect) = if room.saturating_sub(gap) >= minimum {
            let w = room.saturating_sub(gap).min(wanted_w);
            let h = wanted_h.min(self.height);
            let left = if side == MenuSide::Left {
                sprite.left.saturating_sub(gap + w)
            } else {
                sprite.left + size + gap
            };
            let top = sprite.top.min(self.height - h);
            (
                side,
                Rect {
                    left,
                    top,
                    width: w,
                    height: h,
                },
            )
        } else {
            let (vertical, room) = if bottom >= top { (MenuSide::Bottom, bottom) } else { (MenuSide::Top, top) };
            if room.saturating_sub(gap) >= minimum {
                let h = room.saturating_sub(gap).min(wanted_h);
                let w = wanted_w.min(self.width);
                let top = if vertical == MenuSide::Top {
                    sprite.top.saturating_sub(gap + h)
                } else {
                    sprite.top + size + gap
                };
                let left = sprite.left.min(self.width - w);
                (
                    vertical,
                    Rect {
                        left,
                        top,
                        width: w,
                        height: h,
                    },
                )
            } else {
                // Even an exceptionally tiny monitor remains mostly click-through.
                (MenuSide::Overlay, sprite)
            }
        };
        result.menu = Some(rect);
        result.menu_side = Some(side);
        result
    }

    pub fn size(&self, scale: f64) -> u32 {
        ((160.0 * scale * self.dpi).round() as u32).min(self.width / 2).min(self.height / 2)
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
    fn overlay_menu_keeps_sprite_position_and_leaves_empty_space_at_monitor_edges() {
        let a = Area {
            key: "secondary".into(),
            left: -1920,
            top: -120,
            width: 1920,
            height: 1000,
            dpi: 1.5,
        };
        for scale in [0.75, 1.0, 1.25, 1.5] {
            for (rel_x, side) in [(0.0, MenuSide::Right), (1.0, MenuSide::Left)] {
                let p = Placement {
                    rel_x,
                    rel_y: 1.0,
                    monitor_key: a.key.clone(),
                };
                let closed = a.layout(&p, scale, false);
                let opened = a.layout(&p, scale, true);
                assert_eq!((opened.width, opened.height), (a.width, a.height));
                assert_eq!(closed.sprite, opened.sprite);
                assert_eq!(closed.menu, None);
                assert_eq!(opened.menu_side, Some(side));
                let m = opened.menu.unwrap();
                assert!(m.left + m.width <= a.width && m.top + m.height <= a.height);
                assert!(m.left + m.width < opened.sprite.left || opened.sprite.left + opened.sprite.width < m.left);
            }
        }
        let tiny = Area {
            width: 150,
            height: 150,
            dpi: 1.,
            ..a
        };
        let layout = tiny.layout(&Placement::default(), 0.75, true);
        assert_eq!(layout.menu_side, Some(MenuSide::Overlay));
        assert_eq!(layout.menu, Some(layout.sprite));
        assert!(layout.sprite.width <= tiny.width / 2 && layout.sprite.height <= tiny.height / 2);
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
