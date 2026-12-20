//! The token rules every Langium-family Mermaid 13 parser shares, and a small line parser over
//! their tokens.
//!
//! Ports the scans of `shared/src/parser/rule-lexer.ts` (`keyword`, `accessibility`, `string`,
//! `yaml`, `directive`, `commonTrivia`), `mentionId` of `shared/src/parser/document.ts` and
//! `idEscaper` of `shared/src/parser/support.ts`. The lexer reads the diagram body (from the
//! preprocess result's `body_start`): front matter is never in it, and directives and comments
//! are trivia.
//!
//! A diagram's lexer is a function `scan(&Scanner, p) -> Option<(kind, end)>` tried at each
//! offset before the common trivia; [`lex`] drops trivia and keeps [`NEWLINE`] tokens, and a
//! [`Tokens`] cursor reads them.

use std::collections::HashMap;

use super::common_values::{acc_descr_value, acc_title_value, title_value};
use crate::v13::core::preprocess::{is_space, Preprocessed};

/// A line break token.
pub(crate) const NEWLINE: u16 = 0;
/// The end of the text.
pub(crate) const EOF: u16 = 1;
/// `title …`.
pub(crate) const TITLE: u16 = 2;
/// `accTitle: …`.
pub(crate) const ACC_TITLE: u16 = 3;
/// `accDescr: …` or `accDescr { … }`.
pub(crate) const ACC_DESCR: u16 = 4;
/// The first kind a diagram's own tokens may use.
pub(crate) const FIRST_DIAGRAM_KIND: u16 = 16;

/// One token: its kind and its byte range in the source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    pub kind: u16,
    pub start: usize,
    pub end: usize,
}

/// The scans of `RuleLexer`, over the whole source.
pub(crate) struct Scanner<'a> {
    pub text: &'a str,
}

