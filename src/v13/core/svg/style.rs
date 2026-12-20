//! The style allow-list's value checks: `packages/core/src/svg/style.ts` (`checkColor`,
//! `checkCssColor`, `checkFontFamily`, `checkFilter`, `splitTopLevel`, `styleScope`,
//! `hash36`). The declarations allow-list (`checkStyle`) is ported with the diagrams that
//! read `style` statements.

use super::escape::has_invalid_xml;
use crate::v13::core::theme::color::parse_color;

/// JavaScript's `\s`.
#[inline]
pub(crate) fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `String.prototype.trim`.
pub(crate) fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn find_ci(hay: &str, needle: &str) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.len() > h.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// `RE_UNSAFE_STYLE`: `url\s*\(|expression\s*\(|javascript:|@import|image-set|\/\*|[<>{};\\]`.
pub(crate) fn unsafe_style(v: &str) -> bool {
    if v.contains(['<', '>', '{', '}', ';', '\\']) || v.contains("/*") {
        return true;
    }
    if find_ci(v, "javascript:").is_some()
        || find_ci(v, "@import").is_some()
        || find_ci(v, "image-set").is_some()
    {
        return true;
    }
    for word in ["url", "expression"] {
        let mut from = 0;
        while let Some(i) = find_ci(&v[from..], word) {
            let rest = v[from + i + word.len()..].trim_start_matches(is_js_space);
            if rest.starts_with('(') {
                return true;
            }
            from += i + 1;
            while !v.is_char_boundary(from) {
                from += 1;
            }
        }
    }
    false
}

/// `isSafeStyleValue`.
pub(crate) fn is_safe_style_value(v: &str) -> bool {
    !v.is_empty() && !unsafe_style(v) && !has_invalid_xml(v)
}

/// `declarationValue`: without `!important`, trimmed.
pub(crate) fn declaration_value(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut rest = v;
    while let Some(i) = find_ci(rest, "!important") {
        out.push_str(&rest[..i]);
        rest = &rest[i + 10..];
    }
    out.push_str(rest);
    js_trim(&out).to_string()
}

/// `RE_FAMILY`: `^[\p{L}\p{N}\s,'"_.-]{1,200}$` (counted in UTF-16 units).
pub(crate) fn font_family_value(v: &str) -> Option<&str> {
    let units: usize = v.chars().map(char::len_utf16).sum();
    let ok = (1..=200).contains(&units)
        && v.chars().all(|c| {
            c.is_alphabetic()
                || c.is_numeric()
                || is_js_space(c)
                || matches!(c, ',' | '\'' | '"' | '_' | '.' | '-')
        });
    ok.then_some(v)
}

/// `checkFontFamily`.
pub(crate) fn check_font_family(value: &str) -> Option<String> {
    let raw = declaration_value(value);
    if !is_safe_style_value(&raw) {
        return None;
    }
    font_family_value(&raw).map(str::to_string)
}

fn is_hex_color(v: &str) -> bool {
    let b = v.as_bytes();
    b.first() == Some(&b'#')
        && matches!(b.len() - 1, 3 | 4 | 6 | 8)
        && b[1..].iter().all(u8::is_ascii_hexdigit)
}

const COLOR_FUNCS: &[&str] = &[
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "light-dark",
    "var",
];

/// `RE_VAR_ARG`: `^\s*--(?:mermaid-|_)[\w-]`.
fn var_arg(rest: &str) -> bool {
    let r = rest.trim_start_matches(is_js_space);
    let Some(r) = r.strip_prefix("--") else {
        return false;
    };
    let r = if let Some(r) = r.strip_prefix("mermaid-") {
        r
    } else if let Some(r) = r.strip_prefix('_') {
        r
    } else {
        return false;
    };
    r.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `checkColor`: a colour that is safe to write. It takes any word.
pub(crate) fn check_color(value: &str) -> Option<&str> {
    let v = js_trim(value);
    if v.chars().map(char::len_utf16).sum::<usize>() > 200 || !is_safe_style_value(v) {
        return None;
    }
    let named = (3..=30).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphabetic());
    if is_hex_color(v) || named {
        return Some(v);
    }
    let chars_ok = v.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '_' | '#' | '.' | ',' | '%' | '(' | ')' | '+' | '-' | '/')
            || is_js_space(c)
    });
    if !chars_ok {
        return None;
    }
    let mut depth = 0;
    for (i, c) in v.char_indices() {
        if c == '(' {
            let head = v[..i].trim_end_matches(is_js_space);
            let start = head
                .rfind(|c: char| !(c.is_ascii_alphabetic() || c == '-'))
                .map_or(0, |p| p + 1);
            let name = head[start..].to_ascii_lowercase();
            if !COLOR_FUNCS.contains(&name.as_str()) {
                return None;
            }
            if name == "var" && !var_arg(&v[i + 1..]) {
                return None;
            }
            depth += 1;
            if depth > 8 {
                return None;
            }
        } else if c == ')' {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        }
    }
    (depth == 0).then_some(v)
}

