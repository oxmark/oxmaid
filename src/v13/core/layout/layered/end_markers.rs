//! Ports `packages/core/src/layout/layered/end-markers.ts` (Mermaid
//! 13.0.0): the boxes end markers and labels take.

use super::super::types::{EndMarker, Point, RoutePoint, Side, Size};
use super::layered::{jmax, jmin};
use crate::jsmath::hypot;

/// The axis a side faces along (`x` when true), and which way is out of the box.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Outward {
    pub x: bool,
    pub sign: f64,
}

pub(crate) fn outward(side: Side) -> Outward {
    match side {
        Side::Top => Outward {
            x: false,
            sign: -1.0,
        },
        Side::Bottom => Outward {
            x: false,
            sign: 1.0,
        },
        Side::Left => Outward {
            x: true,
            sign: -1.0,
        },
        Side::Right => Outward { x: true, sign: 1.0 },
    }
}

/// A box: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

fn min4(v: [f64; 4]) -> f64 {
    jmin(jmin(jmin(v[0], v[1]), v[2]), v[3])
}

fn max4(v: [f64; 4]) -> f64 {
    jmax(jmax(jmax(v[0], v[1]), v[2]), v[3])
}

/// The box a marker at the end `points[0]` is drawn in (#201).
pub(crate) fn marker_rect(
    points: &[RoutePoint],
    out: Outward,
    marker: EndMarker,
    straight: bool,
) -> Rect {
    let a = points[0];
    let b = points.get(1).copied().unwrap_or(a);
    let len = hypot(b.x - a.x, b.y - a.y);
    let (sx, sy) = if out.x {
        (out.sign, 0.0)
    } else {
        (0.0, out.sign)
    };
    let along = straight && len > 0.0;
    let dx = if along { (b.x - a.x) / len } else { sx };
    let dy = if along { (b.y - a.y) / len } else { sy };
    let h = marker.width / 2.0;
    let r = marker.length;
    let xs = [
        a.x - dy * h,
        a.x + dy * h,
        a.x + dx * r - dy * h,
        a.x + dx * r + dy * h,
    ];
    let ys = [
        a.y + dx * h,
        a.y - dx * h,
        a.y + dy * r + dx * h,
        a.y + dy * r - dx * h,
    ];
    Rect {
        x0: min4(xs),
        y0: min4(ys),
        x1: max4(xs),
        y1: max4(ys),
    }
}

/// The box of size `s` centred on `c`.
pub(crate) fn rect_of(c: Point, s: Size) -> Rect {
    Rect {
        x0: c.x - s.width / 2.0,
        y0: c.y - s.height / 2.0,
        x1: c.x + s.width / 2.0,
        y1: c.y + s.height / 2.0,
    }
}

/// Overlap by more than float noise; boxes that share an edge are clear.
pub(crate) fn hits(a: &Rect, b: &Rect) -> bool {
    let e = 1e-6;
    a.x0 < b.x1 - e && b.x0 < a.x1 - e && a.y0 < b.y1 - e && b.y0 < a.y1 - e
}
