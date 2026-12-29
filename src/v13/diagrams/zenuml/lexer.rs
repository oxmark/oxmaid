//! `parser/lexer.ts` and `parser/tokens.ts`: the tokens of a ZenUML diagram.

use std::ops::Range;

use crate::v13::core::parser_kit::chars::{cp_at, is_blank, is_digit, is_unicode_letter};
use crate::v13::core::preprocess::Directive;

/// A token kind (`T` and the shared `Kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum T {
    Eof,
    Newline,
    /// `%%` and block comments and directives: skipped.
    Comment,
    Error,
    Header,
    Title,
    TitleText,
    AccTitle,
    AccDescr,
    ZenComment,
    Divider,
    Stereotype,
    Wrapper,
    Annotator,
    Color,
    As,
    Group,
    New,
    Return,
    If,
    Else,
    /// `while`, `for`, `forEach`, `foreach` and `loop`.
    Loop,
    Opt,
    Par,
    Try,
    Catch,
    Finally,
    Critical,
    Section,
    Ref,
    Modifier,
    Literal,
    ReturnArrow,
    Arrow,
    Op,
    Equals,
    LBrace,
    RBrace,
    LParen,
    RParen,
    Dot,
    Comma,
    Colon,
    Semi,
    AsyncText,
    String,
    Number,
    Ident,
    /// A `[rocket]` shortcode before a name: skipped, and looked up by the parser.
    Emoji,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Token {
    pub kind: T,
    pub start: usize,
    pub end: usize,
}

fn is_ident_start(c: u32) -> bool {
    (c < 128 && ((c as u8).is_ascii_alphabetic() || c == 95 || c == 36)) || is_unicode_letter(c)
}

fn is_ident_part(c: u32) -> bool {
    is_ident_start(c) || is_digit(c)
}

/// Whether a name starts at byte `i`.
fn ident_part_at(b: &[u8], i: usize) -> bool {
    is_ident_part(cp_at(b, i).0)
}

fn blanks(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(|&c| is_blank(u32::from(c))) {
        i += 1;
    }
    i
}

fn digits(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    i
}

fn line_end(b: &[u8], at: usize) -> usize {
    b[at..]
        .iter()
        .position(|&c| c == b'\n' || c == b'\r')
        .map_or(b.len(), |n| at + n)
}

fn newline_at(b: &[u8], i: usize) -> usize {
    match b.get(i) {
        Some(b'\n') => 1,
        Some(b'\r') => 1 + usize::from(b.get(i + 1) == Some(&b'\n')),
        _ => 0,
    }
}

/// `emojiEnd`: the end of a `[name]` shortcode on one line that a name follows.
fn emoji_end(b: &[u8], pos: usize) -> Option<usize> {
    let n = b[pos + 1..]
        .iter()
        .position(|c| matches!(c, b']' | b'[' | b'\n' | b'\r'))?;
    let close = pos + 1 + n;
    if n == 0 || b[close] != b']' {
        return None;
    }
    let (c, _) = cp_at(b, blanks(b, close + 1));
    (is_ident_start(c) || c == u32::from(b'"')).then_some(close + 1)
}

/// `KEYWORDS[word]`. Mermaid looks a word up in a plain object: a name every JavaScript object
/// has (`toString`, `constructor`) gives a function, which its token table stores as the end of
/// the text, so the diagram stops there.
fn keyword(word: &str) -> T {
    match word {
        "zenuml" => T::Header,
        "as" => T::As,
        "group" => T::Group,
        "new" => T::New,
        "return" => T::Return,
        "if" => T::If,
        "else" => T::Else,
        "while" | "for" | "forEach" | "foreach" | "loop" => T::Loop,
        "opt" => T::Opt,
        "par" => T::Par,
        "try" => T::Try,
        "catch" => T::Catch,
        "finally" => T::Finally,
        "critical" => T::Critical,
        "section" | "frame" => T::Section,
        "ref" => T::Ref,
        "const" | "readonly" | "static" | "await" => T::Modifier,
        "true" | "false" | "null" | "nil" => T::Literal,
        "constructor"
        | "toString"
        | "toLocaleString"
        | "valueOf"
        | "hasOwnProperty"
        | "isPrototypeOf"
        | "propertyIsEnumerable"
        | "__proto__"
        | "__defineGetter__"
        | "__defineSetter__"
        | "__lookupGetter__"
        | "__lookupSetter__" => T::Eof,
        _ => T::Ident,
    }
}

fn accessibility_end(src: &str, i: usize, is_descr: bool) -> Option<usize> {
    let b = src.as_bytes();
    let j = blanks(b, i);
    match b.get(j) {
        Some(b':') => {
            let stop = line_end(b, j + 1);
            Some(src[j + 1..stop].find("%%").map_or(stop, |n| j + 1 + n))
        }
        Some(b'{') if is_descr => Some(src[j + 1..].find('}').map_or(b.len(), |n| j + n + 2)),
        _ => None,
    }
}