const COLOR_KEYWORDS: &[&str] = &[
    "none",
    "currentcolor",
    "inherit",
    "initial",
    "unset",
    "revert",
    "revert-layer",
    "accentcolor",
    "accentcolortext",
    "activetext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "linktext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    "visitedtext",
    "activeborder",
    "activecaption",
    "appworkspace",
    "background",
    "buttonhighlight",
    "buttonshadow",
    "captiontext",
    "inactiveborder",
    "inactivecaption",
    "inactivecaptiontext",
    "infobackground",
    "infotext",
    "menu",
    "menutext",
    "scrollbar",
    "threeddarkshadow",
    "threedface",
    "threedhighlight",
    "threedlightshadow",
    "threedshadow",
    "window",
    "windowframe",
    "windowtext",
];

/// `RE_NUMBER`: `^(?:\d{1,10}(?:\.\d{1,10})?|\.\d{1,10})%?$`.
pub(crate) fn is_css_number(w: &str) -> bool {
    let w = w.strip_suffix('%').unwrap_or(w);
    plain_decimal(w, false).is_some_and(|n| n == w.len())
}

/// The length of `\d{1,10}(?:\.\d{1,10})?|\.\d{1,10}` at the start of `s` (with a sign when
/// `signed`), if it matches there.
fn plain_decimal(s: &str, signed: bool) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    if signed && matches!(b.first(), Some(b'+' | b'-')) {
        i = 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() && i - int_start < 10 {
        i += 1;
    }
    let int_len = i - int_start;
    if i < b.len() && b[i] == b'.' {
        let f0 = i + 1;
        let mut j = f0;
        while j < b.len() && b[j].is_ascii_digit() && j - f0 < 10 {
            j += 1;
        }
        if j > f0 {
            return Some(j);
        }
    }
    (int_len > 0).then_some(i)
}

/// `RE_CHANNEL`: a number, percentage, angle or `none`.
fn is_channel(p: &str) -> bool {
    if p.eq_ignore_ascii_case("none") {
        return true;
    }
    let Some(n) = plain_decimal(p, true) else {
        return false;
    };
    let unit = p[n..].to_ascii_lowercase();
    matches!(unit.as_str(), "" | "%" | "deg" | "rad" | "grad" | "turn")
}

/// `mixArg`.
fn mix_arg(arg: &str, pct: bool) -> bool {
    let words = split_top_level(arg, false).unwrap_or_default();
    let colours: Vec<&String> = words
        .iter()
        .filter(|w| !(pct && w.ends_with('%') && is_css_number(w)))
        .collect();
    colours.len() == 1 && words.len() < 3 && check_css_color(colours[0]).is_some()
}

fn strip_prefix_ci<'a>(s: &'a str, p: &str) -> Option<&'a str> {
    (s.len() >= p.len() && s.as_bytes()[..p.len()].eq_ignore_ascii_case(p.as_bytes()))
        .then(|| &s[p.len()..])
}

const CHANNEL_FUNCS: &[&str] = &[
    "rgba(", "rgb(", "hsla(", "hsl(", "hwb(", "lab(", "lch(", "oklab(", "oklch(",
];
const SPACES: &[&str] = &[
    "srgb-linear",
    "srgb",
    "display-p3",
    "a98-rgb",
    "prophoto-rgb",
    "rec2020",
    "xyz-d50",
    "xyz-d65",
    "xyz",
];

