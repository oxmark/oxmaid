//! `core/src/parser-kit/source-view.ts`: the v12 source view (D114). What v12 did to a
//! diagram's text before its lexer saw it, without rewriting the source:
//!
//! 1. `cleanupText`: `="x"` → `='x'` inside every `<tag …>` (the quotes are marked, [`QUOTE`]);
//! 2. directives, then every line comment (`^\s*%%(?!{)[^\n]+\n?`), removed (holes);
//! 3. `encodeEntities`: the last `;` of a `style…:…#…;` (then `classDef…`) line dropped
//!    ([`DROP`], also a hole); `#name;` entities are decoded back by [`SourceView::cook`];
//! 4. with `brace_newline` (flowchart), `}\s*\n` collapsed to `}\n` by `cook`.
//!
//! Offsets are UTF-8 byte offsets. [`SourceView::text`] is the source with the holes cut out
//! (CRs kept); a lexer reads it and maps its offsets back with [`SourceView::source`].

use super::chars::{cp_at, is_space, is_word, space_len};
use crate::v13::core::text::entities::entity_at;
use std::borrow::Cow;

/// Mask bit: a `"` that v12 turned into `'` (an HTML attribute quote).
pub(crate) const QUOTE: u8 = 1;
/// Mask bit: a `;` that v12's `encodeEntities` dropped.
pub(crate) const DROP: u8 = 2;

/// A removed span of the source.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hole {
    pub start: usize,
    pub end: usize,
}

/// `SourceViewOptions`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SourceViewOptions {
    pub tag_quotes: bool,
    pub style_semicolons: bool,
    pub brace_newline: bool,
}

impl Default for SourceViewOptions {
    fn default() -> Self {
        SourceViewOptions {
            tag_quotes: true,
            style_semicolons: true,
            brace_newline: false,
        }
    }
}

/// `SourceView`.
#[derive(Debug, Clone)]
pub(crate) struct SourceView {
    /// The source with every hole cut out: the text v12's lexer saw (CRs as written).
    pub text: String,
    /// `(text start, source start)` of each kept run; empty when nothing was cut.
    runs: Vec<(usize, usize)>,
    /// The removed spans, in source order.
    pub holes: Vec<Hole>,
    /// [`QUOTE`] / [`DROP`] bits by source offset; empty when nothing is marked.
    mask: Vec<u8>,
    pub brace_newline: bool,
}

fn char_len(b: &[u8], i: usize) -> usize {
    cp_at(b, i).1.max(1)
}

/// `[^\n]` stops: LF and CR (`BREAKS`), or every regex line end (`LINE_ENDS`).
fn line_end_from(b: &[u8], q: usize, all: bool) -> usize {
    let mut i = q;
    while i < b.len() {
        match b[i] {
            b'\n' | b'\r' => return i,
            0xE2 if all
                && b.get(i + 1) == Some(&0x80)
                && matches!(b.get(i + 2), Some(0xA8 | 0xA9)) =>
            {
                return i
            }
            _ => i += 1,
        }
    }
    b.len()
}

/// `skipCrLf`.
fn skip_crlf(b: &[u8], e: usize, min: bool) -> usize {
    let mut n = e;
    if b.get(n) == Some(&b'\r') {
        n += 1;
    }
    if b.get(n) == Some(&b'\n') {
        n += 1;
    }
    if n == e && min {
        e + char_len(b, e)
    } else {
        n
    }
}

