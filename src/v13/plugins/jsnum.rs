//! JavaScript's number conversions the plugins read attribute and config values with.

/// The JavaScript white space and line terminators `parseFloat` and `Number` skip.
fn js_space(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

/// The length of the longest prefix of `s` that is a `StrDecimalLiteral`.
fn decimal_prefix(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if s[i..].starts_with("Infinity") {
        return i + 8;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i > int_start;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > f || digits {
            digits = digits || j > f;
            i = j;
        }
    }
    if !digits {
        return 0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let e = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > e {
            i = j;
        }
    }
    i
}

fn decimal(t: &str) -> f64 {
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let v = if body == "Infinity" {
        f64::INFINITY
    } else {
        let body = body.strip_suffix('.').unwrap_or(body);
        let body = if body.starts_with('.') {
            format!("0{body}")
        } else {
            body.to_string()
        };
        body.parse::<f64>().unwrap_or(f64::NAN)
    };
    if neg {
        -v
    } else {
        v
    }
}

/// `parseFloat(s)`.
pub(crate) fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(js_space);
    let n = decimal_prefix(t);
    if n == 0 {
        return f64::NAN;
    }
    decimal(&t[..n])
}

/// `Number(s)` of a string.
pub(crate) fn string_to_number(s: &str) -> f64 {
    let t = s.trim_matches(js_space);
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = t.strip_prefix(prefix) {
            if digits.is_empty() {
                return f64::NAN;
            }
            let mut v = 0.0f64;
            for c in digits.chars() {
                match c.to_digit(radix) {
                    Some(d) => v = v * f64::from(radix) + f64::from(d),
                    None => return f64::NAN,
                }
            }
            return v;
        }
    }
    if decimal_prefix(t) == t.len() {
        decimal(t)
    } else {
        f64::NAN
    }
}

/// `ToInt32`.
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
    fn converts_as_javascript() {
        assert_eq!(parse_float(" 1.5px"), 1.5);
        assert!(parse_float("var(--_sw)").is_nan());
        assert_eq!(parse_float(".5"), 0.5);
        assert_eq!(parse_float("-Infinityx"), f64::NEG_INFINITY);
        assert_eq!(parse_float("3e"), 3.0);
        assert_eq!(string_to_number(" 42 "), 42.0);
        assert_eq!(string_to_number(""), 0.0);
        assert!(string_to_number("4px").is_nan());
        assert_eq!(string_to_number("0x10"), 16.0);
        assert_eq!(to_int32(4_294_967_297.0), 1);
        assert_eq!(to_int32(-1.5), -1);
    }
}
