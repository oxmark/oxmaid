//! The ER lexer: `packages/diagram-er/src/parser/{lexer,view,tokens}.ts`.
//!
//! A state machine mirroring the start conditions of v12's `erDiagram.jison`: the rules of a
//! state are tried in order and the first match wins, every rule is ASCII case-insensitive and
//! keyword literals ending in a word character carry a trailing `\b`. It lexes the text v12
//! lexed (comments and directives cut, tag quotes as `'`, CR as LF, leading blanks trimmed,
//! `#name;` as v12's entity placeholders, a `\n` appended), in UTF-16 units as jison did. Every
//! scan is linear: the look-aheads to the end of a line or to a closing quote are cached.

use crate::v13::core::svg::style::is_js_space;
use crate::v13::diagrams::charts_view::View;

/// Token kinds (`T` of `tokens.ts`, plus the shared `Newline`, `Error` and `EOF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(super) enum T {
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    DirectionTB,
    DirectionBT,
    DirectionRL,
    DirectionLR,
    EntityName,
    Word,
    ErDiagram,
    BlockStart,
    BlockStop,
    Brkt,
    Comma,
    StyleSeparator,
    Colon,
    AttributeKey,
    AttributeWord,
    AttributeComment,
    Sqs,
    Sqe,
    Style,
    ClassDef,
    Class,
    Subgraph,
    End,
    ZeroOrOne,
    OneOrMore,
    ZeroOrMore,
    OnlyOne,
    DecimalNum,
    EntityOne,
    Num,
    MdParent,
    NonIdentifying,
    Identifying,
    StyleText,
    Semi,
    UnicodeText,
    Char,
    /// jison's `EOF` token, zero-width at the end of the text in the initial state.
    Eof,
    Newline,
    Error,
    /// The end of the token stream (`Kind.EOF`).
    End0,
}

/// A token: its kind and its range in the lexed text.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tok {
    pub kind: T,
    pub start: usize,
    pub end: usize,
}

/// The lexed text and its tokens.
pub(super) struct Lexed {
    /// v12's text in UTF-16 units, the appended `\n` included.
    pub text: Vec<u16>,
    /// The source offset of each unit of `text` (the source length past the end).
    pub at: Vec<usize>,
    pub tokens: Vec<Tok>,
}

const LF: u16 = 10;
const CR: u16 = 13;

fn is_space(c: u16) -> bool {
    if c < 128 {
        return c == 32 || (9..=13).contains(&c);
    }
    char::from_u32(u32::from(c)).is_some_and(is_js_space)
}

fn is_digit(c: u16) -> bool {
    (48..=57).contains(&c)
}

fn is_letter(c: u16) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

fn is_word(c: u16) -> bool {
    is_letter(c) || is_digit(c) || c == 95
}

fn is_line_end(c: u16) -> bool {
    c == 10 || c == 13 || c == 0x2028 || c == 0x2029
}

fn lower(c: u16) -> u16 {
    if (65..=90).contains(&c) {
        c + 32
    } else {
        c
    }
}

/// UNICODE_TEXT `([^\x00-\x7F]|\w|-|\*|\.)+`.
fn is_unicode_text(c: u16) -> bool {
    c > 127 || is_word(c) || c == 45 || c == 42 || c == 46
}

/// STYLE_TEXT `([^\x00-\x7F]|\w|-|\*)+`.
fn is_style_text(c: u16) -> bool {
    c > 127 || is_word(c) || c == 45 || c == 42
}

/// The first character of a block ATTRIBUTE_WORD.
fn is_attr_start(c: u16) -> bool {
    c >= 0xc0 || is_letter(c) || c == 42 || c == 95 || c == 0xb5
}

/// The rest of an ATTRIBUTE_WORD.
fn is_attr_part(c: u16) -> bool {
    c >= 0xc0
        || is_letter(c)
        || is_digit(c)
        || c == 0xb5
        || matches!(c, 45 | 95 | 91 | 93 | 40 | 41 | 46 | 44 | 42)
}

