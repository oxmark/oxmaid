//! The YAML subset front matter is read with: `core/src/preprocess/yaml.ts`, `yaml-text.ts`
//! and `yaml-scalar.ts` (the value mode only; the editors' tree mode is not ported).
//!
//! js-yaml's JSON-schema reading of block and flow collections, quoted, plain and block scalars.
//! The first error stops the read, as in js-yaml; tags, anchors, aliases and duplicate keys are
//! errors, `__proto__`, `constructor` and `prototype` keys are dropped, and nesting is capped at
//! [`MAX_YAML_DEPTH`]. Offsets are byte offsets into the source; every character the reader
//! decides on is ASCII, so they always fall on character boundaries.

use crate::v13::core::config::value::{Map, Value};

/// Maximum nesting of collections.
pub(crate) const MAX_YAML_DEPTH: usize = 64;

/// A YAML error: its message and where it starts.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct YamlError {
    pub message: String,
    pub at: usize,
}

type R<T> = Result<T, YamlError>;

const UNSAFE_KEYS: [&str; 3] = ["__proto__", "constructor", "prototype"];
const END_EXPECTED: &str = "end of the stream or a document separator is expected";
const NO_ANCHORS: &str = "tags, anchors and aliases (`!`, `&`, `*`) are not supported";

fn fail<T>(message: impl Into<String>, at: usize) -> R<T> {
    Err(YamlError {
        message: message.into(),
        at,
    })
}

pub(crate) fn is_space_or_break(c: Option<u8>) -> bool {
    matches!(c, Some(b' ' | b'\t' | b'\n' | b'\r'))
}

fn byte(s: &str, i: usize) -> Option<u8> {
    s.as_bytes().get(i).copied()
}

pub(crate) fn is_seq_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

/// `\r\n` and `\r` as `\n`.
fn lf(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n").into()
    } else {
        text.into()
    }
}

pub(crate) fn leading(s: &str) -> usize {
    s.bytes()
        .take_while(|&c| matches!(c, b' ' | b'\t' | b'\n' | b'\r'))
        .count()
}

/// `end` moved back over blanks, not before `floor`.
pub(crate) fn trim_back(s: &str, mut end: usize, floor: usize) -> usize {
    while end > floor && is_space_or_break(byte(s, end - 1)) {
        end -= 1;
    }
    end
}

/// `s` without the YAML blanks around it.
pub(crate) fn trim_blanks(s: &str) -> &str {
    let from = leading(s);
    &s[from..trim_back(s, s.len(), from)]
}

