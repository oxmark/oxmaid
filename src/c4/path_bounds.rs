//! Bounds of the cylinder paths, as Chromium's `getBBox()` computes them:
//! Skia turns each SVG arc into conics (`SkPath::arcTo`) and
//! `computeTightBounds` evaluates their extrema, all in `float`. The
//! trigonometry is glibc's (see `crate::libm32`), not the platform's.

use crate::libm32::{atan2f, cosf, sinf, tanf};

/// A path in `f32`, with its conic segments.
pub(super) struct Path {
    last: (f32, f32),
    min: (f32, f32),
    max: (f32, f32),
}

const NEARLY_ZERO: f32 = 1.0 / 4096.0;

fn snap(v: f32) -> f32 {
    if v.abs() <= NEARLY_ZERO {
        0.0
    } else {
        v
    }
}

impl Path {
    pub fn move_to(x: f64, y: f64) -> Path {
        let p = (x as f32, y as f32);
        Path {
            last: p,
            min: p,
            max: p,
        }
    }

    fn extend(&mut self, p: (f32, f32)) {
        self.min = (self.min.0.min(p.0), self.min.1.min(p.1));
        self.max = (self.max.0.max(p.0), self.max.1.max(p.1));
    }

    /// `M x,y` after the first point.
    pub fn jump(&mut self, x: f64, y: f64) {
        self.last = (x as f32, y as f32);
        self.extend(self.last);
    }

    /// Relative `l dx,dy`.
    pub fn line(&mut self, dx: f64, dy: f64) {
        self.last = (self.last.0 + dx as f32, self.last.1 + dy as f32);
        self.extend(self.last);
    }

    /// Relative `a rx,ry 0 large,sweep dx,dy`, as `SkPath::arcTo`.
    pub fn arc(&mut self, rx: f64, ry: f64, large: bool, sweep: bool, dx: f64, dy: f64) {
        let (x0, y0) = self.last;
        let (x, y) = (x0 + dx as f32, y0 + dy as f32);
        let (mut rx, mut ry) = ((rx as f32).abs(), (ry as f32).abs());
        if rx == 0.0 || ry == 0.0 || (x0 == x && y0 == y) {
            self.line(f64::from(x - x0), f64::from(y - y0));
            return;
        }
        let (mx, my) = ((x0 - x) * 0.5, (y0 - y) * 0.5);
        let scale = (mx * mx) / (rx * rx) + (my * my) / (ry * ry);
        if scale > 1.0 {
            let s = scale.sqrt();
            rx *= s;
            ry *= s;
        }
        let (sx, sy) = (1.0 / rx, 1.0 / ry);
        let u0 = (x0 * sx, y0 * sy);
        let u1 = (x * sx, y * sy);
        let (mut ddx, mut ddy) = (u1.0 - u0.0, u1.1 - u0.1);
        let d = ddx * ddx + ddy * ddy;
        let mut factor = (1.0 / d - 0.25).max(0.0).sqrt();
        if !sweep != large {
            factor = -factor;
        }
        ddx *= factor;
        ddy *= factor;
        let mut c = ((u0.0 + u1.0) * 0.5, (u0.1 + u1.1) * 0.5);
        c = (c.0 - ddy, c.1 + ddx);
        let v0 = (u0.0 - c.0, u0.1 - c.1);
        let v1 = (u1.0 - c.0, u1.1 - c.1);
        let theta1 = atan2f(v0.1, v0.0);
        let theta2 = atan2f(v1.1, v1.0);
        let mut arc = theta2 - theta1;
        let pi = std::f32::consts::PI;
        if arc < 0.0 && sweep {
            arc += pi * 2.0;
        } else if arc > 0.0 && !sweep {
            arc -= pi * 2.0;
        }
        if arc.abs() < pi / (1000.0 * 1000.0) {
            self.line(f64::from(x - x0), f64::from(y - y0));
            return;
        }
        let segments = (arc / (2.0 * pi / 3.0)).abs().ceil() as i32;
        let width = arc / segments as f32;
        let t = tanf(0.5 * width);
        if !t.is_finite() {
            return;
        }
        let w = (0.5 + cosf(width) * 0.5).sqrt();
        let integral = |v: f32| v == v.floor();
        let expect_integers = (pi / 2.0 - width.abs()).abs() <= NEARLY_ZERO
            && integral(rx)
            && integral(ry)
            && integral(x)
            && integral(y);
        let mut start = theta1;
        for i in 0..segments {
            let end = start + width;
            let (sin, cos) = (snap(sinf(end)), snap(cosf(end)));
            let p1 = (cos + c.0, sin + c.1);
            let p0 = (p1.0 + t * sin, p1.1 - t * cos);
            let mut m0 = (p0.0 * rx, p0.1 * ry);
            let mut m1 = (p1.0 * rx, p1.1 * ry);
            if expect_integers {
                m0 = ((m0.0 + 0.5).floor(), (m0.1 + 0.5).floor());
                m1 = ((m1.0 + 0.5).floor(), (m1.1 + 0.5).floor());
            }
            if i == segments - 1 {
                m1 = (x, y);
            }
            self.conic(self.last, m0, m1, w);
            self.last = m1;
            start = end;
        }
    }

