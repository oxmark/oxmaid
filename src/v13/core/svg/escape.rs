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

/// Bytes [`escape_into`] looks at: `&<>"`, C0 controls, DEL and 0xEF (the lead byte of
/// U+FFFE and U+FFFF).
const SPECIAL: [bool; 256] = {
    let mut t = [false; 256];
    let mut b = 0;
    while b < 0x20 {
        t[b] = true;
        b += 1;
    }
    t[b'&' as usize] = true;
    t[b'<' as usize] = true;
    t[b'>' as usize] = true;
    t[b'"' as usize] = true;
    t[0x7f] = true;
    t[0xef] = true;
    t
};

fn escape_into(out: &mut String, text: &str, attr: bool) {
    let bytes = text.as_bytes();
    let mut from = 0;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if !SPECIAL[b as usize] {
            i += 1;
            continue;
        }
        let (rep, len) = match b {
            b'&' => ("&amp;", 1),
            b'<' => ("&lt;", 1),
            b'>' => ("&gt;", 1),
            b'"' => ("&quot;", 1),
            b'\t' if attr => ("&#9;", 1),
            b'\n' if attr => ("&#10;", 1),
            b'\r' if attr => ("&#13;", 1),
            b'\t' | b'\n' | b'\r' => {
                i += 1;
                continue;
            }
            // U+FFFE and U+FFFF.
            0xef if matches!(bytes.get(i + 1..i + 3), Some([0xbf, 0xbe | 0xbf])) => ("", 3),
            0xef => {
                i += 1;
                continue;
            }
            // The other C0 controls and DEL.
            _ => ("", 1),
        };
        out.push_str(&text[from..i]);
        out.push_str(rep);
        i += len;
        from = i;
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

/// `x.floor()` without the library call x86-64 makes for it (no SSE4.1 by default).
#[inline]
fn floor(x: f64) -> f64 {
    if x.abs() < 4_503_599_627_370_496.0 && x != 0.0 {
        let t = x as i64 as f64;
        if t > x {
            t - 1.0
        } else {
            t
        }
    } else {
        // Integers, zeros, infinities and NaN.
        x.floor()
    }
}

/// `Math.round`: the nearest integer, a half rounded up (towards +∞).
#[inline]
pub(crate) fn js_round(x: f64) -> f64 {
    let f = floor(x);
    if x - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `num()`: a finite number to at most two decimals, without trailing zeros. A number that is
/// not finite, which Mermaid refuses to write, is written as JavaScript spells it.
pub(crate) fn num_into(out: &mut String, value: f64) {
    if (-2_147_483_648.0..=2_147_483_647.0).contains(&value) {
        let i = value as i32;
        if f64::from(i) == value {
            crate::ryu::push_i64(out, i64::from(i));
            return;
        }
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
        // `m` is an integer below 2^53: hundredths.
        let m = m as i64 as u64;
        let (q, r) = (m / 100, (m % 100) as u8);
        let mut buf = [0u8; 24];
        let mut at = buf.len();
        if r != 0 {
            if r % 10 != 0 {
                at -= 1;
                buf[at] = b'0' + r % 10;
            }
            at -= 2;
            buf[at] = b'.';
            buf[at + 1] = b'0' + r / 10;
        }
        let mut digits = [0u8; 20];
        let digits = crate::ryu::decimal_digits(q, &mut digits);
        at -= digits.len();
        buf[at..at + digits.len()].copy_from_slice(digits);
        if n < 0.0 {
            at -= 1;
            buf[at] = b'-';
        }
        crate::ryu::push_ascii(out, &buf[at..]);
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
    let mut buf = [0u8; 20];
    let digits = crate::ryu::decimal_digits(mantissa, &mut buf);
    let push = crate::ryu::push_ascii;
    let k = digits.len() as i32;
    // The decimal point sits after `n` digits.
    let n = k + exponent;
    if k <= n && n <= 21 {
        push(out, digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        push(out, &digits[..n as usize]);
        out.push('.');
        push(out, &digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        push(out, digits);
    } else {
        push(out, &digits[..1]);
        if k > 1 {
            out.push('.');
            push(out, &digits[1..]);
        }
        let e = n - 1;
        out.push_str(if e < 0 { "e-" } else { "e+" });
        crate::ryu::push_u64(out, u64::from(e.unsigned_abs()));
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
    if !may_be_fixed_tie(value, digits) {
        return s;
    }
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

/// Whether `value * 10^digits` can lie halfway between two integers: with `value = m * 2^e`
/// (`m` odd), twice it must be an integer, so `e + digits + 1 >= 0`, and `value` must not be
/// an integer (`e < 0`).
fn may_be_fixed_tie(value: f64, digits: usize) -> bool {
    let bits = value.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let frac = bits & ((1 << 52) - 1);
    let (m, e) = if exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1 << 52), exp - 1075)
    };
    if m == 0 {
        return false;
    }
    let e = e + i64::from(m.trailing_zeros());
    e < 0 && e + digits as i64 + 1 >= 0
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
