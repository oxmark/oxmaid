//! Link and image URL checks: `packages/core/src/svg/url.ts` and `url-policy.ts` (R-SEC-4,
//! R-SEC-6, D48, D62, D854). Control characters, entity codes and escapes that could hide a
//! scheme are stripped until nothing changes (a port of @braintree/sanitize-url as Mermaid
//! reimplements it); the scheme must then be on an allow-list in both the raw and the
//! percent-decoded form, and network paths (`//host`, `\\host`) are refused.
//!
//! Warnings are not reported (`ctx.warn` is not ported): a refused URL is `None`.

use super::style::js_trim;

/// `SecurityLevel` (D854).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SecurityLevel {
    Loose,
    #[default]
    Strict,
    Stricter,
}

impl SecurityLevel {
    /// `resolveSecurityLevel`: `loose` and `stricter` as themselves, anything else `strict`.
    pub(crate) fn resolve(value: Option<&str>) -> SecurityLevel {
        match value {
            Some("loose") => SecurityLevel::Loose,
            Some("stricter") => SecurityLevel::Stricter,
            _ => SecurityLevel::Strict,
        }
    }
}

/// `DEFAULT_SCHEMES`.
pub(crate) const DEFAULT_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// `LINK_TARGETS`: the v12 link targets that are kept.
pub(crate) const LINK_TARGETS: [&str; 4] = ["_self", "_blank", "_parent", "_top"];

/// `decodePercent`: `decodeURIComponent`, or `uri` itself where that throws.
pub(crate) fn decode_percent(uri: &str) -> String {
    decode_uri_component(uri).unwrap_or_else(|| uri.to_string())
}

fn hex_at(b: &[u8], i: usize) -> Option<u8> {
    let h = |c: u8| (c as char).to_digit(16);
    if b.get(i) != Some(&b'%') {
        return None;
    }
    let hi = h(*b.get(i + 1)?)?;
    let lo = h(*b.get(i + 2)?)?;
    Some((hi * 16 + lo) as u8)
}

/// `decodeURIComponent`: `None` for a malformed escape or UTF-8 sequence (`URIError`).
fn decode_uri_component(s: &str) -> Option<String> {
    if !s.contains('%') {
        return Some(s.to_string());
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            let c = s[i..].chars().next()?;
            out.push(c);
            i += c.len_utf8();
            continue;
        }
        let first = hex_at(b, i)?;
        i += 3;
        if first < 0x80 {
            out.push(first as char);
            continue;
        }
        let n = match first {
            0xc0..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf7 => 4,
            _ => return None,
        };
        let mut bytes = vec![first];
        for _ in 1..n {
            let c = hex_at(b, i)?;
            if c & 0xc0 != 0x80 {
                return None;
            }
            bytes.push(c);
            i += 3;
        }
        out.push_str(std::str::from_utf8(&bytes).ok()?);
    }
    Some(out)
}

/// `RE_CTRL`: C0/C1 controls, spaces that render as nothing, the BOM and non-characters (lone
/// surrogates cannot occur in a Rust string).
fn is_ctrl(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2000}'..='\u{200d}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}')
}

fn strip_ctrl(s: &str) -> String {
    s.chars().filter(|&c| !is_ctrl(c)).collect()
}

/// `NAMED`: the named references that could hide a scheme or a path.
fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "colon" => ":",
        "Tab" => "\t",
        "NewLine" => "\n",
        "sol" => "/",
        "bsol" => "\\",
        "period" => ".",
        "num" => "#",
        "quest" => "?",
        "percnt" => "%",
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    })
}

/// The UTF-16 code units of `codePoint(n)`: nothing outside 1..=0x10FFFF.
fn code_units(n: u64, out: &mut Vec<u16>) {
    if n == 0 || n > 0x10ffff {
        return;
    }
    let n = n as u32;
    if n >= 0x10000 {
        let m = n - 0x10000;
        out.push(0xd800 + (m >> 10) as u16);
        out.push(0xdc00 + (m & 0x3ff) as u16);
    } else {
        out.push(n as u16);
    }
}

/// The ASCII byte of unit `i`, if it is one.
fn ascii(u: &[u16], i: usize) -> Option<u8> {
    u.get(i).filter(|&&c| c < 0x80).map(|&c| c as u8)
}

fn count(u: &[u16], from: usize, f: impl Fn(u8) -> bool) -> usize {
    (from..u.len())
        .take_while(|&i| ascii(u, i).is_some_and(&f))
        .count()
}

fn ascii_text(u: &[u16]) -> String {
    u.iter().map(|&c| c as u8 as char).collect()
}

