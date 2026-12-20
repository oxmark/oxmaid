//! The ishikawa parser.
//!
//! Ports `src/parser/{lexer,parser,keywords,tokens}.ts` of `@mermaid-js/diagram-ishikawa`,
//! with the part of core's `parser-kit/source-view.ts` it needs: the lexer reads the text v12's
//! lexer saw (directives and comment lines cut out, line breaks as LF, the last `;` of a
//! `style…:…#…;` line dropped, leading blanks trimmed, a line break appended), and a text
//! token's entity codes (`#35;`) read as entities. The grammar is v12's `ishikawa.jison`:
//!
//! ```text
//! start     = [ SPACELINE ( SPACELINE | NL )* ] ISHIKAWA [ NL ] ( statement stop )+
//! stop      = ( NL | EOF | SPACELINE ) ( NL | EOF )*
//! statement = SPACELIST [ TEXT ] | TEXT | SPACELINE
//! ```
//!
//! Every error diagnostic rejects the render, so the first one is returned.

use super::{Cause, IshikawaModel};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::text::entities::entity_at;
use crate::Result;

/// Token kinds (`tokens.ts`, plus the shared `Kind.Newline`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Ishikawa,
    CommentLine,
    SpaceLine,
    SpaceList,
    Text,
    Eof,
    Newline,
}

struct Token {
    kind: T,
    start: usize,
    end: usize,
}

/// The header keywords, longest first.
const KEYWORDS: [&str; 2] = ["ishikawa-beta", "ishikawa"];

