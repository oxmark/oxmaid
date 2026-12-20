//! Ports `packages/core/src/layout/layered/crossings.ts` (Mermaid 13.0.0):
//! counts where the routes of a compound layout cross, drawn as the
//! renderer draws them (S-curves, steps or straight legs).

use super::compound::{CEdge, CNode};
use super::layered::{ease, jmax, jmin, js_order, or, LayeredOptions};
use crate::jsmath::hypot;

/// Tolerance for collinear points.
pub(crate) const IN_LINE: f64 = 0.5;
const CURVE_PIECES: usize = 3;
const CORNER_PIECES: usize = 2;
const STEP_PIECES: usize = 3;
/// Match the renderer's corner handles.
const HANDLE: f64 = 0.62;
const MAX_INSERT: i32 = 128;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    Curved,
    Stepped,
    Linear,
}

pub(crate) fn style_of(opt: &LayeredOptions) -> Style {
    if opt.tracks {
        return Style::Stepped;
    }
    if opt.straight {
        Style::Linear
    } else {
        Style::Curved
    }
}

/// `Math.floor(x)` stored into an `Int32Array`.
#[inline]
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let t = v.trunc();
    let m = t.rem_euclid(4294967296.0);
    (if m >= 2147483648.0 {
        m - 4294967296.0
    } else {
        m
    }) as i32
}

/// Scratch arrays of [`route_crossings`], kept between calls.
#[derive(Default)]
struct Segs {
    ax: Vec<f64>,
    ay: Vec<f64>,
    bx: Vec<f64>,
    by: Vec<f64>,
    low: Vec<f64>,
    high: Vec<f64>,
    owner: Vec<i32>,
    ends: Vec<u8>,
    count: usize,
    top: f64,
    bottom: f64,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
}

impl Segs {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn add(&mut self, ei: i32, part: u8, mut x0: f64, mut y0: f64, x1: f64, y1: f64) {
        let on = x0 == self.to_x
            && y0 == self.to_y
            && ((y1 == y0 && self.from_y == y0) || (x1 == x0 && self.from_x == x0));
        if on && self.count > 0 {
            let p = self.count - 1;
            if self.owner[p] == ei
                && self.ends[p] == part
                && (x0 - self.from_x) * (x1 - x0) + (y0 - self.from_y) * (y1 - y0) > 0.0
            {
                self.count -= 1;
                x0 = self.from_x;
                y0 = self.from_y;
            }
        }
        self.from_x = x0;
        self.from_y = y0;
        self.to_x = x1;
        self.to_y = y1;
        let c = self.count;
        self.ends[c] = part;
        self.ax[c] = jmin(x0, x1);
        self.bx[c] = jmax(x0, x1);
        self.ay[c] = if x0 <= x1 { y0 } else { y1 };
        self.by[c] = if x0 <= x1 { y1 } else { y0 };
        self.low[c] = jmin(y0, y1);
        self.high[c] = jmax(y0, y1);
        if self.low[c] < self.top {
            self.top = self.low[c];
        }
        if self.high[c] > self.bottom {
            self.bottom = self.high[c];
        }
        self.owner[c] = ei;
        self.count += 1;
    }
}

