//! The state lexer: `src/parser/lexer.ts` (the start conditions of v12's `stateDiagram.jison`
//! as a state machine), `src/parser/tokens.ts` and the token filter of `src/parser/terminals.ts`.
//!
//! It reads the text v12's lexer saw ([`crate::source::Prepared`]: comment lines and directives
//! removed, CRs as LFs, leading blanks trimmed, entities as v12's placeholders, one `\n`
//! appended), which is the `stateView` of `view.ts` with each `#name;` entity as its placeholder:
//! a placeholder holds no `#`, `;`, `:` or blank, so every rule reads it as the TS lexer reads
//! the entity (one opaque unit). Comments are skipped; only the parser's terminals are kept.
//! Every look-ahead scan keeps its answer as a memo, so lexing stays linear.

use crate::v13::core::preprocess::{is_space, is_word};

/// Token kinds (`T` of `tokens.ts`, with the kit's `Newline`, `Error` and `EOF`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum K {
    Newline,
    Error,
    Eof,
    Sd,
    EndOfInput,
    Click,
    Href,
    String,
    Default,
    DirectionTB,
    DirectionBT,
    DirectionRL,
    DirectionLR,
    Scale,
    Width,
    ScaleWidth,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrOpen,
    AccDescrMultilineValue,
    AccDescrClose,
    ClassDef,
    DefaultClassDefId,
    ClassDefId,
    ClassDefStyleOpts,
    Class,
    ClassEntityIds,
    StyleClass,
    Style,
    StyleIds,
    StyleDefStyleOpts,
    State,
    Fork,
    Join,
    Choice,
    Marker,
    Quote,
    As,
    Id,
    StateDescr,
    CompositeState,
    MultiWordState,
    StructStart,
    StructStop,
    Note,
    LeftOf,
    RightOf,
    NoteText,
    EndNote,
    HideEmpty,
    EdgeState,
    Descr,
    Arrow,
    Concurrent,
    StyleSeparator,
    Invalid,
    Embed,
    EmbedId,
    EmbedTitle,
    EmbedOpen,
    EmbedBody,
    EmbedEnd,
    EmbedFold,
}

impl K {
    /// `NO_TERMINAL`: text jison consumed without returning a token.
    fn no_terminal(self) -> bool {
        matches!(
            self,
            K::State
                | K::Quote
                | K::Marker
                | K::EndNote
                | K::AccDescrOpen
                | K::AccDescrClose
                | K::ScaleWidth
        )
    }
}

/// A token: its kind and its view range `[a, b)` (char offsets into the lexed text).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tok {
    pub(crate) kind: K,
    pub(crate) a: usize,
    pub(crate) b: usize,
}

// Start conditions of stateDiagram.jison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Struct,
    State,
    StateString,
    StateId,
    Scale,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    ClassDef,
    ClassDefId,
    Class,
    ClassStyle,
    Style,
    StyleDefStyles,
    Note,
    NoteId,
    NoteText,
    FloatingNote,
    FloatingNoteId,
}

/// States whose one rule is `[^\n]*` (pop, return the value), with the value's kind.
fn line_value(s: S) -> Option<K> {
    Some(match s {
        S::AccTitle => K::AccTitleValue,
        S::AccDescr => K::AccDescrValue,
        S::ClassDefId => K::ClassDefStyleOpts,
        S::ClassStyle => K::StyleClass,
        S::StyleDefStyles => K::StyleDefStyleOpts,
        _ => return None,
    })
}

const DIRECTIONS: [&str; 4] = ["tb", "bt", "rl", "lr"];
const DIRECTION_KINDS: [K; 4] = [
    K::DirectionTB,
    K::DirectionBT,
    K::DirectionRL,
    K::DirectionLR,
];
const MARKERS: [&str; 6] = [
    "<<fork>>",
    "<<join>>",
    "<<choice>>",
    "[[fork]]",
    "[[join]]",
    "[[choice]]",
];
const MARKER_KINDS: [K; 6] = [K::Fork, K::Join, K::Choice, K::Fork, K::Join, K::Choice];

const NONE: isize = -2;

fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// Lexes `t` (the prepared text, ending in `\n`) into the parser's terminals, the last one
/// `EndOfInput` or what `atEnd` gives.
pub(crate) fn lex(t: &[char]) -> Vec<Tok> {
    let mut l = Lexer {
        t,
        lower: t.iter().map(char::to_ascii_lowercase).collect(),
        n: t.len(),
        out: Vec::with_capacity(t.len() / 3 + 8),
        stack: vec![S::Initial],
        state: S::Initial,
        p: 0,
        line_end_at: -1,
        direction_at: [-1; 4],
        marker_at: [-1; 6],
        no_end_note_from: -1,
        brace_at: -1,
        quote_at: -1,
        percent_at: -1,
    };
    while l.p < l.n {
        let before = (l.p, l.out.len(), l.state, l.stack.len());
        l.step();
        // Every step consumes text or changes state; a step that does neither would loop.
        if (l.p, l.out.len(), l.state, l.stack.len()) == before {
            l.p += 1;
        }
    }
    l.at_end();
    l.out
}

struct Lexer<'a> {
    t: &'a [char],
    lower: Vec<char>,
    n: usize,
    out: Vec<Tok>,
    stack: Vec<S>,
    state: S,
    p: usize,
    line_end_at: isize,
    direction_at: [isize; 4],
    marker_at: [isize; 6],
    no_end_note_from: isize,
    brace_at: isize,
    quote_at: isize,
    percent_at: isize,
}

