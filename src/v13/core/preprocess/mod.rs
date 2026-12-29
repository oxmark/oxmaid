//! Preprocess: `core/src/preprocess/` (`preprocess.ts`, `frontmatter.ts`,
//! `frontmatter-config.ts`, `directives.ts`, `diagram-start.ts`).
//!
//! Finds the front matter and the `%%{…}%%` directives and reads them, without rewriting the
//! source: the body, the front matter and the directives are ranges into the original text.
//! Errors (an unclosed front matter, invalid YAML) fail the render as `SYNTAX`; warnings are
//! not kept, as the SVG never shows them.

pub(crate) mod yaml;

use crate::v13::core::config::value::{Map, Value};
use std::borrow::Cow;
use std::ops::Range;

/// What preprocessing found.
#[derive(Debug, Clone, Default)]
pub struct Preprocessed {
    /// Offset where the diagram text starts (after the front matter).
    pub body_start: usize,
    pub front_matter: Option<FrontMatter>,
    /// Every directive above the front matter and in the body, in source order.
    pub directives: Vec<Directive>,
}

/// A read front matter.
#[derive(Debug, Clone, Default)]
pub struct FrontMatter {
    /// `title`, as v12 reads it: any truthy value, as a string.
    pub title: Option<String>,
    /// `config` as written (legacy `displayMode` moved to `gantt.displayMode`).
    pub config: Option<Map>,
    /// The whole YAML document, when it is a mapping.
    pub data: Option<Map>,
}

/// `init` (`init` and `initialize`), `wrap`, or another name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveKind {
    Init,
    Wrap,
    Other,
}

/// One `%%{name: args}%%`.
#[derive(Debug, Clone)]
pub struct Directive {
    pub kind: DirectiveKind,
    /// From `%%{` to the end of `}%%`.
    pub range: Range<usize>,
    /// The argument: a JSON value, or a string for a bare word; `None` when absent or invalid.
    pub args: Option<Value>,
}

/// A preprocessing error (always a `SYNTAX` error).
#[derive(Debug, Clone)]
pub struct PreprocessError {
    pub message: String,
    pub at: usize,
}

