//! The requirement lexer: `packages/diagram-requirement/src/parser/{lexer,tokens}.ts` on the
//! shared state lexer (`packages/shared/src/parser/state-lexer.ts`, `state-helpers.ts`).
//!
//! A state machine mirroring the start conditions and rule order of v12's
//! `requirementDiagram.jison`, with the maintainer's two changes (D431: a blank run after text
//! ends at its first line break, which is then a `NewlineAfterBlank`; D432: a direction only at
//! a line start). It lexes v12's text (comments, directives and dropped `;` cut, CRLF and CR as
//! LF, tag quotes as `'`, each `#name;` entity as an opaque `ﬂname¶`) in UTF-16 units; a
//! token's text is [`View::cook`] of its range, as `cook` reads the source.

use crate::v13::diagrams::charts_view::View;

/// Token kinds (`T` of `tokens.ts`, plus the shared `Newline`, `Error` and `EOF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(super) enum T {
    Title,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrOpen,
    AccDescrMultilineValue,
    AccDescrClose,
    DirectionTB,
    DirectionBT,
    DirectionRL,
    DirectionLR,
    NewlineAfterBlank,
    Eof,
    Rd,
    StructStart,
    StructStop,
    StyleSeparator,
    ColonSep,
    Id,
    Text,
    Risk,
    VerifyMethod,
    Requirement,
    FunctionalRequirement,
    InterfaceRequirement,
    PerformanceRequirement,
    PhysicalRequirement,
    DesignConstraint,
    LowRisk,
    MedRisk,
    HighRisk,
    VerifyAnalysis,
    VerifyDemonstration,
    VerifyInspection,
    VerifyTest,
    Element,
    Contains,
    Copies,
    Derives,
    Satisfies,
    Verifies,
    Refines,
    Traces,
    Type,
    DocRef,
    Style,
    ClassDef,
    Class,
    EndArrowL,
    EndArrowR,
    Line,
    Quote,
    QString,
    UnqString,
    Alpha,
    Comma,
    Colon,
    Semicolon,
    Percent,
    Minus,
    Brkt,
    StyleEnd,
    Newline,
    Error,
    /// The end of the token stream (`Kind.EOF`).
    End0,
}

/// Every keyword rule in jison's order, lower case (`KEYWORD_SPELLINGS`).
const KEYWORDS: &[(&[u8], T)] = &[
    (b"requirementdiagram", T::Rd),
    (b"id", T::Id),
    (b"text", T::Text),
    (b"risk", T::Risk),
    (b"verifymethod", T::VerifyMethod),
    (b"requirement", T::Requirement),
    (b"functionalrequirement", T::FunctionalRequirement),
    (b"interfacerequirement", T::InterfaceRequirement),
    (b"performancerequirement", T::PerformanceRequirement),
    (b"physicalrequirement", T::PhysicalRequirement),
    (b"designconstraint", T::DesignConstraint),
    (b"low", T::LowRisk),
    (b"medium", T::MedRisk),
    (b"high", T::HighRisk),
    (b"analysis", T::VerifyAnalysis),
    (b"demonstration", T::VerifyDemonstration),
    (b"inspection", T::VerifyInspection),
    (b"test", T::VerifyTest),
    (b"element", T::Element),
    (b"contains", T::Contains),
    (b"copies", T::Copies),
    (b"derives", T::Derives),
    (b"satisfies", T::Satisfies),
    (b"verifies", T::Verifies),
    (b"refines", T::Refines),
    (b"traces", T::Traces),
    (b"type", T::Type),
    (b"docref", T::DocRef),
    (b"style", T::Style),
    (b"classdef", T::ClassDef),
    (b"class", T::Class),
];

/// A token: its kind and its range in the lexed text.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tok {
    pub kind: T,
    pub start: usize,
    pub end: usize,
}

/// The lexed text and its tokens.
pub(super) struct Lexed {
    pub view: View,
    /// The raw (view) byte offset of each unit of the text, one more at the end.
    pub at: Vec<usize>,
    pub tokens: Vec<Tok>,
    /// Units of the text without the appended `\n`.
    pub len: usize,
}

impl Lexed {
    /// The text of token `j` as v12's parser read it (`cook`).
    pub fn text(&self, j: usize) -> String {
        let t = self.tokens[j];
        let s = self.at[t.start.min(self.len)];
        let e = self.at[t.end.min(self.len)];
        if e > s {
            self.view.cook(s, e)
        } else {
            String::new()
        }
    }
}

const LF: u16 = 10;
const CR: u16 = 13;