    /// Adds a conic's extrema and end point (`compute_conic_extremas`).
    fn conic(&mut self, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), w: f32) {
        let coord = |p: (f32, f32), k: usize| if k == 0 { p.0 } else { p.1 };
        let mut ts = Vec::new();
        for k in 0..2 {
            let p20 = coord(p2, k) - coord(p0, k);
            let p10 = coord(p1, k) - coord(p0, k);
            let wp10 = w * p10;
            let roots = unit_quad_roots(w * p20 - p20, p20 - 2.0 * wp10, wp10);
            if roots.len() == 1 {
                ts.push(roots[0]);
            }
        }
        for t in ts {
            let eval = |k: usize| {
                let (a0, a1, a2) = (coord(p0, k), coord(p1, k), coord(p2, k));
                let p1w = a1 * w;
                let (na, nb, nc) = (a2 - 2.0 * p1w + a0, 2.0 * (p1w - a0), a0);
                let db = 2.0 * (w - 1.0);
                let da = 0.0 - db;
                ((na * t + nb) * t + nc) / ((da * t + db) * t + 1.0)
            };
            self.extend((eval(0), eval(1)));
        }
        self.extend(p2);
    }

    /// `computeTightBounds()`: (x, y, width, height).
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.min.0),
            f64::from(self.min.1),
            f64::from(self.max.0 - self.min.0),
            f64::from(self.max.1 - self.min.1),
        )
    }
}

