//! The YAML subset front matter is read with: `core/src/preprocess/yaml.ts`, `yaml-text.ts`
//! and `yaml-scalar.ts`, with the `&anchor` and `*alias` reading of the YAML diagram
//! (`diagram-json/src/parser/yaml-reader/reader.ts`, [`parse_yaml_tree`]). The editors' reading
//! on after an error is not ported.
//!
//! js-yaml's JSON-schema reading of block and flow collections, quoted, plain and block scalars.
//! The first error stops the read, as in js-yaml; tags are errors, as are anchors, aliases and
//! duplicate keys outside a YAML diagram; `__proto__`, `constructor` and `prototype` keys are dropped, and nesting is capped at
//! [`MAX_YAML_DEPTH`]. Offsets are byte offsets into the source; every character the reader
//! decides on is ASCII, so they always fall on character boundaries.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::surrogates::{join_surrogates, lone_surrogate, surrogate_char};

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
const DUP_ANCHOR: &str = "duplication of an anchor property";
const ALIAS_PROPS: &str = "alias node should not have any properties";
/// How deep the sequences one key joins may nest, through their aliases.
const MAX_KEY_DEPTH: usize = 256;
const NO_ANCHORS: &str = "tags, anchors and aliases (`!`, `&`, `*`) are not supported";

/// How a scalar is written (`YamlScalarStyle`), as far as a reader of the tree asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    Quoted,
    Literal,
    Folded,
}

/// One entry of a mapping node: its key, where the key is written, and its value's node.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pair {
    pub key: String,
    pub key_range: Range<usize>,
    pub value: usize,
}

/// What a [`Node`] holds (`YamlNode`). Nodes refer to one another by index.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum NodeKind {
    Scalar { value: Value, style: Style },
    Seq(Vec<usize>),
    Map(Vec<Pair>),
    Alias { name: String, target: usize },
}

/// A node of the document. `range` is where a scalar or an alias is written; a collection has
/// only its start.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Node {
    pub kind: NodeKind,
    pub range: Range<usize>,
}

/// A document read by [`parse_yaml_tree`]: its nodes and the root's index. An alias may point
/// to a collection it is in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tree {
    pub nodes: Vec<Node>,
    pub root: usize,
}

/// The most text the aliases in the keys of one document may repeat.
const MAX_ALIAS_KEY_TEXT: usize = 1_000_000;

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
    let mut surrogates = false;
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
                Some(c) => out.push(char::from_u32(c).unwrap_or_else(|| {
                    surrogates = true;
                    surrogate_char(c)
                })),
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
    if surrogates {
        out = join_surrogates(&out);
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

/// `refNameEnd`: where the name after the `&` or `*` at `pos` ends.
fn ref_name_end(s: &str, pos: usize, limit: usize) -> usize {
    let stop = |&c: &u8| b" \t\n\r,[]{}".contains(&c);
    let from = (pos + 1).min(limit);
    let name = &s.as_bytes()[from..limit];
    from + name.iter().position(stop).unwrap_or(name.len())
}

struct Reader<'a> {
    src: &'a str,
    start: usize,
    end: usize,
    lines: Vec<String>,
    at: Vec<usize>,
    raw: Vec<usize>,
    i: usize,
    nodes: Vec<Node>,
    /// A YAML diagram's reader: anchors, aliases and duplicate keys are read.
    anchored: bool,
    anchors: HashMap<&'a str, usize>,
    /// The anchor read before the node it names.
    pending: Option<Anchor<'a>>,
    alias_key_text: usize,
}

/// `PendingAnchor`: an anchor's name and the offset after it.
#[derive(Clone, Copy)]
struct Anchor<'a> {
    name: &'a str,
    end: usize,
}