/// The offset after the quoted value opening at `at`, or `None` when not closed before `limit`.
fn quoted_end(s: &str, at: usize, limit: usize) -> Option<usize> {
    let b = s.as_bytes();
    let q = b[at];
    let mut i = at + 1;
    while i < limit {
        let escaped = q == b'"' && b[i] == b'\\';
        let doubled = b[i] == q && q == b'\'' && b.get(i + 1) == Some(&q);
        if escaped || doubled {
            i += 1;
        } else if b[i] == q {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

/// `key: rest` at the start of a line: the raw key's length and where the value starts.
pub(crate) fn split_key(line: &str) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let first = *b.first()?;
    let end;
    let mut colon;
    if first == b'"' || first == b'\'' {
        end = quoted_end(line, 0, line.len())?;
        colon = end;
        while is_space_or_break(b.get(colon).copied()) {
            colon += 1;
        }
        if b.get(colon) != Some(&b':') {
            return None;
        }
    } else {
        let indicator = matches!(first, b'-' | b'?' | b':');
        if !indicator && b" \t\n\r#:,[]{}&*!|>'\"%@`".contains(&first) {
            return None;
        }
        if indicator
            && (b.len() < 2 || is_space_or_break(Some(b[1])) || b[1] == b':' || b[1] == b'#')
        {
            return None;
        }
        colon = 1;
        while colon < b.len() {
            let c = b[colon];
            if c == b':' && (colon + 1 >= b.len() || is_space_or_break(Some(b[colon + 1]))) {
                break;
            }
            if c == b'#' && is_space_or_break(Some(b[colon - 1])) {
                return None;
            }
            colon += 1;
        }
        if b.get(colon) != Some(&b':') {
            return None;
        }
        let mut e = colon;
        while is_space_or_break(Some(b[e - 1])) {
            e -= 1;
        }
        end = e;
    }
    let mut length = colon + 1;
    if length < b.len() && !is_space_or_break(Some(b[length])) {
        return None;
    }
    while is_space_or_break(b.get(length).copied()) {
        length += 1;
    }
    Some((end, length))
}

/// Folds the line breaks of a scalar: one break is a space, each further one stays.
fn fold(raw: &str) -> String {
    let text = lf(raw);
    if !text.contains('\n') {
        return text.into_owned();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    let mut joined = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        let from = if i > 0 { leading(line) } else { 0 };
        let to = if i < last {
            trim_back(line, line.len(), from)
        } else {
            line.len()
        };
        if i > 0 {
            joined.push('\n');
        }
        joined.push_str(&line[from.min(to)..to]);
    }
    // Runs of `\n`: one is a space, n > 1 are n - 1 breaks.
    let mut out = String::with_capacity(joined.len());
    let mut run = 0;
    for c in joined.chars() {
        if c == '\n' {
            run += 1;
            continue;
        }
        flush_breaks(&mut out, run);
        run = 0;
        out.push(c);
    }
    flush_breaks(&mut out, run);
    out
}

fn flush_breaks(out: &mut String, run: usize) {
    match run {
        0 => {}
        1 => out.push(' '),
        n => out.extend(std::iter::repeat_n('\n', n - 1)),
    }
}

pub(crate) fn strip_comment(s: &str) -> &str {
    let b = s.as_bytes();
    let mut quote = 0u8;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if quote != 0 {
            if c == b'\\' && quote == b'"' {
                i += 1;
            } else if c == quote {
                quote = 0;
            }
        } else if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'#' && (i == 0 || is_space_or_break(Some(b[i - 1]))) {
            return &s[..i];
        }
        i += 1;
    }
    s
}

/// Offset of a `:` followed by a blank or ending `s`.
fn mapping_indicator(s: &str, value: bool) -> Option<usize> {
    let b = s.as_bytes();
    if value && matches!(b.first(), Some(b'"' | b'\'' | b'{' | b'[')) {
        return None;
    }
    (0..b.len()).find(|&i| b[i] == b':' && (i + 1 == b.len() || is_space_or_break(Some(b[i + 1]))))
}

/// The first character js-yaml refuses as non-printable in `[start, end)`.
fn non_printable(src: &str, start: usize, end: usize) -> Option<usize> {
    for (i, c) in src[start..end].char_indices() {
        let c = c as u32;
        let bad = if c < 0x20 {
            c != 9 && c != 10 && c != 13
        } else if (0x7f..=0x9f).contains(&c) {
            c != 0x85
        } else {
            c == 0xfffe || c == 0xffff
        };
        if bad {
            return Some(start + i);
        }
    }
    None
}

fn plain_number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let (sign, body) = match b.first() {
        Some(b'-') => (-1.0, &s[1..]),
        Some(b'+') => (1.0, &s[1..]),
        _ => (1.0, s),
    };
    let digits = |t: &str, radix: u32| !t.is_empty() && t.chars().all(|c| c.is_digit(radix));
    // Integers and floats: `[0-9]+(\.[0-9]*)?` or `\.[0-9]+`, then an optional exponent.
    let int_ok = body == "0" || (digits(body, 10) && !body.starts_with('0'));
    if int_ok || is_float(body) {
        return body.parse::<f64>().ok().map(|v| sign * v);
    }
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(rest) = body.strip_prefix(prefix) {
            if digits(rest, radix) {
                let v = u128::from_str_radix(rest, radix)
                    .map(|v| v as f64)
                    .unwrap_or(f64::INFINITY);
                return Some(sign * v);
            }
        }
    }
    if matches!(body, ".inf" | ".Inf" | ".INF") {
        return Some(sign * f64::INFINITY);
    }
    if matches!(s, ".nan" | ".NaN" | ".NAN") {
        return Some(f64::NAN);
    }
    None
}

