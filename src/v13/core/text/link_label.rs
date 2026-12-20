//! Inline links in labels: `packages/core/src/text/link-label.ts`. Linear-time scanners for
//! HTML `<a …>` / `</a>` and Markdown `[text](url)` (also read for `![alt](url)`); URLs pass
//! through `check_url` and targets through `check_link_target`.
//!
//! Positions are byte offsets into the line (JavaScript's are UTF-16 units): every delimiter
//! is ASCII, so the scans stop at the same characters.

use std::collections::HashMap;
use std::rc::Rc;

use super::entities::{decode_entities, decode_xml_entities};
use super::inline::LinkConfig;
use crate::v13::core::svg::fragment::LabelLink;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::core::svg::url::{check_link_target, check_url};

const MAX_PARENS: i32 = 32;

/// `RE_ESCAPABLE`: the ASCII punctuation a backslash escapes in Markdown labels.
pub(crate) fn is_escapable(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// `LinkLabelContext`: one label's link state, kept across its lines.
#[derive(Debug)]
pub(crate) struct LinkContext<'a> {
    pub cfg: &'a LinkConfig,
    /// Inside `<a>` … `</a>`.
    pub open: bool,
    /// The open `<a>`'s link, when its URL was kept.
    pub link: Option<Rc<LabelLink>>,
    /// A link was made (for `onNestedLink`).
    pub used: bool,
}

impl<'a> LinkContext<'a> {
    /// `linkContext`.
    pub(crate) fn new(cfg: &'a LinkConfig) -> Self {
        LinkContext {
            cfg,
            open: false,
            link: None,
            used: false,
        }
    }
}

/// `MdLink`: a Markdown `[label](dest "title")`'s label, destination, title and end.
#[derive(Debug, Clone)]
pub(crate) struct MdLink {
    pub label: String,
    pub dest: String,
    pub title: Option<String>,
    pub next: usize,
}

/// `LineMarks`: per-line indexes that keep the scans linear.
#[derive(Debug, Default)]
pub(crate) struct LineMarks {
    last_gt: Option<Option<usize>>,
    last_paren: Option<Option<usize>>,
    links: Option<HashMap<usize, MdLink>>,
}

impl LineMarks {
    fn last_gt(&mut self, source: &str) -> Option<usize> {
        *self.last_gt.get_or_insert_with(|| source.rfind('>'))
    }

    fn last_paren(&mut self, source: &str) -> Option<usize> {
        *self.last_paren.get_or_insert_with(|| source.rfind(')'))
    }
}

/// `a < lastIndexOf(…)`, where -1 is "none".
fn before(a: usize, last: Option<usize>) -> bool {
    last.is_some_and(|l| a < l)
}

fn char_at(s: &str, i: usize) -> Option<char> {
    s.get(i..).and_then(|r| r.chars().next())
}

fn next_char(s: &str, i: usize) -> usize {
    i + char_at(s, i).map_or(1, char::len_utf8)
}

/// `tagEnd`: the index just past the `>` of a tag at `at` whose body starts at `body`, or
/// `None` when it is not closed (a `<`, or `stop_at`, outside quotes ends the search).
pub(crate) fn tag_end(
    source: &str,
    at: usize,
    body: usize,
    marks: &mut LineMarks,
    stop_at: Option<u8>,
) -> Option<usize> {
    if !before(at, marks.last_gt(source)) {
        return None;
    }
    let b = source.as_bytes();
    let mut quote = 0u8;
    for (i, &ch) in b.iter().enumerate().skip(body) {
        if quote != 0 {
            if ch == quote {
                quote = 0;
            }
        } else if ch == b'"' || ch == b'\'' {
            quote = ch;
        } else if ch == b'>' {
            return Some(i + 1);
        } else if ch == b'<' || Some(ch) == stop_at {
            return None;
        }
    }
    None
}

fn is_name_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c == b':'
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b':' | b'.' | b'-')
}

fn skip_space(s: &str, mut i: usize) -> usize {
    while let Some(c) = char_at(s, i).filter(|&c| is_js_space(c)) {
        i += c.len_utf8();
    }
    i
}

