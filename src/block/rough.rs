//! The part of rough.js (4.6) Mermaid's classic look still draws with:
//! `rc.path(d, { roughness: 0, fillStyle: 'solid' })` on a polygon path.
//!
//! With no roughness every random offset is zero, but each segment's two
//! Bézier control points still sit at a random `divergePoint` along it, so
//! the path data differs between Mermaid runs. A fixed pseudo-random
//! sequence stands in for `Math.random`; the geometry (and so every bounding
//! box) is the same as Mermaid's.

use crate::dom::js_num;

#[derive(Clone, Copy)]
enum Op {
    Move(f64, f64),
    Curve([f64; 6]),
}

/// A deterministic stand-in for `Math.random`.
pub(super) struct Random(u64);

impl Random {
    pub(super) fn new(seed: u64) -> Self {
        Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `_line` with no roughness: a move (optional) and one curve whose control
/// points lie on the segment.
fn line(ops: &mut Vec<Op>, a: (f64, f64), b: (f64, f64), rnd: &mut Random) {
    let diverge = 0.2 + rnd.next() * 0.2;
    ops.push(Op::Move(a.0, a.1));
    ops.push(Op::Curve([
        a.0 + (b.0 - a.0) * diverge,
        a.1 + (b.1 - a.1) * diverge,
        a.0 + 2.0 * (b.0 - a.0) * diverge,
        a.1 + 2.0 * (b.1 - a.1) * diverge,
        b.0,
        b.1,
    ]));
}

/// `svgPath` of a closed polygon (`M p0 L p1 ... Z`).
fn polygon_ops(points: &[(f64, f64)], double: bool, rnd: &mut Random) -> Vec<Op> {
    let mut ops = Vec::new();
    let Some(&first) = points.first() else {
        return ops;
    };
    let mut current = first;
    let mut segment = |ops: &mut Vec<Op>, a, b| {
        line(ops, a, b, rnd);
        if double {
            line(ops, a, b, rnd);
        }
    };
    for &p in &points[1..] {
        segment(&mut ops, current, p);
        current = p;
    }
    segment(&mut ops, current, first);
    ops
}

fn ops_to_path(ops: &[Op]) -> String {
    let mut out = String::new();
    for op in ops {
        match op {
            Op::Move(x, y) => {
                out.push_str(&format!("M{} {} ", js_num(*x), js_num(*y)));
            }
            Op::Curve(d) => {
                out.push_str(&format!(
                    "C{} {}, {} {}, {} {} ",
                    js_num(d[0]),
                    js_num(d[1]),
                    js_num(d[2]),
                    js_num(d[3]),
                    js_num(d[4]),
                    js_num(d[5])
                ));
            }
        }
    }
    out.trim_end().to_string()
}

/// The `d` of the fill path and of the stroke path rough.js draws for a
/// closed polygon.
pub(super) fn polygon_paths(points: &[(f64, f64)], rnd: &mut Random) -> (String, String) {
    // `svgPath(d, o)` runs first (stroke), then the single-stroke fill shape.
    let stroke = polygon_ops(points, true, rnd);
    let fill: Vec<Op> = polygon_ops(points, false, rnd)
        .into_iter()
        .enumerate()
        .filter(|(i, op)| *i == 0 || !matches!(op, Op::Move(..)))
        .map(|(_, op)| op)
        .collect();
    (ops_to_path(&fill), ops_to_path(&stroke))
}
