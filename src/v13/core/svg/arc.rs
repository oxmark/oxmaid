//! SVG 1.1 elliptical arc geometry (F.6.5–F.6.6): `packages/core/src/svg/arc.ts`.

use super::escape::js_max;
use crate::fdlibm;

/// An arc's parameters, as the `A` path command (`ArcSegment`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ArcSegment {
    pub rx: f64,
    pub ry: f64,
    /// x-axis rotation, in degrees.
    pub rotation: f64,
    pub large: bool,
    pub sweep: bool,
    pub x: f64,
    pub y: f64,
}

/// An arc's ellipse in centre form (`ArcEllipse`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ArcEllipse {
    pub cx: f64,
    pub cy: f64,
    pub rx: f64,
    pub ry: f64,
    pub cos: f64,
    pub sin: f64,
    pub t1: f64,
    pub dt: f64,
}

const TAU: f64 = 2.0 * std::f64::consts::PI;

fn signed_angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
    fdlibm::atan2(ux * vy - uy * vx, ux * vx + uy * vy)
}

/// `ellipseOf`: the ellipse an arc from (`fx`, `fy`) runs on; `None` where it is a line.
pub(crate) fn ellipse_of(fx: f64, fy: f64, a: &ArcSegment) -> Option<ArcEllipse> {
    let mut rx = a.rx.abs();
    let mut ry = a.ry.abs();
    if rx == 0.0 || ry == 0.0 || (fx == a.x && fy == a.y) {
        return None;
    }
    let phi = (a.rotation * std::f64::consts::PI) / 180.0;
    let cos = fdlibm::cos(phi);
    let sin = fdlibm::sin(phi);
    let hx = (fx - a.x) / 2.0;
    let hy = (fy - a.y) / 2.0;
    let x1 = cos * hx + sin * hy;
    let y1 = -sin * hx + cos * hy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let q = if den == 0.0 {
        0.0
    } else {
        js_max(0.0, num / den)
    };
    let k = (if a.large == a.sweep { -1.0 } else { 1.0 }) * q.sqrt();
    let cx1 = (k * rx * y1) / ry;
    let cy1 = (-k * ry * x1) / rx;
    let cx = cos * cx1 - sin * cy1 + (fx + a.x) / 2.0;
    let cy = sin * cx1 + cos * cy1 + (fy + a.y) / 2.0;
    let t1 = signed_angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = signed_angle(
        (x1 - cx1) / rx,
        (y1 - cy1) / ry,
        (-x1 - cx1) / rx,
        (-y1 - cy1) / ry,
    );
    if !a.sweep && dt > 0.0 {
        dt -= TAU;
    }
    if a.sweep && dt < 0.0 {
        dt += TAU;
    }
    Some(ArcEllipse {
        cx,
        cy,
        rx,
        ry,
        cos,
        sin,
        t1,
        dt,
    })
}

/// `pointAt`: the point of the ellipse at angle `t`.
pub(crate) fn point_at(e: &ArcEllipse, t: f64) -> (f64, f64) {
    let (st, ct) = (fdlibm::sin(t), fdlibm::cos(t));
    (
        e.cx + e.rx * e.cos * ct - e.ry * e.sin * st,
        e.cy + e.rx * e.sin * ct + e.ry * e.cos * st,
    )
}

/// `sampleArc`: the arc in `steps` line end points, without the start, ending on its end.
pub(crate) fn sample_arc(fx: f64, fy: f64, a: &ArcSegment, steps: usize) -> Vec<(f64, f64)> {
    if fx == a.x && fy == a.y {
        return Vec::new();
    }
    let e = ellipse_of(fx, fy, a);
    let mut pts = Vec::with_capacity(steps);
    if let Some(e) = &e {
        for k in 1..steps {
            pts.push(point_at(e, e.t1 + (e.dt * k as f64) / steps as f64));
        }
    }
    pts.push((a.x, a.y));
    pts
}
