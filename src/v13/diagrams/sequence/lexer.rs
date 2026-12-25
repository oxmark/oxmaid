//! The sequence lexer: `src/parser/lexer.ts` (with `KeepTextLexer` of
//! `shared/src/parser/state-helpers.ts`), a state machine mirroring the start conditions and
//! rule order of v12's `sequenceDiagram.jison`.
//!
//! It reads [`View::text`] and writes the significant tokens with their offsets into the view
//! (comments are trivia the parser skips, so they are not written). Where jison threw (no rule
//! matches) the source is rejected: Mermaid 13 reports an error there.

use super::view::View;
use crate::v13::core::preprocess::is_space;

/// Token kinds (`tokens.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum T {
    /// `Kind.EOF`.
    End,
    Newline,
    Sd,
    Num,
    ConfigStart,
    ConfigContent,
    ConfigEnd,
    Actor,
    Invalid,
    Box,
    Participant,
    ParticipantActor,
    Create,
    Destroy,
    As,
    Loop,
    Rect,
    Opt,
    Alt,
    Else,
    Par,
    ParOver,
    And,
    Critical,
    OptionKw,
    Break,
    RestOfLine,
    EndKw,
    LeftOf,
    RightOf,
    Links,
    Link,
    Properties,
    Details,
    Over,
    Note,
    Activate,
    Deactivate,
    Title,
    LegacyTitle,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    Autonumber,
    Off,
    Comma,
    Semi,
    Arrow(super::Arrow),
    Txt,
    Plus,
    Minus,
    Parens,
    AliasEnd,
    Eof,
}

/// A token: its kind and its range in the view.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Token {
    pub kind: T,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Id,
    Alias,
    Line,
    Config,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    ArrowEnd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum B {
    Word,
    Menu,
}

struct Keyword {
    word: &'static [u8],
    kind: T,
    begin: Option<S>,
    boundary: B,
}

const fn kw(word: &'static [u8], kind: T, begin: Option<S>, boundary: B) -> Keyword {
    Keyword {
        word,
        kind,
        begin,
        boundary,
    }
}

const KEYWORDS: &[Keyword] = &[
    kw(b"box", T::Box, Some(S::Line), B::Word),
    kw(b"participant", T::Participant, Some(S::Id), B::Word),
    kw(b"actor", T::ParticipantActor, Some(S::Id), B::Word),
    kw(b"create", T::Create, None, B::Word),
    kw(b"destroy", T::Destroy, Some(S::Id), B::Word),
    kw(b"loop", T::Loop, Some(S::Line), B::Word),
    kw(b"rect", T::Rect, Some(S::Line), B::Word),
    kw(b"opt", T::Opt, Some(S::Line), B::Word),
    kw(b"alt", T::Alt, Some(S::Line), B::Word),
    kw(b"else", T::Else, Some(S::Line), B::Word),
    kw(b"par", T::Par, Some(S::Line), B::Word),
    kw(b"par_over", T::ParOver, Some(S::Line), B::Word),
    kw(b"and", T::And, Some(S::Line), B::Word),
    kw(b"critical", T::Critical, Some(S::Line), B::Word),
    kw(b"option", T::OptionKw, Some(S::Line), B::Word),
    kw(b"break", T::Break, Some(S::Line), B::Word),
    kw(b"end", T::EndKw, None, B::Word),
    kw(b"left of", T::LeftOf, None, B::Word),
    kw(b"right of", T::RightOf, None, B::Word),
    kw(b"links", T::Links, None, B::Menu),
    kw(b"link", T::Link, None, B::Menu),
    kw(b"properties", T::Properties, None, B::Menu),
    kw(b"details", T::Details, None, B::Menu),
    kw(b"over", T::Over, None, B::Word),
    kw(b"note", T::Note, None, B::Word),
    kw(b"activate", T::Activate, Some(S::Id), B::Word),
    kw(b"deactivate", T::Deactivate, Some(S::Id), B::Word),
];

const LATE_KEYWORDS: &[Keyword] = &[
    kw(b"sequencediagram", T::Sd, None, B::Word),
    kw(b"autonumber", T::Autonumber, None, B::Word),
    kw(b"off", T::Off, None, B::Word),
];