/// `holes`: the directives, plus the line comments v12 removed after them.
fn holes(src: &str, from: usize, directives: &[(usize, usize)]) -> Vec<Hole> {
    if directives.is_empty() && !src[from..].contains("%%") {
        return Vec::new();
    }
    let b = src.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let dir_at = |i: usize| {
        directives
            .binary_search_by_key(&i, |r| r.0)
            .ok()
            .map(|k| directives[k])
    };
    let holding = |e: usize| {
        let k = directives.partition_point(|r| r.0 <= e);
        (k > 0 && directives[k - 1].1 > e).then(|| directives[k - 1])
    };
    let past = |mut i: usize| {
        while let Some(r) = dir_at(i) {
            if r.1 <= i {
                break;
            }
            i = r.1;
        }
        i
    };
    let outside = |mut q: usize, all: bool| loop {
        let e = line_end_from(b, q, all);
        match holding(e) {
            Some(r) => q = r.1,
            None => return e,
        }
    };
    let mut ls = from;
    while ls < n {
        // `commentAt`.
        let mut q = past(ls);
        while q < n && space_len(b, q) > 0 {
            q = past(q + space_len(b, q));
        }
        let mut third = None;
        if b.get(q) == Some(&b'%') {
            let second = past(q + 1);
            if b.get(second) == Some(&b'%') {
                let t = past(second + 1);
                if t < n && b[t] != b'{' && b[t] != b'\n' && b[t] != b'\r' {
                    third = Some(t);
                }
            }
        }
        if let Some(t) = third {
            let e = skip_crlf(b, outside(t, false), false);
            out.push(Hole { start: ls, end: e });
            ls = e;
            continue;
        }
        let e = outside(ls, true);
        if e >= n {
            break;
        }
        ls = skip_crlf(b, e, true);
    }
    if directives.is_empty() {
        return out;
    }
    // `withDirectives`.
    let mut all = Vec::with_capacity(out.len() + directives.len());
    let mut k = 0;
    for &(start, end) in directives {
        if start < from {
            continue;
        }
        while k < out.len() && out[k].end <= start {
            all.push(out[k]);
            k += 1;
        }
        if let Some(h) = out.get(k) {
            if h.start <= start && end <= h.end {
                continue;
            }
            if h.start <= start {
                all.push(*h);
                k += 1;
            }
        }
        all.push(Hole { start, end });
    }
    all.extend_from_slice(&out[k..]);
    all
}

/// `cut`: `src` without the holes (sorted by start, maybe overlapping), and the kept runs.
fn cut(src: &str, removed: &[Hole]) -> (String, Vec<(usize, usize)>) {
    if removed.is_empty() {
        return (src.to_string(), Vec::new());
    }
    let mut text = String::with_capacity(src.len());
    let mut runs = Vec::with_capacity(removed.len() + 1);
    let mut at = 0;
    let mut keep = |to: usize, at: usize, text: &mut String| {
        if to > at {
            runs.push((text.len(), at));
            text.push_str(&src[at..to]);
        }
    };
    for h in removed {
        keep(h.start, at, &mut text);
        if h.end > at {
            at = h.end;
        }
    }
    keep(src.len(), at, &mut text);
    if runs.is_empty() {
        runs.push((0, 0));
    }
    (text, runs)
}

/// `markTagQuotes`: the source offsets of the `"` of `="…"` inside `<tag …>`.
fn tag_quotes(src: &str, from: usize, mark: &mut dyn FnMut(usize, u8)) {
    let b = src.as_bytes();
    let find = |c: u8, at: usize| {
        b[at.min(b.len())..]
            .iter()
            .position(|&x| x == c)
            .map(|p| p + at)
    };
    let mut gt: Option<usize> = None;
    let mut i = find(b'<', from);
    while let Some(lt) = i {
        if lt + 1 >= b.len() {
            break;
        }
        let next = src[lt + 1..].chars().next().map_or(0, u32::from);
        if next > 0xFFFF || !is_word(next) {
            i = find(b'<', lt + 1);
            continue;
        }
        if gt.is_none_or(|g| g < lt) {
            gt = find(b'>', lt);
        }
        let Some(g) = gt else { return };
        let mut j = lt + 1;
        while j < g {
            if b[j] == b'=' && b.get(j + 1) == Some(&b'"') {
                let mut close = j + 2;
                while close < g && b[close] != b'"' {
                    close += 1;
                }
                if close >= g {
                    break;
                }
                mark(j + 1, QUOTE);
                mark(close, QUOTE);
                j = close + 1;
            } else {
                j += 1;
            }
        }
        i = find(b'<', g + 1);
    }
}