/// The channels of `RE_CHANNEL_FUNC`, if `v` is a channel function or `color()`.
fn channel_body(v: &str) -> Option<&str> {
    let body = v.strip_suffix(')')?;
    for f in CHANNEL_FUNCS {
        if let Some(rest) = strip_prefix_ci(body, f) {
            return (!rest.contains(['\n', '\r', '\u{2028}', '\u{2029}'])).then_some(rest);
        }
    }
    let rest = strip_prefix_ci(body, "color(")?;
    let rest = rest.trim_start_matches(is_js_space);
    for s in SPACES {
        if let Some(after) = strip_prefix_ci(rest, s) {
            let mut it = after.chars();
            if it.next().is_some_and(is_js_space) {
                return Some(it.as_str());
            }
        }
    }
    None
}

/// The two colours of `RE_TWO_COLOURS`, if `v` is `color-mix(in …,` or `light-dark(`.
fn two_colours(v: &str) -> Option<&str> {
    let body = v.strip_suffix(')')?;
    if let Some(rest) = strip_prefix_ci(body, "light-dark(") {
        return Some(rest);
    }
    let rest = strip_prefix_ci(body, "color-mix(")?;
    let rest = rest.trim_start_matches(is_js_space);
    let rest = strip_prefix_ci(rest, "in")?;
    let after = rest.trim_start_matches(is_js_space);
    if after.len() == rest.len() {
        return None;
    }
    let space_end = after
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(after.len());
    if space_end == 0 {
        return None;
    }
    let mut rest = &after[space_end..];
    // `(?:\s+[a-z]+\s+hue)?`
    let t = rest.trim_start_matches(is_js_space);
    if t.len() < rest.len() {
        let w = t
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(t.len());
        if w > 0 {
            let t2 = t[w..].trim_start_matches(is_js_space);
            if t2.len() < t[w..].len() {
                if let Some(t3) = strip_prefix_ci(t2, "hue") {
                    rest = t3;
                }
            }
        }
    }
    let rest = rest.trim_start_matches(is_js_space);
    rest.strip_prefix(',')
}

/// `argsKnown`.
fn args_known(v: &str) -> bool {
    if let Some(body) = channel_body(v) {
        let parts = split_channels(js_trim(body));
        return parts.len() > 2 && parts.len() < 5 && parts.iter().all(|p| is_channel(p));
    }
    if let Some(body) = two_colours(v) {
        let c = v.as_bytes()[0].eq_ignore_ascii_case(&b'c');
        return split_top_level(body, true)
            .is_some_and(|args| args.len() == 2 && args.iter().all(|a| mix_arg(a, c)));
    }
    strip_prefix_ci(v, "var(").is_some()
}

/// `text.split(/\s*[,/]\s*|\s+/)`.
fn split_channels(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if is_js_space(c) || c == ',' || c == '/' {
            // A separator: blanks, at most one `,` or `/` and blanks after it.
            let mut end = i + c.len_utf8();
            let mut seen = c == ',' || c == '/';
            while let Some(&(j, d)) = chars.peek() {
                if is_js_space(d) {
                    end = j + d.len_utf8();
                    chars.next();
                } else if (d == ',' || d == '/') && !seen {
                    seen = true;
                    end = j + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            out.push(&text[start..i]);
            start = end;
        }
    }
    out.push(&text[start..]);
    out
}

/// `checkCssColor`: a colour an author gives, as CSS knows it.
pub(crate) fn check_css_color(value: &str) -> Option<&str> {
    let v = check_color(value)?;
    let lower = v.to_ascii_lowercase();
    let is_func = {
        let open = v.find('(');
        open.is_some_and(|o| {
            let name = v[..o].trim_end_matches(is_js_space);
            !name.is_empty()
                && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
                && v.ends_with(')')
                && !v.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
        })
    };
    let known = COLOR_KEYWORDS.contains(&lower.as_str())
        || parse_color(v).is_some()
        || (is_func && args_known(v));
    known.then_some(v)
}

/// `splitTopLevel`: split on white space (`comma` false) or commas outside parentheses;
/// trimmed, empty parts dropped; `None` when the parentheses do not balance.
pub(crate) fn split_top_level(text: &str, comma: bool) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut part = String::new();
    let flush = |part: &mut String, out: &mut Vec<String>| {
        let t = js_trim(part);
        if !t.is_empty() {
            out.push(t.to_string());
        }
        part.clear();
    };
    for c in text.chars() {
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        }
        let sep = if comma { c == ',' } else { is_js_space(c) };
        if depth == 0 && sep {
            flush(&mut part, &mut out);
        } else {
            part.push(c);
        }
    }
    if depth != 0 {
        return None;
    }
    flush(&mut part, &mut out);
    Some(out)
}