/// The arrow literals in rule order; `x` matches either case.
const ARROWS: &[(&[u8], super::Arrow)] = {
    use super::Arrow::*;
    &[
        (b"->>", Solid),
        (b"<<->>", BidirectionalSolid),
        (b"-->>", Dotted),
        (b"<<-->>", BidirectionalDotted),
        (b"->", SolidOpen),
        (b"-->", DottedOpen),
        (b"-x", SolidCross),
        (b"--x", DottedCross),
        (b"-)", SolidPoint),
        (b"--)", DottedPoint),
        (b"--|\\", SolidTopDotted),
        (b"--|/", SolidBottomDotted),
        (b"--\\\\", StickTopDotted),
        (b"--//", StickBottomDotted),
        (b"/|--", SolidArrowTopReverseDotted),
        (b"\\|--", SolidArrowBottomReverseDotted),
        (b"//--", StickArrowTopReverseDotted),
        (b"\\\\--", StickArrowBottomReverseDotted),
        (b"-|\\", SolidTop),
        (b"-|/", SolidBottom),
        (b"-\\\\", StickTop),
        (b"-//", StickBottom),
        (b"/|-", SolidArrowTopReverse),
        (b"\\|-", SolidArrowBottomReverse),
        (b"//-", StickArrowTopReverse),
        (b"\\\\-", StickArrowBottomReverse),
    ]
};

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Not in the generic ACTOR rule's first class `[^/\\+()<\->:\n,;]`.
fn is_actor_stop(c: u8) -> bool {
    matches!(c, b'/' | b'\\' | b'(' | b')') || is_actor_tail_stop(c)
}

/// Not in the generic ACTOR rule's repeated class `[^+<\->:\n,;]`.
fn is_actor_tail_stop(c: u8) -> bool {
    matches!(c, b'+' | b'<' | b'-' | b'>' | b':' | b'\n' | b',' | b';')
}

/// Not in the ID-state class `[^<>:\n,;@]`.
fn is_id_stop(c: u8) -> bool {
    matches!(c, b'<' | b'>' | b':' | b'\n' | b',' | b';' | b'@')
}

/// Not in `[^#\n;]`.
fn is_line_stop(c: u8) -> bool {
    matches!(c, b'#' | b'\n' | b';')
}

/// The sequence lexer over one view.
struct Lexer<'a> {
    text: &'a [u8],
    /// The view's text, CRs as written.
    raw: &'a [u8],
    /// The text as a `str`: the view's characters, every replacement ASCII.
    s: &'a str,
    len: usize,
    n: usize,
    p: usize,
    state: S,
    stack: Vec<S>,
    out: Vec<Token>,
}

/// Lexes the view from `from` (a view offset). `Err` where jison threw.
pub(crate) fn lex(view: &View, from: usize) -> Result<Vec<Token>, usize> {
    let text = &view.text[..];
    let s = std::str::from_utf8(text).map_err(|_| from)?;
    let mut l = Lexer {
        text,
        raw: view.raw.as_bytes(),
        s,
        len: text.len() - 1,
        n: text.len(),
        p: from,
        state: S::Initial,
        stack: Vec::new(),
        out: Vec::with_capacity((text.len() - from) / 4 + 8),
    };
    // v12 trimmed leading blanks before lexing.
    while l.p < l.len && l.space(l.p) > 0 {
        l.p += l.space(l.p);
    }
    while l.p < l.n {
        let c = l.text[l.p];
        if !l.rule(c) {
            return Err(l.p);
        }
    }
    let end = match l.state {
        S::Initial => Some(T::Eof),
        S::Alias => Some(T::AliasEnd),
        S::Line => Some(T::RestOfLine),
        S::AccTitle => Some(T::AccTitleValue),
        S::AccDescr => Some(T::AccDescrValue),
        S::AccDescrMultiline => Some(T::AccDescrMultilineValue),
        _ => None,
    };
    if let Some(kind) = end {
        let len = l.len;
        l.out.push(Token {
            kind,
            start: len,
            end: len,
        });
    }
    Ok(l.out)
}

