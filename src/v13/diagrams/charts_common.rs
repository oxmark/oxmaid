//! Small JavaScript semantics the chart ports (cynefin, wardley, venn, journey, timeline, gantt)
//! share: `Number(…)` of a config value, truthiness, `Math.min`/`Math.max` and `ToInt32`.
//! Ports `rawConfigNumber` and `configRanges` of `shared/src/config/readers.ts`.

use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::svg::style::js_trim;

/// JavaScript's `Number(text)` for a string.
pub(crate) fn string_number(text: &str) -> f64 {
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
    let radix = |p: &str, r: u32| -> f64 {
        if sign < 0.0 || p.is_empty() || !p.chars().all(|c| c.is_digit(r)) {
            return f64::NAN;
        }
        p.chars().fold(0.0, |acc, c| {
            acc * f64::from(r) + f64::from(c.to_digit(r).unwrap_or(0))
        })
    };
    if body.len() > 2 && body.as_bytes()[0] == b'0' && t.as_bytes()[0] != b'+' {
        match body.as_bytes()[1] {
            b'x' | b'X' => return radix(&body[2..], 16),
            b'o' | b'O' => return radix(&body[2..], 8),
            b'b' | b'B' => return radix(&body[2..], 2),
            _ => {}
        }
    }
    let ok = body
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
        && body
            .bytes()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == b'.');
    if !ok {
        return f64::NAN;
    }
    body.parse::<f64>().map_or(f64::NAN, |v| sign * v)
}

/// `rawConfigNumber`: a number, or a non-blank string read with `Number`; else NaN.
pub(crate) fn raw_config_number(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) if !js_trim(s).is_empty() => string_number(s),
        _ => f64::NAN,
    }
}

/// `configRanges(…)(key, fallback, {min, max})`: the section's value when finite and in range.
pub(crate) fn config_range(config: &Map, path: &str, fallback: f64, min: f64, max: f64) -> f64 {
    match config.at(path) {
        None | Some(Value::Null) => fallback,
        v => {
            let n = raw_config_number(v);
            if n.is_finite() && n >= min && n <= max {
                n
            } else {
                fallback
            }
        }
    }
}

/// JavaScript's `Boolean(v)`.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Num(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty(),
        _ => true,
    }
}

/// `Math.min` of two numbers (NaN spreads).
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        // -0 is below +0.
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else {
        a.min(b)
    }
}

/// `Math.max` of two numbers (NaN spreads).
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else {
        a.max(b)
    }
}

/// `esc` of `parser-kit/ast.ts` (and `idEscaper()`): `%>@#` as `%XX`.
pub(crate) fn esc_reserved(name: &str) -> String {
    if !name.contains(['%', '>', '@', '#']) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 6);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out
}

/// JavaScript's `\s` at byte `i` (a character boundary) of `text`.
pub(crate) fn space_at(text: &str, i: usize) -> bool {
    text[i..]
        .chars()
        .next()
        .is_some_and(crate::v13::core::svg::style::is_js_space)
}

/// The text a state lexer (`StateLexer` with `lexerText`) reads, as bytes at the source's
/// offsets: the directives after `from` blanked, `\r` read as `\n`, the `#` and `;` of each
/// `#name;` entity hidden (v12's placeholders), and a line break appended.
pub(crate) fn lexer_bytes(
    src: &str,
    from: usize,
    pre: &crate::v13::core::preprocess::Preprocessed,
    entities: bool,
) -> String {
    let mut b = src.as_bytes().to_vec();
    for d in &pre.directives {
        if d.range.start >= from {
            for x in &mut b[d.range.start..d.range.end.min(src.len())] {
                *x = b' ';
            }
        }
    }
    for x in &mut b {
        if *x == b'\r' {
            *x = b'\n';
        }
    }
    if entities {
        let mut i = from;
        while i < b.len() {
            if b[i] == b'#' {
                let mut j = i + 1;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                if j > i + 1 && j < b.len() && b[j] == b';' {
                    b[i] = 1;
                    b[j] = 2;
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
    }
    b.push(b'\n');
    String::from_utf8(b).unwrap_or_default()
}

/// `fontSizePx` of `core/text/font-size.ts`: a checked `font-size` in px, units and keywords
/// resolved against `base`.
pub(crate) fn font_size_px(value: Option<&Value>, base: f64) -> Option<f64> {
    let text = match value {
        // `String(n)` matches the pattern only without an exponent or sign.
        Some(Value::Num(n)) => {
            return (*n == 0.0 || (*n >= 1e-6 && *n < 1e21)).then_some(*n);
        }
        Some(Value::Str(s)) => js_trim(s).to_lowercase(),
        _ => return None,
    };
    match text.as_str() {
        "smaller" => return Some(base / 1.2),
        "larger" => return Some(base * 1.2),
        "xx-small" => return Some(9.0),
        "x-small" => return Some(10.0),
        "small" => return Some(13.0),
        "medium" => return Some(16.0),
        "large" => return Some(18.0),
        "x-large" => return Some(24.0),
        "xx-large" => return Some(32.0),
        _ => {}
    }
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j == f {
            return None;
        }
        i = j;
    } else if int == 0 {
        return None;
    }
    let unit = &text[i..];
    if !unit.bytes().all(|c| c.is_ascii_lowercase() || c == b'%') {
        return None;
    }
    let n: f64 = text[..i].parse().ok()?;
    let px = match unit {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "rem" => 16.0,
        "em" => return Some(n * base),
        "ex" | "ch" => return Some(n * 0.5 * base),
        "%" => return Some(n * 0.01 * base),
        _ => return None,
    };
    Some(n * px)
}

/// JavaScript `ToInt32`.
pub(crate) fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    v.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_javascript() {
        assert_eq!(string_number(" 12 "), 12.0);
        assert_eq!(string_number("0x10"), 16.0);
        assert_eq!(string_number("1e3"), 1000.0);
        assert_eq!(string_number(".5"), 0.5);
        assert!(string_number("12px").is_nan());
        assert_eq!(string_number("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(string_number(""), 0.0);
    }
}
