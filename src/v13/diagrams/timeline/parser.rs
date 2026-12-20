//! The timeline lexer and parser. Ports `src/parser/{tokens,lexer,parser}.ts` of
//! `@mermaid-js/diagram-timeline`: a state machine mirroring v12's `timeline.jison` over the v12
//! source view, then recursive descent. The first error diagnostic rejects the diagram;
//! warnings are dropped.

use super::{TimelineEvent, TimelineModel, TimelinePeriod, TimelineSection};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::charts_view::View;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Timeline,
    TimelineLr,
    TimelineTd,
    Title,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultiline,
    AccDescrMultilineValue,
    AccDescrMultilineEnd,
    Section,
    Event,
    Period,
    Invalid,
    Eof,
    Newline,
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: T,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

/// `isWord`: `[A-Za-z0-9_]`.
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

struct Lexer<'a> {
    text: &'a str,
    raw: &'a [u8],
    len: usize,
    n: usize,
    p: usize,
    stack: Vec<State>,
    state: State,
    out: Vec<Token>,
}

impl Lexer<'_> {
    fn byte(&self, i: usize) -> u8 {
        self.text.as_bytes().get(i).copied().unwrap_or(0)
    }

    fn space_len(&self, i: usize) -> usize {
        match self.text.get(i..).and_then(|s| s.chars().next()) {
            Some(c) if is_space(c) => c.len_utf8(),
            _ => 0,
        }
    }

    fn spaces(&self, q: usize) -> usize {
        let mut j = q;
        loop {
            let l = self.space_len(j);
            if l == 0 {
                return j;
            }
            j += l;
        }
    }

    fn line_end(&self, q: usize) -> usize {
        self.text
            .get(q..)
            .and_then(|s| s.find('\n'))
            .map_or(self.n, |e| q + e)
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        let b = self.text.as_bytes();
        q + word.len() <= self.n
            && word
                .bytes()
                .enumerate()
                .all(|(k, w)| b[q + k].to_ascii_lowercase() == w)
    }

    /// `charEnd`: past one character; a CRLF is one.
    fn char_end(&self, q: usize) -> usize {
        if self.raw.get(q) == Some(&b'\r') && self.raw.get(q + 1) == Some(&b'\n') {
            return q + 2;
        }
        q + self
            .text
            .get(q..)
            .and_then(|s| s.chars().next())
            .map_or(1, char::len_utf8)
    }

    /// `space`: past the blank at `q`, if there is one.
    fn space(&self, q: usize) -> Option<usize> {
        (self.space_len(q) > 0).then(|| self.char_end(q))
    }

    fn emit(&mut self, kind: T, start: usize, end: usize, next: usize) {
        self.out.push(Token { kind, start, end });
        self.p = next;
    }

    fn push(&mut self, s: State) {
        self.stack.push(self.state);
        self.state = s;
    }

    fn pop(&mut self) {
        self.state = self.stack.pop().unwrap_or(State::Initial);
    }

    fn run(mut self) -> Vec<Token> {
        while self.p < self.len && self.space_len(self.p) > 0 {
            self.p += self.space_len(self.p);
        }
        while self.p < self.n {
            match self.state {
                State::Initial => self.initial(),
                State::AccTitle | State::AccDescr => {
                    let kind = if self.state == State::AccTitle {
                        T::AccTitleValue
                    } else {
                        T::AccDescrValue
                    };
                    self.pop();
                    let e = self.line_end(self.p);
                    self.emit(kind, self.p, e, e);
                }
                State::AccDescrMultiline => {
                    let p = self.p;
                    if self.byte(p) == b'}' {
                        self.pop();
                        self.emit(T::AccDescrMultilineEnd, p, p + 1, p + 1);
                    } else {
                        let e = self.text[p..].find('}').map_or(self.n, |e| p + e);
                        self.emit(T::AccDescrMultilineValue, p, e, e);
                    }
                }
            }
        }
        let kind = match self.state {
            State::AccTitle => T::AccTitleValue,
            State::AccDescr => T::AccDescrValue,
            State::AccDescrMultiline => T::AccDescrMultilineValue,
            State::Initial => T::Eof,
        };
        let len = self.len;
        self.emit(kind, len, len, len);
        self.out
    }

    fn initial(&mut self) {
        let p = self.p;
        let c = self.byte(p);
        if c == b'%' && self.byte(p + 1) != b'{' {
            self.p = self.line_end(p);
            return;
        }
        let q = self.char_end(p);
        if c != b'}' && self.byte(q) == b'%' && self.byte(q + 1) == b'%' {
            self.p = self.line_end(q);
            return;
        }
        if c == b'\n' {
            let mut e = p + 1;
            while self.byte(e) == b'\n' {
                e += 1;
            }
            self.emit(T::Newline, p, e, e);
            return;
        }
        if self.space_len(p) > 0 {
            self.p = self.spaces(p);
            return;
        }
        if c == b'#' {
            self.p = self.line_end(p);
            return;
        }
        let l = c.to_ascii_lowercase();
        if l == b't' && (self.header() || self.title()) {
            return;
        }
        if l == b'a' && self.acc() {
            return;
        }
        if l == b's' && self.section() {
            return;
        }
        if c == b':' {
            if !self.event() {
                self.emit(T::Invalid, p, p + 1, p + 1);
            }
            return;
        }
        let b = self.text.as_bytes();
        let mut e = p + 1;
        while e < self.n && !matches!(b[e], b'#' | b':' | b'\n') {
            e += 1;
        }
        // `p + 1` may sit inside a character: step to its end.
        while !self.text.is_char_boundary(e) {
            e += 1;
        }
        self.emit(T::Period, p, e, e);
    }

    fn header(&mut self) -> bool {
        let p = self.p;
        if !self.literal("timeline", p) {
            return false;
        }
        let e = p + 8;
        let mut j = e;
        while matches!(self.byte(j), b' ' | b'\t') {
            j += 1;
        }
        if j > e && (self.literal("lr", j) || self.literal("td", j)) && !is_word(self.byte(j + 2)) {
            let kind = if self.byte(j).eq_ignore_ascii_case(&b'l') {
                T::TimelineLr
            } else {
                T::TimelineTd
            };
            self.emit(kind, p, j + 2, j + 2);
            return true;
        }
        if is_word(self.byte(e)) {
            return false;
        }
        self.emit(T::Timeline, p, e, e);
        true
    }

    fn title(&mut self) -> bool {
        let p = self.p;
        if !self.literal("title", p) {
            return false;
        }
        let Some(after) = self.space(p + 5) else {
            return false;
        };
        let e = self.line_end(after);
        if e == after {
            return false;
        }
        self.emit(T::Title, p, e, e);
        true
    }

    fn section(&mut self) -> bool {
        let p = self.p;
        if !self.literal("section", p) {
            return false;
        }
        let Some(after) = self.space(p + 7) else {
            return false;
        };
        let b = self.text.as_bytes();
        let mut e = after;
        while e < self.n && !matches!(b[e], b':' | b'\n') {
            e += 1;
        }
        if e == after {
            return false;
        }
        self.emit(T::Section, p, e, e);
        true
    }

    fn event(&mut self) -> bool {
        let p = self.p;
        let Some(after) = self.space(p + 1) else {
            return false;
        };
        let b = self.text.as_bytes();
        let mut e = after;
        while e < self.n {
            let d = b[e];
            if d == b'\n' || (d == b':' && self.space_len(e + 1) > 0) {
                break;
            }
            e += 1;
        }
        if e == after {
            return false;
        }
        self.emit(T::Event, p, e, e);
        true
    }

    fn acc(&mut self) -> bool {
        let p = self.p;
        let title = self.literal("acctitle", p);
        if !title && !self.literal("accdescr", p) {
            return false;
        }
        let j = self.spaces(p + 8);
        let d = self.byte(j);
        if d == b':' {
            let e = self.spaces(j + 1);
            self.emit(if title { T::AccTitle } else { T::AccDescr }, p, e, e);
            self.push(if title {
                State::AccTitle
            } else {
                State::AccDescr
            });
            return true;
        }
        if title || d != b'{' {
            return false;
        }
        let next = self.spaces(j + 1);
        self.emit(T::AccDescrMultiline, p, j + 1, next);
        self.push(State::AccDescrMultiline);
        true
    }
}

