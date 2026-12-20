//! The treeView parser.
//!
//! Ports `src/parser/{lexer,parser,box,convert,normalise,text,detect,tokens}.ts` of
//! `@mermaid-js/diagram-treeview`, with the part of core's `parser-kit/source-view.ts` it needs.
//! The lexer reads the text v12's Langium lexer saw: directives and comment lines cut out, line
//! breaks as LF, tag-attribute quotes as `'`, leading blanks trimmed, then v12's box-drawing
//! pass (pasted `tree(1)` output as indented lines). The grammar is `treeView.langium`:
//!
//! ```text
//! TreeView: "treeView-beta" (ACC_DESCR | ACC_TITLE | TITLE)* TreeNode* EOF
//! TreeNode: INDENTATION? (QUOTED_NAME | BARE_NAME)
//!           (CLASS_ANNOTATION | ICON_ANNOTATION | DESC_ANNOTATION)*
//! ```
//!
//! Line breaks end nothing. Every error diagnostic rejects the render, so the first is returned.

use super::{TreeNode, TreeViewModel};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{diagram_start, is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::entities::entity_at;
use crate::v13::shared::parser::common_values::{acc_descr_value, acc_title_value};
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Header,
    AccDescr,
    AccTitle,
    Title,
    Class,
    Icon,
    Desc,
    Indentation,
    Quoted,
    Bare,
    Comment,
    Newline,
    Error,
}

struct Token {
    kind: T,
    start: usize,
    end: usize,
}

