//! Private physical desktop geometry. Only monitor-local layouts cross IPC.
use super::placement::Area;

#[derive(Clone, Copy, Debug)]
pub(super) struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SurfaceKind {
    Window,
    DesktopIcon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SurfaceId(pub u64);

#[derive(Clone, Copy, Debug)]
pub(super) struct RawSurface {
    pub id: SurfaceId,
    pub rect: ScreenRect,
    // Tool windows can cover another surface without providing a perch.
    pub kind: Option<SurfaceKind>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Segment {
    pub id: SurfaceId,
    pub kind: SurfaceKind,
    pub origin: i32,
    pub left: i32,
    pub right: i32,
    pub y: i32,
}

impl Segment {
    pub fn contains(self, x: f64) -> bool {
        f64::from(self.left) <= x && x < f64::from(self.right)
    }
}

#[derive(Default)]
pub(super) struct SurfaceSnapshot(Vec<Segment>);

impl SurfaceSnapshot {
    /// Split once per sample, in Z order. Icons follow all windows.
    pub fn collect(items: impl IntoIterator<Item = RawSurface>) -> Self {
        let mut covers: Vec<ScreenRect> = Vec::new();
        let mut edges = Vec::new();
        let mut spans = Vec::new();
        for item in items {
            let r = item.rect;
            if r.left >= r.right || r.top >= r.bottom {
                continue;
            }
            if let Some(kind) = item.kind {
                spans.clear();
                spans.push((r.left, r.right));
                for cover in &covers {
                    if cover.top > r.top || cover.bottom <= r.top {
                        continue;
                    }
                    // New fragments are already outside this cover.
                    for i in (0..spans.len()).rev() {
                        let (l, h) = spans[i];
                        if cover.left >= h || cover.right <= l {
                            continue;
                        }
                        spans.swap_remove(i);
                        if l < cover.left {
                            spans.push((l, cover.left));
                        }
                        if cover.right < h {
                            spans.push((cover.right, h));
                        }
                    }
                    if spans.is_empty() {
                        break;
                    }
                }
                edges.extend(spans.iter().map(|&(left, right)| Segment {
                    id: item.id,
                    kind,
                    origin: r.left,
                    left,
                    right,
                    y: r.top,
                }));
            }
            if item.kind != Some(SurfaceKind::DesktopIcon) {
                covers.push(r);
            }
        }
        edges.sort_by_key(|s| s.y);
        Self(edges)
    }

    pub fn segments<'a>(&'a self, area: &Area, size: u32) -> impl Iterator<Item = Segment> + 'a {
        let left = area.left;
        let right = left.saturating_add_unsigned(area.width);
        let min_y = area.top.saturating_add_unsigned(size);
        let floor = area.floor();
        self.0.iter().copied().filter_map(move |mut edge| {
            // Never synthesize a top by clipping vertically.
            edge.left = edge.left.max(left);
            edge.right = edge.right.min(right);
            (edge.left < edge.right && edge.y >= min_y && edge.y < floor).then_some(edge)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_top_and_hide_icons_behind_windows() {
        let item = |kind, left, top, right, bottom| RawSurface {
            id: SurfaceId(1),
            kind,
            rect: ScreenRect { left, top, right, bottom },
        };
        let snapshot = SurfaceSnapshot::collect([
            item(None, 5, 0, 10, 20),
            item(None, 12, 5, 14, 10),
            item(Some(SurfaceKind::Window), 0, 10, 20, 40),
            item(Some(SurfaceKind::DesktopIcon), 0, 25, 20, 30),
            item(Some(SurfaceKind::DesktopIcon), 0, 40, 3, 42),
        ]);
        let a = Area {
            key: String::new(),
            left: 1,
            top: 0,
            width: 15,
            height: 60,
            dpi: 1.,
        };
        let mut edges: Vec<_> = snapshot.segments(&a, 10).map(|s| (s.y, s.left, s.right)).collect();
        edges.sort();
        assert_eq!(edges, [(10, 1, 5), (10, 10, 16), (40, 1, 3)]);
        assert_eq!(snapshot.segments(&a, 11).count(), 1);
        let shifted = Area { top: 12, ..a };
        assert_eq!(snapshot.segments(&shifted, 0).count(), 1);
    }
}
