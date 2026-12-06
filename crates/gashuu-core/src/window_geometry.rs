//! Window geometry (size + position) persisted across launches, plus the pure
//! restore-decision logic. Stored in PHYSICAL pixels (winit/Slint native units)
//! so size/position math needs no scale-factor conversion. Integer fields keep
//! `Settings`'s `Eq` derive intact.
//!
//! This module is headless: it defines its own [`Rect`] for monitor bounds; the
//! UI crate fills those from winit and converts back to Slint physical types.

use serde::{Deserialize, Serialize};

/// Sanity floor for a restored window size, mirroring the `min-width` /
/// `min-height` declared in `ViewerWindow.slint`. Guards against zero/garbage
/// stored values; Slint's own `min-*` re-enforces the exact minimum (for the
/// active DPI scale) when the size is applied.
pub const MIN_WINDOW_WIDTH: u32 = 480;
pub const MIN_WINDOW_HEIGHT: u32 = 600;

/// Sanity ceiling for a restored window size. A stored value above this is
/// treated as corrupt — not merely too large — and the whole geometry is
/// discarded for the default boot size rather than clamped (an off-screen window
/// is useless). 16384 is far beyond any real display yet well under the values a
/// scale-factor round-trip bug can inflate a size to across launches (the failure
/// that motivated this guard reached 110592).
pub const MAX_WINDOW_WIDTH: u32 = 16384;
pub const MAX_WINDOW_HEIGHT: u32 = 16384;

/// Vertical offset from the window top to a point on the title bar's grab area.
/// The on-screen test requires THIS point to land on a monitor, so the window is
/// always draggable even when its body extends past a screen edge.
const TITLE_BAR_GRAB: i32 = 16;

/// A validated window frame in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(into = "WindowRecord")]
pub struct WindowGeometry(Rect);

/// Version 1 settings representation, in serialization order.
#[derive(Serialize, Deserialize)]
struct WindowRecord {
    width: u32,
    height: u32,
    x: i32,
    y: i32,
}

impl From<WindowGeometry> for WindowRecord {
    fn from(geometry: WindowGeometry) -> Self {
        let frame = geometry.frame();
        Self {
            width: frame.width,
            height: frame.height,
            x: frame.x,
            y: frame.y,
        }
    }
}

pub(crate) fn deserialize_validated<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<WindowGeometry>, D::Error> {
    let record = Option::<WindowRecord>::deserialize(deserializer)?;
    Ok(record.and_then(|record| {
        WindowGeometry::new(Rect {
            x: record.x,
            y: record.y,
            width: record.width,
            height: record.height,
        })
    }))
}

/// Size and placement to apply to a restored window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restore {
    pub width: u32,
    pub height: u32,
    /// Without a known monitor, the OS chooses the position.
    pub position: Option<(i32, i32)>,
}

/// An axis-aligned rectangle in physical pixels for a monitor or window frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// True when `(px, py)` lies inside this rectangle (left/top inclusive,
    /// right/bottom exclusive).
    fn contains(&self, px: i32, py: i32) -> bool {
        let (px, py) = (i64::from(px), i64::from(py));
        px >= i64::from(self.x)
            && py >= i64::from(self.y)
            && px < i64::from(self.x) + i64::from(self.width)
            && py < i64::from(self.y) + i64::from(self.height)
    }
}

impl WindowGeometry {
    /// Discard oversized frames and floor smaller sides to the restore minimum.
    pub fn new(frame: Rect) -> Option<Self> {
        if frame.width > MAX_WINDOW_WIDTH || frame.height > MAX_WINDOW_HEIGHT {
            return None;
        }
        Some(Self(Rect {
            width: frame.width.max(MIN_WINDOW_WIDTH),
            height: frame.height.max(MIN_WINDOW_HEIGHT),
            ..frame
        }))
    }

    pub fn frame(&self) -> Rect {
        self.0
    }

