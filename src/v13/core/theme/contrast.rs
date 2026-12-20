//! `contrast()` as live CSS: `packages/core/src/theme/contrast-css.ts` (#1360).

use super::color::{format_color, Rgba};
use crate::v13::core::svg::{js_number, to_fixed};

/// `dec`: `String(+n.toFixed(6))`.
fn dec(n: f64) -> String {
    let fixed: f64 = to_fixed(n, 6).parse().unwrap_or(0.0);
    js_number(fixed)
}

/// One piece `[hi, colour, luminance]` of a partition of `L(bg)` in [0, 1].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Piece {
    pub hi: f64,
    pub color: Rgba,
    pub lum: f64,
}

/// A `contrast()` rule as a piecewise-constant function of the background's luminance.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    pub bg: String,
    pub pieces: Vec<Piece>,
}

fn combine(a_s: &[Piece], b_s: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut push = |lo: f64, hi: f64, p: &Piece| {
        if hi - lo <= 1e-12 {
            return;
        }
        if let Some(prev) = out.last_mut() {
            if prev.color == p.color {
                prev.hi = hi;
                return;
            }
        }
        out.push(Piece {
            hi,
            color: p.color,
            lum: p.lum,
        });
    };
    let (mut i, mut j, mut lo) = (0, 0, 0.0);
    while i < a_s.len() && j < b_s.len() {
        let x = &a_s[i];
        let y = &b_s[j];
        let hi = x.hi.min(y.hi);
        let (la, lb) = (x.lum, y.lum);
        if la == lb {
            push(lo, hi, x);
        } else {
            let ka = la + 0.05;
            let mid = (ka * (lb + 0.05)).sqrt() - 0.05;
            let b1 = lo.max(hi.min((ka / 4.5 - 0.05).max(if la > lb { mid } else { -1.0 })));
            let b2 = lo.max(hi.min((4.5 * ka - 0.05).min(if la < lb { mid } else { 2.0 })));
            push(lo, b1, x);
            push(b1, b2, y);
            push(b2, hi, x);
        }
        lo = hi;
        if x.hi <= hi {
            i += 1;
        }
        if y.hi <= hi {
            j += 1;
        }
    }
    out
}

fn emit(bg: &str, out: &[Piece]) -> String {
    let n = (out.len().saturating_sub(1)).min(3);
    if n == 0 {
        return format_color(out[0].color);
    }
    let steps: Vec<String> = (0..3)
        .map(|i| {
            if i < n {
                format!(
                    "clamp(0,((0.2126*r + 0.7152*g + 0.0722*b) - {})*1e9,1)",
                    dec(out[i].hi)
                )
            } else {
                "0".into()
            }
        })
        .collect();
    let ch = |k: usize| {
        let div = if k < 3 { 255.0 } else { 1.0 };
        let mut s = dec(out[0].color[k] / div);
        for i in 0..n {
            let d = (out[i + 1].color[k] - out[i].color[k]) / div;
            if d != 0.0 {
                s.push_str(&format!(" + {}*{}", dec(d), &"rgb"[i..i + 1]));
            }
        }
        if s.contains(' ') {
            format!("calc({s})")
        } else {
            s
        }
    };
    let alpha = if out.iter().all(|p| p.color[3] >= 1.0) {
        String::new()
    } else {
        format!(" / {}", ch(3))
    };
    format!(
        "color(from color(from {bg} srgb-linear {} / 1) srgb {} {} {}{alpha})",
        steps.join(" "),
        ch(0),
        ch(1),
        ch(2)
    )
}

/// `contrastCss`.
pub(crate) fn contrast_css(
    bg: &str,
    a: Piece,
    b: Piece,
    pa: Option<&Plan>,
    pb: Option<&Plan>,
) -> (String, Plan) {
    let a_s = match pa {
        Some(p) if p.bg == bg => p.pieces.clone(),
        _ => vec![a],
    };
    let b_s = match pb {
        Some(p) if p.bg == bg => p.pieces.clone(),
        _ => vec![b],
    };
    let pieces = combine(&a_s, &b_s);
    let css = emit(bg, &pieces);
    (
        css,
        Plan {
            bg: bg.to_string(),
            pieces,
        },
    )
}