/// `cleanupText` on `src[from..]`: `="x"` → `='x'` inside every `<tag …>`, one byte for one.
pub(crate) fn turn_tag_quotes(src: &str, from: usize) -> Cow<'_, str> {
    let mut parts: Option<String> = None;
    let mut at = 0;
    tag_quotes(src, from.min(src.len()), &mut |i, _| {
        let out = parts.get_or_insert_with(|| String::with_capacity(src.len()));
        out.push_str(&src[at..i]);
        out.push('\'');
        at = i + 1;
    });
    match parts {
        Some(mut out) => {
            out.push_str(&src[at..]);
            out.into()
        }
        None => src.into(),
    }
}

/// `markDroppedSemicolons` over `t` (the text with holes cut out, from `from`): the offsets in
/// `t` of each `;` that `encodeEntities` cut off a `style…:…#…;` or `classDef…` line.
fn dropped_semicolons(t: &str, from: usize) -> Vec<usize> {
    let mut drops: Vec<usize> = Vec::new();
    if !t[from..].contains("style") && !t[from..].contains("classDef") {
        return drops;
    }
    let b = t.as_bytes();
    let mut gone = vec![false; b.len()];
    let mut ls = from;
    while ls <= b.len() {
        let le = line_end_from(b, ls, true);
        for word in ["style", "classDef"] {
            let Some(k) = t[ls..le].find(word).map(|k| k + ls) else {
                continue;
            };
            // `findHashAfterColon`: a space between the `:` and the `#` resets the colon.
            let mut colon = false;
            let mut hash = None;
            let mut j = k + word.len();
            while j < le {
                if gone[j] {
                    j += 1;
                    continue;
                }
                let c = b[j];
                if c == b':' {
                    colon = true;
                } else if c == b'#' && colon {
                    hash = Some(j);
                    break;
                } else if space_len(b, j) > 0 {
                    colon = false;
                }
                j += char_len(b, j);
            }
            let Some(hash) = hash else { continue };
            let mut j = le;
            while j > hash + 1 {
                j -= 1;
                if b[j] == b';' && !gone[j] {
                    gone[j] = true;
                    drops.push(j);
                    break;
                }
            }
        }
        if le >= b.len() {
            break;
        }
        ls = le
            + if b[le] == b'\r' && b.get(le + 1) == Some(&b'\n') {
                2
            } else {
                char_len(b, le)
            };
    }
    drops
}

impl SourceView {
    /// `sourceView(src, from, directives, options)`: `directives` are the `%%{…}%%` ranges of
    /// preprocessing, sorted.
    pub(crate) fn new(
        src: &str,
        from: usize,
        directives: &[(usize, usize)],
        options: SourceViewOptions,
    ) -> SourceView {
        let from = from.min(src.len());
        let mut mask: Vec<u8> = Vec::new();
        let mut mark = |i: usize, bit: u8| {
            if mask.is_empty() {
                mask = vec![0; src.len()];
            }
            mask[i] |= bit;
        };
        if options.tag_quotes {
            tag_quotes(src, from, &mut mark);
        }
        let mut removed = holes(src, from, directives);
        if options.style_semicolons
            && src[from..].contains(';')
            && (!removed.is_empty()
                || src[from..].contains("style")
                || src[from..].contains("classDef"))
        {
            let (pre, runs) = cut(src, &removed);
            let source_of = |i: usize| map_source(&runs, i);
            // Holes start at or after `from`, so `from` is the same offset in the cut text.
            for d in dropped_semicolons(&pre, from) {
                mark(source_of(d), DROP);
            }
        }
        if !mask.is_empty() {
            let spans = removed.len();
            let mut k = 0;
            let mut extra = Vec::new();
            for (i, &m) in mask.iter().enumerate().skip(from) {
                if m & DROP == 0 {
                    continue;
                }
                while k < spans && removed[k].end <= i {
                    k += 1;
                }
                if k >= spans || removed[k].start > i {
                    extra.push(Hole {
                        start: i,
                        end: i + 1,
                    });
                }
            }
            if !extra.is_empty() {
                removed.extend(extra);
                removed.sort_by_key(|h| h.start);
            }
        }
        let (text, runs) = cut(src, &removed);
        SourceView {
            text,
            runs,
            holes: removed,
            mask,
            brace_newline: options.brace_newline,
        }
    }