/// `s.slice(k)` counted in UTF-16 units: `ascii` ASCII bytes, then one character.
fn after_keyword(s: &str, ascii: usize) -> String {
    match s.get(ascii..) {
        Some(rest) => {
            let mut chars = rest.chars();
            chars.next();
            chars.as_str().to_string()
        }
        None => String::new(),
    }
}

/// `description`: `.replace(/\n\s+/g, '\n')` for a description.
fn drop_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek().is_some_and(|&n| is_space(n)) {
            while chars.peek().is_some_and(|&n| is_space(n)) {
                chars.next();
            }
        }
    }
    out
}

struct Parser<'a> {
    src: &'a str,
    view: &'a View,
    tokens: Vec<Token>,
    i: usize,
    limits: &'a Limits,
    items: usize,
    model: TimelineModel,
    title: Option<String>,
}

impl Parser<'_> {
    fn kind(&self) -> Option<T> {
        self.tokens.get(self.i).map(|t| t.kind)
    }

    fn next(&mut self) -> Token {
        let t = self.tokens[self.i];
        self.i += 1;
        t
    }

    fn raw(&self, t: Token) -> String {
        self.view.cook(t.start, t.end)
    }

    fn fail(&self, at: usize, message: &str) -> crate::Error {
        syntax_error(
            self.src,
            self.view.source_offset(at, self.src.len()),
            message,
        )
    }

    fn here(&self) -> usize {
        self.tokens.get(self.i).map_or(0, |t| t.start)
    }

    fn counted(&mut self) -> Result<()> {
        self.items += 1;
        if self.items > self.limits.max_nodes {
            return Err(limit_error(format!(
                "This timeline has more than {} sections, periods and events (maxNodes)",
                self.limits.max_nodes
            )));
        }
        Ok(())
    }

    fn document(&mut self) -> Result<()> {
        match self.kind() {
            Some(T::Timeline | T::TimelineLr) => {}
            Some(T::TimelineTd) => self.model.td = true,
            _ => {
                return Err(self.fail(
                    self.here(),
                    "a timeline starts with `timeline`, `timeline LR` or `timeline TD`",
                ))
            }
        }
        self.next();
        loop {
            let Some(k) = self.kind() else {
                // The text ended inside an accessibility value.
                return Err(self.fail(self.here(), "The text ends inside an accessible value"));
            };
            match k {
                T::Eof => return Ok(()),
                T::Newline | T::AccDescrMultilineValue | T::AccDescrMultilineEnd => {
                    self.next();
                }
                T::Period => {
                    let t = self.next();
                    let text = self.raw(t);
                    let n = self.model.periods.len() + 1;
                    let section = self.model.sections.len().checked_sub(1);
                    self.model.periods.push(TimelinePeriod {
                        ast: format!("per:{n}"),
                        text,
                        section,
                        events: Vec::new(),
                    });
                    self.counted()?;
                }
                T::Event => {
                    let t = self.next();
                    let text = after_keyword(&self.raw(t), 1);
                    let Some(p) = self.model.periods.len().checked_sub(1) else {
                        return Err(self.fail(
                            t.start,
                            "An event needs a time period before it: write it as `<period> : <event>`",
                        ));
                    };
                    let period = &mut self.model.periods[p];
                    let ast = format!("ev:{}.{}", p + 1, period.events.len() + 1);
                    period.events.push(TimelineEvent { ast, text });
                    self.counted()?;
                }
                T::Section => {
                    let t = self.next();
                    let text = after_keyword(&self.raw(t), 7);
                    let n = self.model.sections.len() + 1;
                    self.model.sections.push(TimelineSection {
                        ast: format!("sec:{n}"),
                        text,
                    });
                    self.counted()?;
                }
                T::Title => {
                    let t = self.next();
                    self.title = Some(after_keyword(&self.raw(t), 5));
                }
                T::AccTitle | T::AccDescr => {
                    let first = self.next();
                    let value = self.next();
                    if self.kind().is_none() {
                        return Err(
                            self.fail(first.start, "The text ends without an accessible value")
                        );
                    }
                    let raw = self.raw(value);
                    let text = js_trim(&raw);
                    if k == T::AccTitle {
                        self.model.acc_title = text.to_string();
                    } else {
                        self.model.acc_descr = drop_indents(text);
                    }
                }
                T::AccDescrMultiline => {
                    let open = self.next();
                    if self.kind() == Some(T::AccDescrMultilineValue) {
                        let value = self.next();
                        if self.kind() != Some(T::AccDescrMultilineEnd) {
                            return Err(self.fail(open.start, "Unclosed description"));
                        }
                        let raw = self.raw(value);
                        self.model.acc_descr = drop_indents(js_trim(&raw));
                    }
                    if self.kind().is_some() {
                        self.next();
                    }
                }
                T::Timeline | T::TimelineLr | T::TimelineTd => {
                    return Err(self.fail(
                        self.here(),
                        "`timeline` starts the diagram and comes only once",
                    ))
                }
                T::Invalid | T::AccTitleValue | T::AccDescrValue => {
                    return Err(self.fail(
                        self.here(),
                        "an event is `:`, a blank and its text, e.g. `2002 : LinkedIn`",
                    ))
                }
            }
        }
    }
}

/// `parseTimeline`: the model, or the first error Mermaid 13 reports.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<TimelineModel> {
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let view = View::new(src, pre.body_start, &directives);
    let from = view.local(pre.body_start);
    let text = String::from_utf8_lossy(&view.text).into_owned();
    let n = text.len();
    let lexer = Lexer {
        text: &text,
        raw: view.raw.as_bytes(),
        len: n - 1,
        n,
        p: from,
        stack: Vec::new(),
        state: State::Initial,
        out: Vec::new(),
    };
    let tokens = lexer.run();
    let mut p = Parser {
        src,
        view: &view,
        tokens,
        i: 0,
        limits,
        items: 0,
        model: TimelineModel {
            td: false,
            title: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            sections: Vec::new(),
            periods: Vec::new(),
        },
        title: None,
    };
    p.document()?;
    let front = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let mut model = p.model;
    model.title = match p.title {
        Some(t) if !js_trim(&t).is_empty() || front.is_none() => Some(t),
        _ => front,
    };
    Ok(model)
}
