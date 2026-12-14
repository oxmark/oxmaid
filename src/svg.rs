//! Small SVG writing helpers.

use std::borrow::Cow;
use std::fmt::{self, Display, Formatter};

/// XML 1.0 characters permitted in SVG text and attribute values.
pub(crate) fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

/// Escapes text for an XML text node or attribute.
pub(crate) fn esc(s: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut start = 0;
    for (i, c) in s.char_indices() {
        let replacement = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ if is_xml_char(c) => continue,
            _ => "�",
        };
        if start == 0 {
            out.reserve(s.len() + replacement.len() - c.len_utf8());
        }
        out.push_str(&s[start..i]);
        out.push_str(replacement);
        start = i + c.len_utf8();
    }
    if start == 0 {
        Cow::Borrowed(s)
    } else {
        out.push_str(&s[start..]);
        Cow::Owned(out)
    }
}

pub(crate) struct Decimal(pub f64);

impl Display for Decimal {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let v = self.0;
        // Exactly representable integers have the same decimal spelling.
        if v.abs() <= 9_007_199_254_740_992.0 && v.trunc() == v {
            Display::fmt(&(v as i64), f)
        } else {
            with_shortest(v, |s| f.write_str(s))
        }
    }
}

/// Calls `k` with [`shortest_ties_even`]'s spelling of a finite, nonzero `v`
/// without allocating, unless `v` may be a tie (16 digits or more and a
/// short enough binary expansion, see [`may_be_tie`]), which almost never
/// happens.
pub(crate) fn with_shortest<R>(v: f64, k: impl FnOnce(&str) -> R) -> R {
    let mut buf = [0u8; 40];
    if !v.is_finite() || v == 0.0 {
        return k(&shortest_ties_even(v));
    }
    if let Some(p) = crate::ryu::write_plain(v, &mut buf) {
        if p.significant < 16 || !may_be_tie(v, p.decimals) {
            // Only ASCII was written.
            return k(std::str::from_utf8(&buf[..p.len]).unwrap_or_default());
        }
    }
    k(&shortest_ties_even(v))
}

/// The shortest round-trip spelling of `v`, as JavaScript's `String(v)`
/// picks it: when two spellings with as many digits are equally close to
/// `v` (`-159.912261962890625` → `…062` or `…063`), the even one. Rust's
/// shortest formatting rounds such ties up.
fn shortest_ties_even(v: f64) -> String {
    let s = v.to_string();
    let digits = s
        .bytes()
        .filter(u8::is_ascii_digit)
        .skip_while(|&b| b == b'0')
        .count();
    // Two candidates can both round-trip only at 16 or 17 digits, and only
    // when `v` lies exactly halfway between them.
    if digits < 16 || !may_be_tie(v, decimals(&s)) {
        return s;
    }
    let exact = format!("{:.*e}", digits - 1, v);
    let mantissa: Vec<u8> = exact
        .split('e')
        .next()
        .unwrap_or_default()
        .bytes()
        .filter(u8::is_ascii_digit)
        .collect();
    let mut next = mantissa.iter();
    let mut leading = true;
    let out: String = s
        .bytes()
        .map(|b| {
            if !b.is_ascii_digit() || (leading && b == b'0') {
                return char::from(b);
            }
            leading = false;
            char::from(*next.next().unwrap_or(&b))
        })
        .collect();
    if out != s && out.parse::<f64>() == Ok(v) {
        out
    } else {
        s
    }
}

/// The number of digits after the decimal point of a plain spelling.
pub(crate) fn decimals(s: &str) -> usize {
    s.find('.').map_or(0, |dot| s.len() - dot - 1)
}

/// Whether `v` can lie exactly halfway between two numbers with `decimals`
/// decimals, that is whether `v * 10^(decimals + 1)` is an integer. With
/// `v = m * 2^e` (`m` odd), that integer is `m * 5^(decimals + 1) *
/// 2^(e + decimals + 1)`, so it needs `e + decimals + 1 >= 0`. This is how
/// the exact (and slow) decimal expansion is skipped for almost every
/// number: a value with a full 53-bit mantissa never qualifies.
pub(crate) fn may_be_tie(v: f64, decimals: usize) -> bool {
    let bits = v.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i64;
    let fraction = bits & ((1 << 52) - 1);
    let (mantissa, exp) = if biased == 0 {
        (fraction, -1074)
    } else {
        (fraction | (1 << 52), biased - 1075)
    };
    if mantissa == 0 {
        return true;
    }
    let exp = exp + i64::from(mantissa.trailing_zeros());
    exp + decimals as i64 + 1 >= 0
}

/// Formats a number with at most two decimals and no trailing zeros.
pub(crate) fn num(v: f64) -> Decimal {
    Decimal((v * 100.0).round() / 100.0)
}

/// Keeps a CSS value only if it contains safe characters (no quotes, angle
/// brackets, `;` or backslashes) and no `url(` or `expression(`, which can
/// load content or run script.
pub(crate) fn safe_css_value(v: &str) -> Option<&str> {
    let v = v.trim();
    let lower = v.to_ascii_lowercase();
    let ok = !v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || " #.,%()-".contains(c))
        && !lower.contains("url")
        && !lower.contains("expression");
    ok.then_some(v)
}

