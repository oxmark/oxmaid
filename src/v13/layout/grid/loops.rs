//! Ports `packages/layout-grid/src/loops.ts` (Mermaid 13.0.0): a self-loop, out of one side of
//! its box and back into the same side; a U without a label, wide and far enough to carry its
//! label with one (widening past the corners beyond `SHOULDER` where the side is short), and a
//! mast (`mast_on`) for a label with no room beside the box.

use super::edges::Rect;
use crate::v13::core::layout::types::{Point, Side, Size};
use crate::v13::core::svg::escape::{js_max, js_min};

/// Between a loop's two ports (v12's `SELF_LOOP_PORT_GAP`).
const PORT_GAP: f64 = 18.0;
/// How far a loop runs before it may turn (v12's `SELF_LOOP_APPROACH`).
const APPROACH: f64 = 14.0;
/// Between the far runs of loops on one side (v12's `SELF_LOOP_TRACK_GAP`).
const TRACK: f64 = 18.0;
/// How much further apart each further loop's ports are, per end.
const STEP: f64 = 4.0;
/// How far a loop's ports keep from the corners.
const CORNER: f64 = 4.0;
/// Where a loop too wide for its side turns outwards.
const SHOULDER: f64 = 20.0;
/// Between a label and the box, and what a label needs beyond its length.
const CLEAR: f64 = 6.0;
const MARGIN: f64 = 2.0;

/// `Loop`.
#[derive(Clone, Debug)]
pub(crate) struct Loop {
    /// Flat `[x, y, …]`.
    pub points: Vec<f64>,
    /// Where the label goes: the middle of the far run.
    pub label: Point,
    /// What the loop and its label cover.
    pub bounds: Vec<Rect>,
}

/// `around`: the box around `points`.
fn around(points: &[Point]) -> Rect {
    let mut r = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    for p in points {
        r.x0 = js_min(r.x0, p.x);
        r.y0 = js_min(r.y0, p.y);
        r.x1 = js_max(r.x1, p.x);
        r.y1 = js_max(r.y1, p.y);
    }
    r
}

fn flat(points: &[Point]) -> Vec<f64> {
    points.iter().flat_map(|p| [p.x, p.y]).collect()
}

/// `loopOn`: the `index`-th loop on `side` of box `b`, made to carry a label of size `label`
/// when it is given one, about the middle of the side or about `at`; `tight` halves how far
/// out it runs.
pub(crate) fn loop_on(
    b: &Rect,
    side: Side,
    index: f64,
    label: Option<Size>,
    at: Option<f64>,
    tight: bool,
) -> Loop {
    let upright = matches!(side, Side::Left | Side::Right);
    let (lo, hi) = if upright { (b.y0, b.y1) } else { (b.x0, b.x1) };
    let mid = at.unwrap_or((lo + hi) / 2.0);
    let size = label.unwrap_or_default();
    let (along, across) = if upright {
        (size.height, size.width)
    } else {
        (size.width, size.height)
    };
    let half = js_min(js_min(PORT_GAP / 2.0 + index * STEP, mid - lo), hi - mid);
    let wide = if label.is_some() {
        js_max(half, (along + 2.0 * CLEAR + MARGIN) / 2.0)
    } else {
        half
    };
    let mut depth = (APPROACH + (index + 1.0) * TRACK) / if tight { 2.0 } else { 1.0 };
    if label.is_some() {
        depth = js_max(depth, across / 2.0 + CLEAR);
    }
    let local: Vec<(f64, f64)> =
        if wide <= half || js_min(mid - wide - lo, hi - mid - wide) >= CORNER {
            vec![
                (mid - wide, 0.0),
                (mid - wide, depth),
                (mid + wide, depth),
                (mid + wide, 0.0),
            ]
        } else {
            depth = js_max(depth, SHOULDER + across / 2.0 + CLEAR);
            vec![
                (mid - half, 0.0),
                (mid - half, SHOULDER),
                (mid - wide, SHOULDER),
                (mid - wide, depth),
                (mid + wide, depth),
                (mid + wide, SHOULDER),
                (mid + half, SHOULDER),
                (mid + half, 0.0),
            ]
        };
    let sign = if matches!(side, Side::Left | Side::Top) {
        -1.0
    } else {
        1.0
    };
    let edge = match side {
        Side::Left => b.x0,
        Side::Right => b.x1,
        Side::Top => b.y0,
        Side::Bottom => b.y1,
    };
    let world = |u: f64, out: f64| -> Point {
        if upright {
            Point {
                x: edge + sign * out,
                y: u,
            }
        } else {
            Point {
                x: u,
                y: edge + sign * out,
            }
        }
    };
    let reach = js_max(wide, along / 2.0);
    let pts: Vec<Point> = local.iter().map(|&(u, out)| world(u, out)).collect();
    Loop {
        points: flat(&pts),
        label: world(mid, depth),
        bounds: vec![around(&[
            world(mid - reach, 0.0),
            world(mid + reach, 0.0),
            world(mid, depth + across / 2.0),
        ])],
    }
}

/// `Mast`: where a mast goes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mast {
    pub at: f64,
    pub room: f64,
    /// The y of its run that is nearer to the box.
    pub level: f64,
    /// It runs up from its ports; else down.
    pub up: bool,
    /// Its label's run leads away from the box; else back over it.
    pub away: bool,
}

/// `mastOn`: a loop on the left or right `side` of box `b` that carries a label of size `label`
/// on a run of its own, above or below the box.
pub(crate) fn mast_on(b: &Rect, side: Side, label: Size, m: &Mast) -> Loop {
    let d = if m.up { -1.0 } else { 1.0 };
    let half = js_min(PORT_GAP / 2.0, m.room / 4.0);
    // The port the mast leads away from first has the run nearer to the box.
    let (inner, outer) = (m.at + d * half, m.at - d * half);
    let (o1, o2) = (APPROACH, APPROACH + 2.0 * half);
    let far = m.level + d * (label.height / 2.0 + CLEAR);
    let length = label.width + 2.0 * CLEAR + MARGIN;
    // The label's run starts at the run it does not have to cross.
    let (from, end) = if m.away {
        (o1, o2 + length)
    } else {
        (o2, o1 - length)
    };
    let first = if m.away { inner } else { outer };
    let second = if m.away { outer } else { inner };
    let local = [
        (first, 0.0),
        (first, from),
        (far, from),
        (far, end),
        (m.level, end),
        (m.level, o1 + o2 - from),
        (second, o1 + o2 - from),
        (second, 0.0),
    ];
    let sign = if side == Side::Left { -1.0 } else { 1.0 };
    let edge = if side == Side::Left { b.x0 } else { b.x1 };
    let world = |u: f64, out: f64| Point {
        x: edge + sign * out,
        y: u,
    };
    let pts: Vec<Point> = local.iter().map(|&(u, out)| world(u, out)).collect();
    Loop {
        points: flat(&pts),
        label: world(far, (from + end) / 2.0),
        bounds: vec![
            around(&[world(outer, 0.0), world(m.level, o2)]),
            around(&[
                world(m.level, from),
                world(far + (d * label.height) / 2.0, end),
            ]),
        ],
    }
}