fn is_float(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int = i > int_start;
    let mut frac = false;
    if int {
        if b.get(i) == Some(&b'.') {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
    } else {
        if b.get(i) != Some(&b'.') {
            return false;
        }
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        frac = i > f;
        if !frac {
            return false;
        }
    }
    let _ = frac;
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let e = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e {
            return false;
        }
    }
    i == b.len()
}

fn unescape_double(body: &str, at: usize) -> R<String> {
    if !body.contains('\\') {
        return Ok(fold(body));
    }
    // `\` + line break + indent is a line continuation.
    let lfd = lf(body);
    let mut cont = String::with_capacity(lfd.len());
    let mut rest: &str = &lfd;
    while let Some(p) = rest.find("\\\n") {
        cont.push_str(&rest[..p]);
        rest = rest[p + 2..].trim_start_matches([' ', '\t']);
    }
    cont.push_str(rest);
    let s = fold(&cont);
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(ch) = it.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let e = it.next();
        let len = match e {
            Some('x') => 2,
            Some('u') => 4,
            Some('U') => 8,
            _ => 0,
        };
        if len > 0 {
            let hex: String = it.clone().take(len).collect();
            let code = if hex.len() == len && hex.chars().all(|c| c.is_ascii_hexdigit()) {
                u32::from_str_radix(&hex, 16).ok()
            } else {
                None
            };
            match code.filter(|&c| c <= 0x10ffff) {
                Some(c) => out.push(char::from_u32(c).unwrap_or('\u{fffd}')),
                None => return fail("invalid escape sequence in a double quoted value", at),
            }
            for _ in 0..len {
                it.next();
            }
            continue;
        }
        out.push(match e {
            Some('0') => '\0',
            Some('a') => '\x07',
            Some('b') => '\x08',
            Some('t') => '\t',
            Some('n') => '\n',
            Some('v') => '\x0b',
            Some('f') => '\x0c',
            Some('r') => '\r',
            Some('e') => '\x1b',
            Some(' ') => ' ',
            Some('"') => '"',
            Some('/') => '/',
            Some('\\') => '\\',
            Some('N') => '\u{85}',
            Some('_') => '\u{a0}',
            Some('L') => '\u{2028}',
            Some('P') => '\u{2029}',
            _ => return fail("unknown escape sequence in a double quoted value", at),
        });
    }
    Ok(out)
}

fn line_end(s: &str, at: usize) -> usize {
    s.as_bytes()[at..]
        .iter()
        .position(|&c| c == b'\n' || c == b'\r')
        .map_or(s.len(), |p| at + p)
}

fn newline_at(s: &str, at: usize) -> usize {
    match byte(s, at) {
        Some(b'\n') => 1,
        Some(b'\r') => 1 + usize::from(byte(s, at + 1) == Some(b'\n')),
        _ => 0,
    }
}

fn is_block_header(t: &str) -> bool {
    // `^[|>][-+0-9]*[ \t]*(?:#.*)?$` (dotAll).
    let b = t.as_bytes();
    if !matches!(b.first(), Some(b'|' | b'>')) {
        return false;
    }
    let mut i = 1;
    while i < b.len() && (b[i] == b'-' || b[i] == b'+' || b[i].is_ascii_digit()) {
        i += 1;
    }
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    i == b.len() || b[i] == b'#'
}

fn is_anchor_only(t: &str) -> bool {
    t.len() > 1
        && t.starts_with('&')
        && !t[1..]
            .bytes()
            .any(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r'))
}

struct Reader<'a> {
    src: &'a str,
    start: usize,
    end: usize,
    lines: Vec<String>,
    at: Vec<usize>,
    raw: Vec<usize>,
    i: usize,
}

impl<'a> Reader<'a> {
    fn new(src: &'a str, start: usize, end: usize, indent: &str) -> Self {
        let mut r = Reader {
            src,
            start,
            end,
            lines: Vec::new(),
            at: Vec::new(),
            raw: Vec::new(),
            i: 0,
        };
        let mut pos = start;
        loop {
            let e = line_end(src, pos).min(end);
            let mut text = &src[pos..e];
            let mut off = pos;
            if !indent.is_empty() && text.starts_with(indent) {
                text = &text[indent.len()..];
                off += indent.len();
            }
            r.lines.push(text.to_string());
            r.at.push(off);
            r.raw.push(pos);
            if e >= end {
                break;
            }
            pos = e + newline_at(src, e).max(1);
        }
        r
    }

    fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |s| s.as_str())
    }

    fn line_at(&self, i: usize) -> usize {
        self.at.get(i).copied().unwrap_or(self.end)
    }

    fn line_range_start(&self, i: usize) -> usize {
        self.line_at(i) + leading(self.line(i))
    }

    fn skip_blank(&mut self) {
        while self.i < self.lines.len() {
            let line = self.line(self.i);
            let t = trim_blanks(line);
            if !t.is_empty() && !t.starts_with('#') && (t != "---" || !line.starts_with('-')) {
                break;
            }
            self.i += 1;
        }
    }

    fn indent(&self, root: bool) -> R<usize> {
        let line = self.line(self.i);
        let b = line.as_bytes();
        let mut k = 0;
        while b.get(k) == Some(&b' ') {
            k += 1;
        }
        if b.get(k) == Some(&b'\t') {
            let lead = leading(line);
            let text = &line[lead..];
            if root && !is_seq_item(text) && split_key(text).is_none() && !is_block_header(text) {
                return Ok(lead);
            }
            return fail(
                "tabs are not allowed for indentation",
                self.line_at(self.i) + k,
            );
        }
        Ok(k)
    }

    fn line_of(&self, offset: usize, from: usize) -> usize {
        let mut i = from;
        while i + 1 < self.raw.len() && self.raw[i + 1] <= offset {
            i += 1;
        }
        i
    }

    fn assign(&self, target: &mut Map, key: String, value: Value, start: usize) -> R<()> {
        if UNSAFE_KEYS.contains(&key.as_str()) {
            return Ok(());
        }
        if target.contains(&key) {
            return fail(format!("duplicated mapping key `{key}`"), start);
        }
        target.insert(key, value);
        Ok(())
    }

    fn depth(&self, depth: usize, at: usize) -> R<()> {
        if depth > MAX_YAML_DEPTH {
            return fail(
                format!("nesting is deeper than {MAX_YAML_DEPTH} levels"),
                at,
            );
        }
        Ok(())
    }

    fn scalar(&self, raw: &str, at: usize) -> R<Value> {
        let s = trim_blanks(raw);
        match s {
            "" | "~" | "null" | "Null" | "NULL" => return Ok(Value::Null),
            "true" | "True" | "TRUE" => return Ok(Value::Bool(true)),
            "false" | "False" | "FALSE" => return Ok(Value::Bool(false)),
            _ => {}
        }
        let c = s.as_bytes()[0];
        if matches!(c, b'!' | b'&' | b'*') {
            return fail(NO_ANCHORS, at);
        }
        if c == b'@' || c == b'`' {
            return fail(
                format!("`{}` is reserved and cannot start a plain value", c as char),
                at,
            );
        }
        if c != b'-' && c != b'+' && c != b'.' && !c.is_ascii_digit() {
            return Ok(Value::Str(s.to_string()));
        }
        Ok(plain_number(s).map_or_else(|| Value::Str(s.to_string()), Value::Num))
    }

    fn plain_start(&self, text: &str, at: usize, after_key: bool) -> R<()> {
        let b = text.as_bytes();
        let c = b.first().copied();
        if matches!(c, Some(b'|' | b'>')) {
            return fail("a line break is expected", at);
        }
        if matches!(c, Some(b']' | b'{' | b'}' | b',' | b'%')) {
            return fail("bad indentation of a mapping entry", at);
        }
        if matches!(c, Some(b'-' | b'?'))
            && (is_space_or_break(b.get(1).copied())
                || ((c == Some(b'-') || after_key) && b.len() == 1))
        {
            return fail("bad indentation of a mapping entry", at);
        }
        Ok(())
    }

    fn printable(&self, start: usize, end: usize) -> R<()> {
        match non_printable(self.src, start, end) {
            Some(bad) => fail("the stream contains non-printable characters", bad),
            None => Ok(()),
        }
    }

    fn printable_quoted(&self, start: usize, end: usize) -> R<()> {
        for (i, &c) in self.src.as_bytes()[start..end].iter().enumerate() {
            if c < 0x20 && c != b'\t' && c != b'\n' && c != b'\r' {
                return fail("expected valid JSON character", start + i);
            }
        }
        Ok(())
    }

    fn skip(&self, mut pos: usize, limit: usize) -> usize {
        let s = self.src.as_bytes();
        while pos < limit {
            let c = s[pos];
            if is_space_or_break(Some(c)) {
                pos += 1;
            } else if c == b'#' && (pos == self.start || is_space_or_break(Some(s[pos - 1]))) {
                pos = line_end(self.src, pos).min(limit);
            } else {
                break;
            }
        }
        pos
    }

    fn flow(&self, pos: usize, limit: usize, stops: &str, depth: usize) -> R<(Value, usize)> {
        let s = self.src;
        let b = s.as_bytes();
        let mut pos = self.skip(pos, limit);
        let ch = b.get(pos).copied();
        let open = pos;
        if pos < limit && matches!(ch, Some(b'{' | b'[')) {
            self.depth(depth + 1, pos)?;
            let is_map = ch == Some(b'{');
            let close = if is_map { b'}' } else { b']' };
            let mut map = Map::new();
            let mut list = Vec::new();
            pos += 1;
            let mut separated = true;
            loop {
                pos = self.skip(pos, limit);
                if pos >= limit {
                    return fail(
                        format!(
                            "this `{}` is never closed with `{}`",
                            ch.unwrap() as char,
                            close as char
                        ),
                        open,
                    );
                }
                if b[pos] == close {
                    let v = if is_map {
                        Value::Obj(map)
                    } else {
                        Value::Arr(list)
                    };
                    return Ok((v, pos + 1));
                }
                if !separated {
                    return fail("missed comma between flow collection entries", pos);
                }
                if b[pos] == b',' {
                    return fail("expected the node content, but found ','", pos);
                }
                if is_map {
                    let key_at = pos;
                    let (key, p) = self.flow(pos, limit, ":,}", depth + 1)?;
                    pos = self.skip(p, limit);
                    let mut value = Value::Null;
                    if b.get(pos) == Some(&b':') {
                        let (v, p) = self.flow(pos + 1, limit, ",}", depth + 1)?;
                        value = v;
                        pos = p;
                    }
                    self.assign(&mut map, key_name(&key), value, key_at)?;
                } else {
                    let (v, p) = self.flow(pos, limit, ",]", depth + 1)?;
                    list.push(v);
                    pos = p;
                }
                pos = self.skip(pos, limit);
                separated = b.get(pos) == Some(&b',');
                if separated {
                    pos += 1;
                }
            }
        }
        if matches!(ch, Some(b'"' | b'\'')) {
            let dbl = ch == Some(b'"');
            let Some(next) = quoted_end(s, pos, limit) else {
                let kind = if dbl { "double" } else { "single" };
                return fail(format!("this {kind} quoted value is never closed"), open);
            };
            let raw = &s[pos + 1..next - 1];
            self.printable_quoted(pos + 1, next - 1)?;
            let value = if dbl {
                unescape_double(raw, open)?
            } else {
                fold(raw).replace("''", "'")
            };
            return Ok((Value::Str(value), next));
        }
        let in_flow = !stops.is_empty();
        if in_flow && matches!(ch, Some(b'>' | b'|' | b'%')) {
            return fail(
                format!(
                    "`{}` cannot start a plain value inside `{{…}}` or `[…]`",
                    ch.unwrap() as char
                ),
                pos,
            );
        }
        let flow_ind = |c: Option<u8>| matches!(c, Some(b',' | b'[' | b']' | b'{' | b'}'));
        if in_flow && matches!(ch, Some(b'-' | b'?')) {
            let next = b.get(pos + 1).copied();
            if pos + 1 >= limit || flow_ind(next) || (ch == Some(b'-') && is_space_or_break(next)) {
                return fail("missed comma between flow collection entries", pos);
            }
        }
        let mut end = pos;
        while end < limit {
            let c = b[end];
            let key_end = |n: Option<u8>| {
                matches!(
                    n,
                    Some(b' ' | b'\t' | b'\n' | b'\r' | b',' | b'[' | b']' | b'{' | b'}')
                )
            };
            if (stops.as_bytes().contains(&c)
                || (in_flow && ((c == b':' && stops.contains('}')) || flow_ind(Some(c)))))
                && (c != b':' || end + 1 >= limit || key_end(b.get(end + 1).copied()))
            {
                break;
            }
            if c == b'#' && end > pos && is_space_or_break(Some(b[end - 1])) {
                self.printable(pos, end)?;
                let value = self.scalar(&fold(trim_blanks(&s[pos..end])), pos)?;
                return Ok((value, line_end(s, end).min(limit)));
            }
            end += 1;
        }
        // `end` may sit inside a multi-byte character only if `limit` does; it never does.
        self.printable(pos, end)?;
        let value = self.scalar(&fold(trim_blanks(&s[pos..end])), pos)?;
        Ok((value, end))
    }

    fn block_scalar(&mut self, header: &str, parent_indent: isize) -> R<String> {
        let folded = header.starts_with('>');
        let chomp = if header.contains('-') {
            b'-'
        } else if header.contains('+') {
            b'+'
        } else {
            0
        };
        let explicit = header.bytes().find(|c| (b'1'..=b'9').contains(c));
        let mut indent: isize = explicit.map_or(-1, |d| parent_indent + isize::from(d - b'0'));
        let mut out: Vec<String> = Vec::new();
        while self.i < self.lines.len() {
            let line = self.line(self.i).to_string();
            if trim_blanks(&line).is_empty() {
                out.push(String::new());
                self.i += 1;
                continue;
            }
            let k = leading(&line) as isize;
            if indent == -1 {
                if k <= parent_indent {
                    break;
                }
                indent = k;
            }
            if k < indent {
                break;
            }
            let line_at = self.line_at(self.i);
            self.printable(line_at, line_at + line.len())?;
            out.push(line.get(indent as usize..).unwrap_or("").to_string());
            self.i += 1;
        }
        let mut trailing = 0;
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
            trailing += 1;
        }
        let blank = |l: &str| l.starts_with([' ', '\t']);
        let text = if folded {
            let mut text = String::new();
            for i in 0..out.len() {
                let cur = &out[i];
                if i > 0 {
                    let prev = &out[i - 1];
                    if cur.is_empty() {
                        text.push('\n');
                    } else if !prev.is_empty() {
                        text.push(if blank(prev) || blank(cur) { '\n' } else { ' ' });
                    }
                }
                text.push_str(cur);
            }
            text
        } else {
            out.join("\n")
        };
        if out.is_empty() {
            return Ok(if chomp == b'+' {
                "\n".repeat(trailing)
            } else {
                String::new()
            });
        }
        Ok(match chomp {
            b'-' => text,
            b'+' => text + &"\n".repeat(trailing + 1),
            _ => text + "\n",
        })
    }

    fn anchors_mapping(&self, text: &str, indent: isize) -> bool {
        if !is_anchor_only(text) {
            return false;
        }
        let mut j = self.i;
        while j < self.lines.len() && trim_blanks(self.line(j)).is_empty() {
            j += 1;
        }
        let line = self.line(j);
        leading(line) as isize > indent && split_key(trim_blanks(line)).is_some()
    }

    fn inline_value(
        &mut self,
        rest: &str,
        at: usize,
        indent: isize,
        depth: usize,
        after_key: bool,
    ) -> R<Value> {
        let first = rest.as_bytes().first().copied();
        if matches!(first, Some(b'|' | b'>')) && is_block_header(rest) {
            return Ok(Value::Str(self.block_scalar(rest, indent)?));
        }
        if matches!(first, Some(b'{' | b'[' | b'"' | b'\'')) {
            let (value, end) = self.flow(at, self.end, "", depth)?;
            return self.end_flow(value, end);
        }
        let body = strip_comment(rest);
        let mut text = trim_blanks(body).to_string();
        self.printable(at, at + text.len())?;
        if self.anchors_mapping(&text, indent) {
            return fail(NO_ANCHORS, at);
        }
        self.plain_start(&text, at, after_key)?;
        if let Some(ind) = mapping_indicator(&text, true) {
            return fail("bad indentation of a mapping entry", at + ind);
        }
        let mut commented = body.len() < rest.len();
        let mut broken = false;
        let tabs = indent < 0
            && !self
                .lines
                .get(self.i.wrapping_sub(1))
                .is_some_and(|l| l.starts_with(' '));
        while self.i < self.lines.len() {
            let line = self.line(self.i).to_string();
            if trim_blanks(&line).is_empty() {
                let mut j = self.i;
                while j < self.lines.len() && trim_blanks(self.line(j)).is_empty() {
                    j += 1;
                }
                if j >= self.lines.len() || leading(self.line(j)) as isize <= indent {
                    break;
                }
                text.extend(std::iter::repeat_n('\n', j - self.i));
                broken = true;
                self.i = j;
                continue;
            }
            if leading(&line) as isize <= indent {
                break;
            }
            let from = self.line_range_start(self.i);
            if line.as_bytes()[leading(&line)] == b'#' {
                commented = true;
                self.i += 1;
                continue;
            }
            if !tabs && line.starts_with('\t') {
                return fail("tab characters must not be used in indentation", from - 1);
            }
            if commented {
                return fail("bad indentation of a mapping entry", from);
            }
            let line_body = strip_comment(&line);
            let more = trim_blanks(line_body);
            if line_body.len() < line.len() {
                commented = true;
            }
            if let Some(colon) = mapping_indicator(more, false) {
                let at = if split_key(more).is_some() {
                    from
                } else {
                    from + colon
                };
                return fail("bad indentation of a mapping entry", at);
            }
            self.printable(from, from + more.len())?;
            if !broken {
                text.push(' ');
            }
            text.push_str(more);
            broken = false;
            self.i += 1;
        }
        let cut = text.trim_end_matches('\n').len();
        text.truncate(cut);
        self.scalar(&text, at)
    }

    fn end_flow(&mut self, value: Value, end: usize) -> R<Value> {
        let line = self.line_of(end, self.i.saturating_sub(1));
        let tail_end = line_end(self.src, end).min(self.end);
        let tail = strip_comment(&self.src[end..tail_end]);
        if !trim_blanks(tail).is_empty() {
            return fail("unexpected content after a value", end + leading(tail));
        }
        self.i = line + 1;
        Ok(value)
    }

    fn block(&mut self, min_indent: usize, depth: usize) -> R<Value> {
        self.skip_blank();
        if self.i >= self.lines.len() {
            return Ok(Value::Null);
        }
        let indent = self.indent(depth == 0)?;
        if indent < min_indent {
            return Ok(Value::Null);
        }
        let line_at = self.line_at(self.i) + indent;
        self.depth(depth + 1, line_at)?;
        let raw = self.line(self.i).to_string();
        let line = &raw[indent..];

        if is_seq_item(line) {
            let mut out = Vec::new();
            while self.i < self.lines.len() {
                self.skip_blank();
                if self.i >= self.lines.len() {
                    break;
                }
                if self.indent(false)? != indent {
                    break;
                }
                let cur = self.line(self.i)[indent..].to_string();
                if !is_seq_item(&cur) {
                    break;
                }
                let rest = &cur[1..];
                let pad = leading(rest) + 1;
                let rest_at = self.line_at(self.i) + indent + pad;
                let body = trim_blanks(strip_comment(rest));
                if body.is_empty() {
                    self.i += 1;
                    out.push(self.block(indent + 1, depth + 1)?);
                } else if split_key(body).is_some() || is_seq_item(body) {
                    let rewritten = " ".repeat(indent + pad) + &rest[pad - 1..];
                    self.lines[self.i] = rewritten;
                    out.push(self.block(indent + pad, depth + 1)?);
                } else {
                    self.i += 1;
                    let v = self.inline_value(
                        trim_blanks(rest),
                        rest_at,
                        indent as isize,
                        depth + 1,
                        false,
                    )?;
                    out.push(v);
                }
            }
            return Ok(Value::Arr(out));
        }

        if split_key(line).is_none() {
            self.i += 1;
            let tab = raw[..indent].find('\t').map_or(-1, |t| t as isize);
            let min = (min_indent as isize).max(tab);
            return self.inline_value(trim_blanks(line), line_at, min - 1, depth, false);
        }

        let mut out = Map::new();
        while self.i < self.lines.len() {
            self.skip_blank();
            if self.i >= self.lines.len() {
                break;
            }
            let k = self.indent(false)?;
            if k < indent {
                break;
            }
            if k > indent {
                return fail(
                    "bad indentation of a mapping entry",
                    self.line_range_start(self.i),
                );
            }
            let cur = self.line(self.i)[indent..].to_string();
            let Some((key_len, length)) = split_key(&cur) else {
                return fail(
                    "can not read a block mapping entry",
                    self.line_range_start(self.i),
                );
            };
            let key_at = self.line_at(self.i) + indent;
            let key = key_name(&self.flow(key_at, key_at + key_len, "", depth)?.0);
            let rest = &cur[length..];
            let rest_at = key_at + length;
            self.i += 1;
            let mut value = Value::Null;
            if trim_blanks(strip_comment(rest)).is_empty() {
                self.skip_blank();
                if self.i < self.lines.len() {
                    let next = self.indent(false)?;
                    let seq = is_seq_item(&self.line(self.i)[next..]);
                    if next > indent || (seq && next == indent) {
                        value = self.block(if seq { indent } else { indent + 1 }, depth + 1)?;
                    }
                }
            } else {
                value = self.inline_value(
                    trim_blanks(rest),
                    rest_at,
                    indent as isize,
                    depth + 1,
                    true,
                )?;
            }
            self.assign(&mut out, key, value, key_at)?;
        }
        Ok(Value::Obj(out))
    }

    fn read(&mut self) -> R<Value> {
        let mut from = self.skip(self.start, self.end);
        let l = self.line_of(from, 0);
        if from == self.line_at(l) && trim_blanks(self.line(l)) == "---" {
            from = self.skip(from + 3, self.end);
        }
        if from < self.end && matches!(byte(self.src, from), Some(b'{' | b'[')) {
            let (value, end) = self.flow(from, self.end, "", 0)?;
            if self.skip(end, self.end) >= self.end {
                return Ok(value);
            }
        }
        let value = self.block(0, 0)?;
        self.skip_blank();
        if self.i < self.lines.len() && trim_blanks(self.line(self.i)) != "..." {
            return fail(END_EXPECTED, self.line_range_start(self.i));
        }
        Ok(value)
    }
}