/// `#f96` → `rgb(255, 153, 102)`, as the browser reports a computed color.
pub(crate) fn css_color(v: &str) -> String {
    let hex = v
        .trim()
        .strip_prefix('#')
        .filter(|h| h.chars().all(|c| c.is_ascii_hexdigit()));
    let digits: Option<Vec<u8>> = hex.and_then(|h| match h.len() {
        3 => h
            .chars()
            .map(|c| u8::from_str_radix(&format!("{c}{c}"), 16).ok())
            .collect(),
        6 => (0..3)
            .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok())
            .collect(),
        _ => None,
    });
    match digits {
        Some(d) => format!("rgb({}, {}, {})", d[0], d[1], d[2]),
        None => v.trim().to_string(),
    }
}

/// The single-precision value Chromium gives a length attribute (`x`, `y`,
/// `width`, `height`, `r`, `rx`, ...) written as `js(v)`.
///
/// Blink's `CSSParserFastPaths::ParseSimpleLength` reads such a plain
/// number without the full decimal machinery: the integer digits one by
/// one in double precision, then at most seven decimals as an integer,
/// scaled by `1e-7` rounded up (`kDiv1e7`) when there are seven or more
/// (the SIMD path), or divided by `10^n` otherwise. The double then rounds
/// to `float` for layout and `getBBox`.
pub(crate) fn css_length(v: f64) -> f32 {
    if !v.is_finite() || v.trunc() == v {
        return v as f32;
    }
    with_shortest(v, |s| fast_length(s.as_bytes()).unwrap_or(v as f32))
}

/// `ParsePositiveDouble` with a sign; `None` for spellings it leaves to the
/// (correctly rounded) slow path, such as exponents.
fn fast_length(s: &[u8]) -> Option<f32> {
    const DIV_1E7: f64 = 1.000_000_000_000_000_1e-7;
    let (negative, s) = match s.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, s),
    };
    let dot = s.iter().position(|&b| b == b'.').unwrap_or(s.len());
    let (int, frac) = (&s[..dot], s.get(dot + 1..).unwrap_or_default());
    if !int.iter().chain(frac).all(u8::is_ascii_digit) {
        return None;
    }
    let mut value = int.iter().fold(0.0, |v, &b| v * 10.0 + f64::from(b - b'0'));
    let kept = &frac[..frac.len().min(7)];
    let fraction = kept.iter().fold(0u32, |v, &b| v * 10 + u32::from(b - b'0'));
    if frac.len() >= 7 {
        value += f64::from(fraction) * DIV_1E7;
    } else if !kept.is_empty() {
        value += f64::from(fraction) / 10f64.powi(kept.len() as i32);
    }
    let value = value.clamp(-f64::from(f32::MAX), f64::from(f32::MAX));
    Some(if negative { -value } else { value } as f32)
}

#[cfg(test)]
mod tests {
    use super::{css_length, safe_css_value, Decimal};

    #[test]
    fn parses_length_attributes_like_chromium() {
        // Probed with `rect.width.baseVal.value` in Chromium 158: seven
        // decimals at most, scaled by 1e-7 rounded up.
        assert_eq!(css_length(463.199_996_948_242_2), 463.199_98_f32);
        assert_eq!(css_length(39.482_774_796_169_24), 39.482_773_f32);
        assert_eq!(css_length(1_527.785_583_496_093_8), 1_527.785_5_f32);
        assert_eq!(css_length(-415.199_996_948_242_2), -415.199_98_f32);
        assert_eq!(css_length(1.3), 1.3_f32);
        assert_eq!(css_length(12.0), 12.0_f32);
    }

    #[test]
    fn spells_ties_like_javascript() {
        // Halfway between two shortest spellings, JavaScript keeps the even one.
        assert_eq!(
            Decimal(587.415_588_378_906_3).to_string(),
            "587.4155883789062"
        );
        assert_eq!(
            Decimal(-587.415_588_378_906_3).to_string(),
            "-587.4155883789062"
        );
        assert_eq!(Decimal(0.1).to_string(), "0.1");
        assert_eq!(Decimal(77.28633880615234).to_string(), "77.28633880615234");
    }

    #[test]
    fn breaks_exact_ties_to_even_like_javascript() {
        assert_eq!(
            Decimal(202.586_090_087_890_62).to_string(),
            "202.58609008789062"
        );
        assert_eq!(
            Decimal(73.166_666_666_666_67).to_string(),
            "73.16666666666667"
        );
        assert_eq!(Decimal(0.1).to_string(), "0.1");
    }

    #[test]
    fn keeps_only_safe_css_values() {
        assert_eq!(safe_css_value(" #f9f "), Some("#f9f"));
        assert_eq!(safe_css_value("rgb(1, 2, 3)"), Some("rgb(1, 2, 3)"));
        assert_eq!(safe_css_value("5px 2px"), Some("5px 2px"));
        for v in [
            "",
            "red;x:y",
            "url(x)",
            "URL(x)",
            "expression(alert(1))",
            "eXpReSsIoN(alert(1))",
            "\\65 xpression(x)",
            "red\"",
            "</style>",
        ] {
            assert_eq!(safe_css_value(v), None, "{v}");
        }
    }
}
