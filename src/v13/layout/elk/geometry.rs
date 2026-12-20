//! Ports `packages/layout-elk/src/geometry.ts` (Mermaid 13.0.0): box geometry the engine's
//! passes share.

use crate::v13::core::layout::types::{Point, Side};

/// A box: its top left corner and its size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `sideOf`: the side of `r` that `p` lies on (or is nearest to); the first of top, bottom,
/// left, right on a tie.
pub(crate) fn side_of(r: &Rect, p: Point) -> Side {
    let d = [
        (Side::Top, (p.y - r.y).abs()),
        (Side::Bottom, (p.y - (r.y + r.height)).abs()),
        (Side::Left, (p.x - r.x).abs()),
        (Side::Right, (p.x - (r.x + r.width)).abs()),
    ];
    let mut best = d[0];
    for cur in &d[1..] {
        if cur.1 < best.1 {
            best = *cur;
        }
    }
    best.0
}
