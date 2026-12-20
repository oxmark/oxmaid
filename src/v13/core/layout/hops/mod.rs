//! Ports `packages/core/src/layout/hops/hops.ts` of Mermaid 13.0.0: line hops
//! (D537), where two edges cross the one that gives way draws a small arc or
//! a break. A pure function over the path data of edges drawn in one frame.
//!
//! `style.ts` (which style a render uses, from its config layers) is
//! `style.rs`, `writer.ts` (the SVG writer's hop step, which `SvgWriter`
//! runs when `WriterOptions::hops` is set) `writer.rs`.

pub(crate) mod style;
pub(crate) mod writer;

use crate::fdlibm::{atan2, hypot};
use crate::v13::core::layout::js_round;

/// `arc` draws a half circle over the crossing; `gap` breaks the line there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HopStyle {
    Arc,
    Gap,
}

const JUMP_RADIUS: f64 = 6.0;
const CORNER_JUMP_CLEARANCE: f64 = 2.0;
const MIN_USEFUL_RADIUS_RATIO: f64 = 0.6;
const ENDPOINT_EPSILON: f64 = 1e-6;

/// One command of a path, absolute.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PathCommand {
    pub op: u8,
    pub args: Vec<f64>,
}

fn arity(op: u8) -> Option<usize> {
    Some(match op {
        b'M' | b'L' => 2,
        b'C' => 6,
        b'Q' => 4,
        b'A' => 7,
        b'Z' => 0,
        _ => return None,
    })
}

/// The tokens of `/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g`.
fn tokens(d: &str) -> Vec<&str> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() {
            out.push(&d[i..i + 1]);
            i += 1;
            continue;
        }
        // A number: optional '-', then digits [. digits*] or . digits.
        let start = i;
        let mut j = i;
        if b[j] == b'-' {
            j += 1;
        }
        let body = j;
        if j < b.len() && b[j].is_ascii_digit() {
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j < b.len() && b[j] == b'.' {
                j += 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
            }
        } else if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
        } else {
            // No match here: the regex moves on by one character.
            i = start + 1;
            let _ = body;
            continue;
        }
        // Optional exponent: e[-+]?\d+ (lowercase only).
        if j < b.len() && b[j] == b'e' {
            let mut k = j + 1;
            if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                k += 1;
            }
            if k < b.len() && b[k].is_ascii_digit() {
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
            }
        }
        out.push(&d[start..j]);
        i = j;
    }
    out
}

