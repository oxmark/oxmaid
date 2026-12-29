//! The c4-beta lexer (`beta/lexer.ts`, `beta/tokens.ts`): one linear pass, no start conditions.
//! Comments and directives are dropped; text no rule matches is an [`K::Error`] token.

use crate::v13::core::parser_kit::chars::{is_line_end, is_space};

/// A token's kind; the element and diagram words are `Word`s, which also read as ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum K {
    Newline,
    Eof,
    Error,
    /// A word that may be an id (`ID_KINDS`): the keywords that open no statement and plain ids.
    Id,
    Direction,
    Legend,
    Style,
    Title,
    AccTitle,
    AccDescr,
    ArrowRight,
    ArrowLeft,
    ArrowBoth,
    ArrowUndirected,
    Tag,
    Colon,
    Comma,
    Lbrace,
    Rbrace,
    Step,
    Hex,
    Str,
    ColorFunction,
}

impl K {
    pub(super) fn is_arrow(self) -> bool {
        matches!(
            self,
            K::ArrowRight | K::ArrowLeft | K::ArrowBoth | K::ArrowUndirected
        )
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Tok {
    pub k: K,
    pub s: usize,
    pub e: usize,
}

fn is_word(b: Option<&u8>) -> bool {
    b.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

struct Lexer<'s> {
    src: &'s str,
    b: &'s [u8],
    p: usize,
    out: Vec<Tok>,
    /// Only blanks, comments or directives since the last line break: where a step may start.
    line_start: bool,
    /// Before the first token any `\s` is a blank; after it, only a tab or a space.
    leading: bool,
    directives: Vec<(usize, usize)>,
    next_directive: usize,
    /// From this offset on there is no `}`.
    no_brace_from: usize,
}

/// `lex`: the tokens of `src[from..]`, ended by [`K::Eof`].
pub(super) fn lex(src: &str, from: usize, directives: Vec<(usize, usize)>) -> Vec<Tok> {
    let mut l = Lexer {
        src,
        b: src.as_bytes(),
        p: from,
        out: Vec::new(),
        line_start: true,
        leading: true,
        directives,
        next_directive: 0,
        no_brace_from: usize::MAX,
    };
    while l.p < src.len() {
        l.step();
    }
    let n = src.len();
    l.out.push(Tok {
        k: K::Eof,
        s: n,
        e: n,
    });
    l.out
}

impl Lexer<'_> {
    fn ch(&self, i: usize) -> Option<char> {
        self.src.get(i..).and_then(|s| s.chars().next())
    }

    fn emit(&mut self, k: K, end: usize) {
        self.out.push(Tok {
            k,
            s: self.p,
            e: end,
        });
        self.p = end;
        self.line_start = false;
        self.leading = false;
    }

    fn directive(&mut self) -> bool {
        while self
            .directives
            .get(self.next_directive)
            .is_some_and(|d| d.0 < self.p)
        {
            self.next_directive += 1;
        }
        match self.directives.get(self.next_directive) {
            Some(&(s, e)) if s == self.p && e > s => {
                self.p = e;
                self.next_directive += 1;
                true
            }
            _ => false,
        }
    }

    fn step(&mut self) {
        let Some(c) = self.ch(self.p) else {
            self.p = self.b.len();
            return;
        };
        let p = self.p;
        if matches!(c, ' ' | '\t')
            || (self.leading && c != '\n' && c != '\r' && is_space(u32::from(c)))
        {
            self.p += c.len_utf8();
            return;
        }
        if self.directive() {
            return;
        }
        match c {
            '\n' | '\r' => {
                let crlf = c == '\r' && self.b.get(p + 1) == Some(&b'\n');
                let e = p + if crlf { 2 } else { 1 };
                self.out.push(Tok {
                    k: K::Newline,
                    s: p,
                    e,
                });
                self.p = e;
                self.line_start = true;
            }
            '"' | '\'' => self.string(c as u8),
            ':' => {
                if self.b[p..].starts_with(b":::") && is_word(self.b.get(p + 3)) {
                    let e = self.word_end(p + 3);
                    self.emit(K::Tag, e);
                } else {
                    self.emit(K::Colon, p + 1);
                }
            }
            '#' => self.hex(),
            '-' | '<' => self.arrow(),
            '%' => {
                if self.b.get(p + 1) == Some(&b'%') {
                    self.p = self.line_end(p);
                } else {
                    self.emit(K::Error, p + 1);
                }
            }
            ',' => self.emit(K::Comma, p + 1),
            '{' => self.emit(K::Lbrace, p + 1),
            '}' => self.emit(K::Rbrace, p + 1),
            c if c.is_ascii_alphanumeric() || c == '_' => self.word(),
            c => self.emit(K::Error, p + c.len_utf8()),
        }
    }

    fn line_end(&self, at: usize) -> usize {
        self.b[at..]
            .iter()
            .position(|&c| c == b'\n' || c == b'\r')
            .map_or(self.b.len(), |i| at + i)
    }

    /// The end of text that runs to the line end or to a `%%`.
    fn text_end(&self, at: usize) -> usize {
        let mut i = at;
        while let Some(&c) = self.b.get(i) {
            if c == b'\n' || c == b'\r' || (c == b'%' && self.b.get(i + 1) == Some(&b'%')) {
                break;
            }
            i += 1;
        }
        i
    }

    fn string(&mut self, quote: u8) {
        let mut i = self.p + 1;
        while let Some(&c) = self.b.get(i) {
            if c == quote || c == b'\n' || c == b'\r' {
                break;
            }
            if c == b'\\' {
                if self.ch(i + 1).is_some_and(|n| is_line_end(u32::from(n))) {
                    break;
                }
                i += 1;
            }
            i += 1;
        }
        if self.b.get(i) == Some(&quote) {
            self.emit(K::Str, i + 1);
        } else {
            // Up to a line end, a backslash or the end of the text: a character boundary.
            self.emit(K::Error, i.min(self.b.len()));
        }
    }

    fn hex(&mut self) {
        let p = self.p;
        let mut i = p + 1;
        while self.b.get(i).is_some_and(u8::is_ascii_hexdigit) {
            i += 1;
        }
        if matches!(i - p - 1, 3 | 4 | 6 | 8) && !is_word(self.b.get(i)) {
            self.emit(K::Hex, i);
        } else {
            self.emit(K::Error, p + 1);
        }
    }

    fn arrow(&mut self) {
        let p = self.p;
        let rest = &self.b[p..];
        let (k, n) = if rest.starts_with(b"---") && !matches!(rest.get(3), Some(b'-' | b'>')) {
            (K::ArrowUndirected, 3)
        } else if rest.starts_with(b"<-->") {
            (K::ArrowBoth, 4)
        } else if rest.starts_with(b"-->") {
            (K::ArrowRight, 3)
        } else if rest.starts_with(b"<--") {
            (K::ArrowLeft, 3)
        } else {
            (K::Error, 1)
        };
        self.emit(k, p + n);
    }

    /// The end of an id's words: word characters joined by single `-`.
    fn word_end(&self, at: usize) -> usize {
        let mut i = at;
        loop {
            while is_word(self.b.get(i)) {
                i += 1;
            }
            if self.b.get(i) == Some(&b'-') && is_word(self.b.get(i + 1)) {
                i += 1;
            } else {
                return i;
            }
        }
    }

    fn blanks(&self, mut i: usize) -> usize {
        while matches!(self.b.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        i
    }

    /// The end of `rgb(…)` and the like, on one line with no `(` or `%%` inside.
    fn color_function_end(&self, name_end: usize) -> Option<usize> {
        if self.b.get(name_end) != Some(&b'(') {
            return None;
        }
        for (k, &c) in self.b[name_end + 1..].iter().enumerate() {
            let i = name_end + 1 + k;
            match c {
                b')' => return Some(i + 1),
                b'(' | b'\n' | b'\r' => return None,
                b'%' if self.b.get(i + 1) == Some(&b'%') => return None,
                _ => {}
            }
        }
        None
    }

    fn word(&mut self) {
        let p = self.p;
        if self.line_start && self.b[p].is_ascii_digit() {
            let mut i = p;
            while self.b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if self.b.get(self.blanks(i)) == Some(&b':') {
                self.emit(K::Step, i);
                return;
            }
        }
        let end = self.word_end(p);
        match &self.src[p..end] {
            "rgb" | "rgba" | "hsl" | "hsla" => match self.color_function_end(end) {
                Some(e) => self.emit(K::ColorFunction, e),
                None => self.emit(K::Id, end),
            },
            "title" => {
                let e = self.text_end(end);
                self.emit(K::Title, e);
            }
            "accTitle" => {
                let colon = self.blanks(end);
                if self.b.get(colon) == Some(&b':') {
                    let e = self.text_end(colon + 1);
                    self.emit(K::AccTitle, e);
                } else {
                    self.emit(K::Error, end);
                }
            }
            "accDescr" => self.acc_descr(end),
            "direction" => self.emit(K::Direction, end),
            "legend" => self.emit(K::Legend, end),
            "style" => self.emit(K::Style, end),
            _ => self.emit(K::Id, end),
        }
    }

    fn acc_descr(&mut self, word_end: usize) {
        let colon = self.blanks(word_end);
        if self.b.get(colon) == Some(&b':') {
            let e = self.text_end(colon + 1);
            self.emit(K::AccDescr, e);
            return;
        }
        let mut brace = word_end;
        while let Some(c) = self.ch(brace).filter(|&c| is_space(u32::from(c))) {
            brace += c.len_utf8();
        }
        if self.b.get(brace) != Some(&b'{') {
            self.emit(K::Error, word_end);
            return;
        }
        let close = if brace >= self.no_brace_from {
            None
        } else {
            self.src[brace..].find('}').map(|i| brace + i)
        };
        match close {
            Some(c) => self.emit(K::AccDescr, c + 1),
            None => {
                self.no_brace_from = self.no_brace_from.min(brace);
                let e = self.line_end(brace);
                self.emit(K::Error, e);
            }
        }
    }
}
