//! Signed physical pixels. Body retains subpixel precision between native region updates.
use super::{
    occlusion::{Segment, SurfaceId, SurfaceKind, SurfaceSnapshot},
    placement::Area,
};
use crate::ipc::{ShimejiIntentV1 as Intent, ShimejiPlacementV1 as Placement};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Support {
    Floor,
    Window { id: SurfaceId, offset_x: f64 },
    DesktopIcon { id: SurfaceId, offset_x: f64 },
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Body {
    pub x: f64,
    pub y: f64,
    pub vy: f64,
    pub support: Option<Support>,
    pub last_tick: Option<Instant>,
}

pub(super) enum Walk {
    Intent(Intent),
    Legacy(f64),
}

#[derive(Default)]
pub(super) struct Outcome {
    pub turned: bool,
    pub lost: bool,
}

struct World<'a> {
    area: &'a Area,
    size: u32,
    surfaces: &'a SurfaceSnapshot,
}

impl<'a> World<'a> {
    fn edges(&self) -> impl Iterator<Item = Segment> + 'a {
        self.surfaces.segments(self.area, self.size)
    }
    fn left(&self) -> f64 {
        f64::from(self.area.left)
    }
    fn right(&self) -> f64 {
        self.left() + f64::from(self.area.width - self.size)
    }
}

impl Body {
    pub fn at(a: &Area, p: &Placement, scale: f64) -> Self {
        let (x, y) = a.position(p, scale);
        let support = (y.saturating_add_unsigned(a.size(scale)) == a.floor()).then_some(Support::Floor);
        Self {
            x: x.into(),
            y: y.into(),
            support,
            ..Self::default()
        }
    }

    pub fn release(&mut self, now: Instant) {
        self.support = None;
        self.vy = 0.;
        self.last_tick = Some(now);
    }

    pub fn perched(&self) -> bool {
        matches!(self.support, Some(Support::Window { .. } | Support::DesktopIcon { .. }))
    }

    fn land(&mut self, edge: Segment, foot_x: f64, size: f64) {
        self.y = f64::from(edge.y) - size;
        self.vy = 0.;
        let id = edge.id;
        let offset_x = foot_x - f64::from(edge.origin);
        self.support = Some(match edge.kind {
            SurfaceKind::Window => Support::Window { id, offset_x },
            SurfaceKind::DesktopIcon => Support::DesktopIcon { id, offset_x },
        });
    }

    fn track(&mut self, w: &World) -> bool {
        let (kind, id, offset) = match self.support {
            Some(Support::Window { id, offset_x }) => (SurfaceKind::Window, id, offset_x),
            Some(Support::DesktopIcon { id, offset_x }) => (SurfaceKind::DesktopIcon, id, offset_x),
            Some(Support::Floor) => {
                self.y = f64::from(w.area.floor()) - f64::from(w.size);
                return true;
            }
            None => return true,
        };
        for edge in w.edges().filter(|e| e.kind == kind && e.id == id) {
            let foot = f64::from(edge.origin) + offset;
            let x = foot - f64::from(w.size) / 2.;
            if edge.contains(foot) && (w.left()..=w.right()).contains(&x) {
                self.x = x;
                self.land(edge, foot, f64::from(w.size));
                return true;
            }
        }
        self.support = None;
        false
    }