/// One `RE_ATTR` match: the name, its value (if any) and where the match and value start.
pub(crate) struct AttrMatch<'s> {
    pub name: &'s str,
    pub value: Option<&'s str>,
    /// Where the match starts.
    pub start: usize,
    /// Where the value starts (past its opening quote).
    pub value_at: usize,
}

/// `body.matchAll(RE_ATTR)`: `name`, then optionally `= "v"`, `= 'v'` or `= v`.
pub(crate) fn attr_matches(body: &str) -> Vec<AttrMatch<'_>> {
    let b = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !is_name_start(b[i]) {
            i = next_char(body, i);
            continue;
        }
        let start = i;
        let mut j = i + 1;
        while j < b.len() && is_name_char(b[j]) {
            j += 1;
        }
        let name = &body[start..j];
        let mut end = j;
        let mut value = None;
        let mut value_at = j;
        let e = skip_space(body, j);
        if b.get(e) == Some(&b'=') {
            let v = skip_space(body, e + 1);
            match b.get(v) {
                Some(&q @ (b'"' | b'\'')) => {
                    if let Some(p) = body[v + 1..].find(q as char) {
                        value = Some(&body[v + 1..v + 1 + p]);
                        value_at = v + 1;
                        end = v + p + 2;
                    }
                }
                Some(_) => {
                    let mut k = v;
                    while let Some(c) = char_at(body, k) {
                        if is_js_space(c) || matches!(c, '"' | '\'' | '<' | '>' | '`') {
                            break;
                        }
                        k += c.len_utf8();
                    }
                    if k > v {
                        value = Some(&body[v..k]);
                        value_at = v;
                        end = k;
                    }
                }
                None => {}
            }
        }
        out.push(AttrMatch {
            name,
            value,
            start,
            value_at,
        });
        i = end;
    }
    out
}

/// `parseTagAttrs`: lowercased names with a value, the first occurrence winning.
pub(crate) fn parse_tag_attrs(body: &str) -> Vec<(String, &str)> {
    let mut out: Vec<(String, &str)> = Vec::new();
    for m in attr_matches(body) {
        let Some(v) = m.value else { continue };
        let name = m.name.to_ascii_lowercase();
        if !out.iter().any(|(n, _)| *n == name) {
            out.push((name, v));
        }
    }
    out
}

/// The value of `name` in parsed attributes.
pub(crate) fn attr<'s>(attrs: &[(String, &'s str)], name: &str) -> Option<&'s str> {
    attrs.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
}

/// `resolveLink`.
fn resolve_link(
    href: Option<&str>,
    target: Option<&str>,
    title: Option<String>,
    ctx: &mut LinkContext<'_>,
) -> Option<Rc<LabelLink>> {
    let raw = js_trim(href?);
    if raw.is_empty() || ctx.cfg.ascii {
        return None;
    }
    let safe = check_url(raw, ctx.cfg.security, ctx.cfg.schemes.as_deref())?;
    let t = check_link_target(target.map(js_trim)).unwrap_or("_blank");
    ctx.used = true;
    Some(Rc::new(LabelLink {
        href: safe,
        target: Some(t),
        title: title.filter(|t| !t.is_empty()),
    }))
}

/// `RE_HTML_TAG` (sticky): `<` and a tag name followed by a space, `/` or `>`; its end.
fn html_tag_name_end(source: &str, i: usize) -> Option<usize> {
    let b = source.as_bytes();
    if b.get(i) != Some(&b'<') || !b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut j = i + 2;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'_' | b':' | b'-')) {
        j += 1;
    }
    let c = char_at(source, j)?;
    (is_js_space(c) || c == '/' || c == '>').then_some(j)
}

fn html_tag_end(source: &str, i: usize, marks: &mut LineMarks) -> usize {
    let Some(body) = html_tag_name_end(source, i) else {
        return i;
    };
    match tag_end(source, i, body, marks, Some(b']')) {
        Some(end) => end - 1,
        None => i,
    }
}