const HEADER: &str = "treeView";
const HEADER_BETA: &str = "treeView-beta";

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_break(c: char) -> bool {
    c == '\n' || c == '\r'
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn starts_with(t: &[char], at: usize, word: &str) -> bool {
    (at..).zip(word.chars()).all(|(i, w)| t.get(i) == Some(&w))
}

// ---- the source view ------------------------------------------------------------------

/// The body with directives cut out and CRLF and CR folded to LF.
fn without_directives(src: &str, pre: &Preprocessed) -> Vec<char> {
    let mut out = Vec::new();
    let mut at = pre.body_start.min(src.len());
    for d in &pre.directives {
        if d.range.end <= at {
            continue;
        }
        let start = d.range.start.max(at).min(src.len());
        out.extend(src[at..start].chars());
        at = d.range.end.min(src.len());
    }
    out.extend(src[at..].chars());
    let mut folded = Vec::with_capacity(out.len());
    let mut i = 0;
    while i < out.len() {
        if out[i] == '\r' {
            folded.push('\n');
            if out.get(i + 1) == Some(&'\n') {
                i += 1;
            }
        } else {
            folded.push(out[i]);
        }
        i += 1;
    }
    folded
}

/// `^\s*%%(?!{)[^\n]+\n?` (multiline) cut out.
fn without_comments(t: Vec<char>) -> Vec<char> {
    let n = t.len();
    let mut keep = vec![true; n];
    let mut any = false;
    let mut ls = 0;
    while ls < n {
        let mut q = ls;
        while q < n && is_space(t[q]) {
            q += 1;
        }
        if q + 2 < n && t[q] == '%' && t[q + 1] == '%' && t[q + 2] != '{' && t[q + 2] != '\n' {
            let mut e = q + 2;
            while e < n && t[e] != '\n' {
                e += 1;
            }
            if e < n {
                e += 1;
            }
            keep[ls..e].iter_mut().for_each(|k| *k = false);
            any = true;
            ls = e;
            continue;
        }
        match (ls..n).find(|&i| is_line_end(t[i])) {
            Some(e) => ls = e + 1,
            None => break,
        }
    }
    if !any {
        return t;
    }
    t.into_iter()
        .zip(keep)
        .filter_map(|(c, k)| k.then_some(c))
        .collect()
}

/// `encodeEntities`'s semicolon drops: on a line with `style…:\S*#…;` (then `classDef…`), the
/// last `;` after the `#` is cut out.
fn without_style_semicolons(t: Vec<char>) -> Vec<char> {
    if !t.contains(&';') {
        return t;
    }
    let n = t.len();
    let mut gone = vec![false; n];
    let mut any = false;
    let mut ls = 0;
    while ls <= n {
        let le = (ls..n).find(|&i| is_line_end(t[i])).unwrap_or(n);
        for word in ["style", "classDef"] {
            let Some(k) = (ls..le).find(|&i| starts_with(&t[..le], i, word)) else {
                continue;
            };
            let mut colon = false;
            let mut hash = None;
            for (j, &c) in t.iter().enumerate().take(le).skip(k + word.len()) {
                if gone[j] {
                    continue;
                }
                if c == ':' {
                    colon = true;
                } else if c == '#' && colon {
                    hash = Some(j);
                    break;
                } else if is_space(c) {
                    colon = false;
                }
            }
            let Some(hash) = hash else { continue };
            if let Some(j) = (hash + 1..le).rev().find(|&j| t[j] == ';' && !gone[j]) {
                gone[j] = true;
                any = true;
            }
        }
        if le >= n {
            break;
        }
        ls = le + 1;
    }
    if !any {
        return t;
    }
    t.into_iter()
        .zip(gone)
        .filter_map(|(c, g)| (!g).then_some(c))
        .collect()
}

/// `cleanupText`: `="x"` → `='x'` inside every `<tag …>`.
fn tag_quotes(mut t: Vec<char>) -> Vec<char> {
    let n = t.len();
    let mut i = 0;
    while i + 1 < n {
        if t[i] != '<' || !(t[i + 1].is_alphanumeric() || t[i + 1] == '_') {
            i += 1;
            continue;
        }
        let Some(gt) = (i..n).find(|&k| t[k] == '>') else {
            return t;
        };
        let mut j = i + 1;
        while j < gt {
            if t[j] == '=' && t.get(j + 1) == Some(&'"') {
                let mut close = j + 2;
                while close < gt && t[close] != '"' {
                    close += 1;
                }
                if close >= gt {
                    break;
                }
                t[j + 1] = '\'';
                t[close] = '\'';
                j = close + 1;
            } else {
                j += 1;
            }
        }
        i = gt + 1;
    }
    t
}

/// The text a token covers, with `#name;` entity codes read as v12 drew them (`ampEntities`).
fn cook(t: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < t.len() {
        if t[i] == '#' {
            let mut j = i + 1;
            while j < t.len() && is_word(t[j]) {
                j += 1;
            }
            if j > i + 1 && j < t.len() && t[j] == ';' {
                let name: String = t[i + 1..j].iter().collect();
                let numeric = name.bytes().all(|b| b.is_ascii_digit());
                let reference = if numeric {
                    format!("&#{name};")
                } else {
                    format!("&{name};")
                };
                if numeric || entity_at(&reference, 0, false).is_some() {
                    out.push_str(&reference);
                } else {
                    out.push('#');
                    out.push_str(&name);
                    out.push(';');
                }
                i = j + 1;
                continue;
            }
        }
        out.push(t[i]);
        i += 1;
    }
    out
}

// ---- the box-drawing pass -----------------------------------------------------------------

fn is_dash(c: char) -> bool {
    c == '\u{2500}' || c == '\u{2501}'
}

fn is_vertical(c: char) -> bool {
    c == '\u{2502}' || c == '\u{2503}'
}

fn is_branch(c: char) -> bool {
    matches!(c, '\u{2514}' | '\u{2517}' | '\u{251c}' | '\u{2523}')
}

fn is_glyph(c: char) -> bool {
    is_dash(c) || is_vertical(c) || is_branch(c)
}

fn trim_chars(line: &[char]) -> String {
    js_trim(&line.iter().collect::<String>()).to_string()
}

/// Blank, comment and metadata lines, which pass unchanged and are not content.
fn passes(line: &[char]) -> bool {
    let trimmed = trim_chars(line);
    if trimmed.is_empty() {
        return true;
    }
    let mut i = 0;
    while i < line.len() && is_space(line[i]) {
        i += 1;
    }
    if starts_with(line, i, "%%") {
        return true;
    }
    if starts_with(line, i, "title") {
        return line.get(i + 5).is_some_and(|c| is_blank(*c));
    }
    for (word, ends) in [("accTitle", ":"), ("accDescr", ":{")] {
        if starts_with(line, i, word) {
            let mut j = i + word.len();
            while j < line.len() && is_blank(line[j]) {
                j += 1;
            }
            if line.get(j).is_some_and(|c| ends.contains(*c)) {
                return true;
            }
        }
    }
    false
}

/// `^[\s│┃]+$`.
fn decoration(line: &[char]) -> bool {
    !line.is_empty() && line.iter().all(|&c| is_space(c) || is_vertical(c))
}

#[derive(PartialEq)]
enum Glyphs {
    None,
    Some,
    Only,
}

fn glyphs(line: &[char]) -> Glyphs {
    let mut only = true;
    let mut some = false;
    for &c in line {
        if is_glyph(c) {
            some = true;
        } else if !is_space(c) {
            only = false;
        }
    }
    match (some, only) {
        (false, _) => Glyphs::None,
        (true, true) => Glyphs::Only,
        (true, false) => Glyphs::Some,
    }
}

/// The `#\w+;` entity at `i`: its end, after the `;`.
fn entity_end(line: &[char], i: usize) -> Option<usize> {
    if line[i] != '#' {
        return None;
    }
    let mut j = i + 1;
    while j < line.len() && is_word(line[j]) {
        j += 1;
    }
    (j > i + 1 && line.get(j) == Some(&';')).then_some(j + 1)
}

/// The line's first branch glyph: its index and its column as v12 counted it.
fn branch_column(line: &[char]) -> Option<(usize, usize)> {
    let mut col = 0;
    let mut j = 0;
    while j < line.len() {
        let c = line[j];
        if is_branch(c) {
            return Some((j, col));
        }
        if c == '\t' {
            col += 4;
            j += 1;
            continue;
        }
        if let Some(end) = entity_end(line, j) {
            let numeric = line[j + 1..end - 1].iter().all(char::is_ascii_digit);
            col += end - j + if numeric { 3 } else { 2 };
            j = end;
            continue;
        }
        col += c.len_utf16();
        j += 1;
    }
    None
}

fn segment_width(lines: &[&[char]]) -> usize {
    let mut boxed = false;
    let mut width = 0;
    for line in lines {
        if passes(line) || decoration(line) {
            continue;
        }
        if !boxed {
            boxed = glyphs(line) != Glyphs::None;
        }
        if width == 0 {
            let col = branch_column(line).map_or(0, |b| b.1);
            if col > 0 {
                width = col;
            }
        }
        if boxed && width > 0 {
            break;
        }
    }
    if !boxed {
        return 0;
    }
    if width == 0 {
        4
    } else {
        width
    }
}

/// v12's box-drawing pass over `t[from…]`: `None` when it leaves the text alone, else the
/// rewritten text (ending with a line break), or an error.
fn box_drawing(t: &[char], from: usize) -> std::result::Result<Option<Vec<char>>, &'static str> {
    if !t[from..].iter().any(|&c| is_glyph(c)) {
        return Ok(None);
    }
    let n = t.len();
    let mut lines: Vec<&[char]> = Vec::new();
    let mut s = from;
    loop {
        match (s..n).find(|&i| is_break(t[i])) {
            Some(e) => {
                lines.push(&t[s..e]);
                s = e + 1;
            }
            None => {
                lines.push(&t[s..n]);
                lines.push(&[]);
                break;
            }
        }
    }
    let Some(header) = lines.iter().position(|l| {
        let tr = trim_chars(l);
        tr == HEADER || tr == HEADER_BETA
    }) else {
        return Ok(None);
    };
    let width = segment_width(&lines[header + 1..]);
    if width == 0 {
        return Ok(None);
    }
    let mut out: Vec<char> = Vec::new();
    let mut first = true;
    let mut keep = |out: &mut Vec<char>| {
        if !first {
            out.push('\n');
        }
        first = false;
    };
    for (i, line) in lines.iter().enumerate() {
        if i <= header || passes(line) {
            keep(&mut out);
            out.extend_from_slice(line);
            continue;
        }
        if decoration(line) {
            continue;
        }
        if let Some((index, col)) = branch_column(line) {
            let mut j = index + 1;
            while j < line.len() && is_dash(line[j]) {
                j += 1;
            }
            while j < line.len() && is_blank(line[j]) {
                j += 1;
            }
            let mut e = line.len();
            while e > j && is_space(line[e - 1]) {
                e -= 1;
            }
            if e <= j {
                return Err("Empty node: this line has a box-drawing prefix and no name after it.");
            }
            keep(&mut out);
            let depth = (col as f64 / width as f64 + 0.5).floor() as usize + 1;
            out.extend(std::iter::repeat_n(' ', 4 * depth));
            for &c in &line[j..e] {
                if c == '\t' {
                    out.extend_from_slice(&[' '; 4]);
                } else {
                    out.push(c);
                }
            }
            continue;
        }
        let kind = glyphs(line);
        if kind == Glyphs::Only {
            continue;
        }
        if kind == Glyphs::None && line.first().is_some_and(|c| is_space(*c)) {
            return Err("Unexpected indentation: this line starts with blanks but has no box-drawing prefix.");
        }
        keep(&mut out);
        out.extend_from_slice(line);
    }
    Ok(Some(out))
}