impl<'a> Reader<'a> {
    fn new(src: &'a str, start: usize, end: usize, indent: &str, anchored: bool) -> Self {
        let mut r = Reader {
            src,
            start,
            end,
            lines: Vec::new(),
            at: Vec::new(),
            raw: Vec::new(),
            i: 0,
            nodes: Vec::new(),
            anchored,
            anchors: HashMap::new(),
            pending: None,
            alias_key_text: 0,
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

    /// `openCol`: a collection's node, made before its entries are read so an alias in it can
    /// name it.
    fn open(&mut self, kind: NodeKind, at: usize) -> usize {
        self.push(kind, at..at)
    }

    fn push(&mut self, kind: NodeKind, range: Range<usize>) -> usize {
        self.nodes.push(Node { kind, range });
        let node = self.nodes.len() - 1;
        if let Some(anchor) = self.pending.take() {
            self.anchors.insert(anchor.name, node);
        }
        node
    }

    /// `leaf`.
    fn leaf(&mut self, value: Value, range: Range<usize>, style: Style) -> usize {
        self.push(NodeKind::Scalar { value, style }, range)
    }

    /// The node of a value that is not written: `null`.
    fn null(&mut self, at: usize) -> usize {
        self.leaf(Value::Null, at..at, Style::Plain)
    }

    fn add_item(&mut self, seq: usize, item: usize) {
        if let NodeKind::Seq(items) = &mut self.nodes[seq].kind {
            items.push(item);
        }
    }

    /// `assign`: stores an entry of `map`, refusing a duplicate key and dropping a prototype key.
    fn assign(&mut self, map: usize, pair: Pair) -> R<()> {
        if UNSAFE_KEYS.contains(&pair.key.as_str()) {
            return Ok(());
        }
        let anchored = self.anchored;
        if let NodeKind::Map(pairs) = &mut self.nodes[map].kind {
            if !anchored && pairs.iter().any(|p| p.key == pair.key) {
                return fail(
                    format!("duplicated mapping key `{}`", pair.key),
                    pair.key_range.start,
                );
            }
            pairs.push(pair);
        }
        Ok(())
    }

    /// `keyName`: the string a key's node stands for.
    fn key_name(&mut self, node: usize) -> R<String> {
        if !self.anchored {
            return Ok(key_name(&self.value(node)));
        }
        if let NodeKind::Scalar { value, .. } = &self.nodes[node].kind {
            return Ok(key_name(value));
        }
        let mut out = String::new();
        self.key_string(node, 0, &mut HashSet::new(), &mut out);
        self.alias_key_text += out.len();
        if self.alias_key_text > MAX_ALIAS_KEY_TEXT {
            return fail(
                "the mapping keys are too long",
                self.nodes[node].range.start,
            );
        }
        Ok(out)
    }

    /// `keyString`: a sequence met again adds nothing. JavaScript follows a chain of aliases
    /// until its stack is full, this one [`MAX_KEY_DEPTH`] sequences deep.
    fn key_string(&self, node: usize, depth: usize, seen: &mut HashSet<usize>, out: &mut String) {
        match &self.nodes[node].kind {
            NodeKind::Alias { target, .. } => self.key_string(*target, depth, seen, out),
            NodeKind::Map(_) => out.push_str("[object Object]"),
            NodeKind::Seq(items) => {
                if depth >= MAX_KEY_DEPTH || !seen.insert(node) {
                    return;
                }
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    if out.len() > MAX_ALIAS_KEY_TEXT {
                        return;
                    }
                    self.key_string(*item, depth + 1, seen, out);
                }
            }
            NodeKind::Scalar { value, .. } => out.push_str(&key_name(value)),
        }
    }

    /// The value of `node`, moved out of the tree. The nodes hold no alias, so it is a tree.
    fn value(&mut self, node: usize) -> Value {
        let kind = std::mem::replace(&mut self.nodes[node].kind, NodeKind::Seq(Vec::new()));
        match kind {
            NodeKind::Scalar { value, .. } => value,
            NodeKind::Seq(items) => Value::Arr(items.into_iter().map(|i| self.value(i)).collect()),
            NodeKind::Map(pairs) => Value::Obj(Map::from_vec(
                pairs
                    .into_iter()
                    .map(|p| (p.key, self.value(p.value)))
                    .collect(),
            )),
            NodeKind::Alias { .. } => Value::Null,
        }
    }

    // ---- anchors and aliases ------------------------------------------------------------

    /// `readRef`: the name after the `&` or `*` at `pos`.
    fn read_ref(&self, pos: usize, limit: usize, kind: &str) -> R<Anchor<'a>> {
        let end = ref_name_end(self.src, pos, limit);
        if end == pos + 1 {
            return fail(
                format!("name of an {kind} node must contain at least one character"),
                pos,
            );
        }
        self.printable(pos + 1, end)?;
        Ok(Anchor {
            name: &self.src[pos + 1..end],
            end,
        })
    }