/// `scanStringEnd`: a `"…"` to its closing quote or the end of the line.
fn string_end(b: &[u8], open: usize) -> usize {
    let mut p = open + 1;
    loop {
        match b.get(p) {
            None | Some(b'\n' | b'\r') => return p,
            Some(b'\\') if !matches!(b.get(p + 1), None | Some(b'\n' | b'\r')) => p += 1,
            Some(b'"') if p > open + 1 && b.get(p + 1) == Some(&b'"') => p += 1,
            Some(b'"') => return p + 1,
            _ => {}
        }
        p += 1;
    }
}

fn ident_end(b: &[u8], mut i: usize) -> usize {
    loop {
        let (c, len) = cp_at(b, i);
        if is_ident_part(c) {
            i += len;
        } else if c == u32::from(b'-') && ident_part_at(b, i + 1) {
            i += 1;
        } else {
            return i;
        }
    }
}

fn color_end(b: &[u8], i: usize) -> Option<usize> {
    let run = |f: fn(&u8) -> bool| i + 1 + b[i + 1..].iter().take_while(|c| f(c)).count();
    let hex = run(u8::is_ascii_hexdigit);
    if (3..=8).contains(&(hex - i - 1)) && !ident_part_at(b, hex) {
        return Some(hex);
    }
    let name = run(u8::is_ascii_alphabetic);
    (name > i + 1 && !ident_part_at(b, name)).then_some(name)
}

/// `isTitleLine`: whether the `title` ending at `end` starts a title line.
fn is_title_line(b: &[u8], end: usize) -> bool {
    let next = blanks(b, end);
    match b.get(next) {
        None | Some(b'\n' | b'\r') => true,
        _ if next == end => false,
        Some(b'=' | b'.' | b'(' | b':') => false,
        Some(b'-') => !matches!(b.get(next + 1), Some(b'>' | b'-')),
        _ => true,
    }
}

fn async_text_end(b: &[u8], i: usize, brace_depth: usize) -> usize {
    let stop = line_end(b, i);
    if brace_depth == 0 {
        return stop;
    }
    let (mut j, mut inner) = (i, 0usize);
    while j < stop {
        match b[j] {
            b'{' => inner += 1,
            b'}' if inner == 0 => break,
            b'}' => inner -= 1,
            _ => {}
        }
        j += 1;
    }
    while j > i && is_blank(u32::from(b[j - 1])) {
        j -= 1;
    }
    j
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    Title,
    Async,
}

struct Lexer<'a> {
    src: &'a str,
    b: &'a [u8],
    directives: Vec<Range<usize>>,
    paren_depth: usize,
    brace_depth: usize,
    line_mode: Option<Line>,
    at_line_start: bool,
    /// The line of the last `<<` read and where its `>>` is: a run of `<` reads it once.
    stereotype_line_end: usize,
    stereotype_close: usize,
    out: Vec<Token>,
}

/// `lex`: the tokens of `src` from `from`, [`T::Eof`] last.
pub(super) fn lex(src: &str, from: usize, directives: &[Directive]) -> Vec<Token> {
    let mut lexer = Lexer {
        src,
        b: src.as_bytes(),
        directives: directives.iter().map(|d| d.range.clone()).collect(),
        paren_depth: 0,
        brace_depth: 0,
        line_mode: None,
        at_line_start: true,
        stereotype_line_end: 0,
        stereotype_close: 0,
        out: Vec::new(),
    };
    let mut pos = from;
    while pos < src.len() {
        pos = lexer.step(pos);
    }
    lexer.emit(src.len(), src.len(), T::Eof);
    lexer.out
}