// ---- the lexer ----------------------------------------------------------------------------

struct Lexer<'a> {
    t: &'a [char],
    /// The text's length without the appended line break.
    len: usize,
    tokens: Vec<Token>,
    seen: bool,
    /// A `"` (`[0]`) or `'` (`[1]`) quote, or an `accDescr {` (`[2]`), scanned from at or past
    /// this has no closing character: each failed scan is not repeated.
    fails: std::cell::Cell<[usize; 3]>,
}

impl Lexer<'_> {
    /// The first `c` at or after `from`, the failure cached in `fails[slot]`.
    fn find(&self, from: usize, c: char, slot: usize) -> Option<usize> {
        let mut fails = self.fails.get();
        if from >= fails[slot] {
            return None;
        }
        let found = (from..self.n()).find(|&i| self.t[i] == c);
        if found.is_none() {
            fails[slot] = from;
            self.fails.set(fails);
        }
        found
    }

    fn n(&self) -> usize {
        self.t.len()
    }

    fn at(&self, i: usize) -> Option<char> {
        self.t.get(i).copied()
    }

    fn blanks(&self, mut q: usize) -> usize {
        while self.at(q).is_some_and(is_blank) {
            q += 1;
        }
        q
    }

    fn spaces(&self, mut q: usize) -> usize {
        while self.at(q).is_some_and(is_space) {
            q += 1;
        }
        q
    }

    fn name_chars(&self, mut q: usize) -> usize {
        while self.at(q).is_some_and(|c| is_word(c) || c == '-') {
            q += 1;
        }
        q
    }

    /// The end of the line from `q` (an LF or CR).
    fn line_end(&self, q: usize) -> usize {
        (q..self.n())
            .find(|&i| is_break(self.t[i]))
            .unwrap_or(self.n())
    }

    /// A line tail: to a line break or `%%`.
    fn line_tail(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n() {
            let c = self.t[j];
            if is_break(c) || (c == '%' && self.at(j + 1) == Some('%')) {
                break;
            }
            j += 1;
        }
        j
    }

    fn accessibility_at(&self, q: usize) -> Option<(T, usize)> {
        let t = self.t;
        if starts_with(t, q, "accDescr") {
            let r = q + 8;
            let colon = self.blanks(r);
            if self.at(colon) == Some(':') {
                return Some((T::AccDescr, self.line_tail(colon + 1)));
            }
            let b = self.spaces(r);
            if self.at(b) == Some('{') {
                if let Some(close) = self.find(b + 1, '}', 2) {
                    return Some((T::AccDescr, close + 1));
                }
            }
        }
        if starts_with(t, q, "accTitle") {
            let r = self.blanks(q + 8);
            if self.at(r) == Some(':') {
                return Some((T::AccTitle, self.line_tail(r + 1)));
            }
        }
        if starts_with(t, q, "title") {
            let r = q + 5;
            let e = if self.at(r).is_some_and(is_blank) {
                self.line_tail(r + 1)
            } else {
                r
            };
            return Some((T::Title, e));
        }
        None
    }

    fn annotation(&self, q: usize) -> Option<(T, usize)> {
        let t = self.t;
        if starts_with(t, q, ":::") {
            let r = self.blanks(q + 3);
            if !self
                .at(r)
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            {
                return None;
            }
            return Some((T::Class, self.name_chars(r + 1)));
        }
        if starts_with(t, q, "icon(") {
            let mut r = self.name_chars(q + 5);
            if self.at(r) == Some(':') {
                let s = self.name_chars(r + 1);
                if s > r + 1 {
                    r = s;
                }
            }
            return (self.at(r) == Some(')')).then_some((T::Icon, r + 1));
        }
        if starts_with(t, q, "##") {
            return Some((T::Desc, self.line_end(q + 2)));
        }
        None
    }

    fn annotation_at(&self, k: usize, run: bool) -> bool {
        let t = self.t;
        if starts_with(t, k, ":::") {
            return !run
                || self
                    .at(self.blanks(k + 3))
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        }
        if self.at(k) == Some('#') {
            return self.at(k + 1) == Some('#');
        }
        starts_with(t, k, "icon(")
    }

    fn bare_name(&self, p: usize) -> usize {
        let Some(c) = self.at(p) else { return p };
        if p >= self.len || is_blank(c) || is_break(c) || c == '"' || c == '\'' {
            return p;
        }
        if self.annotation_at(p, false) {
            return p;
        }
        let mut j = p + 1;
        while j < self.n() {
            let d = self.t[j];
            if is_break(d) {
                break;
            }
            if is_blank(d) {
                let k = self.blanks(j);
                if self.annotation_at(k, true) {
                    break;
                }
                j = k;
                continue;
            }
            j += 1;
        }
        j
    }

    fn header(&self, p: usize) -> Option<(T, usize)> {
        let word = if starts_with(self.t, p, HEADER_BETA) {
            HEADER_BETA
        } else if !self.seen && starts_with(self.t, p, HEADER) {
            HEADER
        } else {
            return None;
        };
        let e = p + word.len();
        let ok = match self.at(e) {
            None => true,
            Some(d) => e >= self.n() || is_space(d) || (d == '%' && self.at(e + 1) == Some('%')),
        };
        if !ok {
            return None;
        }
        let bare = self.bare_name(p);
        Some(if bare > e {
            (T::Bare, bare)
        } else {
            (T::Header, e)
        })
    }

    fn scan(&self, p: usize) -> Option<(T, usize)> {
        if let Some(m) = self.header(p) {
            return Some(m);
        }
        let c = self.t[p];
        let blank = is_blank(c);
        let q = if blank { self.blanks(p) } else { p };
        if let Some(m) = self.accessibility_at(q) {
            return Some(m);
        }
        if blank {
            if let Some(m) = self.annotation(q) {
                return Some(m);
            }
            return Some((T::Indentation, q));
        }
        if c == '"' || c == '\'' {
            if let Some(close) = self.find(p + 1, c, usize::from(c == '\'')) {
                return Some((T::Quoted, close + 1));
            }
        }
        if c == '%' && self.at(p + 1) == Some('%') {
            return Some((T::Comment, self.line_end(p + 2)));
        }
        if is_break(c) {
            return Some((T::Newline, p + 1));
        }
        let bare = self.bare_name(p);
        (bare > p).then_some((T::Bare, bare))
    }

    fn run(mut self) -> Vec<Token> {
        let mut p = 0;
        let mut error: Option<usize> = None;
        while p < self.n() {
            match self.scan(p) {
                None => {
                    self.seen = true;
                    error.get_or_insert(p);
                    p += 1;
                }
                Some((kind, end)) => {
                    if let Some(e) = error.take() {
                        self.tokens.push(Token {
                            kind: T::Error,
                            start: e,
                            end: p,
                        });
                    }
                    self.tokens.push(Token {
                        kind,
                        start: p,
                        end,
                    });
                    if !matches!(kind, T::Newline | T::Comment) {
                        self.seen = true;
                    }
                    p = end.max(p + 1);
                }
            }
        }
        if let Some(e) = error {
            self.tokens.push(Token {
                kind: T::Error,
                start: e,
                end: p,
            });
        }
        self.tokens
    }
}