fn is_space(c: u16) -> bool {
    if c < 128 {
        return c == 32 || (9..=13).contains(&c);
    }
    char::from_u32(u32::from(c)).is_some_and(crate::v13::core::svg::style::is_js_space)
}

fn is_word(c: u16) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c) || (48..=57).contains(&c) || c == 95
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

/// Not in `[^:,\r\n\{\<\>\-\=]`.
fn is_unq_stop(c: u16) -> bool {
    matches!(c, 58 | 44 | 13 | 10 | 123 | 60 | 62 | 45 | 61)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    String,
    Style,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

struct Lexer<'a> {
    t: &'a [u16],
    n: usize,
    len: usize,
    p: usize,
    state: S,
    stack: Vec<S>,
    clean: bool,
    next_quote: Option<Option<usize>>,
    next_brace: Option<Option<usize>>,
    out: Vec<Tok>,
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> u16 {
        self.t.get(i).copied().unwrap_or(0)
    }

    fn push_state(&mut self, s: S) {
        self.stack.push(self.state);
        self.state = s;
    }

    fn pop_state(&mut self) {
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    fn advance(&mut self, to: usize) {
        let mut i = to;
        while i > self.p {
            i -= 1;
            let c = self.t[i];
            if c == LF {
                self.clean = true;
                break;
            }
            if !is_space(c) {
                self.clean = false;
                break;
            }
        }
        self.p = to;
    }

    fn emit(&mut self, kind: T, s: usize, end: usize) {
        self.emit_to(kind, s, end, end);
    }

    fn emit_to(&mut self, kind: T, s: usize, end: usize, consumed: usize) {
        self.out.push(Tok {
            kind,
            start: s,
            end: end.min(self.len).max(s.min(self.len)),
        });
        self.advance(consumed);
    }

    fn spaces(&self, mut q: usize) -> usize {
        while q < self.n && is_space(self.t[q]) {
            q += 1;
        }
        q
    }

    fn line_end(&self, q: usize) -> usize {
        self.t[q.min(self.n)..]
            .iter()
            .position(|&c| c == LF)
            .map_or(self.n, |e| e + q)
    }

    fn literal(&self, word: &[u8], q: usize) -> bool {
        if q + word.len() > self.n {
            return false;
        }
        word.iter()
            .enumerate()
            .all(|(k, &w)| lower(self.t[q + k]) == u16::from(w))
    }

    fn quote(&mut self, q: usize) -> usize {
        let stale = match self.next_quote {
            None => true,
            Some(Some(e)) => e < q,
            Some(None) => false,
        };
        if stale {
            self.next_quote = Some(
                self.t[q.min(self.n)..]
                    .iter()
                    .position(|&c| c == 34)
                    .map(|e| e + q),
            );
        }
        self.next_quote.flatten().unwrap_or(self.n)
    }

    fn brace(&mut self, q: usize) -> usize {
        let stale = match self.next_brace {
            None => true,
            Some(Some(e)) => e < q,
            Some(None) => false,
        };
        if stale {
            self.next_brace = Some(
                self.t[q.min(self.n)..]
                    .iter()
                    .position(|&c| c == 125)
                    .map(|e| e + q),
            );
        }
        self.next_brace.flatten().unwrap_or(self.n)
    }

    fn newlines(&self, q: usize) -> usize {
        let mut e = q + 1;
        while self.at(e) == LF {
            e += 1;
        }
        e
    }

    fn run(&mut self) {
        while self.p < self.len && is_space(self.t[self.p]) {
            self.p += 1;
        }
        while self.p < self.n {
            let c = self.t[self.p];
            self.step(c);
        }
        let end = self.len;
        match self.state {
            S::Initial => self.out.push(Tok {
                kind: T::Eof,
                start: end,
                end,
            }),
            S::String => self.out.push(Tok {
                kind: T::QString,
                start: end,
                end,
            }),
            S::AccTitle => self.out.push(Tok {
                kind: T::AccTitleValue,
                start: end,
                end,
            }),
            S::AccDescr => self.out.push(Tok {
                kind: T::AccDescrValue,
                start: end,
                end,
            }),
            S::AccDescrMultiline => self.out.push(Tok {
                kind: T::AccDescrMultilineValue,
                start: end,
                end,
            }),
            S::Style => {}
        }
        self.out.push(Tok {
            kind: T::End0,
            start: end,
            end,
        });
    }

    fn step(&mut self, c: u16) {
        let p = self.p;
        match self.state {
            S::Initial => self.initial(c),
            S::String => {
                if c == 34 {
                    self.pop_state();
                    self.emit(T::Quote, p, p + 1);
                } else {
                    let e = self.quote(p);
                    self.emit(T::QString, p, e);
                }
            }
            S::Style => self.style(c),
            S::AccTitle | S::AccDescr => {
                let kind = if self.state == S::AccTitle {
                    T::AccTitleValue
                } else {
                    T::AccDescrValue
                };
                self.pop_state();
                let e = self.line_end(p);
                self.emit(kind, p, e);
            }
            S::AccDescrMultiline => {
                if c == 125 {
                    self.pop_state();
                    self.emit(T::AccDescrClose, p, p + 1);
                } else {
                    let e = self.brace(p);
                    self.emit(T::AccDescrMultilineValue, p, e);
                }
            }
        }
    }

    fn initial(&mut self, c: u16) {
        let p = self.p;
        let lc = lower(c);
        if lc == 116 && self.title() {
            return;
        }
        if lc == 97 && self.acc() {
            return;
        }
        if self.clean && lc == 100 && self.direction() {
            return;
        }
        if c == LF {
            let e = self.newlines(p);
            self.emit(T::Newline, p, e);
            return;
        }
        if is_space(c) {
            self.blank_run();
            return;
        }
        if c == 35 || c == 37 {
            // A comment, skipped (trivia).
            let e = self.line_end(p);
            self.advance(e);
            return;
        }
        if self.keyword(lc) || self.punctuation(c) {
            return;
        }
        if is_word(c) {
            let mut e = p + 1;
            while e < self.n && !is_unq_stop(self.t[e]) {
                e += 1;
            }
            let mut t = e;
            while t > p && is_space(self.t[t - 1]) {
                t -= 1;
            }
            self.emit_to(T::UnqString, p, t, e);
            return;
        }
        let e = if (0xd800..=0xdbff).contains(&c) && (0xdc00..=0xdfff).contains(&self.at(p + 1)) {
            p + 2
        } else {
            p + 1
        };
        self.emit(T::Error, p, e);
    }

    fn punctuation(&mut self, c: u16) -> bool {
        let p = self.p;
        match c {
            123 => self.emit(T::StructStart, p, p + 1),
            125 => self.emit(T::StructStop, p, p + 1),
            58 => {
                if self.at(p + 1) == 58 && self.at(p + 2) == 58 {
                    self.emit(T::StyleSeparator, p, p + 3);
                } else {
                    self.emit(T::ColonSep, p, p + 1);
                }
            }
            60 if self.at(p + 1) == 45 => self.emit(T::EndArrowL, p, p + 2),
            45 => {
                if self.at(p + 1) == 62 {
                    self.emit(T::EndArrowR, p, p + 2);
                } else {
                    self.emit(T::Line, p, p + 1);
                }
            }
            34 => {
                self.push_state(S::String);
                self.emit(T::Quote, p, p + 1);
            }
            44 => self.emit(T::Comma, p, p + 1),
            _ => return false,
        }
        true
    }

    fn blank_run(&mut self) {
        let p = self.p;
        if self.clean {
            let e = self.spaces(p);
            self.advance(e);
            return;
        }
        let mut e = p + 1;
        while e < self.n && is_space(self.t[e]) && self.t[e] != LF {
            e += 1;
        }
        self.advance(e);
        if self.at(e) == LF {
            let end = self.newlines(e);
            self.emit(T::NewlineAfterBlank, e, end);
        }
    }

    fn title(&mut self) -> bool {
        let p = self.p;
        if !self.literal(b"title", p) || !is_space(self.at(p + 5)) {
            return false;
        }
        let mut e = p + 6;
        while e < self.n && !matches!(self.t[e], 35 | 10 | 59) {
            e += 1;
        }
        if e == p + 6 {
            return false;
        }
        self.emit(T::Title, p, e);
        true
    }

    fn acc(&mut self) -> bool {
        let p = self.p;
        let title = self.literal(b"acctitle", p);
        if !title && !self.literal(b"accdescr", p) {
            return false;
        }
        let j = self.spaces(p + 8);
        let mark = self.at(j);
        if mark == 58 {
            self.push_state(if title { S::AccTitle } else { S::AccDescr });
            let e = self.spaces(j + 1);
            self.emit(if title { T::AccTitle } else { T::AccDescr }, p, e);
            return true;
        }
        if mark == 123 && !title {
            self.push_state(S::AccDescrMultiline);
            let e = self.spaces(j + 1);
            self.emit(T::AccDescrOpen, p, e);
            return true;
        }
        false
    }

    fn direction(&mut self) -> bool {
        let p = self.p;
        if !self.literal(b"direction", p) {
            return false;
        }
        let mut w = p + 9;
        while is_space(self.at(w)) && !is_line_end(self.at(w)) {
            w += 1;
        }
        if w == p + 9 || is_word(self.at(w + 2)) {
            return false;
        }
        let kind = match [lower(self.at(w)), lower(self.at(w + 1))] {
            [116, 98] => T::DirectionTB,
            [98, 116] => T::DirectionBT,
            [114, 108] => T::DirectionRL,
            [108, 114] => T::DirectionLR,
            _ => return false,
        };
        self.emit(kind, p, w + 2);
        true
    }

    fn keyword(&mut self, lc: u16) -> bool {
        let p = self.p;
        for &(word, kind) in KEYWORDS {
            if u16::from(word[0]) != lc {
                continue;
            }
            if !self.literal(word, p) || is_word(self.at(p + word.len())) {
                continue;
            }
            if matches!(kind, T::Style | T::ClassDef | T::Class) {
                self.push_state(S::Style);
            }
            self.emit(kind, p, p + word.len());
            return true;
        }
        false
    }

    fn style(&mut self, c: u16) {
        let p = self.p;
        if is_word(c) {
            let mut e = p + 1;
            while is_word(self.at(e)) {
                e += 1;
            }
            self.emit(T::Alpha, p, e);
            return;
        }
        match c {
            58 => self.emit(T::Colon, p, p + 1),
            59 => self.emit(T::Semicolon, p, p + 1),
            37 => self.emit(T::Percent, p, p + 1),
            45 => self.emit(T::Minus, p, p + 1),
            35 => self.emit(T::Brkt, p, p + 1),
            32 => {
                let mut e = p + 1;
                while self.at(e) == 32 {
                    e += 1;
                }
                self.advance(e);
            }
            34 => {
                self.push_state(S::String);
                self.emit(T::Quote, p, p + 1);
            }
            LF => {
                self.pop_state();
                self.emit(T::StyleEnd, p, p + 1);
            }
            44 => self.emit(T::Comma, p, p + 1),
            _ => {
                let e = if (0xd800..=0xdbff).contains(&c)
                    && (0xdc00..=0xdfff).contains(&self.at(p + 1))
                {
                    p + 2
                } else {
                    p + 1
                };
                self.emit(T::Error, p, e);
            }
        }
    }
}

/// Lexes the requirement body of `src` from `from`.
pub(super) fn lex(src: &str, from: usize, directives: &[(usize, usize)]) -> Lexed {
    let view = View::new(src, from, directives);
    let raw = &view.raw;
    let rb = raw.as_bytes();
    let start = view.local(from);
    let mut text: Vec<u16> = Vec::with_capacity(raw.len().saturating_sub(start) + 2);
    let mut at: Vec<usize> = Vec::with_capacity(text.capacity() + 1);
    let mut i = start;
    let mut buf = [0u16; 2];
    while i < raw.len() {
        let Some(c) = raw[i..].chars().next() else {
            break;
        };
        if c == '\r' {
            text.push(LF);
            at.push(i);
            i += if rb.get(i + 1) == Some(&b'\n') && view.cook(i, i + 2) == "\n" {
                2
            } else {
                1
            };
            continue;
        }
        if c == '"' && view.cook(i, i + 1) == "'" {
            text.push(39);
            at.push(i);
            i += 1;
            continue;
        }
        for u in c.encode_utf16(&mut buf).iter() {
            text.push(*u);
            at.push(i);
        }
        i += c.len_utf8();
    }
    // `entityPlaceholders`: `#(\w+);` → `ﬂ…¶`, the length kept.
    let mut k = 0;
    while k < text.len() {
        if text[k] == 35 {
            let mut j = k + 1;
            while j < text.len() && is_word(text[j]) {
                j += 1;
            }
            if j > k + 1 && text.get(j) == Some(&59) {
                text[k] = 0xfb02;
                text[j] = 0xb6;
                k = j + 1;
                continue;
            }
        }
        k += 1;
    }
    let len = text.len();
    text.push(LF);
    at.push(raw.len());
    at.push(raw.len());
    let _ = CR;
    let mut lx = Lexer {
        t: &text,
        n: text.len(),
        len,
        p: 0,
        state: S::Initial,
        stack: Vec::new(),
        clean: true,
        next_quote: None,
        next_brace: None,
        out: Vec::with_capacity(len / 4 + 8),
    };
    lx.run();
    let tokens = lx.out;
    Lexed {
        view,
        at,
        tokens,
        len,
    }
}