impl Lexer<'_> {
    fn at(&self, i: usize) -> u8 {
        self.text.get(i).copied().unwrap_or(0)
    }

    /// The byte length of the `\s` character at `i`, or 0.
    fn space(&self, i: usize) -> usize {
        match self.text.get(i) {
            None => 0,
            Some(&c) if c < 0x80 => usize::from(c == b' ' || (9..=13).contains(&c)),
            Some(_) => self.s[i..]
                .chars()
                .next()
                .filter(|&c| is_space(c))
                .map_or(0, char::len_utf8),
        }
    }

    /// The end of the run of `\s` from `q`.
    fn spaces(&self, mut q: usize) -> usize {
        loop {
            let k = self.space(q);
            if k == 0 {
                return q;
            }
            q += k;
        }
    }

    /// A blank of `((?!\n)\s)`: its length, or 0.
    fn line_blank(&self, i: usize) -> usize {
        if self.at(i) == b'\n' {
            0
        } else {
            self.space(i)
        }
    }

    fn line_blanks(&self, mut q: usize) -> usize {
        loop {
            let k = self.line_blank(q);
            if k == 0 {
                return q;
            }
            q += k;
        }
    }

    fn line_end(&self, q: usize) -> usize {
        self.text[q.min(self.n)..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(self.n, |e| e + q)
    }

    fn line_run(&self, q: usize) -> usize {
        let mut j = q;
        while j < self.n && !is_line_stop(self.text[j]) {
            j += 1;
        }
        j
    }

    fn literal(&self, word: &[u8], q: usize) -> bool {
        q + word.len() <= self.n
            && word
                .iter()
                .enumerate()
                .all(|(k, &w)| self.text[q + k].to_ascii_lowercase() == w)
    }

    fn emit(&mut self, kind: T, s: usize, end: usize, next: usize) -> bool {
        let len = self.len;
        let a = s.min(len);
        let b = end.min(len).max(a);
        self.out.push(Token {
            kind,
            start: a,
            end: b,
        });
        self.p = next;
        true
    }

    fn tok(&mut self, kind: T, s: usize, end: usize) -> bool {
        self.emit(kind, s, end, end)
    }

    /// `yytext.trim()` of `text[s..e]`, then move past it.
    fn trimmed(&mut self, kind: T, s: usize, e: usize) -> bool {
        let t = &self.s[s..e];
        let lead = t.len() - t.trim_start_matches(is_space).len();
        let a = s + lead;
        let b = a + t[lead..].trim_end_matches(is_space).len();
        self.emit(kind, a, b, e)
    }

    fn push(&mut self, state: S) {
        self.stack.push(self.state);
        self.state = state;
    }

    fn pop(&mut self) {
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    /// Skips a comment (`#…`) to the line end.
    fn comment(&mut self, p: usize) -> bool {
        self.p = self.line_end(p);
        true
    }

    fn rule(&mut self, c: u8) -> bool {
        match self.state {
            S::Initial => self.initial(c),
            S::Id => self.id(c),
            S::Alias => self.alias(c),
            S::Line => self.line(c),
            S::Config => self.config(c),
            S::AccTitle | S::AccDescr => self.acc_value(),
            S::ArrowEnd => self.arrow_end(c),
            S::AccDescrMultiline => self.acc_descr_multiline(c),
        }
    }

    fn initial(&mut self, c: u8) -> bool {
        let p = self.p;
        if c == b'\n' {
            let mut e = p + 1;
            while self.at(e) == b'\n' {
                e += 1;
            }
            return self.tok(T::Newline, p, e);
        }
        if self.space(p) > 0 {
            self.p = self.spaces(p);
            return true;
        }
        if c == b'#'
            || (c == b'%' && self.at(p + 1) != b'{')
            || (c != b'}' && self.at(p + 1) == b'%' && self.at(p + 2) == b'%')
        {
            return self.comment(p);
        }
        if self.num(c) || self.keyword(KEYWORDS) || self.titles(c) || self.acc(c) {
            return true;
        }
        if self.keyword(LATE_KEYWORDS) {
            return true;
        }
        match c {
            b',' => return self.tok(T::Comma, p, p + 1),
            b';' => return self.tok(T::Semi, p, p + 1),
            _ => {}
        }
        if self.actor(c) {
            return true;
        }
        if matches!(c, b'-' | b'<' | b'/' | b'\\') && self.arrow() {
            return true;
        }
        match c {
            b':' => {
                let e = self.line_run(p + 1);
                self.tok(T::Txt, p, e)
            }
            b'+' => self.tok(T::Plus, p, p + 1),
            b'-' => self.tok(T::Minus, p, p + 1),
            b'(' if self.at(p + 1) == b')' => self.tok(T::Parens, p, p + 2),
            _ => {
                let e = p + self.s[p..].chars().next().map_or(1, char::len_utf8);
                self.tok(T::Invalid, p, e)
            }
        }
    }

    /// `([0-9]+(\.[0-9]{1,2})?|\.[0-9]{1,2})(?=[ \n]+)`.
    fn num(&mut self, c: u8) -> bool {
        let p = self.p;
        let mut e = p;
        while self.at(e).is_ascii_digit() {
            e += 1;
        }
        if e == p && c != b'.' {
            return false;
        }
        if self.at(e) == b'.' && self.at(e + 1).is_ascii_digit() {
            e += 2;
            if self.at(e).is_ascii_digit() {
                e += 1;
            }
        } else if e == p {
            return false;
        }
        if !matches!(self.at(e), b' ' | b'\n') {
            return false;
        }
        self.tok(T::Num, p, e)
    }

    fn keyword(&mut self, list: &[Keyword]) -> bool {
        let p = self.p;
        let c = self.at(p).to_ascii_lowercase();
        for k in list {
            if k.word[0] != c || !self.literal(k.word, p) {
                continue;
            }
            let e = p + k.word.len();
            if k.boundary == B::Word {
                if is_word(self.at(e)) {
                    continue;
                }
            } else {
                let mut j = e;
                while matches!(self.at(j), b' ' | b'\t') {
                    j += 1;
                }
                let d = self.at(j);
                let stop = j >= self.n
                    || self.space(j) > 0
                    || matches!(
                        d,
                        b'/' | b'\\' | b'+' | b'(' | b')' | b'<' | b'>' | b':' | b',' | b';' | b'-'
                    );
                if j == e || stop {
                    continue;
                }
            }
            self.tok(k.kind, p, e);
            if let Some(s) = k.begin {
                self.push(s);
            }
            return true;
        }
        false
    }

    /// `title\s[^#\n;]+` and `title:\s[^#\n;]+`.
    fn titles(&mut self, c: u8) -> bool {
        let p = self.p;
        if !c.eq_ignore_ascii_case(&b't') || !self.literal(b"title", p) {
            return false;
        }
        let q = p + 5;
        let colon = usize::from(self.at(q) == b':');
        let k = self.space(q + colon);
        if k == 0 {
            return false;
        }
        // The one `\s` is a whole CRLF (v12 saw one LF there): a CR in the view takes the
        // character after it too.
        let mut after = q + colon + k;
        if k == 1 && self.raw_is_cr(q + colon) && after < self.n {
            after += self.s[after..].chars().next().map_or(1, char::len_utf8);
        }
        let e = self.line_run(after);
        if e <= after {
            return false;
        }
        let kind = if colon == 1 { T::LegacyTitle } else { T::Title };
        self.tok(kind, p, e)
    }

    fn raw_is_cr(&self, i: usize) -> bool {
        self.raw.get(i) == Some(&b'\r')
    }

    /// `accTitle\s*:\s*`, `accDescr\s*:\s*` and `accDescr\s*\{\s*`.
    fn acc(&mut self, c: u8) -> bool {
        let p = self.p;
        if !c.eq_ignore_ascii_case(&b'a') {
            return false;
        }
        let title = self.literal(b"acctitle", p);
        if !title && !self.literal(b"accdescr", p) {
            return false;
        }
        let j = self.spaces(p + 8);
        let d = self.at(j);
        if d == b':' {
            let e = self.spaces(j + 1);
            self.emit(if title { T::AccTitle } else { T::AccDescr }, p, e, e);
            self.push(if title { S::AccTitle } else { S::AccDescr });
            return true;
        }
        if title || d != b'{' {
            return false;
        }
        // `accDescr {` is trivia to the parser.
        self.p = self.spaces(j + 1);
        self.push(S::AccDescrMultiline);
        true
    }

    /// The generic ACTOR rule, trimmed.
    fn actor(&mut self, c: u8) -> bool {
        let p = self.p;
        if is_actor_stop(c) {
            return false;
        }
        let mut q = p + 1;
        while q < self.n && !is_actor_stop(self.text[q]) {
            q += 1;
        }
        loop {
            if self.arrow_prefix(q) {
                break;
            }
            let mut j = q;
            while self.at(j) == b'-' {
                j += 1;
            }
            if j >= self.n || is_actor_tail_stop(self.text[j]) {
                break;
            }
            while j < self.n && !is_actor_tail_stop(self.text[j]) {
                j += 1;
            }
            q = j;
        }
        self.trimmed(T::Actor, p, q)
    }

    /// The ACTOR rule's negative lookahead.
    fn arrow_prefix(&self, q: usize) -> bool {
        let c = self.at(q);
        let d = self.at(q + 1);
        if c == b'-' {
            if matches!(d.to_ascii_lowercase(), b'x' | b')' | b'\\' | b'/' | b'-') {
                return true;
            }
            let e = self.at(q + 2);
            return d == b'|' && (e == b'\\' || e == b'/');
        }
        if c == b'/' || c == b'\\' {
            return (d == b'|' || d == c) && self.at(q + 2) == b'-';
        }
        c == b'(' && d == b')'
    }

    fn arrow(&mut self) -> bool {
        let p = self.p;
        for &(word, arrow) in ARROWS {
            if !self.literal(word, p) {
                continue;
            }
            self.tok(T::Arrow(arrow), p, p + word.len());
            self.push(S::ArrowEnd);
            return true;
        }
        false
    }

    /// Right after an arrow (D875): a `-` or `+` is the activation shortcut.
    fn arrow_end(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.line_blank(p) > 0 {
            self.p = self.spaces(p);
            return true;
        }
        self.pop();
        match c {
            b'-' => self.tok(T::Minus, p, p + 1),
            b'+' => self.tok(T::Plus, p, p + 1),
            _ => true,
        }
    }

    fn as_at(&self, q: usize) -> bool {
        self.literal(b"as", q) && self.space(q + 2) > 0
    }

    fn id(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.line_blank(p) > 0 {
            self.p = self.line_blanks(p);
            return true;
        }
        if c == b'#' {
            return self.comment(p);
        }
        if c == b'@' && self.at(p + 1) == b'{' {
            self.tok(T::ConfigStart, p, p + 2);
            self.push(S::Config);
            return true;
        }
        let mut e = p;
        // `space` reads whole characters: step over continuation bytes.
        while e < self.n
            && !is_id_stop(self.text[e])
            && (self.text[e] & 0xC0 == 0x80 || self.space(e) == 0)
        {
            e += 1;
        }
        if e > p {
            let j = self.spaces(e);
            if self.at(j) == b'@' && self.at(j + 1) == b'{' {
                return self.tok(T::Actor, p, e);
            }
            if j > e && self.as_at(j) {
                self.tok(T::Actor, p, e);
                self.push(S::Alias);
                return true;
            }
        }
        self.id_run(c, e)
    }

    fn id_run(&mut self, c: u8, from: usize) -> bool {
        let p = self.p;
        let mut e = from;
        while e < self.n && !is_id_stop(self.text[e]) {
            e += 1;
        }
        let d = self.at(e);
        if e > p {
            let mut end = (d == b'\n' || d == b';' || e >= self.n).then_some(e);
            let mut h = e;
            while end.is_none() && h > p + 1 {
                h -= 1;
                if self.text[h] == b'#' {
                    end = Some(h);
                }
            }
            if let Some(end) = end {
                self.trimmed(T::Actor, p, end);
                self.pop();
                return true;
            }
        }
        if d == b'<' {
            let le = self.line_end(e);
            self.tok(T::Invalid, p, le);
            self.pop();
            return true;
        }
        if c == b'\n' {
            return false;
        }
        let le = self.line_end(p);
        self.trimmed(T::Invalid, p, le);
        self.pop();
        true
    }

    fn alias(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.line_blank(p) > 0 {
            self.p = self.line_blanks(p);
            return true;
        }
        if c == b'#' {
            return self.comment(p);
        }
        self.pop();
        self.pop();
        if self.literal(b"as", p) && !is_word(self.at(p + 2)) {
            self.tok(T::As, p, p + 2);
            self.push(S::Line);
            return true;
        }
        self.tok(T::AliasEnd, p, p)
    }

    fn line(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.line_blank(p) > 0 {
            self.p = self.line_blanks(p);
            return true;
        }
        if c == b'#' {
            return self.comment(p);
        }
        self.pop();
        let e = self.line_run(p);
        self.tok(T::RestOfLine, p, e)
    }

    fn config(&mut self, c: u8) -> bool {
        let p = self.p;
        if c != b'}' {
            let e = self.text[p..]
                .iter()
                .position(|&x| x == b'}')
                .map_or(self.n, |e| e + p);
            return self.tok(T::ConfigContent, p, e);
        }
        self.tok(T::ConfigEnd, p, p + 1);
        self.pop();
        let j = self.spaces(p + 1);
        if j > p + 1 && self.as_at(j) {
            self.push(S::Alias);
        } else {
            self.pop();
        }
        true
    }

    /// `[^\n]*`: the acc title and the one-line acc description.
    fn acc_value(&mut self) -> bool {
        let kind = if self.state == S::AccTitle {
            T::AccTitleValue
        } else {
            T::AccDescrValue
        };
        self.pop();
        let p = self.p;
        let e = self.line_end(p);
        self.tok(kind, p, e)
    }

    fn acc_descr_multiline(&mut self, c: u8) -> bool {
        let p = self.p;
        if c == b'}' {
            // Its `}` is trivia to the parser.
            self.pop();
            self.p = p + 1;
            return true;
        }
        let e = self.text[p..]
            .iter()
            .position(|&x| x == b'}')
            .map_or(self.n, |e| e + p);
        self.tok(T::AccDescrMultilineValue, p, e)
    }
}