// ---- the parser ---------------------------------------------------------------------------

/// A node as read, before the tree is built.
struct Read {
    name: String,
    directory: bool,
    markdown: bool,
    level: usize,
    icon: Option<String>,
    css_class: Option<String>,
    description: Option<String>,
}

/// `%`, `/` and `@` percent-encoded.
fn escape_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '/' => out.push_str("%2F"),
            '@' => out.push_str("%40"),
            _ => out.push(c),
        }
    }
    out
}

/// Parses a treeView diagram.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<TreeViewModel> {
    let fail = |message: &str| syntax_error(src, pre.body_start, message);
    let view = tag_quotes(without_style_semicolons(without_comments(
        without_directives(src, pre),
    )));
    let mut from = 0;
    while from < view.len() && is_space(view[from]) {
        from += 1;
    }
    let mut text: Vec<char> = match box_drawing(&view, from).map_err(fail)? {
        Some(rewrite) => rewrite,
        None => view[from..].to_vec(),
    };
    let len = text.len();
    text.push('\n');
    let tokens = Lexer {
        t: &text,
        len,
        tokens: Vec::new(),
        seen: false,
        fails: std::cell::Cell::new([usize::MAX; 3]),
    }
    .run();
    let tokens: Vec<&Token> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, T::Newline | T::Comment))
        .collect();
    let image = |t: &Token| cook(&text[t.start..t.end.min(len)]);
    if tokens.iter().any(|t| t.kind == T::Error) {
        return Err(fail(
            "Unexpected character: it is not part of a name or an annotation.",
        ));
    }
    let mut i = 0;
    if tokens.first().map(|t| t.kind) != Some(T::Header) {
        return Err(fail(
            "Expected `treeView` (or `treeView-beta`): a treeView starts with `treeView`, alone on its line.",
        ));
    }
    i += 1;
    let (mut acc_title, mut acc_descr) = (String::new(), String::new());
    let mut started = false;
    let mut read: Vec<Read> = Vec::new();
    while let Some(tok) = tokens.get(i) {
        match tok.kind {
            T::Title | T::AccTitle | T::AccDescr => {
                if started {
                    return Err(fail(
                        "`title`, `accTitle` and `accDescr` go before the first node.",
                    ));
                }
                let img = image(tok);
                match tok.kind {
                    T::AccTitle => acc_title = acc_title_value(&img),
                    T::AccDescr => acc_descr = acc_descr_value(&img),
                    _ => {}
                }
                i += 1;
            }
            _ => {
                started = true;
                let mut level = 0;
                if tok.kind == T::Indentation {
                    level = tok.end - tok.start;
                    i += 1;
                }
                let Some(head) = tokens
                    .get(i)
                    .filter(|t| matches!(t.kind, T::Quoted | T::Bare))
                else {
                    return Err(fail(
                        "Expected a name (`index.js`, `src/` or `\"my file\"`).",
                    ));
                };
                i += 1;
                let img = image(head);
                let quoted = head.kind == T::Quoted;
                let converted = if quoted {
                    let chars: Vec<char> = img.chars().collect();
                    chars[1..chars.len().saturating_sub(1).max(1)]
                        .iter()
                        .collect::<String>()
                } else {
                    img.trim_end_matches(is_blank).to_string()
                };
                let directory = converted.ends_with('/');
                let name = if directory {
                    converted[..converted.len() - 1].to_string()
                } else {
                    converted
                };
                let markdown = quoted
                    && name.chars().count() >= 2
                    && name.starts_with('`')
                    && name.ends_with('`')
                    && !name[1..name.len() - 1].contains('`');
                let mut node = Read {
                    name,
                    directory,
                    markdown,
                    level,
                    icon: None,
                    css_class: None,
                    description: None,
                };
                while let Some(a) = tokens
                    .get(i)
                    .filter(|t| matches!(t.kind, T::Class | T::Icon | T::Desc))
                {
                    let img = image(a);
                    let t = js_trim(&img);
                    match a.kind {
                        T::Class => node.css_class = Some(js_trim(&t[3..]).to_string()),
                        T::Icon => node.icon = Some(t[5..t.len() - 1].to_string()),
                        _ => node.description = Some(js_trim(&t[2..]).to_string()),
                    }
                    i += 1;
                }
                read.push(node);
                if read.len() > limits.max_nodes {
                    return Err(limit_error(format!(
                        "The diagram has more than {} nodes, the limit.",
                        limits.max_nodes
                    )));
                }
            }
        }
    }
    build(read, acc_title, acc_descr, limits)
}