/// The text v12's lexer saw, from the source view (`erSourceView`, `v12Text`).
fn v12_text(src: &str, from: usize, directives: &[(usize, usize)]) -> (Vec<u16>, Vec<usize>) {
    let view = View::new(src, from, directives);
    let raw = &view.raw;
    let local = view.local(from);
    let mut text: Vec<u16> = Vec::with_capacity(raw.len().saturating_sub(local) + 2);
    let mut at: Vec<usize> = Vec::with_capacity(text.capacity());
    let rb = raw.as_bytes();
    let mut i = local;
    let mut started = false;
    let mut buf = [0u16; 2];
    while i < raw.len() {
        let Some(c) = raw[i..].chars().next() else {
            break;
        };
        let len = c.len_utf8();
        if !started {
            if is_js_space(c) {
                i += len;
                continue;
            }
            started = true;
        }
        let s = view.source_offset(i, src.len());
        if c == '\r' {
            let crlf = rb.get(i + 1) == Some(&b'\n') && view.cook(i, i + 2) == "\n";
            text.push(LF);
            at.push(s);
            i += if crlf { 2 } else { 1 };
            continue;
        }
        if c == '"' && view.cook(i, i + 1) == "'" {
            text.push(u16::from(b'\''));
            at.push(s);
            i += 1;
            continue;
        }
        for u in c.encode_utf16(&mut buf).iter() {
            text.push(*u);
            at.push(s);
        }
        i += len;
    }
    // `encodeEntities`: `#name;` → `ﬂ°name¶ß`, `#123;` → `ﬂ°°123¶ß`.
    if text.contains(&u16::from(b'#')) {
        let mut out = Vec::with_capacity(text.len() + 8);
        let mut out_at = Vec::with_capacity(text.len() + 8);
        let mut i = 0;
        while i < text.len() {
            if text[i] == u16::from(b'#') {
                let mut j = i + 1;
                while j < text.len() && is_word(text[j]) {
                    j += 1;
                }
                if j > i + 1 && text.get(j) == Some(&u16::from(b';')) {
                    let digits = text[i + 1..j].iter().all(|&c| is_digit(c));
                    let open: &[u16] = if digits {
                        &[0xfb02, 0xb0, 0xb0]
                    } else {
                        &[0xfb02, 0xb0]
                    };
                    for &u in open {
                        out.push(u);
                        out_at.push(at[i]);
                    }
                    out.extend_from_slice(&text[i + 1..j]);
                    out_at.extend_from_slice(&at[i + 1..j]);
                    for u in [0xb6, 0xdf] {
                        out.push(u);
                        out_at.push(at[j]);
                    }
                    i = j + 1;
                    continue;
                }
            }
            out.push(text[i]);
            out_at.push(at[i]);
            i += 1;
        }
        text = out;
        at = out_at;
    }
    text.push(LF);
    at.push(src.len());
    (text, at)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Block,
    BlockBq,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Style,
}

struct Lexer<'a> {
    t: &'a [u16],
    n: usize,
    stack: Vec<S>,
    out: Vec<Tok>,
    dir_from: usize,
    dir_line_end: usize,
    dir_valid: bool,
    dir_last: [Option<usize>; 4],
    dir_end: [usize; 4],
    quote_from: usize,
    quote_at: usize,
    quote_valid: bool,
    tilde: Option<(usize, usize)>,
    space: Option<(usize, usize)>,
    line: Option<(usize, usize)>,
    last_tilde_line: Option<usize>,
    last_tilde: Option<usize>,
}

const DIRECTION_KINDS: [T; 4] = [
    T::DirectionTB,
    T::DirectionBT,
    T::DirectionRL,
    T::DirectionLR,
];
const DIRECTIONS: [[u16; 2]; 4] = [[116, 98], [98, 116], [114, 108], [108, 114]];