/// `Number(token)` for a token the regex matched.
fn number(t: &str) -> f64 {
    if t.len() == 1 && t.as_bytes()[0].is_ascii_alphabetic() {
        return f64::NAN;
    }
    // `1.` and `.5` parse in JavaScript; Rust takes both as well.
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// The commands of `d`, or `None` for anything but absolute M, L, C, Q, A and Z.
pub(crate) fn parse_path(d: &str) -> Option<Vec<PathCommand>> {
    let tokens = tokens(d);
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let op = tokens[i];
        i += 1;
        let opb = op.as_bytes();
        let n = if opb.len() == 1 { arity(opb[0]) } else { None }?;
        let end = (i + n).min(tokens.len());
        let args: Vec<f64> = tokens[i..end].iter().map(|t| number(t)).collect();
        if args.len() != n || args.iter().any(|a| !a.is_finite()) {
            return None;
        }
        i += n;
        out.push(PathCommand { op: opb[0], args });
    }
    if !out.is_empty() && out[0].op == b'M' {
        Some(out)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct P {
    x: f64,
    y: f64,
}

#[derive(Clone, Copy)]
struct Run {
    edge: usize,
    index: usize,
    a: P,
    b: P,
}

fn end_of(c: &PathCommand) -> P {
    let n = c.args.len();
    P {
        x: c.args[n - 2],
        y: c.args[n - 1],
    }
}

fn runs_of(edge: usize, commands: &[PathCommand]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut at = P { x: 0.0, y: 0.0 };
    let mut start = at;
    for (index, c) in commands.iter().enumerate() {
        if c.op == b'Z' {
            at = start;
            continue;
        }
        let end = end_of(c);
        if c.op == b'L' {
            runs.push(Run {
                edge,
                index,
                a: at,
                b: end,
            });
        }
        if c.op == b'M' {
            start = end;
        }
        at = end;
    }
    runs
}

fn crossing(a: &Run, b: &Run) -> Option<(P, f64, f64)> {
    let dx_a = a.b.x - a.a.x;
    let dy_a = a.b.y - a.a.y;
    let dx_b = b.b.x - b.a.x;
    let dy_b = b.b.y - b.a.y;
    let denom = dx_a * dy_b - dy_a * dx_b;
    if denom == 0.0 {
        return None;
    }
    let dx = b.a.x - a.a.x;
    let dy = b.a.y - a.a.y;
    let t_a = (dx * dy_b - dy * dx_b) / denom;
    let t_b = (dx * dy_a - dy * dx_a) / denom;
    if t_a <= ENDPOINT_EPSILON
        || t_a >= 1.0 - ENDPOINT_EPSILON
        || t_b <= ENDPOINT_EPSILON
        || t_b >= 1.0 - ENDPOINT_EPSILON
    {
        return None;
    }
    // NaN parameters (a zero-length run) fail every comparison above, as in
    // TypeScript, and go on.
    Some((
        P {
            x: a.a.x + t_a * dx_a,
            y: a.a.y + t_a * dy_a,
        },
        t_a,
        t_b,
    ))
}

fn horizontal(r: &Run) -> bool {
    (r.b.x - r.a.x).abs() >= (r.b.y - r.a.y).abs()
}

#[derive(Clone, Copy)]
struct Hop {
    d: f64,
    point: P,
    r: f64,
    w: Option<f64>,
}

/// Per edge, per command index (in first-insertion order), its hops.
type HopsOf = Vec<(usize, Vec<(usize, Vec<Hop>)>)>;

fn hops_of(lines: &[Option<Vec<PathCommand>>]) -> HopsOf {
    let runs: Vec<Vec<Run>> = lines
        .iter()
        .enumerate()
        .map(|(edge, c)| c.as_deref().map_or_else(Vec::new, |c| runs_of(edge, c)))
        .collect();
    let mut out: HopsOf = Vec::new();
    let mut slot: Vec<Option<usize>> = vec![None; lines.len()];
    let mut add = |run: &Run, t: f64, point: P| {
        let k = *slot[run.edge].get_or_insert_with(|| {
            out.push((run.edge, Vec::new()));
            out.len() - 1
        });
        let by_command = &mut out[k].1;
        let list = match by_command.iter().position(|(i, _)| *i == run.index) {
            Some(i) => &mut by_command[i].1,
            None => {
                by_command.push((run.index, Vec::new()));
                &mut by_command.last_mut().expect("just pushed").1
            }
        };
        list.push(Hop {
            d: t * hypot(run.b.x - run.a.x, run.b.y - run.a.y),
            point,
            r: JUMP_RADIUS,
            w: None,
        });
    };
    for i in 0..runs.len() {
        for j in i + 1..runs.len() {
            for a in &runs[i] {
                for b in &runs[j] {
                    let Some((point, t_a, t_b)) = crossing(a, b) else {
                        continue;
                    };
                    if horizontal(a) != horizontal(b) && horizontal(a) {
                        add(a, t_a, point);
                    } else {
                        add(b, t_b, point);
                    }
                }
            }
        }
    }
    out
}

fn jmin(a: f64, b: f64) -> f64 {
    crate::v13::core::layout::layered::layered::jmin(a, b)
}

fn fitted(hops: &[Hop], length: f64) -> Vec<Hop> {
    let min = JUMP_RADIUS * MIN_USEFUL_RADIUS_RATIO;
    let mut list: Vec<Hop> = hops.to_vec();
    // `(a, b) => a.d - b.d`: a stable sort; NaN differences keep the order.
    list.sort_by(|a, b| {
        let c = a.d - b.d;
        if c < 0.0 {
            std::cmp::Ordering::Less
        } else if c > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut list: Vec<Hop> = list
        .into_iter()
        .filter_map(|mut h| {
            h.r = jmin(h.r, jmin(h.d, length - h.d) - CORNER_JUMP_CLEARANCE);
            (h.r >= min).then_some(h)
        })
        .collect();
    let room: Vec<f64> = list.iter().map(|h| h.r).collect();
    for k in 0..list.len().saturating_sub(1) {
        let gap = list[k + 1].d - list[k].d;
        if list[k].r + list[k + 1].r > gap {
            list[k].r = jmin(list[k].r, gap / 2.0);
            list[k + 1].r = jmin(list[k + 1].r, gap / 2.0);
        }
    }
    let mut out = Vec::new();
    let mut k = 0;
    while k < list.len() {
        let first = list[k];
        if first.r >= min {
            out.push(first);
            k += 1;
            continue;
        }
        let mut j = k;
        while j + 1 < list.len() && list[j + 1].r < min {
            j += 1;
        }
        let last = list[j];
        let before = if k > 0 { Some(list[k - 1]) } else { None };
        let after = list.get(j + 1).copied();
        let r = jmin(
            jmin(room[k], room[j]),
            jmin(
                before.map_or(JUMP_RADIUS, |b| first.d - b.d - b.r),
                after.map_or(JUMP_RADIUS, |a| a.d - last.d - a.r),
            ),
        );
        if r >= min {
            out.push(Hop {
                d: (first.d + last.d) / 2.0,
                point: P {
                    x: (first.point.x + last.point.x) / 2.0,
                    y: (first.point.y + last.point.y) / 2.0,
                },
                r,
                w: Some((last.d - first.d) / 2.0 + r),
            });
        }
        k = j + 1;
    }
    out
}

const FRACTION: [&str; 100] = {
    let mut t = [""; 100];
    let digits = [
        ".01", ".02", ".03", ".04", ".05", ".06", ".07", ".08", ".09", ".1", ".11", ".12", ".13",
        ".14", ".15", ".16", ".17", ".18", ".19", ".2", ".21", ".22", ".23", ".24", ".25", ".26",
        ".27", ".28", ".29", ".3", ".31", ".32", ".33", ".34", ".35", ".36", ".37", ".38", ".39",
        ".4", ".41", ".42", ".43", ".44", ".45", ".46", ".47", ".48", ".49", ".5", ".51", ".52",
        ".53", ".54", ".55", ".56", ".57", ".58", ".59", ".6", ".61", ".62", ".63", ".64", ".65",
        ".66", ".67", ".68", ".69", ".7", ".71", ".72", ".73", ".74", ".75", ".76", ".77", ".78",
        ".79", ".8", ".81", ".82", ".83", ".84", ".85", ".86", ".87", ".88", ".89", ".9", ".91",
        ".92", ".93", ".94", ".95", ".96", ".97", ".98", ".99",
    ];
    let mut i = 1;
    while i < 100 {
        t[i] = digits[i - 1];
        i += 1;
    }
    t
};

/// `num` of `packages/core/src/svg/escape.ts`: at most two decimals, no
/// trailing zeros. Kept here so that the layout engines do not depend on the
/// SVG writer; the two must stay the same.
fn num(v: f64) -> String {
    if v.is_finite() && v == v.trunc() && v.abs() <= i32::MAX as f64 {
        return crate::v13::core::layout::js_number(v);
    }
    let n = js_round(v * 100.0);
    if n == 0.0 {
        return "0".into();
    }
    let m = n.abs();
    if m < 1e11 {
        let q = (m / 100.0).floor();
        let mut s = String::new();
        if n < 0.0 {
            s.push('-');
        }
        s.push_str(&crate::v13::core::layout::js_number(q));
        s.push_str(FRACTION[(m - q * 100.0) as usize]);
        return s;
    }
    crate::v13::core::layout::js_number(n / 100.0)
}

/// A path being built, as `pathBuilder` writes it.
#[derive(Default)]
struct Builder(String);

impl Builder {
    fn move_to(&mut self, x: f64, y: f64) {
        self.0.push('M');
        self.pair(x, y);
    }
    fn line_to(&mut self, x: f64, y: f64) {
        self.0.push('L');
        self.pair(x, y);
    }
    fn pair(&mut self, x: f64, y: f64) {
        self.0.push_str(&num(x));
        self.0.push(',');
        self.0.push_str(&num(y));
    }
    fn curve_to(&mut self, a: &[f64]) {
        self.0.push('C');
        self.pair(a[0], a[1]);
        self.0.push(' ');
        self.pair(a[2], a[3]);
        self.0.push(' ');
        self.pair(a[4], a[5]);
    }
    fn quad_to(&mut self, a: &[f64]) {
        self.0.push('Q');
        self.pair(a[0], a[1]);
        self.0.push(' ');
        self.pair(a[2], a[3]);
    }
    #[allow(clippy::too_many_arguments)]
    fn arc_to(&mut self, rx: f64, ry: f64, rot: f64, large: bool, sweep: bool, x: f64, y: f64) {
        self.0.push('A');
        self.pair(rx, ry);
        self.0.push(' ');
        self.0.push_str(&num(rot));
        self.0.push(' ');
        self.0.push(if large { '1' } else { '0' });
        self.0.push(',');
        self.0.push(if sweep { '1' } else { '0' });
        self.0.push(' ');
        self.pair(x, y);
    }
}

fn with_hops(
    commands: &[PathCommand],
    hops: &[(usize, Vec<Hop>)],
    style: HopStyle,
) -> Option<String> {
    let mut b = Builder::default();
    let mut drawn = 0;
    let mut at = P { x: 0.0, y: 0.0 };
    let mut start = at;
    for (index, c) in commands.iter().enumerate() {
        let a = &c.args;
        let end = if c.op == b'Z' { start } else { end_of(c) };
        match c.op {
            b'L' => {
                let length = hypot(end.x - at.x, end.y - at.y);
                let ux = (end.x - at.x) / length;
                let uy = (end.y - at.y) / length;
                let sweep = if ux.abs() >= uy.abs() {
                    ux >= 0.0
                } else {
                    uy >= 0.0
                };
                let mine = hops
                    .iter()
                    .find(|(i, _)| *i == index)
                    .map_or(&[][..], |(_, h)| &h[..]);
                for h in fitted(mine, length) {
                    drawn += 1;
                    let w = h.w.unwrap_or(h.r);
                    b.line_to(h.point.x - ux * w, h.point.y - uy * w);
                    let x = h.point.x + ux * w;
                    let y = h.point.y + uy * w;
                    let turn = if w - h.r > ENDPOINT_EPSILON {
                        (atan2(uy / ux, 1.0) * 180.0) / std::f64::consts::PI
                    } else {
                        0.0
                    };
                    match style {
                        HopStyle::Arc => b.arc_to(w, h.r, turn, false, sweep, x, y),
                        HopStyle::Gap => b.move_to(x, y),
                    }
                }
                b.line_to(end.x, end.y);
            }
            b'M' => {
                b.move_to(a[0], a[1]);
                start = end;
            }
            b'C' => b.curve_to(a),
            b'Q' => b.quad_to(a),
            b'A' => b.arc_to(a[0], a[1], a[2], a[3] != 0.0, a[4] != 0.0, a[5], a[6]),
            _ => b.0.push('Z'),
        }
        at = end;
    }
    (drawn > 0).then_some(b.0)
}

/// The edges' lines with their hops: per line of `paths` (the path data of
/// edges drawn in one frame, in drawing order), the new path data where it
/// gives way at a crossing, else `None`.
pub(crate) fn hop_paths(paths: &[&str], style: HopStyle) -> Vec<Option<String>> {
    let lines: Vec<Option<Vec<PathCommand>>> = paths.iter().map(|d| parse_path(d)).collect();
    let mut out = vec![None; paths.len()];
    for (edge, by_command) in hops_of(&lines) {
        if let Some(commands) = &lines[edge] {
            out[edge] = with_hops(commands, &by_command, style);
        }
    }
    out
}
