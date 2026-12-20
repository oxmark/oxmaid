//! Small helpers the chart diagrams (packet, quadrant, radar, sankey, treemap, xychart) share:
//! JavaScript's `Number(string)`, `rawConfigNumber` of `shared/src/config/readers.ts`, and
//! `truncateLineWithEllipsis` of `shared/src/text/ellipsis.ts`.

use std::cmp::Ordering;

use crate::v13::core::config::value::Value;
use crate::v13::core::config::{ConfigExt, Map};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::text::entities::entity_at;
use crate::v13::core::text::{layout_label, FontKey, LabelOptions, Measurer, Run};

/// JavaScript's `Number(text)` for a string.
pub(crate) fn js_number_of(text: &str) -> f64 {
    let t = js_trim(text);
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if body.len() > 2 && body.as_bytes()[0] == b'0' && sign > 0.0 && t.as_bytes()[0] != b'+' {
        let radix = match body.as_bytes()[1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            let mut v = 0.0f64;
            for c in body[2..].chars() {
                match c.to_digit(radix) {
                    Some(d) => v = v * f64::from(radix) + f64::from(d),
                    None => return f64::NAN,
                }
            }
            return v;
        }
    }
    // StrDecimalLiteral: digits, an optional fraction, an optional exponent.
    let b = body.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    let int = digits(&mut i);
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        frac = digits(&mut i);
    }
    if int + frac == 0 {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return f64::NAN;
        }
    }
    if i != b.len() {
        return f64::NAN;
    }
    sign * body.parse::<f64>().unwrap_or(f64::NAN)
}

/// `rawConfigNumber`: a number, or a non-blank string as `Number()` reads it; else NaN.
pub(crate) fn raw_config_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) if !js_trim(s).is_empty() => js_number_of(s),
        _ => f64::NAN,
    }
}

/// `configRanges(...)(key, fallback, range)`: the number at `path` (a number or a numeric
/// string), finite and in `[min, max]`; else `fallback`.
pub(crate) fn config_range(config: &Map, path: &str, fallback: f64, min: f64, max: f64) -> f64 {
    let Some(v) = config.at(path) else {
        return fallback;
    };
    let n = raw_config_number(Some(v));
    if n.is_finite() && n >= min && n <= max {
        n
    } else {
        fallback
    }
}

const ELLIPSIS: &str = "…";

/// A run of `…` in style 0, as `truncateLineWithEllipsis` makes it.
fn ellipsis_run(font: &FontKey, measurer: &Measurer) -> Run {
    let label = layout_label(
        ELLIPSIS,
        font,
        f64::INFINITY,
        measurer,
        LabelOptions::default(),
    );
    let mut run = label.lines[0][0].clone();
    run.width = measurer.width(ELLIPSIS, font, 0);
    run
}

/// `fitRunWithEllipsis`.
fn fit_run(run: &Run, rest: f64, room: f64, font: &FontKey, measurer: &Measurer) -> Run {
    let chars: Vec<char> = run.text.chars().collect();
    let text_of = |n: usize| -> String {
        let head: String = chars[..n].iter().collect();
        let mut s = head
            .trim_end_matches(crate::v13::core::svg::style::is_js_space)
            .to_string();
        s.push_str(ELLIPSIS);
        s
    };
    let width_of = |n: usize| measurer.width(&text_of(n), font, run.style);
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if rest + width_of(mid) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out = run.clone();
    out.text = text_of(lo);
    out.width = width_of(lo);
    out
}

/// `truncateLineWithEllipsis`: cuts `runs` from the end until they and a trailing `…` fit in
/// `room`. Returns the runs and their width.
pub(crate) fn truncate_line_with_ellipsis(
    runs: &[Run],
    room: f64,
    font: &FontKey,
    measurer: &Measurer,
    allow_empty: bool,
) -> (Vec<Run>, f64) {
    let mut out: Vec<Run> = runs.to_vec();
    let mut width = out.iter().fold(0.0, |s, r| s + r.width);
    while let Some(last) = out.pop() {
        let rest = width - last.width;
        let dots = measurer.width(ELLIPSIS, font, last.style);
        if rest + dots <= room {
            let run = fit_run(&last, rest, room, font, measurer);
            let w = rest + run.width;
            out.push(run);
            return (out, w);
        }
        width = rest;
    }
    let dots = measurer.width(ELLIPSIS, font, 0);
    if allow_empty && (dots > room || dots.is_nan() || room.is_nan()) {
        return (Vec::new(), 0.0);
    }
    (vec![ellipsis_run(font, measurer)], dots)
}