    fn take_anchor(&self, pos: usize, limit: usize) -> R<Anchor<'a>> {
        if self.pending.is_some() {
            return fail(DUP_ANCHOR, pos);
        }
        self.read_ref(pos, limit, "anchor")
    }

    /// `emptyScalarAnchor`.
    fn empty_anchored(&mut self, anchor: Anchor<'a>) -> usize {
        self.pending = Some(anchor);
        self.null(anchor.end)
    }

    fn resolve_alias(&mut self, pos: usize, limit: usize) -> R<(usize, usize)> {
        if self.pending.is_some() {
            return fail(ALIAS_PROPS, pos);
        }
        let alias = self.read_ref(pos, limit, "alias")?;
        let Some(&target) = self.anchors.get(alias.name) else {
            return fail(format!("unidentified alias `{}`", alias.name), pos);
        };
        let name = alias.name.to_string();
        let node = self.push(NodeKind::Alias { name, target }, pos..alias.end);
        Ok((node, alias.end))
    }

    fn flow_anchored(
        &mut self,
        at: usize,
        limit: usize,
        stops: &str,
        depth: usize,
    ) -> R<(usize, usize)> {
        let anchor = self.take_anchor(at, limit)?;
        let cur = self.skip(anchor.end, limit);
        let ch = byte(self.src, cur).filter(|_| cur < limit);
        match ch {
            Some(b'&') => fail(DUP_ANCHOR, cur),
            Some(b'*') => fail(ALIAS_PROPS, cur),
            Some(c) if !stops.as_bytes().contains(&c) => {
                self.pending = Some(anchor);
                self.flow_value(cur, limit, stops, depth)
            }
            _ => Ok((self.empty_anchored(anchor), cur)),
        }
    }

    fn inline_alias(&mut self, at: usize) -> R<usize> {
        let (node, end) = self.resolve_alias(at, self.end)?;
        self.end_flow(node, end)
    }

    fn inline_anchored(&mut self, at: usize, indent: isize, depth: usize, key: bool) -> R<usize> {
        let line = self.i - 1;
        let line_end = self.line_at(line) + self.line(line).len();
        let anchor = self.take_anchor(at, line_end)?;
        let after = &self.src[anchor.end..line_end];
        let next_at = anchor.end + leading(after);
        let next = trim_blanks(after);
        if next.starts_with('&') {
            return fail(DUP_ANCHOR, next_at);
        }
        if trim_blanks(strip_comment(next)).is_empty() {
            return self.anchor_block_or_empty(anchor, indent, depth, key);
        }
        self.pending = Some(anchor);
        if next.starts_with('*') {
            return self.inline_alias(next_at);
        }
        self.inline_plain(next, next_at, indent, depth, key)
    }

    fn anchor_block_or_empty(
        &mut self,
        anchor: Anchor<'a>,
        indent: isize,
        depth: usize,
        after_key: bool,
    ) -> R<usize> {
        self.skip_blank();
        if self.i < self.lines.len() {
            let next = self.indent(false)?;
            let seq = after_key && is_seq_item(&self.line(self.i)[next..]);
            if next as isize > indent || (seq && next as isize == indent) {
                self.pending = Some(anchor);
                let min = if seq { indent } else { indent + 1 };
                return self.block_or_null(min.max(0) as usize, depth, anchor.end);
            }
        }
        Ok(self.empty_anchored(anchor))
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

    /// A flow value from `pos`, its anchor or alias read: its node and the offset after it.
    fn flow(&mut self, pos: usize, limit: usize, stops: &str, depth: usize) -> R<(usize, usize)> {
        if self.anchored {
            let at = self.skip(pos, limit);
            match byte(self.src, at).filter(|_| at < limit) {
                Some(b'*') => return self.resolve_alias(at, limit),
                Some(b'&') => return self.flow_anchored(at, limit, stops, depth),
                _ => {}
            }
        }
        self.flow_value(pos, limit, stops, depth)
    }

    fn flow_value(
        &mut self,
        pos: usize,
        limit: usize,
        stops: &str,
        depth: usize,
    ) -> R<(usize, usize)> {
        let s = self.src;
        let b = s.as_bytes();
        let mut pos = self.skip(pos, limit);
        let ch = b.get(pos).copied();
        let open = pos;
        if pos < limit && matches!(ch, Some(b'{' | b'[')) {
            self.depth(depth + 1, pos)?;
            let is_map = ch == Some(b'{');
            let close = if is_map { b'}' } else { b']' };
            let node = self.open(
                if is_map {
                    NodeKind::Map(Vec::new())
                } else {
                    NodeKind::Seq(Vec::new())
                },
                open,
            );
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
                    return Ok((node, pos + 1));
                }
                if !separated {
                    return fail("missed comma between flow collection entries", pos);
                }
                if b[pos] == b',' {
                    return fail("expected the node content, but found ','", pos);
                }
                if is_map {
                    let (key_node, p) = self.flow(pos, limit, ":,}", depth + 1)?;
                    let key_range = self.nodes[key_node].range.clone();
                    let key = self.key_name(key_node)?;
                    pos = self.skip(p, limit);
                    let value = if b.get(pos) == Some(&b':') {
                        let (v, p) = self.flow(pos + 1, limit, ",}", depth + 1)?;
                        pos = p;
                        v
                    } else {
                        self.null(key_range.end)
                    };
                    let pair = Pair {
                        key,
                        key_range,
                        value,
                    };
                    self.assign(node, pair)?;
                } else {
                    let (v, p) = self.flow(pos, limit, ",]", depth + 1)?;
                    self.add_item(node, v);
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
                let text = unescape_double(raw, open)?;
                if self.anchored {
                    text
                } else {
                    text.replace(|c| lone_surrogate(c).is_some(), "\u{fffd}")
                }
            } else {
                fold(raw).replace("''", "'")
            };
            let node = self.leaf(Value::Str(value), open..next, Style::Quoted);
            return Ok((node, next));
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
                let node = self.leaf(value, pos..trim_back(s, end, pos), Style::Plain);
                return Ok((node, line_end(s, end).min(limit)));
            }
            end += 1;
        }
        // `end` may sit inside a multi-byte character only if `limit` does; it never does.
        self.printable(pos, end)?;
        let value = self.scalar(&fold(trim_blanks(&s[pos..end])), pos)?;
        let node = self.leaf(value, pos..trim_back(s, end, pos), Style::Plain);
        Ok((node, end))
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
    ) -> R<usize> {
        match rest.as_bytes().first() {
            Some(b'&') if self.anchored => self.inline_anchored(at, indent, depth, after_key),
            Some(b'*') if self.anchored => self.inline_alias(at),
            _ => self.inline_plain(rest, at, indent, depth, after_key),
        }
    }

    fn inline_plain(
        &mut self,
        rest: &str,
        at: usize,
        indent: isize,
        depth: usize,
        after_key: bool,
    ) -> R<usize> {
        let first = rest.as_bytes().first().copied();
        if matches!(first, Some(b'|' | b'>')) && is_block_header(rest) {
            let value = Value::Str(self.block_scalar(rest, indent)?);
            let style = if first == Some(b'|') {
                Style::Literal
            } else {
                Style::Folded
            };
            return Ok(self.leaf(value, at..at, style));
        }
        if matches!(first, Some(b'{' | b'[' | b'"' | b'\'')) {
            let (node, end) = self.flow(at, self.end, "", depth)?;
            return self.end_flow(node, end);
        }
        let body = strip_comment(rest);
        let mut text = trim_blanks(body).to_string();
        let mut text_end = at + text.len();
        self.printable(at, text_end)?;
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
            text_end = from + more.len();
            self.i += 1;
        }
        let cut = text.trim_end_matches('\n').len();
        text.truncate(cut);
        let value = self.scalar(&text, at)?;
        Ok(self.leaf(value, at..text_end, Style::Plain))
    }

    fn end_flow(&mut self, node: usize, end: usize) -> R<usize> {
        let line = self.line_of(end, self.i.saturating_sub(1));
        let tail_end = line_end(self.src, end).min(self.end);
        let tail = strip_comment(&self.src[end..tail_end]);
        if !trim_blanks(tail).is_empty() {
            return fail("unexpected content after a value", end + leading(tail));
        }
        self.i = line + 1;
        Ok(node)
    }

    /// The block's node, or a `null` at `at` when there is none.
    fn block_or_null(&mut self, min_indent: usize, depth: usize, at: usize) -> R<usize> {
        match self.block(min_indent, depth)? {
            Some(node) => Ok(node),
            None => Ok(self.null(at)),
        }
    }

    fn block(&mut self, min_indent: usize, depth: usize) -> R<Option<usize>> {
        self.skip_blank();
        let indent = if self.i < self.lines.len() {
            Some(self.indent(depth == 0)?)
        } else {
            None
        };
        let Some(indent) = indent.filter(|&k| k >= min_indent) else {
            return Ok(self.pending.take().map(|a| self.empty_anchored(a)));
        };
        let line_at = self.line_at(self.i) + indent;
        if self.anchored && self.line(self.i)[indent..].starts_with('&') {
            // An anchor alone on its line names the block below it (`blockAnchorLine`).
            let end = self.line_at(self.i) + self.line(self.i).len();
            let anchor = self.take_anchor(line_at, end)?;
            if trim_blanks(strip_comment(&self.src[anchor.end..end])).is_empty() {
                self.i += 1;
                self.pending = Some(anchor);
                return self.block(indent, depth);
            }
        }
        self.depth(depth + 1, line_at)?;
        let raw = self.line(self.i).to_string();
        let line = &raw[indent..];

        if is_seq_item(line) {
            let node = self.open(NodeKind::Seq(Vec::new()), line_at);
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
                let item = if body.is_empty() {
                    self.i += 1;
                    self.block_or_null(indent + 1, depth + 1, rest_at - pad + 1)?
                } else if split_key(body).is_some() || is_seq_item(body) {
                    let rewritten = " ".repeat(indent + pad) + &rest[pad - 1..];
                    self.lines[self.i] = rewritten;
                    self.block_or_null(indent + pad, depth + 1, rest_at - pad + 1)?
                } else {
                    self.i += 1;
                    self.inline_value(
                        trim_blanks(rest),
                        rest_at,
                        indent as isize,
                        depth + 1,
                        false,
                    )?
                };
                self.add_item(node, item);
            }
            return Ok(Some(node));
        }

        if split_key(line).is_none() {
            self.i += 1;
            let tab = raw[..indent].find('\t').map_or(-1, |t| t as isize);
            let min = (min_indent as isize).max(tab);
            return self
                .inline_value(trim_blanks(line), line_at, min - 1, depth, false)
                .map(Some);
        }

        let node = self.open(NodeKind::Map(Vec::new()), line_at);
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
            let (key_node, _) = self.flow(key_at, key_at + key_len, "", depth)?;
            let key = self.key_name(key_node)?;
            let rest = &cur[length..];
            let rest_at = key_at + length;
            self.i += 1;
            let mut value = None;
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
                value = Some(self.inline_value(
                    trim_blanks(rest),
                    rest_at,
                    indent as isize,
                    depth + 1,
                    true,
                )?);
            }
            let value = match value {
                Some(v) => v,
                None => self.null(rest_at),
            };
            let pair = Pair {
                key,
                key_range: key_at..key_at + key_len,
                value,
            };
            self.assign(node, pair)?;
        }
        Ok(Some(node))
    }

    fn read(&mut self) -> R<usize> {
        let mut from = self.skip(self.start, self.end);
        let l = self.line_of(from, 0);
        if from == self.line_at(l) && trim_blanks(self.line(l)) == "---" {
            from = self.skip(from + 3, self.end);
        }
        // `flowAt`: a root collection may have an anchor.
        let mut flow_at = from;
        if self.anchored && from < self.end && byte(self.src, from) == Some(b'&') {
            flow_at = self.skip(ref_name_end(self.src, from, self.end), self.end);
        }
        if flow_at < self.end && matches!(byte(self.src, flow_at), Some(b'{' | b'[')) {
            let (node, end) = self.flow(from, self.end, "", 0)?;
            if self.skip(end, self.end) >= self.end {
                return Ok(node);
            }
            self.nodes.clear();
            self.anchors.clear();
            self.pending = None;
        }
        let node = self.block_or_null(0, 0, self.start)?;
        self.skip_blank();
        if self.i < self.lines.len() && trim_blanks(self.line(self.i)) != "..." {
            return fail(END_EXPECTED, self.line_range_start(self.i));
        }
        Ok(node)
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
    no_null_byte(src, start, end)?;
    let mut reader = Reader::new(src, start, end, indent, false);
    let root = reader.read()?;
    Ok(reader.value(root))
}