/// `SkFindUnitQuadRoots`.
fn unit_quad_roots(a: f32, b: f32, c: f32) -> Vec<f32> {
    fn unit_divide(mut numer: f32, mut denom: f32, out: &mut Vec<f32>) {
        if numer < 0.0 {
            numer = -numer;
            denom = -denom;
        }
        if denom == 0.0 || numer == 0.0 || numer >= denom {
            return;
        }
        let r = numer / denom;
        if r.is_nan() || r == 0.0 {
            return;
        }
        out.push(r);
    }
    let mut out = Vec::new();
    if a == 0.0 {
        unit_divide(-c, b, &mut out);
        return out;
    }
    let dr = f64::from(b) * f64::from(b) - 4.0 * f64::from(a) * f64::from(c);
    if dr < 0.0 {
        return out;
    }
    let r = dr.sqrt() as f32;
    if !r.is_finite() {
        return out;
    }
    let q = if b < 0.0 {
        -(b - r) / 2.0
    } else {
        -(b + r) / 2.0
    };
    unit_divide(q, a, &mut out);
    unit_divide(c, q, &mut out);
    if out.len() == 2 {
        if out[0] > out[1] {
            out.swap(0, 1);
        } else if out[0] == out[1] {
            out.pop();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::Path;

    fn h_cyl(w: f64, h: f64, rx: f64, ry: f64) -> Path {
        let mut p = Path::move_to(0.0, 0.0);
        p.arc(rx, ry, false, true, 0.0, -h);
        p.line(w, 0.0);
        p.arc(rx, ry, false, true, 0.0, h);
        p.jump(w, -h);
        p.arc(rx, ry, false, false, 0.0, h);
        p.line(-w, 0.0);
        p
    }

    fn cyl(w: f64, h: f64, rx: f64, ry: f64) -> Path {
        let mut p = Path::move_to(0.0, ry);
        p.arc(rx, ry, false, false, w, 0.0);
        p.arc(rx, ry, false, false, -w, 0.0);
        p.line(0.0, h);
        p.arc(rx, ry, false, false, w, 0.0);
        p.line(0.0, -h);
        p
    }

    #[test]
    fn bounds_match_chromium() {
        type Case = (bool, f64, f64, f64, f64, [f64; 4]);
        let cases: &[Case] = &[
            (
                true,
                227.32211758633272,
                40.0,
                6.0606060606060606,
                20.0,
                [-6.060606002807617, -40.0, 239.44334411621094, 40.0],
            ),
            (
                true,
                244.4831711652532,
                85.25599670410156,
                10.137165888315236,
                42.62799835205078,
                [
                    -10.137166023254395,
                    -85.25599670410156,
                    264.75750732421875,
                    85.25599670410156,
                ],
            ),
            (
                true,
                233.8560301667239,
                71.51199340820312,
                9.097662713600302,
                35.75599670410156,
                [
                    -9.097662925720215,
                    -71.51199340820312,
                    252.0513458251953,
                    71.51199340820312,
                ],
            ),
            (
                true,
                249.44201382443336,
                42.0,
                6.287425149700599,
                21.0,
                [-6.2874250411987305, -42.0, 262.0168762207031, 42.0],
            ),
            (
                true,
                263.14559686158196,
                80.02398681640624,
                9.757881023948881,
                40.01199340820312,
                [
                    -9.757881164550781,
                    -80.02398681640625,
                    282.6613464355469,
                    80.02398681640625,
                ],
            ),
            (
                true,
                245.1790328648704,
                63.2799835205078,
                8.402377982152206,
                31.6399917602539,
                [
                    -8.40237808227539,
                    -63.27998352050781,
                    261.9837951660156,
                    63.27998352050781,
                ],
            ),
            (
                false,
                216.0,
                115.50481514136334,
                108.0,
                15.835777126099707,
                [0.0, 0.0, 216.0, 147.17636108398438],
            ),
            (
                false,
                223.5219225359717,
                66.98562467911657,
                111.76096126798585,
                16.03356260271558,
                [
                    0.0,
                    0.005535268224775791,
                    223.5219268798828,
                    99.04167938232422,
                ],
            ),
            (
                false,
                216.0,
                107.1430951976119,
                108.0,
                15.835777126099707,
                [0.0, 0.0, 216.0, 138.8146514892578],
            ),
            (
                false,
                268.09482790534145,
                104.8228693401675,
                134.04741395267072,
                17.050264266635146,
                [0.0, 0.0, 268.0948181152344, 138.9233856201172],
            ),
            (
                false,
                216.0,
                110.009247984665,
                108.0,
                15.835777126099707,
                [0.0, 0.0, 216.0, 141.68080139160156],
            ),
            (
                false,
                216.0,
                119.1501099453242,
                108.0,
                15.835777126099707,
                [0.0, 0.0, 216.0, 150.82167053222656],
            ),
        ];
        for &(h, w, hh, rx, ry, b) in cases {
            let p = if h {
                h_cyl(w, hh, rx, ry)
            } else {
                cyl(w, hh, rx, ry)
            };
            let (x, y, bw, bh) = p.bounds();
            assert_eq!([x, y, bw, bh], b);
        }
    }
}