/// `formatChecked('points', list)`: `x,y` pairs joined by spaces, each number through `num`.
pub(crate) fn points_value(pairs: impl Iterator<Item = (f64, f64)>) -> String {
    let mut out = String::new();
    for (i, (x, y)) in pairs.enumerate() {
        if i > 0 {
            out.push(' ');
        }
        crate::v13::core::svg::escape::num_into(&mut out, x);
        out.push(',');
        crate::v13::core::svg::escape::num_into(&mut out, y);
    }
    out
}

/// A stable merge sort, as V8's `Array.prototype.sort` (TimSort) orders: unlike
/// `slice::sort_by`, it accepts a comparator that is not a total order (NaN) without panicking.
pub(crate) fn stable_sort_by<T: Copy>(v: &mut [T], cmp: &mut impl FnMut(&T, &T) -> Ordering) {
    if v.len() < 2 {
        return;
    }
    if v.len() <= 16 {
        for i in 1..v.len() {
            let mut j = i;
            while j > 0 && cmp(&v[j], &v[j - 1]) == Ordering::Less {
                v.swap(j, j - 1);
                j -= 1;
            }
        }
        return;
    }
    let mid = v.len() / 2;
    stable_sort_by(&mut v[..mid], cmp);
    stable_sort_by(&mut v[mid..], cmp);
    let left: Vec<T> = v[..mid].to_vec();
    let (mut i, mut j, mut k) = (0, mid, 0);
    while i < left.len() && j < v.len() {
        if cmp(&v[j], &left[i]) == Ordering::Less {
            v[k] = v[j];
            j += 1;
        } else {
            v[k] = left[i];
            i += 1;
        }
        k += 1;
    }
    while i < left.len() {
        v[k] = left[i];
        i += 1;
        k += 1;
    }
}

/// A JavaScript comparator's result as an ordering: NaN and 0 are equal.
pub(crate) fn js_order(d: f64) -> Ordering {
    if d < 0.0 {
        Ordering::Less
    } else if d > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// `Math.min` (a NaN spreads).
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.max` (a NaN spreads).
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `commentAt`: the offset of the comment text when the line from `ls` is a `%%` comment.
fn comment_at(
    src: &[u8],
    ls: usize,
    directive_at: &dyn Fn(usize) -> Option<usize>,
) -> Option<usize> {
    let past = |mut i: usize| {
        while let Some(e) = directive_at(i) {
            i = e;
        }
        i
    };
    let mut q = past(ls);
    while q < src.len() && (src[q] as char).is_ascii_whitespace() {
        q = past(q + 1);
    }
    if src.get(q) != Some(&b'%') {
        return None;
    }
    let second = past(q + 1);
    if src.get(second) != Some(&b'%') {
        return None;
    }
    let third = past(second + 1);
    (third < src.len() && !matches!(src[third], b'{' | b'\n' | b'\r')).then_some(third)
}

/// The spans v12 removed before lexing the body: its directives and its `%%` comment lines (each
/// with its line break), sorted by start. Ports the holes of the parser kit's `sourceView`.
pub(crate) fn v12_holes(src: &str, pre: &Preprocessed) -> Vec<(usize, usize)> {
    let from = pre.body_start;
    let dirs: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .filter(|&(_, e)| e > from)
        .collect();
    v12_holes_with(src, from, dirs)
}

/// [`v12_holes`] over the given directive spans (sorted, each ending after `from`).
pub(crate) fn v12_holes_with(
    src: &str,
    from: usize,
    dirs: Vec<(usize, usize)>,
) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let directive_at = |i: usize| {
        dirs.binary_search_by_key(&i, |d| d.0)
            .ok()
            .map(|k| dirs[k].1)
    };
    let mut holes: Vec<(usize, usize)> = dirs.clone();
    if src[from..].contains("%%") {
        let mut ls = from;
        while ls < b.len() {
            if let Some(third) = comment_at(b, ls, &directive_at) {
                let mut e = third;
                while e < b.len() && b[e] != b'\n' && b[e] != b'\r' {
                    e += 1;
                }
                if b.get(e) == Some(&b'\r') {
                    e += 1;
                }
                if b.get(e) == Some(&b'\n') {
                    e += 1;
                }
                holes.push((ls, e));
                ls = e.max(ls + 1);
                continue;
            }
            let mut e = ls;
            while e < b.len() && b[e] != b'\n' && b[e] != b'\r' {
                e += 1;
            }
            if e >= b.len() {
                break;
            }
            ls = if b[e] == b'\r' && b.get(e + 1) == Some(&b'\n') {
                e + 2
            } else {
                e + 1
            };
        }
    }
    holes.sort_unstable();
    holes
}

const PLACEHOLDER_OPEN: &str = "\u{fb02}\u{b0}";
const PLACEHOLDER_DIGITS: &str = "\u{fb02}\u{b0}\u{b0}";
const PLACEHOLDER_CLOSE: &str = "\u{b6}\u{df}";

/// `v12Text`: the body as v12's lexer saw it, with its appended `\n`, and the source offset of
/// each character.
pub(crate) fn v12_text(
    src: &str,
    from: usize,
    holes: &[(usize, usize)],
) -> (Vec<char>, Vec<usize>) {
    let from = from.min(src.len());
    let mut chars = Vec::with_capacity(src.len() - from + 1);
    let mut at = Vec::with_capacity(src.len() - from + 1);
    let mut h = 0;
    let mut it = src[from..]
        .char_indices()
        .map(|(i, c)| (i + from, c))
        .peekable();
    let mut started = false;
    while let Some((q, c)) = it.next() {
        while h < holes.len() && holes[h].1 <= q {
            h += 1;
        }
        if h < holes.len() && holes[h].0 <= q {
            continue;
        }
        let c = if c == '\r' {
            if it.peek().is_some_and(|&(j, d)| d == '\n' && j == q + 1) {
                it.next();
            }
            '\n'
        } else {
            c
        };
        if !started {
            if is_js_space(c) {
                continue;
            }
            started = true;
        }
        chars.push(c);
        at.push(q);
    }
    // `encodeEntities`: `#name;` and `#123;` as v12's placeholders.
    if chars.contains(&'#') {
        let (mut out, mut out_at) = (Vec::with_capacity(chars.len() + 8), Vec::new());
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '#' {
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                if j > i + 1 && chars.get(j) == Some(&';') {
                    let digits = chars[i + 1..j].iter().all(char::is_ascii_digit);
                    let open = if digits {
                        PLACEHOLDER_DIGITS
                    } else {
                        PLACEHOLDER_OPEN
                    };
                    for c in open.chars() {
                        out.push(c);
                        out_at.push(at[i]);
                    }
                    out.extend_from_slice(&chars[i + 1..j]);
                    out_at.extend_from_slice(&at[i + 1..j]);
                    for c in PLACEHOLDER_CLOSE.chars() {
                        out.push(c);
                        out_at.push(at[j]);
                    }
                    i = j + 1;
                    continue;
                }
            }
            out.push(chars[i]);
            out_at.push(at[i]);
            i += 1;
        }
        chars = out;
        at = out_at;
    }
    chars.push('\n');
    at.push(src.len());
    (chars, at)
}