    /// A view over holes a diagram computed itself (sorted by start, maybe overlapping) and a
    /// mask of [`QUOTE`] bits by source offset (empty for none): agentflow's, which keeps the
    /// comments v12 kept.
    pub(crate) fn from_parts(src: &str, holes: Vec<Hole>, mask: Vec<u8>) -> SourceView {
        let (text, runs) = cut(src, &holes);
        SourceView {
            text,
            runs,
            holes,
            mask,
            brace_newline: false,
        }
    }

    /// The [`QUOTE`] mask of `src[from..]` (`markTagQuotes`), empty when no quote is marked.
    pub(crate) fn tag_quote_mask(src: &str, from: usize) -> Vec<u8> {
        let mut mask: Vec<u8> = Vec::new();
        tag_quotes(src, from.min(src.len()), &mut |i, bit| {
            if mask.is_empty() {
                mask = vec![0; src.len()];
            }
            mask[i] |= bit;
        });
        mask
    }

    /// `markDroppedSemicolons` over `src` with `holes` cut out: the source offsets of the `;`s
    /// `encodeEntities` dropped.
    pub(crate) fn dropped_semicolons_of(src: &str, from: usize, holes: &[Hole]) -> Vec<usize> {
        let (pre, runs) = cut(src, holes);
        dropped_semicolons(&pre, from.min(pre.len()))
            .into_iter()
            .map(|d| map_source(&runs, d))
            .collect()
    }

    /// The source offset of `text[i]`.
    pub(crate) fn source(&self, i: usize) -> usize {
        map_source(&self.runs, i)
    }

    /// The source range of the token `text[a, b)`: the holes at its ends are left out.
    pub(crate) fn source_range(&self, a: usize, b: usize) -> (usize, usize) {
        let start = self.source(a);
        (start, if b > a { self.source(b - 1) + 1 } else { start })
    }

    /// `localOffset`: the first text offset whose source offset is at or after `at`.
    pub(crate) fn local(&self, at: usize) -> usize {
        if self.runs.is_empty() {
            return at;
        }
        let k = self.runs.partition_point(|r| r.1 <= at).max(1) - 1;
        let (t, s) = self.runs[k];
        if at < s {
            return t;
        }
        let end = self.runs.get(k + 1).map_or(self.text.len(), |r| r.0);
        (t + at - s).min(end)
    }

    /// Whether the `"` at text offset `i` was an attribute quote v12 turned into `'`.
    pub(crate) fn quoted(&self, i: usize) -> bool {
        !self.mask.is_empty()
            && self
                .mask
                .get(self.source(i))
                .is_some_and(|m| m & QUOTE != 0)
    }

    /// Whether any source offset in `[a, b)` is marked.
    fn marked(&self, a: usize, b: usize) -> bool {
        !self.mask.is_empty()
            && self.mask[a.min(self.mask.len())..b.min(self.mask.len())]
                .iter()
                .any(|&m| m != 0)
    }

    /// Whether text offsets `i` and `i + 1` are side by side in the source.
    fn adjacent(&self, i: usize) -> bool {
        self.runs.is_empty() || self.source(i + 1) == self.source(i) + 1
    }

