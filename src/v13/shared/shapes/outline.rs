//! v12's arc outlines (the cloud and the box an outline covers):
//! `packages/shared/src/shapes/outline.ts`.

use crate::fdlibm;
use crate::v13::core::svg::arc::{ellipse_of, point_at, ArcSegment};
use crate::v13::core::svg::escape::{js_max, js_min};

/// A closed path: `M start`, the arcs, `Z` (`Outline`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outline {
    pub start: (f64, f64),
    pub arcs: Vec<ArcSegment>,
}

/// A box by its sides (`Box`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// `[rx, ry, rotation, dx, dy]`: one relative arc of v12's path.
pub(crate) type Step = [f64; 5];

/// `fromCorner`.
pub(crate) fn from_corner(w: f64, h: f64, sweep: bool, steps: &[Step]) -> Outline {
    let start = (-w / 2.0, -h / 2.0);
    let (mut x, mut y) = start;
    let arcs = steps
        .iter()
        .map(|&[rx, ry, rotation, dx, dy]| {
            x += dx;
            y += dy;
            ArcSegment {
                rx,
                ry,
                rotation,
                large: false,
                sweep,
                x,
                y,
            }
        })
        .collect();
    Outline { start, arcs }
}

/// `cloudOutline`.
pub(crate) fn cloud_outline(w: f64, h: f64) -> Outline {
    let r1 = 0.15 * w;
    let r2 = 0.25 * w;
    let r3 = 0.35 * w;
    let r4 = 0.2 * w;
    from_corner(
        w,
        h,
        true,
        &[
            [r1, r1, 0.0, w * 0.25, -w * 0.1],
            [r3, r3, 1.0, w * 0.4, -w * 0.1],
            [r2, r2, 1.0, w * 0.35, w * 0.2],
            [r1, r1, 1.0, w * 0.15, h * 0.35],
            [r4, r4, 1.0, -w * 0.15, h * 0.65],
            [r2, r1, 1.0, -w * 0.25, w * 0.15],
            [r3, r3, 1.0, -w * 0.5, 0.0],
            [r1, r1, 1.0, -w * 0.25, -w * 0.15],
            [r1, r1, 1.0, -w * 0.1, -h * 0.35],
            [r4, r4, 1.0, w * 0.1, -h * 0.65],
        ],
    )
}

const TAU: f64 = 2.0 * std::f64::consts::PI;

/// JavaScript's `%` (`fmod`, the sign of the dividend).
fn js_rem(a: f64, b: f64) -> f64 {
    a % b
}

fn js_sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

/// `arcBox`: the box an arc from `from` covers.
pub(crate) fn arc_box(from: (f64, f64), a: &ArcSegment) -> OBox {
    let mut out = OBox {
        x0: js_min(from.0, a.x),
        y0: js_min(from.1, a.y),
        x1: js_max(from.0, a.x),
        y1: js_max(from.1, a.y),
    };
    let Some(e) = ellipse_of(from.0, from.1, a) else {
        return out;
    };
    let on = |t: f64| -> bool {
        let along = js_rem(js_rem((t - e.t1) * js_sign(e.dt), TAU) + TAU, TAU);
        along <= e.dt.abs()
    };
    let tx = fdlibm::atan2(-e.ry * e.sin, e.rx * e.cos);
    let ty = fdlibm::atan2(e.ry * e.cos, e.rx * e.sin);
    for t in [tx, tx + std::f64::consts::PI, ty, ty + std::f64::consts::PI] {
        if !on(t) {
            continue;
        }
        let (px, py) = point_at(&e, t);
        out.x0 = js_min(out.x0, px);
        out.x1 = js_max(out.x1, px);
        out.y0 = js_min(out.y0, py);
        out.y1 = js_max(out.y1, py);
    }
    out
}

/// `outlinePoints`: a closed outline as flat polygon coordinates shifted by (`dx`, `dy`).
pub(crate) fn outline_points(o: &Outline, steps: usize, dx: f64, dy: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut at = o.start;
    for a in &o.arcs {
        if let Some(e) = ellipse_of(at.0, at.1, a) {
            for k in 1..steps {
                let (px, py) = point_at(&e, e.t1 + (e.dt * k as f64) / steps as f64);
                out.push(px + dx);
                out.push(py + dy);
            }
        }
        out.push(a.x + dx);
        out.push(a.y + dy);
        at = (a.x, a.y);
    }
    out
}

/// `outlineBox`: the box a closed outline covers.
pub(crate) fn outline_box(o: &Outline) -> OBox {
    let mut b = OBox {
        x0: o.start.0,
        y0: o.start.1,
        x1: o.start.0,
        y1: o.start.1,
    };
    let mut at = o.start;
    for a in &o.arcs {
        let c = arc_box(at, a);
        b = OBox {
            x0: js_min(b.x0, c.x0),
            y0: js_min(b.y0, c.y0),
            x1: js_max(b.x1, c.x1),
            y1: js_max(b.y1, c.y1),
        };
        at = (a.x, a.y);
    }
    b
}
