//! Magnetic edges for moving and resizing windows (기현님, 2026-12-08):
//! an edge near another edge is pulled to it at two distances, touching
//! (flush) and a small gap. Coming closer, the gap catches first; pushed
//! on, the edge goes flush. Targets are the screens' work areas and other
//! rectangles (the Suite's other windows, a board's memos).
//!
//! Pure geometry in one coordinate space (physical pixels for windows,
//! logical for frames inside a window); the caller gathers the targets.

use glasslet_num::to_int;
/// A rectangle: x, y, width, height.
pub type Rect = (i32, i32, u32, u32);

/// How strongly edges pull, in the rectangles' own units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    /// The second stop: this far from the other edge.
    pub gap: i32,
    /// An edge this close to a stop goes to it.
    pub reach: i32,
}

impl Pull {
    /// The Suite's distances (logical 10 and 8) at a scale factor.
    #[must_use]
    pub fn at_scale(scale: f64) -> Self {
        let px = |v: f64| to_int::<i32>((v * scale).round().max(1.0));
        Pull {
            gap: px(GAP),
            reach: px(REACH),
        }
    }
}

/// The gap stop, logical pixels.
pub const GAP: f64 = 10.0;
/// How near a stop an edge must come, logical pixels.
pub const REACH: f64 = 8.0;

/// What an edge can be pulled to.
#[derive(Clone, Debug, Default)]
pub struct Targets {
    /// Areas to stay inside (a screen's work area, a board's area): an
    /// edge goes flush with their inner edge or a gap inside it.
    pub areas: Vec<Rect>,
    /// Rectangles to lie beside (other windows, other frames): an edge goes
    /// against their outer edge or a gap away, and lines up with their
    /// same edge when the two are side by side.
    pub others: Vec<Rect>,
}

impl Targets {
    /// Drops the rectangles that hold `r` or lie inside it (its own board,
    /// its own memos): those are not beside it.
    #[must_use]
    pub fn without_nested(mut self, r: Rect) -> Self {
        let inside = |a: Rect, b: Rect| {
            a.0 >= b.0 && a.1 >= b.1 && right(a) <= right(b) && bottom(a) <= bottom(b)
        };
        self.others.retain(|&o| !inside(o, r) && !inside(r, o));
        self
    }
}

fn right(r: Rect) -> i32 {
    r.0 + to_int::<i32>(r.2)
}

fn bottom(r: Rect) -> i32 {
    r.1 + to_int::<i32>(r.3)
}

/// Two spans [a0, a1) and [b0, b1) come within `d` of each other.
fn near(a0: i32, a1: i32, b0: i32, b1: i32, d: i32) -> bool {
    a0 < b1 + d && b0 < a1 + d
}

/// The stops for one edge along one axis, each marked whether it is a gap
/// stop. `lead` is true for the left or
/// top edge (the rectangle lies after it). `span` is the rectangle's extent
/// on the other axis, to know which others it is beside.
fn stops(
    t: &Targets,
    pull: Pull,
    lead: bool,
    horizontal: bool,
    span: (i32, i32),
) -> Vec<(i32, bool)> {
    let along = |r: Rect| {
        if horizontal {
            (r.0, right(r))
        } else {
            (r.1, bottom(r))
        }
    };
    let across = |r: Rect| {
        if horizontal {
            (r.1, bottom(r))
        } else {
            (r.0, right(r))
        }
    };
    let mut out = Vec::new();
    for &a in &t.areas {
        let (a0, a1) = along(a);
        if lead {
            out.extend([(a0, false), (a0 + pull.gap, true)]);
        } else {
            out.extend([(a1, false), (a1 - pull.gap, true)]);
        }
    }
    for &o in &t.others {
        let (o0, o1) = along(o);
        let (c0, c1) = across(o);
        // Beside it on the other axis (overlapping, or within a gap).
        if !near(span.0, span.1, c0, c1, pull.gap + pull.reach) {
            continue;
        }
        if lead {
            // Against its far edge, a gap after it; or lined up with it.
            out.extend([(o1, false), (o1 + pull.gap, true)]);
            if touching(span, (c0, c1), pull) {
                out.push((o0, false));
            }
        } else {
            out.extend([(o0, false), (o0 - pull.gap, true)]);
            if touching(span, (c0, c1), pull) {
                out.push((o1, false));
            }
        }
    }
    out
}

/// The two rectangles meet on the other axis (one's edge at the other's,
/// or a gap apart): then lining up their sides is wanted, not when they
/// merely overlap far apart.
fn touching(span: (i32, i32), other: (i32, i32), pull: Pull) -> bool {
    let d = pull.gap + pull.reach;
    (span.0 - other.1).abs() <= d || (other.0 - span.1).abs() <= d
}

/// The nearest stop to `v` within reach (flush before gap when equally
/// near), else `v`.
fn nearest(v: i32, stops: &[(i32, bool)], reach: i32) -> i32 {
    stops
        .iter()
        .copied()
        .filter(|(s, _)| (s - v).abs() <= reach)
        .min_by_key(|&(s, gap)| ((s - v).abs(), gap, s))
        .map_or(v, |(s, _)| s)
}

/// Where a rectangle being moved to `r` goes: its left or right edge, and
/// its top or bottom edge, each to the nearest stop (the size never
/// changes).
#[must_use]
pub fn snap_move(rect: Rect, targets: &Targets, pull: Pull) -> (i32, i32) {
    let axis = |horizontal: bool| {
        let (p, len) = if horizontal {
            (rect.0, to_int::<i32>(rect.2))
        } else {
            (rect.1, to_int::<i32>(rect.3))
        };
        let span = if horizontal {
            (rect.1, bottom(rect))
        } else {
            (rect.0, right(rect))
        };
        let near = nearest(p, &stops(targets, pull, true, horizontal, span), pull.reach);
        let far = nearest(
            p + len,
            &stops(targets, pull, false, horizontal, span),
            pull.reach,
        ) - len;
        // The closer pull wins; neither: where it was asked.
        match (near != p, far != p) {
            (true, true) => {
                if (near - p).abs() <= (far - p).abs() {
                    near
                } else {
                    far
                }
            }
            (true, false) => near,
            (false, true) => far,
            _ => p,
        }
    };
    (axis(true), axis(false))
}