fn no_null_byte(src: &str, start: usize, end: usize) -> R<()> {
    match src.as_bytes()[start..end].iter().position(|&c| c == 0) {
        Some(p) => fail("null byte is not allowed in input", start + p),
        None => Ok(()),
    }
}

/// `parseYamlDocument` with a YAML diagram's options: the node tree of `src[start..end]`, with
/// `&anchor` and `*alias` nodes and with duplicate keys kept in source order.
pub(crate) fn parse_yaml_tree(src: &str, start: usize, end: usize, indent: &str) -> R<Tree> {
    no_null_byte(src, start, end)?;
    let mut reader = Reader::new(src, start, end, indent, true);
    let root = reader.read()?;
    Ok(Tree {
        nodes: reader.nodes,
        root,
    })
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

    #[test]
    fn reads_anchors_and_aliases_into_a_tree() {
        let src = "a: &x\n  k: 1\nb: *x\na: [&s 2, *s]\n";
        let tree = parse_yaml_tree(src, 0, src.len(), "").unwrap();
        let NodeKind::Map(pairs) = &tree.nodes[tree.root].kind else {
            panic!("a mapping");
        };
        let keys: Vec<&str> = pairs.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["a", "b", "a"]);
        assert_eq!(
            tree.nodes[pairs[1].value].kind,
            NodeKind::Alias {
                name: "x".into(),
                target: pairs[0].value
            }
        );
        // A collection may hold itself.
        let cyclic = parse_yaml_tree("&r [*r]", 0, 7, "").unwrap();
        assert!(matches!(&cyclic.nodes[cyclic.root].kind, NodeKind::Seq(i) if i.len() == 1));
        for bad in [
            "a: *x",
            "a: &x &y 1",
            "a: !t 1",
            "a: &x 1\nb: &y *x",
            "a: & 1",
        ] {
            assert!(parse_yaml_tree(bad, 0, bad.len(), "").is_err(), "{bad}");
        }
    }
}