fn key_name(key: &Value) -> String {
    match key {
        Value::Str(s) => s.clone(),
        Value::Arr(a) => a
            .iter()
            .map(|v| v.js_string().unwrap_or_else(|| key_name(v)))
            .collect::<Vec<_>>()
            .join(","),
        Value::Obj(_) => "[object Object]".into(),
        v => v.js_string().unwrap_or_default(),
    }
}

/// Reads the YAML in `src[start..end]`, `indent` stripped from each line that has it.
pub(crate) fn parse_yaml(src: &str, start: usize, end: usize, indent: &str) -> R<Value> {
    if let Some(p) = src.as_bytes()[start..end].iter().position(|&c| c == 0) {
        return fail("null byte is not allowed in input", start + p);
    }
    Reader::new(src, start, end, indent).read()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn y(s: &str) -> Value {
        parse_yaml(s, 0, s.len(), "").unwrap()
    }

    #[test]
    fn reads_front_matter_shapes() {
        let v = y("title: Hi\nconfig:\n  theme: dark\n  pie:\n    textPosition: 0.5\n  list: [1, 'a', \"b\"]\n");
        assert_eq!(v.path("config.theme").and_then(Value::as_str), Some("dark"));
        assert_eq!(
            v.path("config.pie.textPosition").and_then(Value::as_f64),
            Some(0.5)
        );
        assert_eq!(
            v.path("config.list"),
            Some(&Value::Arr(vec![
                Value::Num(1.0),
                Value::Str("a".into()),
                Value::Str("b".into())
            ]))
        );
        let v = y("description: >-\n  Simple pie\n  chart.\nx: |\n  a\n  b\n");
        assert_eq!(
            v.get("description").and_then(Value::as_str),
            Some("Simple pie chart.")
        );
        assert_eq!(v.get("x").and_then(Value::as_str), Some("a\nb\n"));
        assert!(parse_yaml("a: 1\na: 2", 0, 9, "").is_err());
        assert!(parse_yaml("a: &x 1", 0, 7, "").is_err());
    }
}