/// A window's (least, largest) size, (w, h) each.
pub type Limits = ((u32, u32), (u32, u32));

/// Where a rectangle being resized to `r` by its `edge` goes: only the
/// moving edges (-1 left or top, 1 right or bottom, 0 none) are pulled,
/// and the size stays within `size` (least, largest).
#[must_use]
pub fn snap_resize(
    rect: Rect,
    edge: (i32, i32),
    targets: &Targets,
    pull: Pull,
    size: Limits,
) -> Rect {
    let axis = |horizontal: bool, e: i32, (least, most): (u32, u32)| -> (i32, u32) {
        let (p, len) = if horizontal {
            (rect.0, to_int::<i32>(rect.2))
        } else {
            (rect.1, to_int::<i32>(rect.3))
        };
        let span = if horizontal {
            (rect.1, bottom(rect))
        } else {
            (rect.0, right(rect))
        };
        match e {
            -1 => {
                let end = p + len;
                let a = nearest(p, &stops(targets, pull, true, horizontal, span), pull.reach)
                    .min(end - to_int::<i32>(least))
                    .max(end.saturating_sub_unsigned(most));
                (a, to_int::<u32>(end - a))
            }
            1 => {
                let b = nearest(
                    p + len,
                    &stops(targets, pull, false, horizontal, span),
                    pull.reach,
                )
                .max(p + to_int::<i32>(least))
                .min(p.saturating_add_unsigned(most));
                (p, to_int::<u32>(b - p))
            }
            _ => (p, to_int::<u32>(len)),
        }
    };
    let (x, w) = axis(true, edge.0, (size.0.0, size.1.0));
    let (y, h) = axis(false, edge.1, (size.0.1, size.1.1));
    (x, y, w, h)
}

/// The rectangle `rect` (x, y, w, h) with its `edge` moved by `delta`, the
/// opposite edge kept where it was at the drag's `start`: never past
/// `bounds`, never under the least nor over the largest `size`.
#[must_use]
pub fn resize_rect(
    rect: (i32, i32, u32, u32),
    start: (i32, i32, u32, u32),
    edge: (i32, i32),
    delta: (i32, i32),
    bounds: Option<(i32, i32, u32, u32)>,
    size: Limits,
) -> (i32, i32, u32, u32) {
    // One axis: now (start, length), at the drag's start, edge, move,
    // bounds, least length.
    let axis = |now: (i32, u32),
                was: (i32, u32),
                side: i32,
                shift: i32,
                lo: i32,
                hi: i32,
                (least, most): (u32, u32)|
     -> (i32, u32) {
        let end = now.0 + to_int::<i32>(now.1);
        match side {
            1 => {
                let fixed = was.0;
                let far_end = (end + shift)
                    .min(hi.max(end))
                    .max(fixed + to_int::<i32>(least))
                    .min(fixed.saturating_add_unsigned(most));
                (fixed, to_int::<u32>(far_end - fixed))
            }
            -1 => {
                let end = was.0 + to_int::<i32>(was.1);
                let moved = (now.0 + shift)
                    .max(lo.min(now.0))
                    .min(end - to_int::<i32>(least))
                    .max(end.saturating_sub_unsigned(most));
                (moved, to_int::<u32>(end - moved))
            }
            _ => now,
        }
    };
    let (bx0, by0, bx1, by1) = bounds.map_or(
        (i32::MIN / 2, i32::MIN / 2, i32::MAX / 2, i32::MAX / 2),
        |(x, y, w, h)| (x, y, x + to_int::<i32>(w), y + to_int::<i32>(h)),
    );
    let (x, w) = axis(
        (rect.0, rect.2),
        (start.0, start.2),
        edge.0,
        delta.0,
        bx0,
        bx1,
        (size.0.0, size.1.0),
    );
    let (y, h) = axis(
        (rect.1, rect.3),
        (start.1, start.3),
        edge.1,
        delta.1,
        by0,
        by1,
        (size.0.1, size.1.1),
    );
    (x, y, w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Pull = Pull { gap: 10, reach: 8 };

    #[test]
    fn the_screen_edge_pulls_to_the_gap_then_flush() {
        let t = Targets {
            areas: vec![(0, 0, 1000, 800)],
            others: vec![],
        };
        let x = |x| snap_move((x, 100, 200, 100), &t, P).0;
        assert_eq!([x(100), x(15), x(7), x(3), x(-6)], [100, 10, 10, 0, 0]);
        assert_eq!([x(786), x(795)], [790, 800]);
    }

    #[test]
    fn another_window_pulls_beside_and_under_it() {
        let t = Targets {
            areas: vec![],
            others: vec![(400, 100, 200, 300)],
        };
        let at = |x, y| snap_move((x, y, 200, 100), &t, P);
        // Left of it and right of it, flush or a gap away.
        assert_eq!([at(198, 150), at(186, 150)], [(200, 150), (190, 150)]);
        assert_eq!([at(603, 150), at(613, 150)], [(600, 150), (610, 150)]);
        // Far below: no pull sideways. Just under it: left sides line up.
        assert_eq!(at(198, 600), (198, 600));
        assert_eq!(at(405, 402), (400, 400));
    }
}