fn is_blank(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn is_break(b: u8) -> bool {
    b == b'\n' || b == b'\r'
}

impl<'a> Scanner<'a> {
    fn byte(&self, p: usize) -> u8 {
        self.text.as_bytes().get(p).copied().unwrap_or(0)
    }

    /// `[\t ]*` from `q`.
    pub(crate) fn blanks(&self, q: usize) -> usize {
        let b = self.text.as_bytes();
        let mut j = q;
        while j < b.len() && is_blank(b[j]) {
            j += 1;
        }
        j
    }

    /// `\s*` (JavaScript's) from `q`.
    pub(crate) fn spaces(&self, q: usize) -> usize {
        q + self.text[q..]
            .find(|c| !is_space(c))
            .unwrap_or(self.text.len() - q)
    }

    /// `[0-9]*` from `q`.
    pub(crate) fn digits(&self, q: usize) -> usize {
        let b = self.text.as_bytes();
        let mut j = q;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        j
    }

    /// The length of the line break at `q`: 0, 1 or 2 (`\r\n`).
    pub(crate) fn newline(&self, q: usize) -> usize {
        match self.byte(q) {
            b'\n' => 1,
            b'\r' if self.byte(q + 1) == b'\n' => 2,
            b'\r' => 1,
            _ => 0,
        }
    }

    /// Up to the line break or a `%%` comment.
    pub(crate) fn line_tail(&self, q: usize) -> usize {
        let b = self.text.as_bytes();
        let mut j = q;
        while j < b.len() {
            if is_break(b[j]) || (b[j] == b'%' && self.byte(j + 1) == b'%') {
                break;
            }
            j += 1;
        }
        j
    }

    fn line_end(&self, q: usize) -> usize {
        q + self.text.as_bytes()[q..]
            .iter()
            .position(|&b| is_break(b))
            .unwrap_or(self.text.len() - q)
    }

    /// `(?=%%)|(?!\S)` at `q`.
    pub(crate) fn boundary(&self, q: usize) -> bool {
        let rest = &self.text[q..];
        rest.starts_with("%%") || rest.chars().next().is_none_or(is_space)
    }

    /// `word` as a keyword: followed by a space, a comment or the end.
    pub(crate) fn keyword(&self, word: &str, p: usize) -> Option<usize> {
        let q = p + word.len();
        (self.text[p..].starts_with(word) && self.boundary(q)).then_some(q)
    }

    /// `title`, `accTitle:` and `accDescr`, after optional blanks.
    pub(crate) fn accessibility(&self, p: usize) -> Option<(u16, usize)> {
        let q = self.blanks(p);
        let rest = &self.text[q..];
        if rest.starts_with("accDescr") {
            if let Some(e) = self.acc_descr(q + 8) {
                return Some((ACC_DESCR, e));
            }
        }
        if rest.starts_with("accTitle") {
            let r = self.blanks(q + 8);
            if self.byte(r) == b':' {
                return Some((ACC_TITLE, self.line_tail(r + 1)));
            }
        }
        if rest.starts_with("title") {
            let r = q + 5;
            return Some((
                TITLE,
                if is_blank(self.byte(r)) {
                    self.line_tail(r + 1)
                } else {
                    r
                },
            ));
        }
        None
    }

    fn acc_descr(&self, r: usize) -> Option<usize> {
        let colon = self.blanks(r);
        if self.byte(colon) == b':' {
            return Some(self.line_tail(colon + 1));
        }
        let b = self.spaces(r);
        if self.byte(b) != b'{' {
            return None;
        }
        self.text[b + 1..].find('}').map(|i| b + 1 + i + 1)
    }

    /// `"([^"\\]|\\.)*"` (or with `'`) from the quote at `p`; a backslash before a line break
    /// or the end fails it.
    pub(crate) fn string(&self, p: usize) -> Option<usize> {
        let b = self.text.as_bytes();
        let quote = b[p];
        let mut j = p + 1;
        while j < b.len() {
            let c = b[j];
            if c == quote {
                return Some(j + 1);
            }
            if c == b'\\' {
                if j + 1 >= b.len() || is_break(b[j + 1]) {
                    return None;
                }
                j += 2;
            } else {
                j += 1;
            }
        }
        None
    }

    fn closer(&self, q: usize) -> Option<usize> {
        let nl = self.newline(q);
        if nl > 0 {
            return Some(q + nl);
        }
        (q >= self.text.len() || self.text[q..].chars().next().is_some_and(is_space)).then_some(q)
    }

    fn yaml(&self, p: usize) -> Option<usize> {
        if !self.text[p..].starts_with("---") {
            return None;
        }
        let b = self.blanks(p + 3);
        let nl = self.newline(b);
        if nl == 0 {
            return None;
        }
        let body = b + nl;
        let bytes = self.text.as_bytes();
        for k in body + 1..bytes.len() {
            if is_break(bytes[k - 1]) && self.text[k..].starts_with("---") {
                if let Some(e) = self.closer(k + 3) {
                    return Some(e);
                }
            }
        }
        if self.text[body..].starts_with("---") {
            return self.closer(body + 3);
        }
        None
    }

    fn directive_or_comment(&self, p: usize) -> usize {
        if self.byte(p + 2) == b'{' {
            let mut from = p + 3;
            while let Some(i) = self.text[from..].find("}%%") {
                let k = from + i;
                if let Some(e) = self.closer(k + 3) {
                    return e;
                }
                from = k + 1;
            }
        }
        self.line_end(p + 2)
    }

    /// `commonTrivia`: a line break (`Some((true, end))`), or blanks, a `---` block, a
    /// directive or a comment (`Some((false, end))`).
    pub(crate) fn trivia(&self, p: usize) -> Option<(bool, usize)> {
        let c = self.byte(p);
        if is_break(c) {
            return Some((true, p + self.newline(p)));
        }
        if is_blank(c) {
            return Some((false, self.blanks(p)));
        }
        if c == b'-' {
            return self.yaml(p).map(|e| (false, e));
        }
        if c == b'%' && self.byte(p + 1) == b'%' {
            return Some((false, self.directive_or_comment(p)));
        }
        None
    }
}

/// Lexes `src` from `from`: the diagram's `scan` first, then the common trivia. Fails with the
/// offset of the first text no rule matches.
pub(crate) fn lex(
    src: &str,
    from: usize,
    scan: impl Fn(&Scanner<'_>, usize) -> Option<(u16, usize)>,
) -> Result<Vec<Token>, usize> {
    let s = Scanner { text: src };
    let mut out = Vec::new();
    let mut p = from;
    while p < src.len() {
        if let Some((kind, end)) = scan(&s, p).filter(|&(_, e)| e > p) {
            out.push(Token {
                kind,
                start: p,
                end,
            });
            p = end;
            continue;
        }
        match s.trivia(p) {
            Some((true, end)) => {
                out.push(Token {
                    kind: NEWLINE,
                    start: p,
                    end,
                });
                p = end;
            }
            Some((false, end)) if end > p => p = end,
            _ => return Err(p),
        }
    }
    out.push(Token {
        kind: EOF,
        start: src.len(),
        end: src.len(),
    });
    Ok(out)
}

/// A cursor over a token list (ending with [`EOF`]).
pub(crate) struct Tokens<'a> {
    pub src: &'a str,
    pub tokens: Vec<Token>,
    pub i: usize,
    mentions: HashMap<String, u32>,
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(src: &'a str, tokens: Vec<Token>) -> Self {
        Tokens {
            src,
            tokens,
            i: 0,
            mentions: HashMap::new(),
        }
    }

    /// The current token's kind.
    pub(crate) fn kind(&self) -> u16 {
        self.tokens.get(self.i).map_or(EOF, |t| t.kind)
    }

    /// The current token.
    pub(crate) fn token(&self) -> Token {
        self.tokens[self.i.min(self.tokens.len() - 1)]
    }

    /// The text of token `j`.
    pub(crate) fn raw(&self, j: usize) -> &'a str {
        let t = self.tokens[j];
        &self.src[t.start..t.end]
    }

    /// Skips line breaks.
    pub(crate) fn skip_newlines(&mut self) {
        while self.kind() == NEWLINE {
            self.i += 1;
        }
    }

    /// Consumes a token of `kind` and returns its index, or `None` (left in place).
    pub(crate) fn accept(&mut self, kind: u16) -> Option<usize> {
        (self.kind() == kind).then(|| {
            self.i += 1;
            self.i - 1
        })
    }

    /// `EOL`: a line break or the end.
    pub(crate) fn line_end(&mut self) -> bool {
        match self.kind() {
            EOF => true,
            NEWLINE => {
                self.i += 1;
                true
            }
            _ => false,
        }
    }

    /// `mentionId`: `base`, then `base@2`, `base@3`, …
    pub(crate) fn id(&mut self, base: &str) -> String {
        let n = self.mentions.entry(base.to_string()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base.to_string()
        } else {
            format!("{base}@{n}")
        }
    }

    /// How often `base` was mentioned.
    pub(crate) fn mentions(&self, base: &str) -> u32 {
        self.mentions.get(base).copied().unwrap_or(0)
    }
}