    fn advance(&mut self, w: &World, dx: f64, dt: f64, instant: bool, out: &mut Outcome) {
        let size = f64::from(w.size);
        let before = self.x;
        self.x = (before + dx).clamp(w.left(), w.right());
        out.turned |= (dx < 0. && self.x == w.left()) || (dx > 0. && self.x == w.right());
        let foot = self.x + size / 2.;
        if dx != 0. {
            if let Some(Support::Window { offset_x, .. } | Support::DesktopIcon { offset_x, .. }) = &mut self.support {
                *offset_x += self.x - before;
                // Walking past a segment releases the foot; only monitor boundaries turn us.
                out.lost |= !self.track(w);
            }
        }
        if self.support.is_some() {
            return;
        }
        let old = self.y + size;
        let floor = f64::from(w.area.floor());
        self.vy = (self.vy + 1800. * w.area.dpi * dt).min(1200. * w.area.dpi);
        let next = if instant { floor } else { old + self.vy * dt };
        if let Some(edge) = w.edges().find(|e| e.contains(foot) && old <= f64::from(e.y) && f64::from(e.y) <= next) {
            self.land(edge, foot, size);
        } else if next >= floor {
            self.y = floor - size;
            self.vy = 0.;
            self.support = Some(Support::Floor);
        } else {
            self.y = next - size;
        }
    }

