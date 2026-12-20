//! Escaping and number formatting: `packages/core/src/svg/escape.ts`, and JavaScript's
//! `Number.prototype.toString` (`String(n)`), which Mermaid writes wherever it does not go
//! through `num()`.

/// Whether XML 1.0 cannot hold `c` (`RE_INVALID_XML`): C0 controls but tab, LF and CR, DEL,
/// U+FFFE and U+FFFF. A Rust string has no lone surrogate.
#[inline]
pub(crate) fn invalid_xml(c: char) -> bool {
    matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}' | '\u{fffe}' | '\u{ffff}')
}

/// Whether `text` holds a character XML 1.0 cannot hold.
pub(crate) fn has_invalid_xml(text: &str) -> bool {
    text.chars().any(invalid_xml)
}

fn escape_into(out: &mut String, text: &str, attr: bool) {
    let mut from = 0;
    for (i, c) in text.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\t' if attr => "&#9;",
            '\n' if attr => "&#10;",
            '\r' if attr => "&#13;",
            c if invalid_xml(c) => "",
            _ => continue,
        };
        out.push_str(&text[from..i]);
        out.push_str(rep);
        from = i + c.len_utf8();
    }
    out.push_str(&text[from..]);
}

/// `esc()`: `text` escaped for XML text, invalid characters dropped, appended to `out`.
pub(crate) fn esc_into(out: &mut String, text: &str) {
    escape_into(out, text, false);
}

/// `escAttr()`: `esc()` for a double-quoted attribute value, tab, LF and CR as references.
pub(crate) fn esc_attr_into(out: &mut String, text: &str) {
    escape_into(out, text, true);
}

/// `esc()` as a new string.
pub(crate) fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    esc_into(&mut out, text);
    out
}

/// `escAttr()` as a new string.
pub(crate) fn esc_attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    esc_attr_into(&mut out, text);
    out
}

/// `Math.round`: the nearest integer, a half rounded up (towards +∞).
#[inline]
pub(crate) fn js_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `num()`: a finite number to at most two decimals, without trailing zeros. A number that is
/// not finite, which Mermaid refuses to write, is written as JavaScript spells it.
pub(crate) fn num_into(out: &mut String, value: f64) {
    use std::fmt::Write;
    if value.fract() == 0.0 && value.abs() <= 2_147_483_647.0 && value >= -2_147_483_648.0 {
        let _ = write!(out, "{}", value as i32);
        return;
    }
    if !value.is_finite() {
        js_number_into(out, value);
        return;
    }
    let n = js_round(value * 100.0);
    if n == 0.0 {
        out.push('0');
        return;
    }
    let m = n.abs();
    if m < 1e11 {
        let q = (m / 100.0).floor();
        let r = (m - q * 100.0) as u32;
        if n < 0.0 {
            out.push('-');
        }
        let _ = write!(out, "{}", q as u64);
        if r != 0 {
            out.push('.');
            out.push(char::from(b'0' + (r / 10) as u8));
            if r % 10 != 0 {
                out.push(char::from(b'0' + (r % 10) as u8));
            }
        }
        return;
    }
    js_number_into(out, n / 100.0);
}

/// `num()` as a new string.
pub(crate) fn num(value: f64) -> String {
    let mut out = String::new();
    num_into(&mut out, value);
    out
}

/// `String(value)` for a JavaScript number.
pub(crate) fn js_number_into(out: &mut String, value: f64) {
    use std::fmt::Write;
    if value.is_nan() {
        out.push_str("NaN");
        return;
    }
    if value.is_infinite() {
        out.push_str(if value > 0.0 { "Infinity" } else { "-Infinity" });
        return;
    }
    if value == 0.0 {
        out.push('0');
        return;
    }
    if value < 0.0 {
        out.push('-');
    }
    let (mantissa, exponent) = crate::ryu::shortest(value);
    let digits = mantissa.to_string();
    let k = digits.len() as i32;
    // The decimal point sits after `n` digits.
    let n = k + exponent;
    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = n - 1;
        let _ = write!(out, "e{}{}", if e < 0 { '-' } else { '+' }, e.abs());
    }
}

/// `String(value)` as a new string.
pub(crate) fn js_number(value: f64) -> String {
    let mut out = String::new();
    js_number_into(&mut out, value);
    out
}

/// `value.toFixed(digits)` for `digits` up to 20 and `|value| < 1e21`, exact as V8's.
pub(crate) fn to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return js_number(value);
    }
    let value = if value == 0.0 { 0.0 } else { value };
    // Rust's `{:.N}` formats the exact binary value, rounding half to even on exact ties;
    // V8 rounds a tie up (away from zero). A tie is exact only when the value has at most
    // `digits + 1` decimals in binary, so check it exactly.
    let s = format!("{:.*}", digits, value);
    let longer = format!("{:.*}", digits + 30, value);
    let tail = &longer[longer.len() - 30..];
    if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
        // An exact tie: round away from zero.
        let base = &longer[..longer.len() - 30];
        let neg = base.starts_with('-');
        let mut bytes: Vec<u8> = base.trim_start_matches('-').bytes().collect();
        let mut i = bytes.len();
        loop {
            if i == 0 {
                bytes.insert(0, b'1');
                break;
            }
            i -= 1;
            match bytes[i] {
                b'.' => continue,
                b'9' => bytes[i] = b'0',
                b => {
                    bytes[i] = b + 1;
                    break;
                }
            }
        }
        let body = String::from_utf8(bytes).unwrap_or_default();
        let body = body.trim_end_matches('.').to_string();
        return if neg { format!("-{body}") } else { body };
    }
    if s.starts_with('-') && s[1..].bytes().all(|b| b == b'0' || b == b'.') {
        // V8 keeps the sign of a negative number that rounds to zero: (-0.4).toFixed(0) is "-0".
        return s;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers_as_mermaid() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(-0.0), "0");
        assert_eq!(num(172.2149), "172.21");
        assert_eq!(num(0.005), "0.01");
        assert_eq!(num(-0.005), "0");
        assert_eq!(num(1.10), "1.1");
        assert_eq!(js_number(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(js_number(1e21), "1e+21");
        assert_eq!(js_number(1.5e-7), "1.5e-7");
        assert_eq!(js_number(123456.0), "123456");
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(esc_attr("a\"b\n<"), "a&quot;b&#10;&lt;");
        assert_eq!(esc("x\u{1}y"), "xy");
    }
}

/// `Math.min(a, b)`: NaN spreads, and -0 is below 0.
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            a
        } else {
            b
        }
    } else if a < b {
        a
    } else {
        b
    }
}

/// `Math.max(a, b)`: NaN spreads, and 0 is above -0.
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() {
            b
        } else {
            a
        }
    } else if a > b {
        a
    } else {
        b
    }
}