/// A character of regex `\w` (ASCII).
fn is_word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
}

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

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
            let w: Vec<char> = word.chars().collect();
            let Some(k) = (ls..le.saturating_sub(w.len() - 1).max(ls))
                .find(|&i| i + w.len() <= le && t[i..i + w.len()] == w[..])
            else {
                continue;
            };
            let mut colon = false;
            let mut hash = None;
            for j in k + w.len()..le {
                if gone[j] {
                    continue;
                }
                let c = t[j];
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

/// The text a token covers, with `#name;` entity codes read as v12 drew them (`cook`).
fn cook(t: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < t.len() {
        if t[i] == '#' {
            let mut j = i + 1;
            while j < t.len() && is_word(Some(&t[j])) {
                j += 1;
            }
            if j > i + 1 && j < t.len() && t[j] == ';' {
                let name: String = t[i + 1..j].iter().collect();
                let reference = if name.bytes().all(|b| b.is_ascii_digit()) {
                    format!("&#{name};")
                } else {
                    format!("&{name};")
                };
                if name.bytes().all(|b| b.is_ascii_digit())
                    || entity_at(&reference, 0, false).is_some()
                {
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

/// The length of the keyword at `t[p]`, or 0.
fn keyword_at(t: &[char], p: usize) -> usize {
    for word in KEYWORDS {
        let len = word.len();
        let after = p + len;
        if after > t.len() || is_word(t.get(after)) {
            continue;
        }
        if word
            .chars()
            .zip(&t[p..after])
            .all(|(w, c)| c.to_ascii_lowercase() == w && c.is_ascii())
        {
            return len;
        }
    }
    0
}

/// `ishikawa.jison`'s rules in order over `t` (the appended line break included), from `p`;
/// `len` is the length of v12's text without it.
fn lex(t: &[char], len: usize) -> Vec<Token> {
    let n = t.len();
    let mut out = Vec::new();
    let mut p = 0;
    while p < len && is_space(t[p]) {
        p += 1;
    }
    let push = |kind, start, end: usize, out: &mut Vec<Token>| {
        out.push(Token { kind, start, end });
        end
    };
    while p < n {
        let c = t[p];
        let mut blank_end = p;
        while blank_end < n && is_space(t[blank_end]) {
            blank_end += 1;
        }
        if t.get(blank_end) == Some(&'%') && t.get(blank_end + 1) == Some(&'%') {
            let end = (blank_end + 2..n).find(|&i| is_line_end(t[i])).unwrap_or(n);
            p = push(T::CommentLine, p, end, &mut out);
            continue;
        }
        let keyword = if c.eq_ignore_ascii_case(&'i') {
            keyword_at(t, p)
        } else {
            0
        };
        if keyword > 0 {
            p = push(T::Ishikawa, p, p + keyword, &mut out);
            continue;
        }
        if blank_end > p {
            let mut last_lf = blank_end - 1;
            while last_lf > p && t[last_lf] != '\n' {
                last_lf -= 1;
            }
            p = if last_lf > p {
                push(T::SpaceLine, p, last_lf + 1, &mut out)
            } else if c == '\n' {
                push(T::Newline, p, p + 1, &mut out)
            } else {
                push(T::SpaceList, p, blank_end, &mut out)
            };
            continue;
        }
        let end = (p..n).find(|&i| t[i] == '\n').unwrap_or(n);
        p = push(T::Text, p, end, &mut out);
    }
    out.push(Token {
        kind: T::Eof,
        start: len,
        end: len,
    });
    out
}

/// An open entry of v12's stack: the effect (level 0, `None`) or a cause.
struct Open {
    level: usize,
    cause: Option<usize>,
}

struct Parser<'a> {
    src: &'a str,
    at: usize,
    t: Vec<char>,
    tokens: Vec<Token>,
    pos: usize,
    model: IshikawaModel,
    stack: Vec<Open>,
    baseline: Option<usize>,
    limits: &'a Limits,
}

impl Parser<'_> {
    fn kind(&self) -> Option<T> {
        self.tokens.get(self.pos).map(|t| t.kind)
    }

    fn next(&mut self) -> usize {
        let j = self.pos;
        self.pos += 1;
        j
    }

    fn fail(&self, message: &str) -> crate::Error {
        syntax_error(self.src, self.at, message)
    }

    fn is_blank_line(k: Option<T>) -> bool {
        matches!(k, Some(T::SpaceLine | T::CommentLine))
    }

    fn start(&mut self) -> Result<()> {
        if Self::is_blank_line(self.kind()) {
            self.next();
            while Self::is_blank_line(self.kind()) || self.kind() == Some(T::Newline) {
                self.next();
            }
        }
        if self.kind() != Some(T::Ishikawa) {
            return Err(self.fail("an Ishikawa diagram starts with `ishikawa` or `ishikawa-beta`"));
        }
        self.next();
        if self.kind() == Some(T::Newline) {
            self.next();
        }
        Ok(())
    }

    fn document(&mut self) -> Result<()> {
        let mut first = true;
        while first || self.kind().is_some() {
            first = false;
            let read_blank = self.statement()?;
            self.stop(read_blank)?;
        }
        Ok(())
    }

    /// `statement`; whether it read a blank or comment line.
    fn statement(&mut self) -> Result<bool> {
        match self.kind() {
            Some(T::SpaceList) => {
                let j = self.next();
                let indent = self.tokens[j].end - self.tokens[j].start;
                if self.kind() == Some(T::Text) {
                    self.line(indent)?;
                }
                Ok(false)
            }
            Some(T::Text) => {
                self.line(0)?;
                Ok(false)
            }
            k if Self::is_blank_line(k) => {
                self.next();
                Ok(true)
            }
            _ => Err(self.fail("expected a line of text: the effect or a cause")),
        }
    }

    fn stop(&mut self, _read_blank: bool) -> Result<()> {
        match self.kind() {
            None => Ok(()),
            Some(T::Newline | T::Eof | T::SpaceLine | T::CommentLine) => {
                self.next();
                while matches!(self.kind(), Some(T::Newline | T::Eof)) {
                    self.next();
                }
                Ok(())
            }
            _ => Err(self.fail("expected a line break")),
        }
    }

    /// v12's `addNode(indent, text.trim())`.
    fn line(&mut self, indent: usize) -> Result<()> {
        let j = self.next();
        let token = &self.tokens[j];
        let text = js_trim(&cook(&self.t[token.start..token.end])).to_string();
        if self.model.effect.is_none() {
            self.model.effect = Some(text);
            self.stack.push(Open {
                level: 0,
                cause: None,
            });
            return Ok(());
        }
        let baseline = *self.baseline.get_or_insert(indent);
        let level = (indent as i64 - baseline as i64 + 1).max(1) as usize;
        while self.stack.len() > 1 && self.stack.last().is_some_and(|top| top.level >= level) {
            self.stack.pop();
        }
        let depth = self.stack.len();
        if depth > self.limits.max_depth {
            return Err(limit_error(format!(
                "The causes are nested {depth} deep; the limit is {}.",
                self.limits.max_depth
            )));
        }
        let index = self.model.arena.len();
        if index + 1 > self.limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} causes.",
                self.limits.max_nodes
            )));
        }
        self.model.arena.push(Cause {
            text,
            causes: Vec::new(),
        });
        match self.stack.last().and_then(|o| o.cause) {
            Some(parent) => self.model.arena[parent].causes.push(index),
            None => self.model.causes.push(index),
        }
        self.stack.push(Open {
            level,
            cause: Some(index),
        });
        Ok(())
    }
}

/// Parses an ishikawa diagram.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<IshikawaModel> {
    let t = without_style_semicolons(without_comments(without_directives(src, pre)));
    let len = t.len();
    let mut t = t;
    t.push('\n');
    let tokens = lex(&t, len);
    let title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    let mut p = Parser {
        src,
        at: pre.body_start,
        t,
        tokens,
        pos: 0,
        model: IshikawaModel {
            effect: None,
            causes: Vec::new(),
            arena: Vec::new(),
            title,
        },
        stack: Vec::new(),
        baseline: None,
        limits,
    };
    p.start()?;
    p.document()?;
    Ok(p.model)
}

/// `detectIshikawa`: `/^ishikawa(?:-beta)?\b/i` at the diagram start.
pub(crate) fn is_ishikawa_header(src: &str, pre: &Preprocessed) -> bool {
    let at = crate::v13::core::preprocess::diagram_start(src, pre).min(src.len());
    let rest = src.as_bytes().get(at..).unwrap_or_default();
    let word = |i: usize| {
        rest.get(i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
    };
    if rest.len() < 8 || !rest[..8].eq_ignore_ascii_case(b"ishikawa") {
        return false;
    }
    (rest.len() >= 13 && rest[8..13].eq_ignore_ascii_case(b"-beta") && !word(13)) || !word(8)
}
