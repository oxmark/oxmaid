//! Small SVG writing helpers.

use std::borrow::Cow;
use std::fmt::{self, Display, Formatter, Write};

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

/// Encodes a fragment identifier component without merging distinct IDs.
pub(crate) fn resource_id(s: &str) -> Cow<'_, str> {
    const ENCODED: &str = "_oxmaid_";
    if !s.starts_with(ENCODED)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
    {
        return Cow::Borrowed(s);
    }
    let mut encoded = String::from(ENCODED);
    for byte in s.bytes() {
        let _ = write!(encoded, "{byte:02x}");
    }
    Cow::Owned(encoded)
}

pub(crate) struct Decimal(pub f64);

impl Display for Decimal {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let v = self.0;
        // Exactly representable integers have the same decimal spelling.
        if v.abs() <= 9_007_199_254_740_992.0 && v.trunc() == v {
            Display::fmt(&(v as i64), f)
        } else {
            f.write_str(&shortest_ties_even(v))
        }
    }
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
    // Two candidates can both round-trip only at 16 or 17 digits.
    if digits < 16 {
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

#[cfg(test)]
mod tests {
    use super::{safe_css_value, Decimal};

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