/// `skipInBracket`: where the bracket scan resumes (it then steps past that character).
fn skip_in_bracket(source: &str, i: usize, ch: u8, marks: &mut LineMarks) -> usize {
    match ch {
        b'\\' => {
            if i + 1 < source.len() {
                i + 1
            } else {
                i
            }
        }
        b'`' => match source[i + 1..].find('`') {
            Some(p) if p > 0 => i + 1 + p,
            _ => i,
        },
        b'<' => html_tag_end(source, i, marks),
        _ => i,
    }
}

fn bracket_map(source: &str, marks: &mut LineMarks) -> HashMap<usize, MdLink> {
    let b = source.as_bytes();
    let mut stack: Vec<usize> = Vec::new();
    let mut links = HashMap::new();
    let last_paren = marks.last_paren(source);
    let mut i = 0;
    while i < b.len() {
        let ch = b[i];
        if ch == b'[' {
            stack.push(i);
        } else if ch == b']' && !stack.is_empty() {
            let open = stack.pop().unwrap_or(0);
            let tail = if before(i, last_paren) && b.get(i + 1) == Some(&b'(') {
                md_link_tail(source, i + 2)
            } else {
                None
            };
            if let Some((dest, title, next)) = tail {
                links.insert(
                    open,
                    MdLink {
                        label: source[open + 1..i].to_string(),
                        dest,
                        title,
                        next,
                    },
                );
                i = next;
                continue;
            }
        } else {
            i = skip_in_bracket(source, i, ch, marks);
        }
        i = next_char(source, i);
    }
    links
}

fn skip_blanks(source: &str, from: usize) -> usize {
    let b = source.as_bytes();
    let mut i = from;
    while matches!(b.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    i
}

/// `escapedAt`: the character a backslash at `i` escapes.
fn escaped_at(source: &str, i: usize) -> Option<char> {
    if source.as_bytes().get(i) != Some(&b'\\') {
        return None;
    }
    char_at(source, i + 1).filter(|&c| is_escapable(c))
}

/// `scanDelimited`: the text from past `from` up to `end`, escapes resolved, and the index
/// past `end`.
fn scan_delimited(
    source: &str,
    from: usize,
    end: u8,
    forbid: Option<u8>,
) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut i = next_char(source, from);
    while let Some(c) = char_at(source, i) {
        if c as u32 == u32::from(end) {
            return Some((out, i + 1));
        }
        if forbid.is_some_and(|f| c as u32 == u32::from(f)) || c == '\n' || c == '\r' {
            return None;
        }
        if let Some(e) = escaped_at(source, i) {
            out.push(e);
            i += 1 + e.len_utf8();
            continue;
        }
        out.push(c);
        i += c.len_utf8();
    }
    None
}

fn scan_bare_dest(source: &str, from: usize) -> Option<(String, usize)> {
    let mut dest = String::new();
    let mut depth = 0i32;
    let mut i = from;
    while let Some(c) = char_at(source, i) {
        if is_js_space(c) || (c == ')' && depth == 0) {
            break;
        }
        if let Some(e) = escaped_at(source, i) {
            dest.push(e);
            i += 1 + e.len_utf8();
            continue;
        }
        depth += i32::from(c == '(') - i32::from(c == ')');
        if depth > MAX_PARENS {
            return None;
        }
        dest.push(c);
        i += c.len_utf8();
    }
    (depth == 0).then_some((dest, i))
}

fn md_link_tail(source: &str, from: usize) -> Option<(String, Option<String>, usize)> {
    let b = source.as_bytes();
    let s = skip_blanks(source, from);
    let dest = if b.get(s) == Some(&b'<') {
        scan_delimited(source, s, b'>', Some(b'<'))
    } else {
        scan_bare_dest(source, s)
    }?;
    if js_trim(&dest.0).is_empty() {
        return None;
    }
    let p = skip_blanks(source, dest.1);
    let q = b.get(p).copied();
    let mut title = None;
    let mut end = p;
    if p > dest.1 && matches!(q, Some(b'"' | b'\'')) {
        let t = scan_delimited(source, p, q.unwrap_or(b'"'), None)?;
        title = Some(decode_entities(&t.0));
        end = skip_blanks(source, t.1);
    }
    (b.get(end) == Some(&b')')).then(|| (decode_xml_entities(&dest.0), title, end + 1))
}