/// `isSpace` of the parser kit: JavaScript's `\s`.
pub(crate) fn is_space(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `isWord` of the parser kit: a letter, a digit or `_` (Unicode letters and digits).
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn char_at(src: &str, i: usize) -> Option<char> {
    src.get(i..).and_then(|s| s.chars().next())
}

/// End of the run of `\s` at `i`.
fn spaces(src: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(src, i).filter(|&c| is_space(c)) {
        i += c.len_utf8();
    }
    i
}

fn word_end(src: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(src, i).filter(|&c| is_word(c)) {
        i += c.len_utf8();
    }
    i
}

/// End of horizontal whitespace (`\s` without line breaks) at `at`.
fn hspace(src: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(src, i).filter(|&c| c != '\n' && c != '\r' && is_space(c)) {
        i += c.len_utf8();
    }
    i
}

pub(crate) fn line_end(src: &str, at: usize) -> usize {
    src.as_bytes()[at.min(src.len())..]
        .iter()
        .position(|&c| c == b'\n' || c == b'\r')
        .map_or(src.len(), |p| at + p)
}

fn next_line(src: &str, at: usize) -> usize {
    let b = src.as_bytes();
    match b.get(at) {
        Some(b'\n') => at + 1,
        Some(b'\r') => at + 1 + usize::from(b.get(at + 1) == Some(&b'\n')),
        _ => at,
    }
}

fn is_fence(src: &str, start: usize, end: usize, indent: &str) -> bool {
    let dash = start + indent.len();
    src[start..].starts_with(indent)
        && src.get(dash..).is_some_and(|s| s.starts_with("---"))
        && hspace(src, dash + 3) == end
}

fn skippable_line(src: &str, start: usize) -> Option<usize> {
    let first = hspace(src, start);
    let end = line_end(src, first);
    if end >= src.len() {
        return None;
    }
    if end > first {
        if !src[first..].starts_with("%%") {
            return None;
        }
        if src.as_bytes().get(first + 2) == Some(&b'{') {
            let close = src[first + 3..].find("}%%").map(|p| p + first + 3)?;
            if close >= end || hspace(src, close + 3) != end {
                return None;
            }
        }
    }
    Some(next_line(src, end))
}

fn trim_back_blank(src: &str, end: usize, floor: usize) -> usize {
    yaml::trim_back(src, end, floor)
}

/// Preprocesses one diagram source.
pub fn preprocess(src: &str) -> Result<Preprocessed, PreprocessError> {
    let (body_start, fence_start, front_matter) = scan_front_matter(src)?;
    let mut directives = Vec::new();
    // Whole directive lines above the fence still apply (D705).
    let head = &src[..fence_start];
    let mut line_start = 0;
    while line_start < head.len() {
        let end = head[line_start..]
            .find('\n')
            .map_or(head.len(), |p| line_start + p);
        let line = &head[line_start..end];
        let lead = line.len() - line.trim_start_matches(is_space).len();
        if line[lead..].starts_with("%%{") {
            scan_directives(&src[..end], line_start, &mut directives);
        }
        line_start = end + 1;
    }
    scan_directives(src, body_start, &mut directives);
    Ok(Preprocessed {
        body_start,
        front_matter,
        directives,
    })
}

type Scan = (usize, usize, Option<FrontMatter>);

fn scan_front_matter(src: &str) -> Result<Scan, PreprocessError> {
    let mut line_start = if src.starts_with('\u{feff}') { 3 } else { 0 };
    while let Some(next) = skippable_line(src, line_start) {
        line_start = next;
    }
    let dash = hspace(src, line_start);
    let open_end = line_end(src, dash);
    if !is_fence(src, dash, open_end, "") {
        return Ok((0, 0, None));
    }
    let indent = &src[line_start..dash];
    let yaml_start = next_line(src, open_end);
    let mut first = yaml_start;
    let mut closer: Option<usize> = None;
    let mut unindented: Option<usize> = None;
    let mut at = yaml_start;
    while at < src.len() && closer.is_none_or(|c| c <= first) {
        let end = line_end(src, at);
        if is_fence(src, at, end, indent) {
            closer = Some(at);
        } else if at == first && trim_back_blank(src, end, at) == at {
            first = next_line(src, end);
        } else if unindented.is_none() && !indent.is_empty() && is_fence(src, at, end, "") {
            unindented = Some(at);
        }
        let next = next_line(src, end);
        if next == end {
            break;
        }
        at = next;
    }
    if let Some(closer) = closer {
        let body_start = next_line(src, line_end(src, closer));
        let fm = interpret(src, yaml_start, closer, indent)?;
        return Ok((body_start, line_start, Some(fm)));
    }
    if let Some(u) = unindented {
        return Ok((next_line(src, line_end(src, u)), line_start, None));
    }
    Err(PreprocessError {
        message: format!(
            "The front matter is never closed. Add a line with {}`---` after it.",
            if indent.is_empty() {
                ""
            } else {
                "the same indent and "
            }
        ),
        at: src.len(),
    })
}

/// `frontmatter-config.ts`: `config:` then `  key: word` lines, read without the YAML reader.
fn simple_config(src: &str, start: usize, end: usize) -> Option<Map> {
    let mut at = line_end(src, start);
    if at >= end || &src[start..at] != "config:" {
        return None;
    }
    let mut config = Map::new();
    loop {
        at = next_line(src, at);
        let to = line_end(src, at);
        if to > end {
            return None;
        }
        let line = &src[at..to];
        let rest = line.strip_prefix("  ")?;
        let colon = rest.find(':')?;
        let (key, value) = (&rest[..colon], &rest[colon + 1..]);
        let kb = key.as_bytes();
        if kb.is_empty()
            || !kb[0].is_ascii_alphabetic()
            || !kb.iter().all(u8::is_ascii_alphanumeric)
        {
            return None;
        }
        if !value.starts_with(' ') {
            return None;
        }
        let value = value.trim_start_matches(' ').trim_end_matches(' ');
        let vb = value.as_bytes();
        if vb.is_empty()
            || !vb[0].is_ascii_alphabetic()
            || !vb
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-')
        {
            return None;
        }
        if matches!(
            value,
            "null" | "Null" | "NULL" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
        ) || matches!(key, "constructor" | "prototype")
            || config.contains(key)
        {
            return None;
        }
        config.insert(key, Value::Str(value.to_string()));
        at = to;
        if at >= end {
            break;
        }
    }
    let mut out = Map::new();
    out.insert("config", Value::Obj(config));
    Some(out)
}

fn interpret(
    src: &str,
    yaml_start: usize,
    yaml_end: usize,
    indent: &str,
) -> Result<FrontMatter, PreprocessError> {
    let b = src.as_bytes();
    let mut end = yaml_end;
    if end > yaml_start && b[end - 1] == b'\n' {
        end -= 1;
    }
    if end > yaml_start && b[end - 1] == b'\r' {
        end -= 1;
    }
    let value = match indent
        .is_empty()
        .then(|| simple_config(src, yaml_start, end))
        .flatten()
    {
        Some(m) => Value::Obj(m),
        None => yaml::parse_yaml(src, yaml_start, end.max(yaml_start), indent).map_err(|e| {
            PreprocessError {
                message: format!("Invalid YAML: {}.", e.message),
                at: e.at,
            }
        })?,
    };
    let mut fm = FrontMatter::default();
    let Value::Obj(map) = value else {
        return Ok(fm);
    };
    if let Some(t) = map.get("title").filter(|t| t.truthy()) {
        fm.title = Some(t.js_string().unwrap_or_else(|| {
            match t {
                Value::Obj(_) => "[object Object]".into(),
                Value::Arr(a) => a
                    .iter()
                    .map(|v| v.js_string().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(","),
                _ => String::new(),
            }
        }));
    }
    if let Some(Value::Obj(c)) = map.get("config") {
        fm.config = Some(c.clone());
    }
    if let Some(d) = map.get("displayMode").filter(|d| d.truthy()) {
        let cfg = fm.config.get_or_insert_with(Map::new);
        if let Value::Obj(g) = cfg.entry("gantt", || Value::Obj(Map::new())) {
            g.insert("displayMode", Value::Str(d.js_string().unwrap_or_default()));
        }
    }
    fm.data = Some(map);
    Ok(fm)
}

/// Offset after a closed front-matter block whose `---` is at `at`, or `None`.
fn closed_front_matter_end(src: &str, at: usize) -> Option<usize> {
    let open_end = line_end(src, at);
    if !is_fence(src, at, open_end, "") {
        return None;
    }
    let mut line = next_line(src, open_end);
    while line > open_end && line < src.len() {
        let end = line_end(src, line);
        if is_fence(src, line, end, "") {
            let after = next_line(src, end);
            return (after != end).then_some(after);
        }
        let next = next_line(src, end);
        if next == end {
            break;
        }
        line = next;
    }
    None
}

// --- directives -------------------------------------------------------------------------

/// Finds and reads every directive in `src` from `from` on.
fn scan_directives(src: &str, from: usize, out: &mut Vec<Directive>) {
    let mut close: Option<usize> = Some(0);
    let mut at = src[from..].find("%%{").map(|p| p + from);
    while let Some(a) = at {
        if let Some(c) = close {
            if c < a + 3 {
                close = src[a + 3..].find("}%%").map(|p| p + a + 3);
            }
        }
        let d = read_directive(src, a, close);
        let next = d.as_ref().map_or(a + 3, |d| d.range.end);
        if let Some(d) = d {
            out.push(d);
        }
        at = src
            .get(next..)
            .and_then(|s| s.find("%%{"))
            .map(|p| p + next);
    }
}

fn read_directive(src: &str, open: usize, close: Option<usize>) -> Option<Directive> {
    let name_start = spaces(src, open + 3);
    let name_end = word_end(src, name_start);
    if name_end == name_start {
        return None;
    }
    let mut a = spaces(src, name_end);
    if src.as_bytes().get(a) == Some(&b':') {
        a = spaces(src, a + 1);
    }
    let (mut b, end) = match close {
        Some(c) => (c, c + 3),
        None => {
            let mut b = word_end(src, a);
            if b == a {
                while let Some(c) = char_at(src, b) {
                    if c == '\u{2028}' || c == '\u{2029}' {
                        break;
                    }
                    b += c.len_utf8();
                }
            }
            (b, spaces(src, b))
        }
    };
    let name = src[name_start..name_end].to_string();
    let kind = match name.as_str() {
        "init" | "initialize" => DirectiveKind::Init,
        "wrap" => DirectiveKind::Wrap,
        _ => DirectiveKind::Other,
    };
    let mut d = Directive {
        kind,
        range: open..end,
        args: None,
    };
    while b > a {
        let Some(c) = src[..b].chars().next_back() else {
            break;
        };
        if !is_space(c) {
            break;
        }
        b -= c.len_utf8();
    }
    if b <= a {
        return Some(d);
    }
    if word_end(src, a) == b {
        d.args = Some(Value::Str(src[a..b].to_string()));
        return Some(d);
    }
    d.args = JsonReader { src, end: b }.parse(a);
    Some(d)
}

/// Strict JSON where `'` and `"` are the same quote (v12's swap), as `directives.ts` reads it.
struct JsonReader<'a> {
    src: &'a str,
    end: usize,
}

const MAX_DIRECTIVE_DEPTH: usize = 64;

impl JsonReader<'_> {
    fn parse(&self, a: usize) -> Option<Value> {
        let (v, next) = self.value(a, 1)?;
        (next >= self.end).then_some(v)
    }

    fn byte(&self, at: usize) -> Option<u8> {
        if at < self.end {
            self.src.as_bytes().get(at).copied()
        } else {
            None
        }
    }

    fn skip(&self, mut at: usize) -> usize {
        while matches!(self.byte(at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            at += 1;
        }
        at
    }

    fn value(&self, at: usize, depth: usize) -> Option<(Value, usize)> {
        let at = self.skip(at);
        match self.byte(at)? {
            b'{' | b'[' if depth > MAX_DIRECTIVE_DEPTH => None,
            b'{' => self.object(at, depth),
            b'[' => self.array(at, depth),
            b'"' | b'\'' => self.string(at).map(|(s, n)| (Value::Str(s), n)),
            b'-' | b'0'..=b'9' => self.number(at),
            _ => {
                for (word, v) in [
                    ("true", Value::Bool(true)),
                    ("false", Value::Bool(false)),
                    ("null", Value::Null),
                ] {
                    if self.src[at..].starts_with(word) && at + word.len() <= self.end {
                        return Some((v, at + word.len()));
                    }
                }
                None
            }
        }
    }

    fn object(&self, open: usize, depth: usize) -> Option<(Value, usize)> {
        let mut out = Map::new();
        let mut at = self.skip(open + 1);
        if self.byte(at) == Some(b'}') {
            return Some((Value::Obj(out), at + 1));
        }
        loop {
            at = self.skip(at);
            if !matches!(self.byte(at), Some(b'"' | b'\'')) {
                return None;
            }
            let (key, n) = self.string(at)?;
            at = self.skip(n);
            if self.byte(at) != Some(b':') {
                return None;
            }
            let (value, n) = self.value(at + 1, depth + 1)?;
            if !matches!(key.as_str(), "__proto__" | "constructor" | "prototype") {
                out.insert(key, value);
            }
            at = self.skip(n);
            match self.byte(at) {
                Some(b'}') => return Some((Value::Obj(out), at + 1)),
                Some(b',') => at += 1,
                _ => return None,
            }
        }
    }

    fn array(&self, open: usize, depth: usize) -> Option<(Value, usize)> {
        let mut out = Vec::new();
        let mut at = self.skip(open + 1);
        if self.byte(at) == Some(b']') {
            return Some((Value::Arr(out), at + 1));
        }
        loop {
            let (v, n) = self.value(at, depth + 1)?;
            out.push(v);
            at = self.skip(n);
            match self.byte(at) {
                Some(b']') => return Some((Value::Arr(out), at + 1)),
                Some(b',') => at += 1,
                _ => return None,
            }
        }
    }

    fn string(&self, open: usize) -> Option<(String, usize)> {
        let s = self.src;
        let mut units: Vec<u16> = Vec::new();
        let mut at = open + 1;
        loop {
            let c = char_at(s, at).filter(|_| at < self.end)?;
            match c {
                '"' | '\'' => return Some((String::from_utf16_lossy(&units), at + 1)),
                '\n' | '\r' => return None,
                c if (c as u32) < 0x20 => return None,
                '\\' => {
                    let e = self.byte(at + 1)?;
                    if e == b'u' {
                        let hex = s.get(at + 2..at + 6)?;
                        if at + 6 > self.end || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                            return None;
                        }
                        units.push(u16::from_str_radix(hex, 16).ok()?);
                        at += 6;
                        continue;
                    }
                    units.push(match e {
                        b'"' | b'\'' => b'"',
                        b'\\' => b'\\',
                        b'/' => b'/',
                        b'b' => 8,
                        b'f' => 12,
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        _ => return None,
                    } as u16);
                    at += 2;
                }
                c => {
                    let mut buf = [0u16; 2];
                    units.extend_from_slice(c.encode_utf16(&mut buf));
                    at += c.len_utf8();
                }
            }
        }
    }

    fn number(&self, start: usize) -> Option<(Value, usize)> {
        let digits = |mut at: usize| {
            while self.byte(at).is_some_and(|c| c.is_ascii_digit()) {
                at += 1;
            }
            at
        };
        let mut at = start;
        if self.byte(at) == Some(b'-') {
            at += 1;
        }
        let int_start = at;
        if self.byte(at) == Some(b'0') {
            at += 1;
        } else {
            at = digits(at);
        }
        if at == int_start {
            return None;
        }
        if self.byte(at) == Some(b'.') {
            let frac = digits(at + 1);
            if frac == at + 1 {
                return None;
            }
            at = frac;
        }
        if matches!(self.byte(at), Some(b'e' | b'E')) {
            at += 1;
            if matches!(self.byte(at), Some(b'+' | b'-')) {
                at += 1;
            }
            let exp = digits(at);
            if exp == at {
                return None;
            }
            at = exp;
        }
        Some((Value::Num(self.src[start..at].parse().ok()?), at))
    }
}