impl Lexer<'_> {
    fn emit(&mut self, start: usize, end: usize, kind: T) -> usize {
        self.out.push(Token { kind, start, end });
        end
    }

    fn step(&mut self, pos: usize) -> usize {
        let space = blanks(self.b, pos);
        if space > pos {
            return space;
        }
        let nl = newline_at(self.b, pos);
        if nl > 0 {
            self.line_mode = None;
            self.at_line_start = true;
            return self.emit(pos, pos + nl, T::Newline);
        }
        if let Some(mode) = self.line_mode.take() {
            return match mode {
                Line::Title => self.emit(pos, line_end(self.b, pos), T::TitleText),
                Line::Async if self.b[pos] == b'}' && self.brace_depth > 0 => {
                    self.brace_depth -= 1;
                    self.emit(pos, pos + 1, T::RBrace)
                }
                Line::Async => {
                    let end = async_text_end(self.b, pos, self.brace_depth);
                    self.emit(pos, end, T::AsyncText)
                }
            };
        }
        let line_start = std::mem::replace(&mut self.at_line_start, false);
        self.step_code(pos, line_start)
    }

    fn step_code(&mut self, pos: usize, line_start: bool) -> usize {
        let b = self.b;
        let ch = b[pos];
        let next = b.get(pos + 1).copied().unwrap_or(0);
        let one = |k: T| Some((pos + 1, k));
        let found = match ch {
            b'%' if next == b'%' => {
                let k = self.directives.partition_point(|d| d.start < pos);
                let end = self
                    .directives
                    .get(k)
                    .filter(|d| d.start == pos)
                    .map_or_else(|| line_end(b, pos), |d| d.end);
                Some((end, T::Comment))
            }
            b'/' if next == b'/' => Some((line_end(b, pos), T::ZenComment)),
            b'/' if next == b'*' => {
                let end = self.src[pos + 2..]
                    .find("*/")
                    .map_or(b.len(), |n| pos + 4 + n);
                Some((end, T::Comment))
            }
            b'=' if next == b'=' && line_start && self.paren_depth == 0 => {
                Some((line_end(b, pos), T::Divider))
            }
            b'<' if next == b'<' => self.stereotype(pos).or(one(T::Op)),
            b'@' if next.is_ascii_alphabetic() || next == b'_' => {
                let end = pos
                    + 1
                    + b[pos + 1..]
                        .iter()
                        .take_while(|&&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
                        .count();
                let word = self.src[pos..end].to_ascii_lowercase();
                let wrapper = matches!(
                    word.as_str(),
                    "@startuml" | "@enduml" | "@startzenuml" | "@endzenuml"
                );
                Some((end, if wrapper { T::Wrapper } else { T::Annotator }))
            }
            b'#' => color_end(b, pos).map(|end| (end, T::Color)),
            b'[' => emoji_end(b, pos).map(|end| (end, T::Emoji)),
            b'-' if next == b'-' && b.get(pos + 2) == Some(&b'>') => {
                Some((pos + 3, T::ReturnArrow))
            }
            b'-' if next == b'>' => Some((pos + 2, T::Arrow)),
            b'=' | b'!' | b'<' | b'>' if next == b'=' => Some((pos + 2, T::Op)),
            b'&' | b'|' if next == ch => Some((pos + 2, T::Op)),
            b'.' => one(T::Dot),
            b',' => one(T::Comma),
            b';' => one(T::Semi),
            b'=' => one(T::Equals),
            b'<' | b'>' | b'!' | b'+' | b'-' | b'*' | b'/' | b'%' => one(T::Op),
            b'{' => {
                self.brace_depth += 1;
                one(T::LBrace)
            }
            b'}' => {
                self.brace_depth = self.brace_depth.saturating_sub(1);
                one(T::RBrace)
            }
            b'(' => {
                self.paren_depth += 1;
                one(T::LParen)
            }
            b')' => {
                self.paren_depth = self.paren_depth.saturating_sub(1);
                one(T::RParen)
            }
            b':' => {
                if self.paren_depth == 0 {
                    self.line_mode = Some(Line::Async);
                }
                one(T::Colon)
            }
            b'"' => Some((string_end(b, pos), T::String)),
            b'0'..=b'9' => Some(self.number(pos)),
            _ => None,
        };
        if let Some((end, kind)) = found {
            return self.emit(pos, end, kind);
        }
        let (c, len) = cp_at(b, pos);
        if is_ident_start(c) {
            return self.word(pos, line_start);
        }
        self.emit(pos, pos + len.max(1), T::Error)
    }

    fn number(&self, pos: usize) -> (usize, T) {
        let b = self.b;
        let end = digits(b, pos);
        if is_ident_start(cp_at(b, end).0) {
            return (ident_end(b, end), T::Ident);
        }
        if b.get(end) == Some(&b'.') && b.get(end + 1).is_some_and(u8::is_ascii_digit) {
            return (digits(b, end + 1), T::Number);
        }
        (end, T::Number)
    }

    fn stereotype(&mut self, pos: usize) -> Option<(usize, T)> {
        let open = pos + 2;
        if pos >= self.stereotype_line_end {
            self.stereotype_line_end = line_end(self.b, pos);
            self.stereotype_close = pos;
        }
        let stop = self.stereotype_line_end;
        if self.stereotype_close < open {
            self.stereotype_close = self.src[open..stop]
                .find(">>")
                .map_or(stop.max(open), |n| open + n);
        }
        if self.stereotype_close < stop && self.stereotype_close > open {
            return Some((self.stereotype_close + 2, T::Stereotype));
        }
        self.src[open..stop]
            .trim_start_matches(crate::v13::core::svg::style::is_js_space)
            .is_empty()
            .then_some((open, T::Stereotype))
    }

    fn word(&mut self, pos: usize, line_start: bool) -> usize {
        let end = ident_end(self.b, pos);
        let word = &self.src[pos..end];
        if self.paren_depth == 0 {
            if word == "accTitle" || word == "accDescr" {
                let descr = word == "accDescr";
                if let Some(stop) = accessibility_end(self.src, end, descr) {
                    let kind = if descr { T::AccDescr } else { T::AccTitle };
                    return self.emit(pos, stop, kind);
                }
            } else if line_start && word == "title" && is_title_line(self.b, end) {
                self.line_mode = Some(Line::Title);
                return self.emit(pos, end, T::Title);
            }
        }
        self.emit(pos, end, keyword(word))
    }
}