    /// `cook`: the text v12's parser saw for the text range `[from, to)`: entity placeholders
    /// decoded back to `&name;` / `&#123;`, CRLF as LF, tag quotes as `'`, and with
    /// `brace_newline` `}\s*\n` collapsed.
    pub(crate) fn cook(&self, from: usize, to: usize) -> String {
        let text = self.text.as_bytes();
        let to = to.min(text.len());
        let from = from.min(to);
        let slice = &self.text[from..to];
        // `isPlainRange`: nothing that reads otherwise.
        let split = !self.runs.is_empty() && {
            let a = self.source(from);
            let b = if to > from {
                self.source(to - 1) + 1
            } else {
                a
            };
            b - a != to - from || (from > 0 && self.source(from - 1) + 1 != a)
        };
        if !split
            && !(self.brace_newline && from > 0 && text[from - 1] == b'}')
            && !slice.contains(['\r', '#'])
            && !(self.brace_newline && slice.contains('}'))
            && !(!self.mask.is_empty() && {
                let a = self.source(from);
                self.marked(a, a + (to - from))
            })
        {
            return slice.to_string();
        }
        let mut out = String::with_capacity(slice.len());
        let mut i = from;
        let mut run = from;
        while i < to {
            let c = text[i];
            if c == b'"' && self.quoted(i) {
                out.push_str(&self.text[run..i]);
                out.push('\'');
                i += 1;
                run = i;
            } else if c == b'\r' {
                out.push_str(&self.text[run..i]);
                out.push('\n');
                if text.get(i + 1) == Some(&b'\n') && self.adjacent(i) {
                    i += 1;
                }
                i += 1;
                run = i;
            } else if c == b'#' && entity_end(text, i, to).is_some() {
                let r = entity_end(text, i, to).unwrap_or(i);
                out.push_str(&self.text[run..i]);
                entity_ref(&mut out, &self.text[i + 1..r]);
                i = r + 1;
                run = i;
            } else if self.brace_newline
                && (c == b'}'
                    || (i == from && from > 0 && text[i - 1] == b'}' && space_len(text, i) > 0))
            {
                let brace = c == b'}';
                let at = if brace { i + 1 } else { i };
                let mut j = at;
                while j < to {
                    let l = space_len(text, j);
                    if l == 0 {
                        break;
                    }
                    j += l;
                }
                let nl = (at..j)
                    .rev()
                    .find(|&k| text[k] == b'\n' || text[k] == b'\r');
                if j >= text.len() {
                    // The blanks run to the end, where v12's appended line break was.
                    out.push_str(&self.text[run..i]);
                    if brace {
                        out.push('}');
                    }
                    i = j;
                    run = i;
                } else if let Some(nl) = nl {
                    let k = if text[nl] == b'\r' && text.get(nl + 1) == Some(&b'\n') {
                        nl + 1
                    } else {
                        nl
                    };
                    out.push_str(&self.text[run..i]);
                    if brace {
                        out.push('}');
                    }
                    out.push('\n');
                    i = k + 1;
                    run = i;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        out.push_str(&self.text[run..to.max(run)]);
        out
    }
}

fn map_source(runs: &[(usize, usize)], i: usize) -> usize {
    if runs.is_empty() {
        return i;
    }
    let k = runs.partition_point(|r| r.0 <= i).max(1) - 1;
    runs[k].1 + i - runs[k].0
}

/// `entityEnd`: the index of the `;` closing the `#name` entity at `i` (below `to`).
fn entity_end(text: &[u8], i: usize, to: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < to && is_word(u32::from(text[j])) {
        j += 1;
    }
    (j > i + 1 && j < to && text[j] == b';').then_some(j)
}

/// `entityRef`: `#name;` as v12 drew it, `&#123;` or `&name;`; a name core cannot decode stays
/// `#name;` (D561).
fn entity_ref(out: &mut String, name: &str) {
    if name.bytes().all(|c| c.is_ascii_digit()) {
        out.push_str("&#");
        out.push_str(name);
        out.push(';');
        return;
    }
    let r = format!("&{name};");
    if entity_at(&r, 0, false).is_some() {
        out.push_str(&r);
    } else {
        out.push('#');
        out.push_str(name);
        out.push(';');
    }
}

/// Whether `c` is regex `\s`, for callers that hold a decoded character.
pub(crate) fn is_space_char(c: char) -> bool {
    is_space(c as u32)
}
