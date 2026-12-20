//! `shared/src/text/ellipsis.ts`: a measured line cut from the end to fit with a `…`
//! (D506, D810).

use crate::v13::core::text::{FontKey, Measurer, Run};

const ELLIPSIS: &str = "\u{2026}";

/// `fitRunWithEllipsis`: the longest head of `run` (whole code points, trimmed at the end)
/// plus `…` that fits in `room` after `rest`.
fn fit_run(run: &Run, rest: f64, room: f64, font: &FontKey, m: &Measurer) -> Run {
    let chars: Vec<char> = run.text.chars().collect();
    let text_of = |n: usize| {
        let head: String = chars[..n].iter().collect();
        let mut t = head
            .trim_end_matches(crate::v13::core::svg::style::is_js_space)
            .to_string();
        t.push_str(ELLIPSIS);
        t
    };
    let width_of = |n: usize| m.width(&text_of(n), font, run.style);
    let mut lo = 0;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if rest + width_of(mid) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    run.with_text(text_of(lo), width_of(lo))
}

/// `truncateLineWithEllipsis`: `runs` cut from the end until the rest and a `…` fit in `room`,
/// with their width. Where not even a `…` fits, `allow_empty` gives an empty line, else the
/// bare `…`.
pub(crate) fn truncate_line_with_ellipsis(
    runs: &[Run],
    room: f64,
    font: &FontKey,
    m: &Measurer,
    allow_empty: bool,
) -> (Vec<Run>, f64) {
    let mut out = runs.to_vec();
    let mut width = out.iter().fold(0.0, |s, r| s + r.width);
    while let Some(last) = out.pop() {
        let rest = width - last.width;
        let dots = m.width(ELLIPSIS, font, last.style);
        if !last.is_box() && rest + dots <= room {
            let run = fit_run(&last, rest, room, font, m);
            let w = rest + run.width;
            out.push(run);
            return (out, w);
        }
        width = rest;
    }
    let dots = m.width(ELLIPSIS, font, 0);
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN: not even a `…` fits.
    if allow_empty && !(dots <= room) {
        return (Vec::new(), 0.0);
    }
    (vec![Run::plain(ELLIPSIS.to_string(), 0, dots)], dots)
}