    /// Keep the saved size and position when the title-bar grab point is on a
    /// monitor. Otherwise shrink to fit the primary monitor (never below
    /// `MIN_WINDOW_*`) and centre on it. With no known monitors, keep the saved
    /// size and leave placement to the OS.
    pub fn restore_on(&self, monitors: &[Rect]) -> Restore {
        let Rect {
            width,
            height,
            x,
            y,
        } = self.frame();
        match monitors.first() {
            None => Restore {
                width,
                height,
                position: None,
            },
            Some(_) if self.is_position_visible(monitors) => Restore {
                width,
                height,
                position: Some((x, y)),
            },
            Some(primary) => {
                let width = width.min(primary.width).max(MIN_WINDOW_WIDTH);
                let height = height.min(primary.height).max(MIN_WINDOW_HEIGHT);
                Restore {
                    width,
                    height,
                    position: Some(center_in(*primary, (width, height))),
                }
            }
        }
    }

    /// Top-center grab point a little below the window's top edge. Uses
    /// saturating/u32-first arithmetic so absurd hand-edited values cannot
    /// overflow (and panic in debug).
    fn grab_point(&self) -> (i32, i32) {
        let half_w = (self.0.width / 2) as i32;
        (
            self.0.x.saturating_add(half_w),
            self.0.y.saturating_add(TITLE_BAR_GRAB),
        )
    }

    /// True when the title-bar grab point falls on some monitor (the window can
    /// be grabbed and moved). An empty monitor list returns `false`.
    pub fn is_position_visible(&self, monitors: &[Rect]) -> bool {
        let (gx, gy) = self.grab_point();
        monitors.iter().any(|m| m.contains(gx, gy))
    }
}