// --- diagram start ----------------------------------------------------------------------

fn skip_trivia(src: &str, from: usize, directive_at: &[usize]) -> usize {
    let mut i = from;
    loop {
        i = spaces(src, i);
        if !src[i..].starts_with("%%")
            || (src.as_bytes().get(i + 2) == Some(&b'{') && directive_at.contains(&i))
        {
            return i;
        }
        match src[i..].find('\n') {
            Some(p) => i += p,
            None => return src.len(),
        }
    }
}

fn lead(src: &str, from: usize, pre: &Preprocessed) -> usize {
    let starts: Vec<usize> = pre.directives.iter().map(|d| d.range.start).collect();
    let mut i = skip_trivia(src, from, &starts);
    for d in &pre.directives {
        if d.range.end <= i {
            continue;
        }
        if d.range.start > i {
            break;
        }
        i = skip_trivia(src, d.range.end, &starts);
    }
    i
}

/// Offset of the diagram keyword: after the front matter, one more front-matter block,
/// directives, `%%` comments and whitespace (`diagram-start.ts`).
pub fn diagram_start(src: &str, pre: &Preprocessed) -> usize {
    let mut i = lead(src, pre.body_start, pre);
    if let Some(after) = closed_front_matter_end(src, i) {
        i = lead(src, after, pre);
    }
    i
}

