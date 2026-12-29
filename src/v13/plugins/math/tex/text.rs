//! Reading TeX as text: `ParseUtil`, `UnitUtil` and the like.

use super::{Refused, Res, MAX_BUFFER};
use crate::v13::core::svg::escape::to_fixed;
use std::borrow::Cow;

pub(super) fn is_space(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

pub(super) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `trimSpaces`: a space the text escapes at its end stays.
pub(super) fn trim_spaces(text: &str) -> Cow<'_, str> {
    let trimmed = trim(text);
    if trimmed.ends_with('\\') && text.ends_with(' ') {
        return Cow::Owned(format!("{trimmed} "));
    }
    Cow::Borrowed(trimmed)
}

/// Whether `text` ends with the name of a command that a letter would extend.
fn ends_with_command(text: &str) -> bool {
    let head = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let slashes = head.len() - head.trim_end_matches('\\').len();
    head.len() < text.len() && slashes % 2 == 1
}

/// `addArgs`.
pub(super) fn join(a: &str, b: &str) -> Res<String> {
    let apart = b.starts_with(|c: char| c.is_ascii_alphabetic()) && ends_with_command(a);
    let mut out = String::with_capacity(a.len() + b.len() + 1);
    out.push_str(a);
    if apart {
        out.push(' ');
    }
    out.push_str(b);
    if out.len() > MAX_BUFFER && out.encode_utf16().count() > MAX_BUFFER {
        return Err(Refused);
    }
    Ok(out)
}

/// `substituteArgs`: puts `args` where `text` says `#1`.
pub(super) fn substitute(args: &[String], text: &str) -> Res<String> {
    let mut out = String::new();
    let mut plain = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                plain.push(c);
                plain.extend(chars.next());
            }
            '#' => match chars.next() {
                Some('#') => plain.push('#'),
                c => {
                    let at = c.and_then(|c| c.to_digit(10)).unwrap_or(0) as usize;
                    let arg = args.get(at.wrapping_sub(1)).ok_or(Refused)?;
                    out = join(&join(&out, &plain)?, arg)?;
                    plain.clear();
                }
            },
            c => plain.push(c),
        }
    }
    join(&out, &plain)
}

/// The length of the number `text` starts with: `numberPattern`.
pub(super) fn number(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from.min(bytes.len())..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut end = digits(0);
    if end == 0 {
        let len = digits(1);
        return (bytes.first() == Some(&b'.') && len > 0).then_some(len + 1);
    }
    while text[end..].starts_with("{,}") && digits(end + 3) >= 3 {
        end += 6;
    }
    if bytes.get(end) == Some(&b'.') {
        end += 1 + digits(end + 1);
    }
    Some(end)
}

const UNITS: [(&str, f64); 9] = [
    ("em", 1.0),
    ("ex", 0.43),
    ("pt", 0.1),
    ("pc", 1.2),
    ("px", 7.2 / 72.0),
    ("in", 7.2),
    ("cm", 7.2 / 2.54),
    ("mm", 7.2 / 25.4),
    ("mu", 1.0 / 18.0),
];

