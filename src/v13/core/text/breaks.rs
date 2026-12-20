//! Where label text may break: `RE_PIECE` (words, CJK characters and break hints) and
//! `RE_BREAK` (Chromium's UAX #14 punctuation opportunities inside a word) of
//! `packages/core/src/text/label.ts`, as scanners over byte offsets.

use crate::v13::core::svg::style::is_js_space;

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}')
}

const CLOSE: &str = "、。，．：；！？）］｝」』】〕〉》〙〗ー…‥・ゝゞぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ,.:;!?)]}";
const OPEN: &str = "（［｛「『【〔〈《〘〖([{";

fn is_close(c: char) -> bool {
    CLOSE.contains(c)
}
fn is_open(c: char) -> bool {
    OPEN.contains(c)
}
pub(crate) fn is_hint(c: char) -> bool {
    c == '\u{200b}' || c == '\u{ad}'
}
fn is_mark(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{300}'..='\u{36f}')
}

fn skip_while(s: &str, mut i: usize, f: impl Fn(char) -> bool) -> usize {
    while let Some(c) = s[i..].chars().next() {
        if !f(c) {
            break;
        }
        i += c.len_utf8();
    }
    i
}

/// The end of the `RE_PIECE` match at byte `at`, or of the one character there when none
/// starts there.
pub(crate) fn piece_end(s: &str, at: usize) -> usize {
    let p = skip_while(s, at, is_js_space);
    if let Some(e) = piece_core(s, p) {
        return skip_while(s, e, is_js_space);
    }
    if p > at {
        return p;
    }
    at + s[at..].chars().next().map_or(1, char::len_utf8)
}

/// `[OPEN]*[CJK][MARKS]*(?:[CLOSE][MARKS]*)*|[^\s CJK HINT]+[HINT]*[CLOSE]*|[HINT]+` at `p`.
fn piece_core(s: &str, p: usize) -> Option<usize> {
    // A CJK character after a run of opening punctuation, backtracking into the run.
    let mut opens = vec![p];
    let mut i = p;
    while let Some(c) = s[i..].chars().next().filter(|&c| is_open(c)) {
        i += c.len_utf8();
        opens.push(i);
    }
    for &j in opens.iter().rev() {
        if let Some(c) = s[j..].chars().next().filter(|&c| is_cjk(c)) {
            let mut e = skip_while(s, j + c.len_utf8(), is_mark);
            while let Some(c) = s[e..].chars().next().filter(|&c| is_close(c)) {
                e = skip_while(s, e + c.len_utf8(), is_mark);
            }
            return Some(e);
        }
    }
    let e = skip_while(s, p, |c| !is_js_space(c) && !is_cjk(c) && !is_hint(c));
    if e > p {
        let e = skip_while(s, e, is_hint);
        return Some(skip_while(s, e, is_close));
    }
    let e = skip_while(s, p, is_hint);
    (e > p).then_some(e)
}

/// `text.match(RE_PIECE)`: the label's pieces, in order.
pub(crate) fn pieces(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let e = piece_end(s, i);
        out.push(&s[i..e]);
        i = e;
    }
    out
}

const DASH_AFTER: [char; 3] = ['\u{2010}', '\u{2012}', '\u{2013}'];
const CURRENCY: &str = "€£¥¢°±‰";

fn no_start(c: char) -> bool {
    is_js_space(c)
        || is_hint(c)
        || matches!(c, '"' | '\'' | '/' | '\u{2010}'..='\u{2013}')
        || is_close(c)
}
fn open_before(c: char) -> bool {
    is_js_space(c) || c == '<' || is_open(c)
}

/// Whether `RE_BREAK` matches the character `c` at a position with `prev` before it and
/// `next` after it.
fn breaks(prev: Option<char>, c: char, next: Option<char>) -> bool {
    let Some(n) = next else {
        return false;
    };
    match c {
        '-' => {
            if prev.is_some_and(|p| !open_before(p) && p != '-')
                && !(n.is_ascii_digit() || n == '$' || no_start(n) || n == '-')
            {
                return true;
            }
        }
        '\u{2010}' | '\u{2012}' | '\u{2013}' | '…' => {
            let lead = c == '…' || prev.is_some_and(|p| !open_before(p));
            if lead && !(n == '-' || no_start(n)) {
                return true;
            }
        }
        _ => {}
    }
    if !open_before(c)
        && c != '—'
        && n == '—'
        && !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
    {
        return true;
    }
    if c == '—' && !(n == '-' || n == '—' || no_start(n)) {
        return true;
    }
    if c == '?' && !no_start(n) {
        return true;
    }
    if (matches!(
        c,
        '!' | '"'
            | '#'
            | '%'
            | '&'
            | ')'
            | '*'
            | '+'
            | ','
            | '.'
            | ':'
            | ';'
            | '='
            | '>'
            | '\\'
            | ']'
            | '|'
            | '}'
            | '~'
    )) && matches!(n, '(' | '[' | '{' | '<')
    {
        return true;
    }
    if c == '$' && (n == '%' || CURRENCY.contains(n)) {
        return true;
    }
    if (c == '%' || CURRENCY.contains(c)) && (n == '$' || n == '%' || CURRENCY.contains(n)) {
        return true;
    }
    matches!(c, '!' | '.' | ',' | ':' | ';' | ')' | ']' | '}' | '/')
        && (CURRENCY.contains(n) || n == '¡' || n == '¿')
}

/// The end of the first `RE_BREAK` match at or after byte `at`, or `usize::MAX`.
fn next_break(s: &str, at: usize) -> usize {
    let mut prev = s[..at].chars().next_back();
    let mut it = s[at..].char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let next = it.peek().map(|&(_, n)| n);
        if breaks(prev, c, next) {
            return at + i + c.len_utf8();
        }
        prev = Some(c);
    }
    usize::MAX
}

/// `breakAt`: advances the break cursor `brk` (start at 0) to the next break strictly after
/// `from` (never right after a dash at `from`), or `usize::MAX`.
pub(crate) fn break_at(s: &str, from: usize, brk: usize) -> usize {
    let mut at = brk;
    let dash_len = s[from..]
        .chars()
        .next()
        .filter(|&c| c == '-' || DASH_AFTER.contains(&c))
        .map(char::len_utf8);
    while at != usize::MAX && (at <= from || dash_len.is_some_and(|l| at == from + l)) {
        // `lastIndex = at`: the match starts at `at` at the earliest.
        let start = if at > s.len() { s.len() } else { at };
        let mut start = start;
        while !s.is_char_boundary(start) {
            start += 1;
        }
        at = next_break(s, start);
    }
    at
}

/// `lineBreaks`: each piece split at its UAX #14 opportunities.
pub(crate) fn line_breaks<'a>(parts: &[&'a str]) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(parts.len());
    for part in parts {
        let mut brk = 0;
        let mut from = 0;
        while from < part.len() {
            brk = break_at(part, from, brk);
            let to = brk.min(part.len());
            out.push(&part[from..to]);
            from = to;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words() {
        assert_eq!(
            pieces("Hello  big world "),
            vec!["Hello  ", "big ", "world "]
        );
        assert_eq!(pieces("中文"), vec!["中", "文"]);
        assert_eq!(line_breaks(&["well-known "]), vec!["well-", "known "]);
        assert_eq!(line_breaks(&["a-1"]), vec!["a-1"]);
    }
}
