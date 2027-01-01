use crate::ipc::ShimejiPlacementV1 as Placement;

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