/// `matchDimen`: a number, its unit and their length. With `rest`, more text may follow.
pub(super) fn match_dimen(text: &str, rest: bool) -> Option<(String, &'static str, usize)> {
    let start = text.len() - text.trim_start_matches(is_space).len();
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes[from.min(bytes.len())..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut at = start;
    if matches!(bytes.get(at), Some(b'+' | b'-')) {
        at += 1;
    }
    let whole = digits(at);
    at += whole;
    if matches!(bytes.get(at), Some(b'.' | b',')) {
        let part = digits(at + 1);
        if whole + part == 0 {
            return None;
        }
        at += 1 + part;
    } else if whole == 0 {
        return None;
    }
    let value = text[start..at].replacen(',', ".", 1);
    let tail = text[at..].trim_start_matches(is_space);
    let (unit, factor) = *UNITS.iter().find(|(unit, _)| tail.starts_with(unit))?;
    let after = &tail[unit.len()..];
    let mut len = text.len() - after.len();
    if !rest && !trim(after).is_empty() {
        return None;
    }
    if rest && after.starts_with(' ') {
        len += 1;
    }
    if unit == "mu" {
        let em = em(factor * crate::v13::plugins::jsnum::parse_float(&value));
        return Some((em[..em.len() - 2].to_owned(), "em", len));
    }
    Some((value, unit, len))
}

/// `dimen2em`.
pub(super) fn to_em(dimen: &str) -> f64 {
    match match_dimen(dimen, false) {
        Some((value, unit, _)) => {
            let factor = UNITS.iter().find(|(u, _)| *u == unit).map_or(0.1, |u| u.1);
            factor * crate::v13::plugins::jsnum::parse_float(&value)
        }
        None => 0.1,
    }
}

/// `UnitUtil.em`.
pub(super) fn em(value: f64) -> String {
    if value.abs() < 0.0006 {
        return "0em".to_owned();
    }
    let mut out = to_fixed(value, 3);
    let len = out.trim_end_matches('0').trim_end_matches('.').len();
    out.truncate(len);
    out + "em"
}

/// `\ref{` or `\eqref{`, its backslash read.
pub(super) fn is_reference(text: &str) -> bool {
    let text = text.strip_prefix("eq").unwrap_or(text);
    text.strip_prefix("ref")
        .is_some_and(|rest| rest.trim_start_matches(is_space).starts_with('{'))
}

/// The character `\U` names in text, and the length of its code.
pub(super) fn raw_unicode(text: &str) -> Option<(char, usize)> {
    let is_hex = |c: char| matches!(c, '0'..='9' | 'A'..='F');
    let rest = text.trim_start_matches(is_space);
    let (code, len) = match rest.strip_prefix('{') {
        Some(inner) => {
            let code = inner.trim_start_matches(is_space);
            let end = code.find(|c| !is_hex(c))?;
            let after = code[end..].trim_start_matches(is_space).strip_prefix('}')?;
            (&code[..end], text.len() - after.len())
        }
        None => (rest.get(..1)?, text.len() - rest.len() + 1),
    };
    if !code.starts_with(is_hex) {
        return None;
    }
    let c = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
    Some((c, len))
}

/// `replaceUnicode`: `\U` codes in the text of `\mmlToken`.
pub(super) fn replace_unicode(text: &str) -> Res<String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('\\') {
            out.push('\\');
            rest = after;
            continue;
        }
        if rest.is_empty() || rest.starts_with('\n') {
            out.push('\\');
            continue;
        }
        let code = rest.strip_prefix('U').ok_or(Refused)?;
        let is_hex = |c: char| c.is_ascii_hexdigit();
        let (digits, after) = match code.strip_prefix('{') {
            Some(inner) => {
                let digits = inner.trim_start_matches(is_space);
                let end = digits.find(|c| !is_hex(c)).ok_or(Refused)?;
                let after = digits[end..].trim_start_matches(is_space);
                (&digits[..end], after.strip_prefix('}').ok_or(Refused)?)
            }
            None => (
                code.get(..4)
                    .filter(|d| d.chars().all(is_hex))
                    .ok_or(Refused)?,
                &code[4..],
            ),
        };
        let value = u32::from_str_radix(digits, 16).map_err(|_| Refused)?;
        out.push(char::from_u32(value).ok_or(Refused)?);
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

/// `internalText`: line breaks and spaces at the ends of text.
pub(super) fn fix_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line = false;
    for c in text.chars() {
        if c != '\n' {
            out.push(c);
        } else if !line {
            out.push(' ');
        }
        line = c == '\n';
    }
    let inner = out.trim_start_matches(' ');
    let start = inner.len() < out.len();
    let end = inner.ends_with(' ');
    let inner = inner.trim_end_matches(' ');
    format!(
        "{}{inner}{}",
        if start { "\u{A0}" } else { "" },
        if end { "\u{A0}" } else { "" }
    )
}

/// `splitAlignArray`: the names of alignment letters.
pub(super) fn align_names(letters: &str) -> Res<Vec<&'static str>> {
    letters
        .chars()
        .filter(|&c| !is_space(c))
        .map(|c| match c {
            't' => Ok("top"),
            'b' => Ok("bottom"),
            'm' => Ok("middle"),
            'c' => Ok("center"),
            _ => Err(Refused),
        })
        .collect()
}

/// `l`, `c` and `r` as the names of alignments.
pub(super) fn columns(letters: &str) -> String {
    let names: Vec<_> = letters
        .chars()
        .filter_map(|c| match c {
            'l' => Some("left"),
            'c' => Some("center"),
            'r' => Some("right"),
            _ => None,
        })
        .collect();
    names.join(" ")
}

/// The keys and values of `keyvalOptions`, all of them.
pub(super) fn key_values(text: &str) -> Res<Vec<(String, Option<String>)>> {
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let mut rest = text.to_owned();
    let mut first = true;
    while !rest.is_empty() {
        let (key, end, after) = read_value(&rest, &['=', ','], first)?;
        first = false;
        rest = after;
        if end == Some('=') {
            let (value, _, after) = read_value(&rest, &[','], false)?;
            rest = after;
            out.push((key, Some(value)));
        } else if !key.is_empty() {
            out.push((key, None));
        }
    }
    Ok(out)
}

/// `readValue`: a key or a value, what ends it and the text after.
fn read_value(text: &str, ends: &[char], drop_brace: bool) -> Res<(String, Option<char>, String)> {
    let mut value = String::new();
    let (mut depth, mut start, mut counting) = (0usize, 0usize, true);
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                value.push(c);
                value.extend(chars.next());
                counting = false;
                continue;
            }
            ' ' => {}
            '{' => {
                start += usize::from(counting);
                depth += 1;
            }
            '}' => {
                depth = depth.checked_sub(1).ok_or(Refused)?;
                counting = false;
            }
            c => {
                if depth == 0 && ends.contains(&c) {
                    let rest = chars.as_str().to_owned();
                    return Ok((remove_braces(&value, start), Some(c), rest));
                }
                start = start.min(depth);
                counting = false;
            }
        }
        value.push(c);
    }
    if depth > 0 {
        return Err(Refused);
    }
    if drop_brace && start > 0 {
        return Ok((String::new(), None, remove_braces(&value, 1)));
    }
    Ok((remove_braces(&value, start), None, String::new()))
}

fn remove_braces(text: &str, count: usize) -> String {
    let mut text = if count == 0 { trim(text) } else { text };
    for _ in 0..count {
        let inner = trim(text);
        text = inner.get(1..inner.len().saturating_sub(1)).unwrap_or("");
    }
    text.to_owned()
}