impl Lexer<'_> {
    fn at(&self, i: usize) -> u16 {
        self.t.get(i).copied().unwrap_or(0)
    }

    fn state(&self) -> S {
        *self.stack.last().unwrap_or(&S::Initial)
    }

    fn emit(&mut self, kind: T, start: usize, end: usize) -> usize {
        self.out.push(Tok { kind, start, end });
        end
    }

    fn scan_while(&self, mut i: usize, pred: impl Fn(u16) -> bool) -> usize {
        while i < self.n && pred(self.t[i]) {
            i += 1;
        }
        i
    }

    /// `word` (lower case ASCII) at `i`, ignoring case; with `\b` after it when `boundary`.
    fn lit(&self, word: &[u8], i: usize, boundary: bool) -> Option<usize> {
        for (k, &w) in word.iter().enumerate() {
            if lower(self.at(i + k)) != u16::from(w) {
                return None;
            }
        }
        let end = i + word.len();
        if boundary && is_word(self.at(end)) {
            None
        } else {
            Some(end)
        }
    }

    /// A literal with jison's `\b` when it ends in a word character.
    fn word(&self, word: &[u8], i: usize) -> Option<usize> {
        self.lit(word, i, is_word(u16::from(word[word.len() - 1])))
    }

    fn lex(&mut self) {
        let mut i = 0;
        while i < self.n {
            i = self.step(i);
        }
        let n = self.n;
        match self.state() {
            S::Initial => {
                self.emit(T::Eof, n, n);
            }
            S::AccTitle => {
                self.emit(T::AccTitleValue, n, n);
            }
            S::AccDescr => {
                self.emit(T::AccDescrValue, n, n);
            }
            S::AccDescrMultiline => {
                self.emit(T::AccDescrMultilineValue, n, n);
            }
            _ => {}
        }
        self.out.push(Tok {
            kind: T::End0,
            start: n,
            end: n,
        });
    }

    fn step(&mut self, i: usize) -> usize {
        match self.state() {
            S::Initial => self.initial(i),
            S::Block => self.block(i),
            S::BlockBq => {
                if self.t[i] == 96 {
                    self.stack.pop();
                    i + 1
                } else {
                    let e = self.t[i..]
                        .iter()
                        .position(|&c| c == 96)
                        .map_or(self.n, |p| p + i);
                    self.emit(T::AttributeWord, i, e)
                }
            }
            s @ (S::AccTitle | S::AccDescr) => {
                self.stack.pop();
                let e = self.t[i..]
                    .iter()
                    .position(|&c| c == LF)
                    .map_or(self.n, |p| p + i);
                let kind = if s == S::AccTitle {
                    T::AccTitleValue
                } else {
                    T::AccDescrValue
                };
                self.emit(kind, i, e)
            }
            S::AccDescrMultiline => {
                if self.t[i] == 125 {
                    self.stack.pop();
                    i + 1
                } else {
                    let e = self.t[i..]
                        .iter()
                        .position(|&c| c == 125)
                        .map_or(self.n, |p| p + i);
                    self.emit(T::AccDescrMultilineValue, i, e)
                }
            }
            S::Style => self.style(i),
        }
    }

    fn opener(&self, prefix: &[u8], mark: u16, i: usize) -> Option<usize> {
        let j = self.lit(prefix, i, false)?;
        let j = self.scan_while(j, is_space);
        (self.at(j) == mark).then(|| self.scan_while(j + 1, is_space))
    }

    fn push_emit(&mut self, kind: T, i: usize, end: usize, begin: S) -> usize {
        self.stack.push(begin);
        self.emit(kind, i, end)
    }

    fn initial(&mut self, i: usize) -> usize {
        let c = self.t[i];
        let lc = lower(c);
        if lc == 97 {
            if let Some(e) = self.opener(b"acctitle", 58, i) {
                return self.push_emit(T::AccTitle, i, e, S::AccTitle);
            }
            if let Some(e) = self.opener(b"accdescr", 58, i) {
                return self.push_emit(T::AccDescr, i, e, S::AccDescr);
            }
            if let Some(e) = self.opener(b"accdescr", 123, i) {
                self.stack.push(S::AccDescrMultiline);
                return e;
            }
        }
        for (d, &kind) in DIRECTION_KINDS.iter().enumerate() {
            if let Some(e) = self.direction(i, d) {
                return self.emit(kind, i, e);
            }
        }
        if c == 32 || c == 9 || c == CR {
            return self.scan_while(i, |c| c == 32 || c == 9 || c == CR);
        }
        if c == LF {
            let e = self.scan_while(i, |c| c == LF);
            return self.emit(T::Newline, i, e);
        }
        if c == 34 {
            if let Some(e) = self.entity_name(i) {
                return self.emit(T::EntityName, i, e);
            }
            if let Some(e) = self.quoted(i) {
                return self.emit(T::Word, i, e);
            }
        }
        if let Some(e) = self.word(b"erdiagram", i) {
            return self.emit(T::ErDiagram, i, e);
        }
        match c {
            123 => return self.push_emit(T::BlockStart, i, i + 1, S::Block),
            35 => return self.emit(T::Brkt, i, i + 1),
            44 => return self.emit(T::Comma, i, i + 1),
            58 => {
                if self.at(i + 1) == 58 && self.at(i + 2) == 58 {
                    return self.emit(T::StyleSeparator, i, i + 3);
                }
                return self.emit(T::Colon, i, i + 1);
            }
            91 => return self.emit(T::Sqs, i, i + 1),
            93 => return self.emit(T::Sqe, i, i + 1),
            _ => {}
        }
        if let Some(e) = self.word(b"style", i) {
            return self.push_emit(T::Style, i, e, S::Style);
        }
        if let Some(e) = self.word(b"classdef", i) {
            return self.push_emit(T::ClassDef, i, e, S::Style);
        }
        if let Some(e) = self.word(b"class", i) {
            return self.emit(T::Class, i, e);
        }
        if let Some(e) = self.word(b"subgraph", i) {
            return self.emit(T::Subgraph, i, e);
        }
        if self.word(b"end", i).is_some() {
            let e = self.scan_while(i + 3, is_space);
            return self.emit(T::End, i, e);
        }
        const CARDS: &[(&[u8], T)] = &[
            (b"one or zero", T::ZeroOrOne),
            (b"one or more", T::OneOrMore),
            (b"one or many", T::OneOrMore),
            (b"1+", T::OneOrMore),
            (b"|o", T::ZeroOrOne),
            (b"zero or one", T::ZeroOrOne),
            (b"zero or more", T::ZeroOrMore),
            (b"zero or many", T::ZeroOrMore),
            (b"0+", T::ZeroOrMore),
            (b"}o", T::ZeroOrMore),
            (b"many(0)", T::ZeroOrMore),
            (b"many(1)", T::OneOrMore),
            (b"many", T::ZeroOrMore),
            (b"}|", T::OneOrMore),
            (b"one", T::OnlyOne),
            (b"only one", T::OnlyOne),
        ];
        for (w, kind) in CARDS {
            if let Some(e) = self.word(w, i) {
                return self.emit(*kind, i, e);
            }
        }
        if let Some(e) = self.decimal(i) {
            return self.emit(T::DecimalNum, i, e);
        }
        if c == 49 && (self.one_before_word(i) || self.one_before_link(i)) {
            return self.emit(T::OnlyOne, i, i + 1);
        }
        if let Some(e) = self.word(b"1", i) {
            return self.emit(T::EntityOne, i, e);
        }
        if is_digit(c) {
            let e = self.scan_while(i, is_digit);
            return self.emit(T::Num, i, e);
        }
        const LINKS: &[(&[u8], T)] = &[
            (b"||", T::OnlyOne),
            (b"o|", T::ZeroOrOne),
            (b"o{", T::ZeroOrMore),
            (b"|{", T::OneOrMore),
        ];
        for (w, kind) in LINKS {
            if let Some(e) = self.word(w, i) {
                return self.emit(*kind, i, e);
            }
        }
        if lc == 117 && matches!(self.at(i + 1), 46 | 45 | 124) {
            return self.emit(T::MdParent, i, i + 1);
        }
        const LINES: &[(&[u8], T)] = &[
            (b"..", T::NonIdentifying),
            (b"--", T::Identifying),
            (b"to", T::Identifying),
            (b"optionally to", T::NonIdentifying),
            (b".-", T::NonIdentifying),
            (b"-.", T::NonIdentifying),
        ];
        for (w, kind) in LINES {
            if let Some(e) = self.word(w, i) {
                return self.emit(*kind, i, e);
            }
        }
        if is_unicode_text(c) {
            let e = self.scan_while(i, is_unicode_text);
            return self.emit(T::UnicodeText, i, e);
        }
        if !is_line_end(c) {
            return self.emit(T::Char, i, i + 1);
        }
        i + 1
    }

    fn block(&mut self, i: usize) -> usize {
        let c = self.t[i];
        if is_space(c) {
            return self.scan_while(i, is_space);
        }
        let c0 = lower(c);
        if (c0 == 112 || c0 == 102 || c0 == 117)
            && lower(self.at(i + 1)) == 107
            && !is_word(self.at(i + 2))
        {
            return self.emit(T::AttributeKey, i, i + 2);
        }
        if let Some(e) = self.generic(i) {
            return self.emit(T::AttributeWord, i, e);
        }
        if is_attr_start(c) {
            let e = self.scan_while(i + 1, is_attr_part);
            return self.emit(T::AttributeWord, i, e);
        }
        if c == 96 {
            self.stack.push(S::BlockBq);
            return i + 1;
        }
        if c == 34 {
            if let Some(e) = self.quoted(i) {
                return self.emit(T::AttributeComment, i, e);
            }
        }
        if c == 125 {
            self.stack.pop();
            return self.emit(T::BlockStop, i, i + 1);
        }
        self.emit(T::Char, i, i + 1)
    }

    fn style(&mut self, i: usize) -> usize {
        let c = self.t[i];
        if c == LF {
            self.stack.pop();
            let e = self.scan_while(i + 1, |c| c == LF);
            return self.emit(T::Newline, i, e);
        }
        if is_space(c) {
            return self.scan_while(i, is_space);
        }
        match c {
            58 => return self.emit(T::Colon, i, i + 1),
            44 => return self.emit(T::Comma, i, i + 1),
            35 => return self.emit(T::Brkt, i, i + 1),
            _ => {}
        }
        if is_style_text(c) {
            let e = self.scan_while(i + 1, is_style_text);
            return self.emit(T::StyleText, i, e);
        }
        if c == 59 {
            return self.emit(T::Semi, i, i + 1);
        }
        let e = if (0xd800..=0xdbff).contains(&c) && (0xdc00..=0xdfff).contains(&self.at(i + 1)) {
            i + 2
        } else {
            i + 1
        };
        self.emit(T::Error, i, e)
    }

    /// `"[^"%\r\n\v\b\\]+"` at `i`.
    fn entity_name(&self, i: usize) -> Option<usize> {
        let mut j = i + 1;
        while j < self.n {
            let c = self.t[j];
            if matches!(c, 34 | 37 | 13 | 10 | 11 | 8 | 92) {
                break;
            }
            j += 1;
        }
        (j > i + 1 && self.at(j) == 34).then_some(j + 1)
    }

    /// `"[^"]*"` at `i`.
    fn quoted(&mut self, i: usize) -> Option<usize> {
        if !(self.quote_valid && self.quote_from <= i + 1 && i < self.quote_at) {
            self.quote_valid = true;
            self.quote_from = i + 1;
            self.quote_at = self.t[(i + 1).min(self.n)..]
                .iter()
                .position(|&c| c == 34)
                .map_or(self.n, |p| p + i + 1);
        }
        (self.quote_at < self.n).then_some(self.quote_at + 1)
    }

    /// `[0-9]+\.[0-9]+` at `i`.
    fn decimal(&self, i: usize) -> Option<usize> {
        let j = self.scan_while(i, is_digit);
        if j == i || self.at(j) != 46 || !is_digit(self.at(j + 1)) {
            return None;
        }
        Some(self.scan_while(j + 1, is_digit))
    }

    fn one_before_word(&self, i: usize) -> bool {
        let j = self.scan_while(i + 1, is_space);
        if j == i + 1 {
            return false;
        }
        let c = self.at(j);
        is_word(c) || c == 34 || c == 39
    }

    fn one_before_link(&self, i: usize) -> bool {
        let a = self.at(i + 1);
        let b = self.at(i + 2);
        (a == 45 || a == 46) && (b == 45 || b == 46)
    }

    /// `.*direction\s+XX[^\n]*` at `i`: its end.
    fn direction(&mut self, i: usize, d: usize) -> Option<usize> {
        if !(self.dir_valid && self.dir_from <= i && i < self.dir_line_end) {
            self.directions(i);
        }
        match self.dir_last[d] {
            Some(k) if k >= i => Some(self.dir_end[d]),
            _ => None,
        }
    }

    fn directions(&mut self, i: usize) {
        let mut le = i;
        while le < self.n && !is_line_end(self.t[le]) {
            le += 1;
        }
        self.dir_valid = true;
        self.dir_from = i;
        self.dir_line_end = le;
        self.dir_last = [None; 4];
        let mut k = i;
        while k + 9 <= le {
            if lower(self.t[k]) == 100 && self.lit(b"direction", k, false).is_some() {
                let w = self.scan_while(k + 9, is_space);
                if w != k + 9 {
                    let pair = [lower(self.at(w)), lower(self.at(w + 1))];
                    if let Some(dir) = DIRECTIONS.iter().position(|p| *p == pair) {
                        let lf = self.t[(w + 2).min(self.n)..]
                            .iter()
                            .position(|&c| c == LF)
                            .map_or(self.n, |p| p + w + 2);
                        self.dir_last[dir] = Some(k);
                        self.dir_end[dir] = lf;
                    }
                }
            }
            k += 1;
        }
    }

    /// `([^\s]*)[~].*[~]([^\s]*)` at `i`: its end.
    fn generic(&mut self, i: usize) -> Option<usize> {
        let first = self.next_tilde(i);
        if first >= self.next_space(i) {
            return None;
        }
        let last = self.last_tilde_on_line(i)?;
        (last > first).then(|| self.next_space(last + 1))
    }

    fn next_tilde(&mut self, i: usize) -> usize {
        match self.tilde {
            Some((from, at)) if from <= i && i <= at => at,
            _ => {
                let at = self.t[i.min(self.n)..]
                    .iter()
                    .position(|&c| c == 126)
                    .map_or(self.n, |p| p + i);
                self.tilde = Some((i, at));
                at
            }
        }
    }

    fn next_space(&mut self, i: usize) -> usize {
        match self.space {
            Some((from, at)) if from <= i && i <= at => at,
            _ => {
                let at = self.scan_while(i, |c| !is_space(c));
                self.space = Some((i, at));
                at
            }
        }
    }

    fn last_tilde_on_line(&mut self, i: usize) -> Option<usize> {
        let line_at = match self.line {
            Some((from, at)) if from <= i && i <= at => at,
            _ => {
                let at = self.scan_while(i, |c| !is_line_end(c));
                self.line = Some((i, at));
                self.last_tilde_line = None;
                at
            }
        };
        if self.last_tilde_line != Some(line_at) {
            self.last_tilde_line = Some(line_at);
            self.last_tilde = if line_at > 0 {
                self.t[..line_at].iter().rposition(|&c| c == 126)
            } else {
                None
            };
        }
        self.last_tilde.filter(|&t| t >= i)
    }
}

/// Lexes the ER body of `src` from `from`, with the directives core's preprocess found.
pub(super) fn lex(src: &str, from: usize, directives: &[(usize, usize)]) -> Lexed {
    let (text, at) = v12_text(src, from, directives);
    let mut lx = Lexer {
        t: &text,
        n: text.len(),
        stack: vec![S::Initial],
        out: Vec::with_capacity(text.len() / 3 + 4),
        dir_from: 0,
        dir_line_end: 0,
        dir_valid: false,
        dir_last: [None; 4],
        dir_end: [0; 4],
        quote_from: 0,
        quote_at: 0,
        quote_valid: false,
        tilde: None,
        space: None,
        line: None,
        last_tilde_line: None,
        last_tilde: None,
    };
    lx.lex();
    let tokens = lx.out;
    Lexed { text, at, tokens }
}