/// Top-left position centering `size` on `monitor`, clamped so the window never
/// starts above/left of the monitor origin (a window larger than the monitor
/// still keeps a grabbable title bar).
fn center_in(monitor: Rect, size: (u32, u32)) -> (i32, i32) {
    let center_axis = |origin, extent, window| {
        let offset = ((i64::from(extent) - i64::from(window)) / 2).max(0);
        (i64::from(origin) + offset).clamp(i32::MIN.into(), i32::MAX.into()) as i32
    };
    (
        center_axis(monitor.x, monitor.width, size.0),
        center_axis(monitor.y, monitor.height, size.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32, x: i32, y: i32) -> Rect {
        Rect {
            width,
            height,
            x,
            y,
        }
    }

    fn geom(width: u32, height: u32, x: i32, y: i32) -> WindowGeometry {
        WindowGeometry::new(frame(width, height, x, y)).unwrap()
    }

    #[test]
    fn new_discards_corrupt_size_and_floors_small_size() {
        assert_eq!(WindowGeometry::new(frame(20_000, 768, 0, 0)), None);
        assert_eq!(geom(100, 100, 5, -7).frame(), frame(480, 600, 5, -7));
        let sane = frame(1024, 768, 50, -70);
        assert_eq!(WindowGeometry::new(sane).unwrap().frame(), sane);
    }

    #[test]
    fn new_checks_each_size_bound() {
        for invalid in [
            frame(110592, 1982, 0, 66),
            frame(1400, MAX_WINDOW_HEIGHT + 1, 0, 0),
        ] {
            assert_eq!(WindowGeometry::new(invalid), None);
        }
        for valid in [
            frame(MAX_WINDOW_WIDTH, MAX_WINDOW_HEIGHT, 0, 0),
            frame(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT, 0, 0),
            frame(1400, 900, 100, 100),
        ] {
            assert_eq!(WindowGeometry::new(valid).unwrap().frame(), valid);
        }
        assert_eq!(geom(10, 10, 0, 0).frame(), frame(480, 600, 0, 0));
    }

    #[test]
    fn position_visible_when_grab_point_on_a_monitor() {
        let monitors = [Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        // Grab point = (100 + 400, 100 + 16) = (500, 116), inside the monitor.
        let g = geom(800, 600, 100, 100);
        assert!(g.is_position_visible(&monitors));
    }

    #[test]
    fn position_not_visible_when_off_all_monitors() {
        let monitors = [Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        // A window placed far past the right edge (e.g. unplugged second display).
        let g = geom(800, 600, 5000, 100);
        assert!(!g.is_position_visible(&monitors));
    }

    #[test]
    fn position_visible_on_secondary_monitor_with_negative_origin() {
        // A monitor to the left of the primary (negative x), as winit reports it.
        let monitors = [
            Rect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            Rect {
                x: -1280,
                y: 0,
                width: 1280,
                height: 1024,
            },
        ];
        // Grab point = (-1000 + 400, 50 + 16) = (-600, 66), inside the second.
        let g = geom(800, 600, -1000, 50);
        assert!(g.is_position_visible(&monitors));
    }

    #[test]
    fn position_not_visible_with_no_monitors() {
        let g = geom(800, 600, 0, 0);
        assert!(!g.is_position_visible(&[]));
    }

    #[test]
    fn restore_on_clamps_to_monitor_origin() {
        let restore = geom(1024, 768, 5000, 0).restore_on(&[frame(640, 480, 10, 20)]);
        assert_eq!(
            restore,
            Restore {
                width: 640,
                height: 600,
                position: Some((10, 20))
            }
        );
    }

    #[test]
    fn restore_on_shrinks_an_off_screen_window_to_the_primary_monitor() {
        let restore = geom(3000, 1600, 5000, 0).restore_on(&[frame(1280, 800, 0, 0)]);
        assert_eq!(
            restore,
            Restore {
                width: 1280,
                height: 800,
                position: Some((0, 0))
            }
        );
    }

    #[test]
    fn recentred_window_grab_point_is_on_screen() {
        let monitors = [frame(1280, 800, 0, 0)];
        let restore = geom(3000, 1600, 5000, 0).restore_on(&monitors);
        assert_eq!(
            restore,
            Restore {
                width: 1280,
                height: 800,
                position: Some((0, 0))
            }
        );
        assert!(geom(1280, 800, 0, 0).is_position_visible(&monitors));
    }

    #[test]
    fn restore_on_shrinks_only_the_oversized_axis() {
        assert_eq!(
            geom(3000, 700, 9000, 0).restore_on(&[frame(1440, 900, 0, 0)]),
            Restore {
                width: 1440,
                height: 700,
                position: Some((0, 100))
            }
        );
    }

    #[test]
    fn restore_on_shrinks_onto_a_negative_origin_primary() {
        assert_eq!(
            geom(2000, 1200, 9000, 9000).restore_on(&[frame(1280, 1024, -1280, 0)]),
            Restore {
                width: 1280,
                height: 1024,
                position: Some((-1280, 0))
            }
        );
    }

    #[test]
    fn restore_on_keeps_a_visible_oversized_window() {
        assert_eq!(
            geom(3000, 1600, -1000, 0).restore_on(&[frame(1280, 800, 0, 0)]),
            Restore {
                width: 3000,
                height: 1600,
                position: Some((-1000, 0))
            }
        );
    }

    #[test]
    fn restore_on_a_monitor_smaller_than_the_minimum_keeps_the_minimum_size() {
        assert_eq!(
            geom(800, 900, 5000, 0).restore_on(&[frame(400, 300, 0, 0)]),
            Restore {
                width: 480,
                height: 600,
                position: Some((0, 0))
            }
        );
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn dimension(min: u32, max: u32) -> impl Strategy<Value = u32> {
            prop_oneof![
                0u32..40_000,
                Just(min - 1),
                Just(min),
                Just(max),
                Just(max + 1)
            ]
        }

        proptest! {
            /// Validation discards oversized frames and floors each small axis exactly once.
            #[test]
            fn prop_sanitized_floors_or_discards_and_is_idempotent(
                w in dimension(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH),
                h in dimension(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT), x in any::<i32>(), y in any::<i32>(),
            ) {
                let result = WindowGeometry::new(frame(w, h, x, y));
                let expected = (w <= MAX_WINDOW_WIDTH && h <= MAX_WINDOW_HEIGHT)
                    .then(|| frame(w.max(MIN_WINDOW_WIDTH), h.max(MIN_WINDOW_HEIGHT), x, y));
                prop_assert_eq!(result.map(|g| g.frame()), expected);
                prop_assert_eq!(result.and_then(|g| WindowGeometry::new(g.frame())), result);
            }

            /// Restore centres each off-screen axis within the monitor and keeps the grab point
            /// visible on the next launch when the monitor accommodates the minimum window.
            #[test]
            fn prop_centered_window_starts_on_the_monitor(
                mx in -8000i32..8000, my in -8000i32..8000, mw in 1u32..8000, mh in 1u32..8000,
                x in -20_000i32..20_000, y in -20_000i32..20_000,
                width in 0u32..20_000, height in 0u32..20_000,
            ) {
                let primary = frame(mw, mh, mx, my);
                let Some(g) = WindowGeometry::new(frame(width, height, x, y)) else { return Ok(()) };
                let monitors = [primary, frame(1280, 800, 50_000, 0)];
                let restore = g.restore_on(&monitors);
                let (rx, ry) = restore.position.unwrap();
                if mw >= MIN_WINDOW_WIDTH && mh >= MIN_WINDOW_HEIGHT {
                    prop_assert!(geom(restore.width, restore.height, rx, ry).is_position_visible(&[primary]));
                }
                if !g.is_position_visible(&monitors) {
                    for (start, origin, size, monitor, stored, min) in [
                        (rx, mx, restore.width, mw, width, MIN_WINDOW_WIDTH),
                        (ry, my, restore.height, mh, height, MIN_WINDOW_HEIGHT),
                    ] {
                        prop_assert_eq!(size, stored.min(monitor).max(min));
                        prop_assert_eq!(start - origin, (monitor.saturating_sub(size) / 2) as i32);
                    }
                }
            }
        }
    }

    #[test]
    fn restore_on_keeps_a_visible_position() {
        let restore = geom(800, 600, 100, 100).restore_on(&[frame(1920, 1080, 0, 0)]);
        assert_eq!(
            restore,
            Restore {
                width: 800,
                height: 600,
                position: Some((100, 100))
            }
        );
    }

    #[test]
    fn restore_on_without_monitors_leaves_placement_to_the_os() {
        let restore = geom(800, 600, 100, 100).restore_on(&[]);
        assert_eq!(
            restore,
            Restore {
                width: 800,
                height: 600,
                position: None
            }
        );
    }

    #[test]
    fn center_in_never_overflows_on_extreme_rects() {
        for (origin, extent, window) in [
            (0, 1 << 31, 1),
            (i32::MAX, u32::MAX, 0),
            (i32::MIN, 0, u32::MAX),
        ] {
            let monitor = Rect {
                x: origin,
                y: origin,
                width: extent,
                height: extent,
            };
            let (x, y) = center_in(monitor, (window, window));
            assert!(x >= monitor.x && y >= monitor.y);
        }
    }

    #[test]
    fn grab_point_does_not_overflow_on_extreme_values() {
        // Hand-edited garbage must not panic (debug) when computing the grab point.
        let g = geom(MAX_WINDOW_WIDTH, 600, i32::MAX, 0);
        let monitors = [Rect {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        }];
        assert!(!g.is_position_visible(&monitors));
    }

    #[test]
    fn rect_contains_point_across_overflowing_right_edge() {
        let rect = Rect {
            x: 943_717_885,
            y: 0,
            width: 1_745_879_555,
            height: 100,
        };
        assert!(rect.contains(2_147_483_132, 50));
    }

    #[test]
    fn rect_contains_does_not_overflow_on_extreme_values() {
        let rect = Rect {
            x: i32::MAX,
            y: i32::MAX,
            width: u32::MAX,
            height: u32::MAX,
        };
        assert!(rect.contains(i32::MAX, i32::MAX));
    }
}