/// `decodePlaceholders`.
pub(crate) fn decode_placeholders(text: &str) -> String {
    if !text.contains('\u{fb02}') && !text.contains(PLACEHOLDER_CLOSE) {
        return text.to_string();
    }
    // `ﬂ°(?!°)(\w+)¶ß` whose name no entity has: `#name;`.
    let mut first = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(PLACEHOLDER_OPEN) {
        first.push_str(&rest[..i]);
        let after = &rest[i + PLACEHOLDER_OPEN.len()..];
        let name_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if !after.starts_with('\u{b0}')
            && name_len > 0
            && after[name_len..].starts_with(PLACEHOLDER_CLOSE)
        {
            let name = &after[..name_len];
            if entity_at(&format!("&{name};"), 0, false).is_some() {
                first.push_str(&rest[i..i + PLACEHOLDER_OPEN.len() + name_len]);
                first.push_str(PLACEHOLDER_CLOSE);
            } else {
                first.push('#');
                first.push_str(name);
                first.push(';');
            }
            rest = &after[name_len + PLACEHOLDER_CLOSE.len()..];
            continue;
        }
        first.push_str(PLACEHOLDER_OPEN);
        rest = after;
    }
    first.push_str(rest);
    first
        .replace(PLACEHOLDER_DIGITS, "&#")
        .replace(PLACEHOLDER_OPEN, "&")
        .replace(PLACEHOLDER_CLOSE, ";")
}

#[cfg(test)]
mod tests {
    use super::js_number_of;

    #[test]
    fn numbers() {
        assert_eq!(js_number_of(" 8 "), 8.0);
        assert_eq!(js_number_of("0x10"), 16.0);
        assert_eq!(js_number_of("-1.5e2"), -150.0);
        assert_eq!(js_number_of(".5"), 0.5);
        assert_eq!(js_number_of("5."), 5.0);
        assert!(js_number_of("inf").is_nan());
        assert!(js_number_of("1_0").is_nan());
        assert_eq!(js_number_of("-Infinity"), f64::NEG_INFINITY);
    }
}