pub(crate) fn route_crossings(
    nodes: &[CNode],
    edges: &[CEdge],
    style: Style,
    fan_room: f64,
) -> i64 {
    let mut size = 0usize;
    for e in edges {
        if e.src != e.dst && e.route.len() > 3 {
            size += (e.route.len() / 3 - 1) * STEP_PIECES;
        }
    }
    let mut s = Segs {
        ax: vec![0.0; size],
        ay: vec![0.0; size],
        bx: vec![0.0; size],
        by: vec![0.0; size],
        low: vec![0.0; size],
        high: vec![0.0; size],
        owner: vec![0; size],
        ends: vec![0; size],
        count: 0,
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
        from_x: f64::NAN,
        from_y: f64::NAN,
        to_x: f64::NAN,
        to_y: f64::NAN,
    };
    for (ei, e) in edges.iter().enumerate() {
        if e.src == e.dst {
            continue;
        }
        let r = &e.route[..];
        let ei = ei as i32;
        let aligned =
            |k: usize| (r[k] - r[k - 3]).abs() < 0.01 || (r[k + 1] - r[k - 2]).abs() < 0.01;
        let length = |k: usize| (r[k] - r[k - 3]).abs() + (r[k + 1] - r[k - 2]).abs();
        let turns = |k: usize| {
            style == Style::Curved
                && k > 0
                && k + 3 < r.len()
                && aligned(k)
                && aligned(k + 3)
                && length(k) >= 0.01
                && length(k + 3) >= 0.01
                && (((r[k] - r[k - 3]).abs() < 0.01) != ((r[k + 3] - r[k]).abs() < 0.01))
        };
        if r.is_empty() {
            continue;
        }
        let mut at_x = r[0];
        let mut at_y = r[1];
        let mut k = 3;
        while k < r.len() {
            let part = (if k == 3 { 1 } else { 0 }) | (if k + 3 == r.len() { 2 } else { 0 });
            let x0 = at_x;
            let y0 = at_y;
            let x1 = r[k];
            let y1 = r[k + 1];
            at_x = x1;
            at_y = y1;
            if aligned(k) || style == Style::Linear {
                if !turns(k) {
                    s.add(ei, part, x0, y0, x1, y1);
                    k += 3;
                    continue;
                }
                let before = if turns(k - 3) {
                    length(k) / 2.0
                } else {
                    length(k)
                };
                let after = if turns(k + 3) {
                    length(k + 3) / 2.0
                } else {
                    length(k + 3)
                };
                let ux = (x1 - r[k - 3]) / length(k);
                let uy = (y1 - r[k - 2]) / length(k);
                let vx = (r[k + 3] - x1) / length(k + 3);
                let vy = (r[k + 4] - y1) / length(k + 3);
                let sx = x1 - ux * before;
                let sy = y1 - uy * before;
                s.add(ei, part, x0, y0, sx, sy);
                let c1x = x1 - ux * before * (1.0 - HANDLE);
                let c1y = y1 - uy * before * (1.0 - HANDLE);
                let c2x = x1 + vx * after * (1.0 - HANDLE);
                let c2y = y1 + vy * after * (1.0 - HANDLE);
                at_x = x1 + vx * after;
                at_y = y1 + vy * after;
                let turn = part | (if k + 6 == r.len() { 2 } else { 0 });
                let mut px = sx;
                let mut py = sy;
                for i in 1..=CORNER_PIECES {
                    let t = i as f64 / CORNER_PIECES as f64;
                    let u = 1.0 - t;
                    let x = u * u * u * sx
                        + 3.0 * u * u * t * c1x
                        + 3.0 * u * t * t * c2x
                        + t * t * t * at_x;
                    let y = u * u * u * sy
                        + 3.0 * u * u * t * c1y
                        + 3.0 * u * t * t * c2y
                        + t * t * t * at_y;
                    s.add(ei, turn, px, py, x, y);
                    px = x;
                    py = y;
                }
                k += 3;
                continue;
            }
            if style == Style::Stepped {
                let down = r[k + 2] == 0.0;
                let mx = if down { x0 } else { (x0 + x1) / 2.0 };
                let my = if down { (y0 + y1) / 2.0 } else { y0 };
                s.add(ei, part, x0, y0, mx, my);
                let (nx, ny) = if down { (x1, my) } else { (mx, y1) };
                s.add(ei, part, mx, my, nx, ny);
                s.add(ei, part, nx, ny, x1, y1);
                k += 3;
                continue;
            }
            let down = r[k + 2] == 0.0;
            let c = if down {
                ease(x1 - x0, y1 - y0)
            } else {
                ease(y1 - y0, x1 - x0)
            };
            let mut px = x0;
            let mut py = y0;
            for i in 1..=CURVE_PIECES {
                let t = i as f64 / CURVE_PIECES as f64;
                let u = 1.0 - t;
                let across = t * t * (3.0 - 2.0 * t);
                let along = 3.0 * c * t * u * u + 3.0 * (1.0 - c) * t * t * u + t * t * t;
                let x = x0 + (x1 - x0) * (if down { across } else { along });
                let y = y0 + (y1 - y0) * (if down { along } else { across });
                s.add(ei, part, px, py, x, y);
                px = x;
                py = y;
            }
            k += 3;
        }
    }
    let count = s.count;
    let (top, bottom) = (s.top, s.bottom);
    let bands: f64 = if bottom > top {
        js_round((count as f64).sqrt())
    } else {
        1.0
    };
    let scale = if bottom > top {
        bands / (bottom - top)
    } else {
        0.0
    };
    let band_of = |y: f64| jmin(bands - 1.0, ((y - top) * scale).floor());
    let nb = bands as usize;
    let mut first = vec![0i32; count];
    let mut band_start = vec![0i32; nb + 1];
    for p in 0..count {
        first[p] = to_int32(band_of(s.low[p]));
        let last = band_of(s.high[p]);
        let mut b = first[p];
        while (b as f64) <= last {
            band_start[(b + 1) as usize] += 1;
            b += 1;
        }
    }
    for b in 0..nb {
        band_start[b + 1] += band_start[b];
    }
    let mut fill = band_start[..nb].to_vec();
    let mut in_band = vec![0i32; band_start[nb] as usize];
    for p in 0..count {
        let last = band_of(s.high[p]);
        let mut b = first[p];
        while (b as f64) <= last {
            in_band[fill[b as usize] as usize] = p as i32;
            fill[b as usize] += 1;
            b += 1;
        }
    }
    let mut runs = vec![0f64; edges.len() * 8];
    let in_line = |r: &[f64], a: usize, b: usize, c: usize| {
        ((r[a] - r[b]).abs() < IN_LINE && (r[a] - r[c]).abs() < IN_LINE)
            || ((r[a + 1] - r[b + 1]).abs() < IN_LINE && (r[a + 1] - r[c + 1]).abs() < IN_LINE)
    };
    for (ei, e) in edges.iter().enumerate() {
        let r = &e.route[..];
        if r.len() < 6 {
            continue;
        }
        let mut k = 3;
        while k + 3 < r.len() && in_line(r, 0, k, k + 3) {
            k += 3;
        }
        let last = r.len() - 3;
        let mut j = last as isize - 3;
        while j >= 3 && in_line(r, last, j as usize, j as usize - 3) {
            j -= 3;
        }
        let j = j as usize;
        runs[ei * 8..ei * 8 + 8].copy_from_slice(&[
            r[0],
            r[1],
            r[k],
            r[k + 1],
            r[j],
            r[j + 1],
            r[last],
            r[last + 1],
        ]);
    }
    let on_run = |ei: usize, end: u8, x: f64, y: f64| -> bool {
        let o = ei * 8 + if end == 1 { 0 } else { 4 };
        let x0 = runs[o];
        let y0 = runs[o + 1];
        let dx = runs[o + 2] - x0;
        let dy = runs[o + 3] - y0;
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            jmax(0.0, jmin(1.0, ((x - x0) * dx + (y - y0) * dy) / length))
        } else {
            0.0
        };
        hypot(x - x0 - t * dx, y - y0 - t * dy) < IN_LINE
    };
    let (ax, ay, bx, by, low, high, owner, ends) = (
        &s.ax, &s.ay, &s.bx, &s.by, &s.low, &s.high, &s.owner, &s.ends,
    );
    let mut total = 0i64;
    for band in 0..nb {
        let bs = band_start[band] as usize;
        let band_end = band_start[band + 1] as usize;
        if band_end as i32 - bs as i32 > MAX_INSERT {
            in_band[bs..band_end].sort_by(|&p, &q| {
                let d = ax[p as usize] - ax[q as usize];
                js_order(or(d, (p - q) as f64))
            });
        } else {
            for i in bs + 1..band_end {
                let p = in_band[i];
                let mut j = i;
                while j > bs && ax[in_band[j - 1] as usize] > ax[p as usize] {
                    in_band[j] = in_band[j - 1];
                    j -= 1;
                }
                in_band[j] = p;
            }
        }
        for si in bs..band_end {
            let p = in_band[si] as usize;
            let dx = bx[p] - ax[p];
            let dy = by[p] - ay[p];
            let here = first[p] as usize == band;
            for &q in &in_band[si + 1..band_end] {
                let q = q as usize;
                if ax[q] > bx[p] {
                    break;
                }
                if high[q] < low[p]
                    || low[q] > high[p]
                    || owner[p] == owner[q]
                    || (!here && first[q] as usize != band)
                {
                    continue;
                }
                let d1 = dx * (ay[q] - ay[p]) - dy * (ax[q] - ax[p]);
                let d2 = dx * (by[q] - ay[p]) - dy * (bx[q] - ax[p]);
                if (d1 > 0.0) == (d2 > 0.0) {
                    continue;
                }
                let ex = bx[q] - ax[q];
                let ey = by[q] - ay[q];
                let d3 = ex * (ay[p] - ay[q]) - ey * (ax[p] - ax[q]);
                let d4 = ex * (by[p] - ay[q]) - ey * (bx[p] - ax[q]);
                if (d3 > 0.0) == (d4 > 0.0) {
                    continue;
                }
                let ep = &edges[owner[p] as usize];
                let eq = &edges[owner[q] as usize];
                let at = d3 / (d3 - d4);
                let x = ax[p] + at * dx;
                let y = ay[p] + at * dy;
                let fan = |v: usize, pe: u8, qe: u8| -> bool {
                    ((ends[p] & pe) != 0 && (ends[q] & qe) != 0)
                        || ((x - nodes[v].x).abs() < nodes[v].w / 2.0 + fan_room
                            && (y - nodes[v].y).abs() < nodes[v].h / 2.0 + fan_room)
                        || (on_run(owner[p] as usize, pe, x, y)
                            && on_run(owner[q] as usize, qe, x, y))
                };
                if ep.src == eq.src && fan(ep.src, 1, 1) {
                    continue;
                }
                if ep.src == eq.dst && fan(ep.src, 1, 2) {
                    continue;
                }
                if ep.dst == eq.src && fan(ep.dst, 2, 1) {
                    continue;
                }
                if ep.dst == eq.dst && fan(ep.dst, 2, 2) {
                    continue;
                }
                total += 1;
            }
        }
    }
    total
}

/// `Math.round`.
#[inline]
pub(crate) fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}