/// `RE_NUMERIC_ENTITY` replaced.
fn numeric_entities(u: &[u16]) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::with_capacity(u.len());
    let mut i = 0;
    while i < u.len() {
        if ascii(u, i) == Some(b'&') && ascii(u, i + 1) == Some(b'#') {
            let hex = matches!(ascii(u, i + 2), Some(b'x' | b'X'));
            let from = if hex { i + 3 } else { i + 2 };
            let n = if hex {
                count(u, from, |c| c.is_ascii_hexdigit()).min(8)
            } else {
                count(u, from, |c| c.is_ascii_digit()).min(10)
            };
            if n > 0 {
                let text = ascii_text(&u[from..from + n]);
                let v = if hex {
                    u64::from_str_radix(&text, 16).unwrap_or(0)
                } else {
                    text.parse::<u64>().unwrap_or(0)
                };
                code_units(v, &mut out);
                i = from + n;
                if ascii(u, i) == Some(b';') {
                    i += 1;
                }
                continue;
            }
        }
        out.push(u[i]);
        i += 1;
    }
    out
}

/// `RE_NAMED_ENTITY` replaced (`named`), or `RE_MERMAID_ENTITY` (`mermaid`: `#colon;`,
/// `#58;`).
fn named_entities(u: &[u16], mermaid: bool) -> Vec<u16> {
    let lead = if mermaid { b'#' } else { b'&' };
    let mut out: Vec<u16> = Vec::with_capacity(u.len());
    let mut i = 0;
    while i < u.len() {
        if ascii(u, i) == Some(lead) {
            let l = count(u, i + 1, |c| c.is_ascii_alphabetic());
            if (2..=8).contains(&l) && ascii(u, i + 1 + l) == Some(b';') {
                match named(&ascii_text(&u[i + 1..i + 1 + l])) {
                    Some(t) => out.extend(t.encode_utf16()),
                    None => out.extend_from_slice(&u[i..i + l + 2]),
                }
                i += l + 2;
                continue;
            }
            if mermaid {
                let d = count(u, i + 1, |c| c.is_ascii_digit());
                if (1..=10).contains(&d) && ascii(u, i + 1 + d) == Some(b';') {
                    code_units(
                        ascii_text(&u[i + 1..i + 1 + d]).parse().unwrap_or(0),
                        &mut out,
                    );
                    i += d + 2;
                    continue;
                }
            }
        }
        out.push(u[i]);
        i += 1;
    }
    out
}

/// `RE_WS_ESCAPE` removed: `\n`, `\t`, `\r` written as backslash escapes, raw or
/// percent-encoded.
fn strip_ws_escapes(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut last = 0;
    while i < b.len() {
        let lead = if b[i] == b'\\' {
            1
        } else if b[i] == b'%'
            && b.get(i + 1) == Some(&b'5')
            && matches!(b.get(i + 2), Some(b'c' | b'C'))
        {
            3
        } else {
            0
        };
        if lead > 0 {
            let j = i + lead;
            let tail = if matches!(b.get(j), Some(b'n' | b'r' | b't')) {
                1
            } else if b.get(j) == Some(&b'%')
                && matches!(
                    (b.get(j + 1), b.get(j + 2)),
                    (Some(b'6'), Some(b'e' | b'E')) | (Some(b'7'), Some(b'2' | b'4'))
                )
            {
                3
            } else {
                0
            };
            if tail > 0 {
                out.push_str(&s[last..i]);
                i = j + tail;
                last = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&s[last..]);
    out
}

/// `decodeOnce`. The replacements run on UTF-16 units, as a reference may make half of a
/// surrogate pair; `RE_CTRL` then drops the lone halves with the controls.
fn decode_once(text: &str, mermaid: bool) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut u = named_entities(&numeric_entities(&units), false);
    if mermaid {
        u = named_entities(&u, true);
    }
    let s: String = char::decode_utf16(u.iter().copied())
        .filter_map(Result::ok)
        .collect();
    strip_ws_escapes(&strip_ctrl(&s))
}

/// `unwrap`: strips what could hide a scheme until nothing changes; `None` for a URL wrapped
/// more than 32 times.
fn unwrap(url: &str, deep: bool) -> Option<String> {
    let start = if deep {
        decode_percent(url)
    } else {
        url.to_string()
    };
    let mut out = js_trim(&strip_ctrl(&start)).to_string();
    for _ in 0..32 {
        let mut next = js_trim(&decode_once(&out, deep)).to_string();
        if deep {
            next = decode_percent(&next);
        }
        if next == out {
            return Some(out);
        }
        out = next;
    }
    None
}

/// `RE_FORBIDDEN_SCHEME`.
fn forbidden(s: &str) -> bool {
    ["javascript", "vbscript", "data", "file"]
        .iter()
        .any(|f| s.eq_ignore_ascii_case(f))
}

/// `RE_SCHEME`: the scheme before the first `:`, when the URL starts with one.
fn scheme_of(url: &str) -> Option<&str> {
    let b = url.as_bytes();
    if !b.first()?.is_ascii_alphabetic() {
        return None;
    }
    let n = b
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'.' | b'-'))
        .count();
    (b.get(n) == Some(&b':')).then(|| &url[..n])
}