/// `RE_SHADOW_LENGTH`: `^(-?)(\d{1,6}(?:\.\d{1,6})?|\.\d{1,6})(px|em|rem)?$`, as px.
fn shadow_px(word: &str) -> Option<(bool, f64)> {
    let (neg, w) = match word.strip_prefix('-') {
        Some(w) => (true, w),
        None => (false, word),
    };
    let b = w.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i;
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        let f0 = i + 1;
        let mut j = f0;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        frac = j - f0;
        if frac > 0 {
            i = j;
        }
    }
    if int > 6 || frac > 6 || (int == 0 && frac == 0) {
        return None;
    }
    let unit = w[i..].to_ascii_lowercase();
    let scale = match unit.as_str() {
        "" | "px" => 1.0,
        "em" | "rem" => 16.0,
        _ => return None,
    };
    let n: f64 = w[..i].parse().ok()?;
    Some((neg, n * scale))
}

fn check_shadow(f: &str) -> Option<String> {
    let body = strip_prefix_ci(f, "drop-shadow(")?.strip_suffix(')')?;
    let args = split_top_level(body, false)?;
    let mut lengths = 0;
    while lengths < args.len() && lengths < 3 {
        let Some((neg, px)) = shadow_px(&args[lengths]) else {
            break;
        };
        if (lengths == 2 && neg) || px > 100.0 {
            return None;
        }
        lengths += 1;
    }
    if lengths < 2 || args.len() > lengths + 1 {
        return None;
    }
    if let Some(colour) = args.get(lengths) {
        check_color(colour)?;
    }
    Some(format!("drop-shadow({})", args.join(" ")))
}

/// `checkFilter`: `none`, or one to four checked `drop-shadow()`s.
pub(crate) fn check_filter(value: &str) -> Option<String> {
    let v = js_trim(value);
    if v.chars().map(char::len_utf16).sum::<usize>() > 400 || !is_safe_style_value(v) {
        return None;
    }
    if v.eq_ignore_ascii_case("none") {
        return Some("none".into());
    }
    let fns = split_top_level(v, false)?;
    if fns.is_empty() || fns.len() > 4 {
        return None;
    }
    let mut out = Vec::with_capacity(fns.len());
    for f in &fns {
        out.push(check_shadow(f)?);
    }
    Some(out.join(" "))
}

/// `hash36`: FNV-1a (32-bit) over UTF-16 units, in base 36.
pub(crate) fn hash36(text: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for u in text.encode_utf16() {
        h ^= u32::from(u);
        h = h.wrapping_mul(0x0100_0193);
    }
    let mut digits = Vec::new();
    let mut n = h;
    loop {
        let d = (n % 36) as u8;
        digits.push(if d < 10 { b'0' + d } else { b'a' + d - 10 });
        n /= 36;
        if n == 0 {
            break;
        }
    }
    digits.reverse();
    String::from_utf8(digits).unwrap_or_default()
}

/// `styleScope`: the id itself when it is a style scope (`^[A-Za-z_][\w-]{0,63}$`), else
/// `p-<hash36>`.
pub(crate) fn style_scope(id: &str) -> String {
    let b = id.as_bytes();
    let ok = !b.is_empty()
        && b.len() <= 64
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b[1..]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-');
    if ok {
        id.to_string()
    } else {
        format!("p-{}", hash36(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_colours() {
        assert_eq!(check_color(" red "), Some("red"));
        assert_eq!(check_css_color("notacolour"), None);
        assert_eq!(check_css_color("#ff0000"), Some("#ff0000"));
        assert_eq!(
            check_css_color("rgb(1 2 3 / 50%)"),
            Some("rgb(1 2 3 / 50%)")
        );
        assert_eq!(
            check_css_color("color-mix(in srgb, red 20%, blue)"),
            Some("color-mix(in srgb, red 20%, blue)")
        );
        assert_eq!(check_css_color("url(x)"), None);
        assert_eq!(
            check_filter("drop-shadow(1px 2px 3px rgb(0 0 0 / 0.1))").as_deref(),
            Some("drop-shadow(1px 2px 3px rgb(0 0 0 / 0.1))")
        );
        assert_eq!(style_scope("d"), "d");
    }
}