    pub fn tick(&mut self, a: &Area, scale: f64, surfaces: &SurfaceSnapshot, now: Instant, walk: Walk, reduced: bool) -> Outcome {
        let w = World {
            area: a,
            size: a.size(scale),
            surfaces,
        };
        let dt = self
            .last_tick
            .replace(now)
            .map_or(0., |t| now.saturating_duration_since(t).as_secs_f64().min(0.1));
        let distance = if reduced {
            0.
        } else {
            a.dpi
                * match walk {
                    Walk::Intent(Intent::Left) => -45. * dt,
                    Walk::Intent(Intent::Right) => 45. * dt,
                    Walk::Legacy(delta) if delta.is_finite() => delta.clamp(-12., 12.),
                    _ => 0.,
                }
        };
        let mut out = Outcome {
            lost: !self.track(&w),
            ..Default::default()
        };
        let steps = (dt * 60.).ceil().max(1.) as u32;
        for _ in 0..steps {
            self.advance(&w, distance / f64::from(steps), dt / f64::from(steps), reduced, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::occlusion::{RawSurface, ScreenRect};
    use super::*;
    use std::time::Duration;
    use SurfaceKind::{DesktopIcon, Window};
    fn area() -> Area {
        Area {
            key: "p".into(),
            left: 0,
            top: 0,
            width: 1200,
            height: 1500,
            dpi: 1.,
        }
    }
    fn edge(kind: SurfaceKind, left: i32, right: i32, top: i32) -> RawSurface {
        RawSurface {
            id: SurfaceId(42),
            kind: Some(kind),
            rect: ScreenRect {
                left,
                right,
                top,
                bottom: top + 50,
            },
        }
    }
    fn step(b: &mut Body, a: &Area, items: &[RawSurface], ms: u64, walk: Walk, reduced: bool) -> Outcome {
        let now = *b.last_tick.get_or_insert_with(Instant::now) + Duration::from_millis(ms);
        b.tick(a, 1., &SurfaceSnapshot::collect(items.iter().copied()), now, walk, reduced)
    }
    fn rest() -> Walk {
        Walk::Intent(Intent::Rest)
    }
    fn perched(kind: SurfaceKind) -> (Body, RawSurface) {
        let mut b = Body { x: 120., ..Default::default() };
        let r = edge(kind, 180, 210, 400);
        step(&mut b, &area(), &[r], 0, rest(), true);
        assert!(b.perched());
        assert_eq!(b.y, 240.);
        (b, r)
    }
    #[test]
    fn acceleration_substeps_time_clamp_and_terminal_velocity() {
        for dpi in [1., 1.5] {
            let a = Area { dpi, ..area() };
            let mut b = Body::default();
            step(&mut b, &a, &[], 5000, rest(), false);
            assert!((b.vy - 180. * dpi).abs() < 1e-6);
            assert!((b.y - 10.5 * dpi).abs() < 1e-6);
            for _ in 0..7 {
                step(&mut b, &a, &[], 100, rest(), false);
            }
            assert_eq!(b.vy, 1200. * dpi);
        }
    }
    #[test]
    fn sweep_lands_on_nearest_edge_at_terminal_velocity() {
        let mut b = Body {
            vy: 1200.,
            ..Default::default()
        };
        step(&mut b, &area(), &[edge(Window, 0, 100, 177), edge(Window, 80, 81, 163)], 2000, rest(), false);
        assert_eq!((b.y, b.vy), (3., 0.));
        assert!(b.perched());
    }
    #[test]
    fn both_kinds_walk_off_half_open_edges_without_turning() {
        for kind in [Window, DesktopIcon] {
            let (mut b, r) = perched(kind);
            let out = step(&mut b, &area(), &[r], 16, Walk::Legacy(10.), false);
            assert!(!out.turned && out.lost && b.support.is_none() && b.vy > 0.);
            assert_eq!(b.x, 130.);
        }
    }
    #[test]
    fn follow_origin_not_clipped_segment_and_keep_walking_offset() {
        let (mut b, _) = perched(Window);
        let moved = edge(Window, 300, 450, 330);
        let tool = RawSurface {
            kind: None,
            ..edge(Window, 300, 318, 320)
        };
        step(&mut b, &area(), &[tool, moved], 16, Walk::Legacy(3.), false);
        assert_eq!((b.x, b.y), (243., 170.));
        step(&mut b, &area(), &[edge(Window, 200, 300, 430)], 16, rest(), false);
        assert_eq!((b.x, b.y), (143., 270.));
    }
    #[test]
    fn absent_minimized_narrow_occluded_or_too_high_detach() {
        let (original, r) = perched(Window);
        let cover = RawSurface {
            kind: None,
            ..edge(Window, 190, 220, 390)
        };
        for items in [vec![], vec![edge(Window, 180, 200, 400)], vec![cover, r], vec![edge(Window, 180, 210, 159)]] {
            let mut b = original;
            assert!(step(&mut b, &area(), &items, 16, rest(), false).lost);
            assert_eq!(b.support, None);
            assert!(b.y > original.y);
        }
    }
    #[test]
    fn reduced_motion_ignores_walk_settles_without_a_loop() {
        let (mut b, _) = perched(DesktopIcon);
        step(&mut b, &area(), &[edge(Window, 150, 300, 620)], 100, Walk::Intent(Intent::Left), true);
        assert_eq!((b.x, b.y, b.vy), (120., 460., 0.));
        step(&mut b, &area(), &[], 0, Walk::Legacy(3.), true);
        assert_eq!((b.x, b.y), (120., 1340.));
        assert_eq!(b.support, Some(Support::Floor));
    }
    #[test]
    fn mixed_dpi_negative_desktop_foot_and_legacy_step() {
        for dpi in [1., 1.5] {
            let a = Area {
                left: -1200,
                top: -800,
                dpi,
                ..area()
            };
            let size = a.size(1.) as f64;
            let mut b = Body {
                x: -500. - size / 2.,
                y: -800.,
                ..Default::default()
            };
            let r = edge(DesktopIcon, -500, -450, -400);
            step(&mut b, &a, &[r], 0, rest(), true);
            assert_eq!(b.y + size, -400.);
            step(&mut b, &a, &[r], 0, Walk::Legacy(2.), false);
            assert_eq!(b.x + size / 2., -500. + 2. * dpi);
        }
    }
    #[test]
    fn work_area_edges_turn_and_taskbar_is_floor() {
        let a = area();
        let mut b = Body::at(&a, &Placement::default(), 1.);
        assert!(step(&mut b, &a, &[], 100, Walk::Intent(Intent::Right), false).turned);
        let shifted = Area { height: 1400, ..a };
        assert!(!step(&mut b, &shifted, &[], 100, Walk::Intent(Intent::Left), false).turned);
        assert_eq!((b.x, b.y), (1035.5, 1240.));
        b.x = 0.;
        assert!(step(&mut b, &shifted, &[], 16, Walk::Legacy(-1.), false).turned);
    }
}