/// `src` with the front matter that is not the first thing in it blanked out, for the parsers
/// that have no hidden YAML token and expect their header there. Every byte keeps its offset.
pub fn hide_front_matter<'a>(src: &'a str, pre: &Preprocessed) -> Cow<'a, str> {
    // A block those parsers cut off themselves: its fence is on the first line.
    let own = src.trim_start_matches(|c| is_space(c) && c != '\n');
    let leading = if own.starts_with("---") {
        0
    } else {
        pre.body_start
    };
    let from = lead(src, pre.body_start, pre);
    let second = closed_front_matter_end(src, from).map_or(from..from, |end| from..end);
    if leading == 0 && second.is_empty() {
        return Cow::Borrowed(src);
    }
    let blank = |out: &mut String, part: &str| {
        out.extend(part.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }));
    };
    let mut out = String::with_capacity(src.len());
    blank(&mut out, &src[..leading]);
    out.push_str(&src[leading..second.start]);
    blank(&mut out, &src[second.start..second.end]);
    out.push_str(&src[second.end..]);
    Cow::Owned(out)
}

/// `detectText` with `keepLastLineComment`: the text from `start` with directives removed
/// and each `%%` comment cut from its line, except on a last line without a line break.
pub fn detect_text(src: &str, start: usize, pre: &Preprocessed) -> String {
    let mut text = String::new();
    let mut at = start;
    for d in &pre.directives {
        if d.range.end <= at {
            continue;
        }
        text.push_str(&src[at..at.max(d.range.start)]);
        at = d.range.end;
    }
    text.push_str(&src[at.min(src.len())..]);
    let mut out = String::new();
    let mut from = 0;
    let mut search = 0;
    while let Some(p) = text[search..].find("%%") {
        let c = search + p;
        let eol = text[c..].find('\n').map(|p| c + p);
        if eol.is_none() {
            break;
        }
        let line = text[..c].rfind('\n').map_or(0, |p| p + 1);
        out.push_str(&text[from..line]);
        out.push_str(text[line..c].trim_end_matches(is_space));
        from = eol.unwrap_or(text.len());
        search = from;
    }
    if from == 0 {
        return text;
    }
    out.push_str(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_front_matter_and_directives() {
        let src = "---\ntitle: T\nconfig:\n  theme: dark\n---\n%%{init: {'theme':'base'}}%%\npie\n";
        let pre = preprocess(src).unwrap();
        let fm = pre.front_matter.as_ref().unwrap();
        assert_eq!(fm.title.as_deref(), Some("T"));
        assert_eq!(
            fm.config
                .as_ref()
                .unwrap()
                .get("theme")
                .and_then(Value::as_str),
            Some("dark")
        );
        assert_eq!(pre.directives.len(), 1);
        assert_eq!(
            pre.directives[0]
                .args
                .as_ref()
                .unwrap()
                .get("theme")
                .and_then(Value::as_str),
            Some("base")
        );
        assert_eq!(&src[diagram_start(src, &pre)..], "pie\n");
        assert!(preprocess("---\na: 1\n").is_err());
    }
}