/// v12's `addNode`: a node goes under the nearest earlier node with a smaller level.
fn build(
    read: Vec<Read>,
    acc_title: String,
    acc_descr: String,
    limits: &Limits,
) -> Result<TreeViewModel> {
    let mut nodes: Vec<TreeNode> = Vec::with_capacity(read.len());
    let mut roots = Vec::new();
    let mut stack: Vec<(usize, usize, String)> = Vec::new();
    let mut paths: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for n in read {
        while stack.last().is_some_and(|top| n.level <= top.1) {
            stack.pop();
        }
        let depth = stack.len();
        if depth > limits.max_depth {
            return Err(limit_error(format!(
                "The diagram is nested {depth} deep here, over the limit of {}.",
                limits.max_depth
            )));
        }
        let path = match stack.last() {
            Some(parent) => format!("{}/{}", parent.2, escape_name(&n.name)),
            None => escape_name(&n.name),
        };
        let count = paths.entry(path.clone()).or_insert(0);
        *count += 1;
        let ast_id = if *count == 1 {
            format!("node:{path}")
        } else {
            format!("node:{path}@{count}")
        };
        let index = nodes.len();
        nodes.push(TreeNode {
            name: n.name,
            directory: n.directory,
            markdown: n.markdown,
            icon: n
                .icon
                .map(|i| if i.is_empty() { "none".to_string() } else { i }),
            css_class: n.css_class.filter(|c| !c.is_empty()),
            description: n.description.filter(|d| !d.is_empty()),
            children: Vec::new(),
            ast_id,
        });
        match stack.last() {
            Some(parent) => nodes[parent.0].children.push(index),
            None => roots.push(index),
        }
        stack.push((index, n.level, path));
    }
    Ok(TreeViewModel {
        nodes,
        roots,
        acc_title,
        acc_descr,
    })
}

/// `detectTreeView`: `treeView-beta`, or `treeView` before no word character or `-`, at the
/// diagram start.
pub(crate) fn is_treeview_header(src: &str, pre: &Preprocessed) -> bool {
    let at = diagram_start(src, pre).min(src.len());
    let rest = &src[at..];
    if rest.starts_with(HEADER_BETA) {
        return true;
    }
    rest.starts_with(HEADER)
        && !rest[HEADER.len()..]
            .chars()
            .next()
            .is_some_and(|c| is_word(c) || c == '-')
}