/// `mdLinkAt`: the Markdown `[label](dest "title")` whose `[` is at `at`.
pub(crate) fn md_link_at(source: &str, at: usize, marks: &mut LineMarks) -> Option<MdLink> {
    if !before(at, marks.last_paren(source)) {
        return None;
    }
    if marks.links.is_none() {
        let map = bracket_map(source, marks);
        marks.links = Some(map);
    }
    marks.links.as_ref()?.get(&at).cloned()
}

/// `readMdLink`: the link text, its link (when its URL is kept) and its end, for a Markdown
/// link at `[` (`i`) outside an `<a>`.
pub(crate) fn read_md_link(
    source: &str,
    i: usize,
    marks: &mut LineMarks,
    ctx: Option<&mut LinkContext<'_>>,
) -> Option<(String, Option<Rc<LabelLink>>, usize)> {
    let ctx = ctx?;
    if ctx.open {
        return None;
    }
    let found = md_link_at(source, i, marks)?;
    if found.label.is_empty() {
        return None;
    }
    let link = resolve_link(Some(&found.dest), None, found.title, ctx);
    Some((found.label, link, found.next))
}

/// `RE_A_OPEN` (sticky, case-insensitive): `<a` followed by a space or `>`.
fn a_open_at(source: &str, i: usize) -> bool {
    let b = source.as_bytes();
    b.get(i) == Some(&b'<')
        && matches!(b.get(i + 1), Some(b'a' | b'A'))
        && char_at(source, i + 2).is_some_and(|c| is_js_space(c) || c == '>')
}

/// `RE_A_CLOSE` (sticky, case-insensitive): `</a\s*>`; its end.
fn a_close_at(source: &str, i: usize) -> Option<usize> {
    let b = source.as_bytes();
    if b.get(i) != Some(&b'<')
        || b.get(i + 1) != Some(&b'/')
        || !matches!(b.get(i + 2), Some(b'a' | b'A'))
    {
        return None;
    }
    let j = skip_space(source, i + 3);
    (b.get(j) == Some(&b'>')).then_some(j + 1)
}

/// What [`scan_anchor_at`] found: an `<a>` or `</a>` that ends at `next`, after which the
/// caller has flushed its text.
pub(crate) enum Anchor {
    Open(usize),
    Close(usize),
}

/// `scanAnchorAt`: an `<a …>` (outside a link) or `</a>` (inside one) at `i`. The caller
/// flushes its pending text first, then calls [`apply_anchor`].
pub(crate) fn scan_anchor_at(
    source: &str,
    i: usize,
    marks: &mut LineMarks,
    ctx: Option<&LinkContext<'_>>,
) -> Option<Anchor> {
    let ctx = ctx?;
    if ctx.open {
        return a_close_at(source, i).map(Anchor::Close);
    }
    if !a_open_at(source, i) {
        return None;
    }
    tag_end(source, i, i + 2, marks, None).map(Anchor::Open)
}

/// The state change of an anchor [`scan_anchor_at`] found at `i`; the index past it.
pub(crate) fn apply_anchor(
    source: &str,
    i: usize,
    found: Anchor,
    ctx: &mut LinkContext<'_>,
) -> usize {
    match found {
        Anchor::Close(next) => {
            ctx.open = false;
            ctx.link = None;
            next
        }
        Anchor::Open(next) => {
            let a = parse_tag_attrs(&source[i + 2..next - 1]);
            ctx.open = true;
            let href = attr(&a, "href").map(decode_xml_entities);
            let title = attr(&a, "title").map(decode_entities);
            ctx.link = resolve_link(href.as_deref(), attr(&a, "target"), title, ctx);
            next
        }
    }
}