impl Lexer<'_> {
    fn c(&self, i: usize) -> char {
        self.t.get(i).copied().unwrap_or('\0')
    }

    fn at_eof(&self, i: usize) -> bool {
        i >= self.n
    }

    fn space(&self, i: usize) -> bool {
        !self.at_eof(i) && is_space(self.c(i))
    }

    fn word(&self, i: usize) -> bool {
        !self.at_eof(i) && is_word(self.c(i))
    }

    fn emit(&mut self, kind: K, a: usize, b: usize) {
        if !kind.no_terminal() {
            self.out.push(Tok { kind, a, b });
        }
    }

    /// `[a, b)` trimmed of blanks (jison's `yytext.trim()`).
    fn emit_trimmed(&mut self, kind: K, a: usize, b: usize) {
        let (mut x, mut y) = (a, b);
        while x < y && self.space(x) {
            x += 1;
        }
        while y > x && self.space(y - 1) {
            y -= 1;
        }
        self.emit(kind, x, y);
    }

    fn token(&mut self, kind: K, end: usize) {
        self.emit(kind, self.p, end);
        self.p = end;
    }

    fn push(&mut self, s: S) {
        self.stack.push(s);
        self.state = s;
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
        self.state = *self.stack.last().unwrap_or(&S::Initial);
    }

    // --- scanning helpers ---

    /// The lower-cased literal `lit` at `i`.
    fn lit(&self, i: usize, lit: &str) -> Option<usize> {
        let mut j = i;
        for (k, c) in (i..).zip(lit.chars()) {
            if self.lower.get(k) != Some(&c) {
                return None;
            }
            j = k + 1;
        }
        Some(j)
    }

    /// `\s+` from `i`.
    fn spaces1(&self, i: usize) -> Option<usize> {
        let j = self.spaces0(i);
        (j > i).then_some(j)
    }

    fn spaces0(&self, mut i: usize) -> usize {
        while self.space(i) {
            i += 1;
        }
        i
    }

    /// `\b` after a literal ending in a word character.
    fn boundary(&self, i: usize) -> Option<usize> {
        (!self.word(i)).then_some(i)
    }

    /// The first offset at or after `from` that regex `.` does not match.
    fn line_end(&mut self, from: usize) -> usize {
        if self.line_end_at < from as isize {
            let mut i = from;
            while i < self.n && !is_line_end(self.c(i)) {
                i += 1;
            }
            self.line_end_at = i as isize;
        }
        self.line_end_at as usize
    }

    /// The next `\n` at or after `i`.
    fn next_lf(&self, i: usize) -> usize {
        let mut k = i.min(self.n);
        while k < self.n && self.t[k] != '\n' {
            k += 1;
        }
        k
    }

    /// After `i`, the end of one unit of `[^:\n;]`, or `None`.
    fn text_unit(&self, i: usize) -> Option<usize> {
        if i >= self.n || matches!(self.c(i), ':' | '\n' | ';') {
            return None;
        }
        Some(i + 1)
    }

    /// `#…` and `%%(?!{)…` comments: the end of the comment at `p`.
    fn comment(&self) -> Option<usize> {
        let p = self.p;
        let c = self.c(p);
        let hash = c == '#';
        let percent = c == '%' && self.c(p + 1) == '%' && self.c(p + 2) != '{';
        (hash || percent).then(|| self.next_lf(p))
    }

    /// `((?!\n)\s)+`: the end of same-line blanks at `p`.
    fn blanks(&self) -> Option<usize> {
        let mut i = self.p;
        while i < self.n && self.c(i) != '\n' && is_space(self.c(i)) {
            i += 1;
        }
        (i > self.p).then_some(i)
    }

    /// The first `%%` at or after `a`.
    fn find_percent(&self, a: usize) -> isize {
        let mut k = a;
        while k + 1 < self.n {
            if self.t[k] == '%' && self.t[k + 1] == '%' {
                return k as isize;
            }
            k += 1;
        }
        NONE
    }

    /// jison's `processId`: an id holding `%%` ends before it; an id that starts with `%%` is
    /// dropped. Returns false when dropped.
    fn process_id(&mut self, kind: K, a: usize, b: usize) -> bool {
        if self.percent_at != NONE && self.percent_at < a as isize {
            self.percent_at = self.find_percent(a);
        }
        let k = self.percent_at;
        if k == a as isize && b > a {
            self.p = b;
            return false;
        }
        let end = if k >= 0 && (k as usize) < b {
            k as usize
        } else {
            b
        };
        self.emit(kind, a, end);
        self.p = end;
        true
    }

    /// `.*direction\s+XX[^\n]*`: `(kind, end)` at `p`.
    fn direction(&mut self) -> Option<(K, usize)> {
        let le = self.line_end(self.p);
        for (d, &kind) in DIRECTION_KINDS.iter().enumerate() {
            let mut q = self.next_direction(d, self.p);
            if q < 0 || q as usize >= le {
                continue;
            }
            loop {
                let r = self.next_direction(d, q as usize + 1);
                if r >= 0 && (r as usize) < le {
                    q = r;
                } else {
                    break;
                }
            }
            let i = self.spaces0(q as usize + 9);
            return Some((kind, self.next_lf(i + 2)));
        }
        None
    }

    fn find_lower(&self, needle: &str, from: usize) -> isize {
        let first = needle.chars().next().unwrap_or('\0');
        let mut k = from;
        while k < self.n {
            if self.lower[k] == first && self.lit(k, needle).is_some() {
                return k as isize;
            }
            k += 1;
        }
        -1
    }

    /// The first `direction\s+XX` at or after `from`, or -1.
    fn next_direction(&mut self, d: usize, from: usize) -> isize {
        let memo = self.direction_at[d];
        if memo == NONE {
            return -1;
        }
        if memo >= from as isize {
            return memo;
        }
        let xx = DIRECTIONS[d];
        let mut k = self.find_lower("direction", from);
        while k >= 0 {
            let mut i = k as usize + 9;
            if self.space(i) {
                i = self.spaces0(i);
                if self.lit(i, xx).is_some() {
                    self.direction_at[d] = k;
                    return k;
                }
            }
            k = self.find_lower("direction", k as usize + 1);
        }
        self.direction_at[d] = NONE;
        -1
    }

    fn next_marker(&mut self, m: usize, from: usize) -> isize {
        let memo = self.marker_at[m];
        if memo == NONE {
            return -1;
        }
        if memo >= from as isize {
            return memo;
        }
        let k = self.find_lower(MARKERS[m], from);
        self.marker_at[m] = if k < 0 { NONE } else { k };
        k
    }

    // --- rules per start condition ---

    fn step(&mut self) {
        match self.state {
            S::Initial => self.initial(),
            S::Struct => self.structure(),
            S::State => self.state_rules(),
            _ => self.leaf(),
        }
    }

    /// No rule matched: an error. In a value state, leave it; else skip one character.
    fn error(&mut self) {
        if !matches!(self.state, S::Initial | S::Struct | S::State) {
            self.emit(K::Error, self.p, self.p);
            self.pop();
            return;
        }
        let end = self.p + 1;
        self.emit(K::Error, self.p, end);
        self.p = end;
    }

    /// `classDef`, `class`, `style`.
    fn statements(&mut self) -> bool {
        let p = self.p;
        if let Some(e) = self.lit(p, "classdef").and_then(|e| self.spaces1(e)) {
            self.token(K::ClassDef, e);
            self.push(S::ClassDef);
        } else if let Some(e) = self.lit(p, "class").and_then(|e| self.spaces1(e)) {
            self.token(K::Class, e);
            self.push(S::Class);
        } else if let Some(e) = self.lit(p, "style").and_then(|e| self.spaces1(e)) {
            self.token(K::Style, e);
            self.push(S::Style);
        } else {
            return false;
        }
        true
    }

    fn state_keyword(&mut self) -> bool {
        let Some(e) = self.lit(self.p, "state").and_then(|e| self.spaces1(e)) else {
            return false;
        };
        self.token(K::State, e);
        self.push(S::State);
        true
    }

    fn note(&mut self) -> bool {
        let Some(e) = self.lit(self.p, "note").and_then(|e| self.spaces1(e)) else {
            return false;
        };
        self.token(K::Note, e);
        self.push(S::Note);
        true
    }

    /// `[*]`, the id, the description, `-->`, (`--` in struct), `:::`, `@{`.
    fn edges(&mut self, in_struct: bool) -> bool {
        let p = self.p;
        let c = self.c(p);
        if self.starts(p, "[*]") {
            self.token(K::EdgeState, p + 3);
            return true;
        }
        let mut i = p;
        while i < self.n {
            let x = self.c(i);
            if x == ':' || x == '\n' || x == '-' || x == '{' || is_space(x) {
                break;
            }
            if self.starts(i, "@{") {
                break;
            }
            i += 1;
        }
        if i > p {
            self.process_id(K::Id, p, i);
            return true;
        }
        if let Some(e) = self.descr() {
            self.emit_trimmed(K::Descr, p, e);
            self.p = e;
            return true;
        }
        if c == '-' && self.starts(p, "-->") {
            self.token(K::Arrow, p + 3);
        } else if in_struct && c == '-' && self.c(p + 1) == '-' {
            self.token(K::Concurrent, p + 2);
        } else if self.starts(p, ":::") {
            self.token(K::StyleSeparator, p + 3);
        } else if self.starts(p, "@{") {
            // `@\{[^}\n]*\}?`.
            let mut e = p + 2;
            while e < self.n && self.c(e) != '}' && self.c(e) != '\n' {
                e += 1;
            }
            if self.c(e) == '}' && e < self.n {
                e += 1;
            }
            self.token(K::EmbedFold, e);
        } else {
            return false;
        }
        true
    }

    fn starts(&self, i: usize, s: &str) -> bool {
        (i..).zip(s.chars()).all(|(j, c)| self.t.get(j) == Some(&c))
    }

    /// `\s*:(?:[^:\n;]|:[^:\n;])+`: its end at `p`.
    fn descr(&self) -> Option<usize> {
        let mut i = self.spaces0(self.p);
        if self.c(i) != ':' || i >= self.n {
            return None;
        }
        i += 1;
        let mut units = 0;
        loop {
            let mut e = self.text_unit(i);
            if e.is_none() && self.c(i) == ':' && i < self.n {
                e = self.text_unit(i + 1);
            }
            let Some(e) = e else { break };
            i = e;
            units += 1;
        }
        (units > 0).then_some(i)
    }

    /// INITIAL's first rules: `click`, `href`, a string, `default`, the `direction` lines.
    fn initial_head(&mut self) -> bool {
        let p = self.p;
        if let Some(e) = self.lit(p, "click").and_then(|e| self.boundary(e)) {
            self.token(K::Click, e);
        } else if let Some(e) = self.lit(p, "href").and_then(|e| self.boundary(e)) {
            self.token(K::Href, e);
        } else if let Some(e) = self.string() {
            self.token(K::String, e);
        } else if let Some(e) = self.lit(p, "default").and_then(|e| self.boundary(e)) {
            self.token(K::Default, e);
        } else {
            let Some((k, e)) = self.direction() else {
                return false;
            };
            self.token(k, e);
        }
        self.p > p
    }

    /// `"[^"]*"`: its end at `p`.
    fn string(&mut self) -> Option<usize> {
        let p = self.p;
        if self.c(p) != '"' || p >= self.n {
            return None;
        }
        if self.quote_at != NONE && self.quote_at <= p as isize {
            let mut k = p + 1;
            while k < self.n && self.t[k] != '"' {
                k += 1;
            }
            self.quote_at = if k < self.n { k as isize } else { NONE };
        }
        (self.quote_at >= 0).then(|| self.quote_at as usize + 1)
    }

    fn initial(&mut self) {
        let p = self.p;
        let c = self.c(p);
        if c == 'm' && self.embed() {
            return;
        }
        if self.initial_head() {
            return;
        }
        if c == '\n' {
            let mut i = p;
            while i < self.n && self.t[i] == '\n' {
                i += 1;
            }
            return self.token(K::Newline, i);
        }
        if is_space(c) {
            self.p = self.spaces0(p);
            return;
        }
        if let Some(e) = self.comment() {
            self.p = e;
            return;
        }
        if let Some(e) = self.lit(p, "scale").and_then(|e| self.spaces1(e)) {
            self.token(K::Scale, e);
            return self.push(S::Scale);
        }
        if let Some(e) = self.acc(p, "acctitle", ':') {
            self.token(K::AccTitle, e);
            return self.push(S::AccTitle);
        }
        if let Some(e) = self.acc(p, "accdescr", ':') {
            self.token(K::AccDescr, e);
            return self.push(S::AccDescr);
        }
        if let Some(e) = self.acc(p, "accdescr", '{') {
            self.token(K::AccDescrOpen, e);
            return self.push(S::AccDescrMultiline);
        }
        if self.statements() || self.state_keyword() {
            return;
        }
        if c == '{' {
            self.token(K::StructStart, p + 1);
            self.pop();
            return self.push(S::Struct);
        }
        if self.note() {
            return;
        }
        let sd = self
            .lit(p, "statediagram")
            .and_then(|e| self.spaces1(e))
            .or_else(|| self.lit(p, "statediagram-v2").and_then(|e| self.spaces1(e)));
        if let Some(e) = sd {
            return self.token(K::Sd, e);
        }
        if let Some(e) = self
            .lit(p, "hide empty description")
            .and_then(|e| self.boundary(e))
        {
            return self.token(K::HideEmpty, e);
        }
        if self.edges(false) {
            return;
        }
        self.token(K::Invalid, p + 1);
    }

    /// `word\s*<sep>\s*`.
    fn acc(&self, p: usize, word: &str, sep: char) -> Option<usize> {
        let e = self.spaces0(self.lit(p, word)?);
        (self.c(e) == sep && e < self.n).then(|| self.spaces0(e + 1))
    }

    fn structure(&mut self) {
        let p = self.p;
        let c = self.c(p);
        if let Some(e) = self.blanks() {
            self.p = e;
            return;
        }
        if let Some(e) = self.comment() {
            self.p = e;
            return;
        }
        if c == 'm' && self.embed() {
            return;
        }
        if self.statements() || self.state_keyword() {
            return;
        }
        if let Some((k, e)) = self.direction() {
            return self.token(k, e);
        }
        if c == '}' {
            self.token(K::StructStop, p + 1);
            return self.pop();
        }
        if c == '\n' {
            self.p += 1;
            return;
        }
        if self.note() || self.edges(true) {
            return;
        }
        self.error();
    }

    // --- embedded diagram blocks (ADR-15) ---

    /// `mermaid <id>["Title"] {` opening a block, first on its line; its body and closing line.
    fn embed(&mut self) -> bool {
        let p = self.p;
        let mut b = p;
        while b > 0 && is_blank(self.c(b - 1)) {
            b -= 1;
        }
        if b > 0 && self.c(b - 1) != '\n' {
            return false;
        }
        let le = self.next_lf(p);
        let Some(last) = self.opener_brace(p, le) else {
            return false;
        };
        self.emit(K::Embed, p, p + 7);
        let mut from = p + 7;
        while from < self.n && is_blank(self.c(from)) {
            from += 1;
        }
        self.embed_head(from, last);
        self.emit(K::EmbedOpen, last, last + 1);
        self.embed_body(le + 1);
        true
    }

    /// `openerBrace`.
    fn opener_brace(&self, p: usize, end: usize) -> Option<usize> {
        if !self.starts(p, "mermaid") || !is_blank(self.c(p + 7)) {
            return None;
        }
        let mut last = end - 1;
        while last > p + 7 && is_blank(self.c(last)) {
            last -= 1;
        }
        if self.c(last) != '{' {
            return None;
        }
        let mut id = p + 7;
        while id < last && is_blank(self.c(id)) {
            id += 1;
        }
        (id != last).then_some(last)
    }

    fn embed_head(&mut self, from: usize, last: usize) {
        let mut i = from;
        while i < last && self.c(i) != '[' && !is_blank(self.c(i)) {
            i += 1;
        }
        if i > from {
            self.emit(K::EmbedId, from, i);
        }
        if self.c(i) == '[' {
            let mut k = i + 1;
            if self.c(k) == '"' {
                k += 1;
                while k < last && self.c(k) != '"' {
                    k += 1;
                }
                k += 1;
            }
            while k < last && self.c(k) != ']' {
                k += 1;
            }
            if k < last {
                self.emit(K::EmbedTitle, i, k + 1);
                i = k + 1;
            }
        }
        while i < last && is_blank(self.c(i)) {
            i += 1;
        }
        if i < last {
            self.emit(K::Error, i, last);
        }
    }

    /// `endsInBrace`: the line `[a, e)` ends in a `{` outside a `"…"` string.
    fn ends_in_brace(&self, a: usize, e: usize) -> bool {
        let mut quoted = false;
        let mut last = None;
        let mut last_quoted = false;
        for i in a..e {
            let c = self.c(i);
            if c == '"' {
                quoted = !quoted;
            }
            if !is_space(c) {
                last = Some(c);
                last_quoted = quoted;
            }
        }
        last == Some('{') && !last_quoted
    }

    /// `closingLine`: the start of the line whose `}` closes the block, or `None`.
    fn closing_line(&self, s: usize) -> Option<usize> {
        let mut depth = 1;
        let mut line = s;
        while line < self.n {
            let mut e = line;
            while e < self.n && self.c(e) != '\n' {
                e += 1;
            }
            let mut a = line;
            while a < e && is_blank(self.c(a)) {
                a += 1;
            }
            if self.c(a) == '}' && a < e {
                depth -= 1;
                if depth == 0 {
                    return Some(line);
                }
            }
            if self.ends_in_brace(a, e) {
                depth += 1;
            }
            line = e + 1;
        }
        None
    }

    fn embed_body(&mut self, s: usize) {
        let Some(line) = self.closing_line(s) else {
            self.emit(K::EmbedBody, s.min(self.n), self.n);
            self.p = self.n;
            return;
        };
        let mut a = line;
        while a < self.n && is_blank(self.c(a)) {
            a += 1;
        }
        self.emit(K::EmbedBody, s, line);
        self.emit(K::EmbedEnd, a, a + 1);
        self.p = a + 1;
    }

    fn state_rules(&mut self) {
        let p = self.p;
        let c = self.c(p);
        if let Some(e) = self.blanks() {
            self.p = e;
            return;
        }
        if let Some(e) = self.comment() {
            self.p = e;
            return;
        }
        let le = self.line_end(p);
        for m in 0..MARKERS.len() {
            let mut q = self.next_marker(m, p);
            if q < 0 || q as usize >= le {
                continue;
            }
            loop {
                let r = self.next_marker(m, q as usize + 1);
                if r >= 0 && (r as usize) < le {
                    q = r;
                } else {
                    break;
                }
            }
            let q = q as usize;
            let end = q + MARKERS[m].chars().count();
            self.emit_trimmed(MARKER_KINDS[m], p, q);
            self.emit(K::Marker, q, end);
            self.p = end;
            return self.pop();
        }
        if c == '"' {
            self.token(K::Quote, p + 1);
            return self.push(S::StateString);
        }
        if let Some(e) = self.as_rule(p, true) {
            self.token(K::As, e);
            return self.push(S::StateId);
        }
        if let Some(e) = self.multi_word() {
            return self.token(K::MultiWordState, e);
        }
        let mut i = p;
        while i < self.n && self.c(i) != '{' && !is_space(self.c(i)) {
            i += 1;
        }
        if i > p {
            return self.token(K::CompositeState, i);
        }
        if c == '\n' {
            self.p += 1;
            return self.pop();
        }
        if c == '{' {
            self.token(K::StructStart, p + 1);
            self.pop();
            return self.push(S::Struct);
        }
        self.error();
    }

    /// `\s*as\s+` (`spaces` true) or `\s*as\s*`.
    fn as_rule(&self, p: usize, spaces: bool) -> Option<usize> {
        let e = self.lit(self.spaces0(p), "as")?;
        if spaces {
            self.spaces1(e)
        } else {
            Some(self.spaces0(e))
        }
    }

    /// `\w+\s+\w+.*?\{`: the offset of the `{`.
    fn multi_word(&mut self) -> Option<usize> {
        let mut i = self.p;
        while self.word(i) {
            i += 1;
        }
        if i == self.p || !self.space(i) {
            return None;
        }
        i = self.spaces0(i);
        if !self.word(i) {
            return None;
        }
        if self.brace_at != NONE && self.brace_at <= i as isize {
            let mut k = i + 1;
            while k < self.n && self.t[k] != '{' {
                k += 1;
            }
            self.brace_at = if k < self.n { k as isize } else { NONE };
        }
        if self.brace_at >= 0 && (self.brace_at as usize) < self.line_end(i) {
            Some(self.brace_at as usize)
        } else {
            None
        }
    }

    fn up_to(&self, x: char) -> usize {
        let mut k = self.p;
        while k < self.n && self.t[k] != x {
            k += 1;
        }
        k
    }

    fn leaf(&mut self) {
        if let Some(line) = line_value(self.state) {
            let e = self.next_lf(self.p);
            self.token(line, e);
            return self.pop();
        }
        let p = self.p;
        let c = self.c(p);
        match self.state {
            S::StateId => {
                let mut i = p;
                while i < self.n && self.c(i) != '\n' && self.c(i) != '{' {
                    i += 1;
                }
                if self.process_id(K::Id, p, i) {
                    self.pop();
                }
            }
            S::StateString => {
                if c == '"' {
                    self.token(K::Quote, p + 1);
                    return self.pop();
                }
                let e = self.up_to('"');
                self.token(K::StateDescr, e)
            }
            S::Scale => self.scale(),
            S::AccDescrMultiline => {
                if c == '}' {
                    self.token(K::AccDescrClose, p + 1);
                    return self.pop();
                }
                let e = self.up_to('}');
                self.token(K::AccDescrMultilineValue, e)
            }
            S::ClassDef | S::Class | S::Style => self.style_names(),
            S::Note => self.note_side(),
            S::NoteId => self.note_id(),
            S::NoteText => self.note_text(),
            S::FloatingNote => {
                if let Some(e) = self.as_rule(p, false) {
                    self.token(K::As, e);
                    self.pop();
                    return self.push(S::FloatingNoteId);
                }
                if c == '"' {
                    return self.token(K::Quote, p + 1);
                }
                let e = self.up_to('"');
                self.token(K::NoteText, e)
            }
            S::FloatingNoteId => {
                let e = self.next_lf(p);
                if self.process_id(K::Id, p, e) {
                    self.pop();
                }
            }
            _ => self.error(),
        }
    }

    fn scale(&mut self) {
        if self.c(self.p).is_ascii_digit() && self.p < self.n {
            let mut i = self.p;
            while i < self.n && self.c(i).is_ascii_digit() {
                i += 1;
            }
            return self.token(K::Width, i);
        }
        let e = self
            .spaces1(self.p)
            .and_then(|e| self.lit(e, "width"))
            .and_then(|e| self.boundary(e));
        let Some(e) = e else {
            return self.error();
        };
        self.token(K::ScaleWidth, e);
        self.pop();
    }

    fn style_names(&mut self) {
        let p = self.p;
        let next;
        if self.state == S::ClassDef {
            next = S::ClassDefId;
            if let Some(e) = self.lit(p, "default").and_then(|e| self.spaces1(e)) {
                self.token(K::DefaultClassDefId, e);
            } else if let Some(e) = self.word_space(p, false) {
                self.token(K::ClassDefId, e);
            } else {
                return self.error();
            }
        } else if self.state == S::Class {
            next = S::ClassStyle;
            let Some(e) = self.class_ids() else {
                return self.error();
            };
            self.token(K::ClassEntityIds, e);
        } else {
            next = S::StyleDefStyles;
            let Some(e) = self.word_space(p, true) else {
                return self.error();
            };
            self.token(K::StyleIds, e);
        }
        self.pop();
        self.push(next);
    }

    /// `\w+\s+` (or `[\w,]+\s+` with `commas`), backtracking as a regex does: the word run
    /// must end where the blanks start.
    fn word_space(&self, p: usize, commas: bool) -> Option<usize> {
        let mut i = p;
        while i < self.n && (self.word(i) || (commas && self.c(i) == ',')) {
            i += 1;
        }
        if i == p {
            return None;
        }
        self.spaces1(i)
    }

    /// `(\w+)+((,\s*\w+)*)`.
    fn class_ids(&self) -> Option<usize> {
        let mut i = self.p;
        while self.word(i) {
            i += 1;
        }
        if i == self.p {
            return None;
        }
        loop {
            if self.c(i) != ',' || i >= self.n {
                return Some(i);
            }
            let j = self.spaces0(i + 1);
            if !self.word(j) {
                return Some(i);
            }
            let mut j = j;
            while self.word(j) {
                j += 1;
            }
            i = j;
        }
    }

    fn note_side(&mut self) {
        let p = self.p;
        if let Some(e) = self.lit(p, "left of").and_then(|e| self.boundary(e)) {
            self.token(K::LeftOf, e);
        } else if let Some(e) = self.lit(p, "right of").and_then(|e| self.boundary(e)) {
            self.token(K::RightOf, e);
        } else if self.c(p) == '"' && p < self.n {
            self.token(K::Quote, p + 1);
            self.pop();
            return self.push(S::FloatingNote);
        } else {
            return self.error();
        }
        self.pop();
        self.push(S::NoteId);
    }

    /// `\s*[^:\n\s\-]+`, then `processId`.
    fn note_id(&mut self) {
        let p = self.p;
        let s = self.spaces0(p);
        let mut i = s;
        while i < self.n {
            let x = self.c(i);
            if x == ':' || x == '\n' || x == '-' || is_space(x) {
                break;
            }
            i += 1;
        }
        if i == s {
            return self.error();
        }
        if !self.process_id(K::Id, p, i) {
            return;
        }
        self.pop();
        self.push(S::NoteText);
    }

    fn note_text(&mut self) {
        let p = self.p;
        // `\s*:[^:\n;]+`, image `substr(2).trim()`.
        let i = self.spaces0(p);
        if self.c(i) == ':' && i < self.n {
            let mut j = i + 1;
            while let Some(e) = self.text_unit(j) {
                j = e;
            }
            if j > i + 1 {
                self.emit_trimmed(K::NoteText, (p + 2).min(j), j);
                self.p = j;
                return self.pop();
            }
        }
        // `[\s\S]*?\n\s*end note\b`, image `slice(0, -8).trim()`.
        let Some(k) = self.end_note() else {
            return self.error();
        };
        self.emit_trimmed(K::NoteText, p, k);
        self.emit(K::EndNote, k, k + 8);
        self.p = k + 8;
        self.pop();
    }

    /// The first `end note\b` at or after `p` with a `\n` in the blanks before it.
    fn end_note(&mut self) -> Option<usize> {
        let p = self.p;
        if self.no_end_note_from >= 0 && self.no_end_note_from <= p as isize {
            return None;
        }
        let mut k = self.find_lower("end note", p);
        while k >= 0 {
            let ku = k as usize;
            if !self.word(ku + 8) {
                let mut j = ku;
                while j > p && self.space(j - 1) {
                    j -= 1;
                    if self.c(j) == '\n' {
                        return Some(ku);
                    }
                }
            }
            k = self.find_lower("end note", ku + 1);
        }
        self.no_end_note_from = p as isize;
        None
    }

    /// The one match jison tries on the empty rest of the text.
    fn at_end(&mut self) {
        let n = self.n;
        if let Some(line) = line_value(self.state) {
            return self.emit(line, n, n);
        }
        match self.state {
            S::Initial => self.emit(K::EndOfInput, n, n),
            S::StateId | S::FloatingNoteId => self.emit(K::Id, n, n),
            S::StateString => self.emit(K::StateDescr, n, n),
            S::AccDescrMultiline => self.emit(K::AccDescrMultilineValue, n, n),
            S::FloatingNote => self.emit(K::NoteText, n, n),
            _ => {}
        }
    }
}