fn allowed(url: &str, schemes: &[String]) -> bool {
    let b = url.as_bytes();
    let network = b.len() >= 2 && matches!(b[0], b'\\' | b'/') && matches!(b[1], b'\\' | b'/');
    if network || url.contains(['<', '>']) {
        return false;
    }
    match scheme_of(url) {
        None => true,
        Some(s) => {
            let s = s.to_ascii_lowercase();
            !forbidden(&s) && schemes.contains(&s)
        }
    }
}

/// `checkUrl`: the URL to write, with control characters and entity codes removed (percent
/// escapes kept), or `None` when it is refused.
pub(crate) fn check_url(
    url: &str,
    level: SecurityLevel,
    link_schemes: Option<&[String]>,
) -> Option<String> {
    let schemes: Vec<String> = if level == SecurityLevel::Stricter {
        Vec::new()
    } else {
        match link_schemes {
            Some(l) => l.iter().filter(|s| !forbidden(s)).cloned().collect(),
            None => DEFAULT_SCHEMES.iter().map(|s| s.to_string()).collect(),
        }
    };
    let kept = unwrap(url, false)?;
    let decoded = unwrap(url, true)?;
    (!kept.is_empty() && allowed(&kept, &schemes) && allowed(&decoded, &schemes)).then_some(kept)
}

/// `isImageDataUrl`: a data URL of an allowed raster image type.
pub(crate) fn is_image_data_url(url: &str) -> bool {
    let b = url.as_bytes();
    let head = b"data:image/";
    if b.len() < head.len() || !b[..head.len()].eq_ignore_ascii_case(head) {
        return false;
    }
    let rest = &url[head.len()..];
    let Some(kind) = ["png", "jpeg", "gif", "webp"].iter().find(|k| {
        rest.len() >= k.len() && rest.as_bytes()[..k.len()].eq_ignore_ascii_case(k.as_bytes())
    }) else {
        return false;
    };
    let mut rest = &rest[kind.len()..];
    let b64 = ";base64";
    if rest.len() >= b64.len() && rest.as_bytes()[..b64.len()].eq_ignore_ascii_case(b64.as_bytes())
    {
        rest = &rest[b64.len()..];
    }
    rest.starts_with(',') && !url.contains(['<', '>'])
}

/// `checkImageUrl`: relative, `http`/`https` (not under `stricter`), or a raster data URL.
pub(crate) fn check_image_url(url: &str, level: SecurityLevel) -> Option<String> {
    let schemes: Vec<String> = if level == SecurityLevel::Stricter {
        Vec::new()
    } else {
        vec!["http".into(), "https".into()]
    };
    let kept = unwrap(url, false)?;
    let decoded = unwrap(url, true)?;
    if kept.is_empty() {
        return None;
    }
    if is_image_data_url(&kept) && is_image_data_url(&decoded) {
        return Some(kept);
    }
    (allowed(&kept, &schemes) && allowed(&decoded, &schemes)).then_some(kept)
}

/// `checkLinkTarget`: a v12 link target, or `None` (also for one that is dropped).
pub(crate) fn check_link_target(target: Option<&str>) -> Option<&'static str> {
    let t = target?;
    LINK_TARGETS.iter().find(|k| **k == t).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_urls() {
        let s = SecurityLevel::Strict;
        assert_eq!(
            check_url("https://x.org", s, None).as_deref(),
            Some("https://x.org")
        );
        assert_eq!(check_url("javascript:alert(1)", s, None), None);
        assert_eq!(check_url("java&#x09;script:alert(1)", s, None), None);
        assert_eq!(check_url("#colon;", s, None).as_deref(), Some("#colon;"));
        assert_eq!(check_url("//evil", s, None), None);
        assert_eq!(check_url("a%2", s, None).as_deref(), Some("a%2"));
        assert_eq!(
            check_url("https://x.org", SecurityLevel::Stricter, None),
            None
        );
        assert_eq!(
            check_image_url("data:image/png;base64,AAA", s).as_deref(),
            Some("data:image/png;base64,AAA")
        );
        assert_eq!(check_link_target(Some("_top")), Some("_top"));
        assert_eq!(check_link_target(Some("x")), None);
    }
}