/// The values of the `title`, `accTitle` and `accDescr` statements (`TextValues`): the last
/// of each wins.
#[derive(Debug, Default, Clone)]
pub(crate) struct TextValues {
    pub title: String,
    pub acc_title: String,
    pub acc_descr: String,
}

impl TextValues {
    /// Reads the text statement token `j` when it is one (`textStatement`).
    pub(crate) fn read(&mut self, tokens: &Tokens<'_>, j: usize) -> bool {
        let raw = tokens.raw(j);
        match tokens.tokens[j].kind {
            TITLE => self.title = title_value(raw),
            ACC_TITLE => self.acc_title = acc_title_value(raw),
            ACC_DESCR => self.acc_descr = acc_descr_value(raw),
            _ => return false,
        }
        true
    }

    /// The model's `title`: the in-text one if non-empty, else the front matter's (D218).
    pub(crate) fn title(&self, pre: &Preprocessed) -> Option<String> {
        if !self.title.is_empty() {
            return Some(self.title.clone());
        }
        pre.front_matter
            .as_ref()
            .and_then(|f| f.title.clone())
            .filter(|t| !t.is_empty())
    }
}

/// `idEscaper(ID_RESERVED + ID_CONTROL)`: `%>@#`, control characters and non-characters as
/// `%XX` (`%XXXX` from U+0080).
pub(crate) fn escape_id(name: &str) -> String {
    let needs = |c: char| {
        matches!(
            c,
            '%' | '>' | '@' | '#' | '\u{7f}' | '\u{fffe}' | '\u{ffff}'
        ) || (c < ' ' && !matches!(c, '\t' | '\n' | '\r'))
    };
    if !name.contains(needs) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        if needs(c) {
            let n = c as u32;
            if n < 0x80 {
                out.push_str(&format!("%{n:02X}"));
            } else {
                out.push_str(&format!("%{n:04X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(escape_id("a%b#\u{1}"), "a%25b%23%01");
    }

    #[test]
    fn lexes_trivia() {
        let src = "x %% c\n  title  T %%c\n%%{init: {}}%%\n";
        let toks = lex(src, 1, |s, p| s.accessibility(p)).unwrap();
        let kinds: Vec<u16> = toks.iter().map(|t| t.kind).collect();
        // A directive takes the line break after it.
        assert_eq!(kinds, [NEWLINE, TITLE, NEWLINE, EOF]);
    }
}
