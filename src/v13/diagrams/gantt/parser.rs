//! The gantt lexer and parser. Ports `src/parser/{tokens,lexer,parser}.ts` of
//! `@mermaid-js/diagram-gantt`: a state machine mirroring v12's `gantt.jison` over the v12
//! source view, then recursive descent into a [`GanttModel`]. The first error diagnostic
//! rejects the diagram; warnings are dropped.

use std::collections::{HashMap, HashSet};

use super::{GanttClick, GanttModel, GanttSection, GanttTask, Tag};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::charts_common::esc_reserved;
use crate::v13::diagrams::charts_view::View;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Gantt,
    DateFormat,
    InclusiveEndDates,
    TopAxis,
    AxisFormat,
    TickInterval,
    Includes,
    Excludes,
    TodayMarker,
    Weekday(u8),
    Weekend(bool),
    Date,
    Title,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultiline,
    AccDescrMultilineValue,
    AccDescrMultilineEnd,
    AccDescription,
    Section,
    TaskText,
    TaskData,
    Colon,
    ClickKeyword,
    ClickId,
    ClickEnd,
    HrefKeyword,
    Href,
    HrefEnd,
    CallKeyword,
    CallbackName,
    CallbackEmptyArgs,
    CallbackArgsOpen,
    CallbackArgs,
    CallbackArgsClose,
    OpenDirective,
    Error,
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
    Click,
    Href,
    CallbackName,
    CallbackArgs,
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

const DAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// `[word, kind, hash]` of the value keywords, in rule order.
const VALUE_KEYWORDS: [(&str, T, bool); 8] = [
    ("dateformat", T::DateFormat, false),
    ("inclusiveenddates", T::InclusiveEndDates, false),
    ("topaxis", T::TopAxis, false),
    ("axisformat", T::AxisFormat, false),
    ("tickinterval", T::TickInterval, false),
    ("includes", T::Includes, false),
    ("excludes", T::Excludes, false),
    ("todaymarker", T::TodayMarker, true),
];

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

    fn until(&self, c: char, q: usize) -> usize {
        self.text
            .get(q..)
            .and_then(|s| s.find(c))
            .map_or(self.n, |e| q + e)
    }

    fn values(&self, q: usize, hash: bool) -> usize {
        let b = self.text.as_bytes();
        let mut j = q;
        while j < self.n {
            let c = b[j];
            if c == b'\n' || c == b';' || (c == b'#' && !hash) {
                break;
            }
            j += 1;
        }
        j
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        let b = self.text.as_bytes();
        q + word.len() <= self.n
            && word
                .bytes()
                .enumerate()
                .all(|(k, w)| b[q + k].to_ascii_lowercase() == w)
    }

    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !is_word(self.byte(q + word.len()))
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

    fn space(&self, q: usize) -> Option<usize> {
        (self.space_len(q) > 0).then(|| self.char_end(q))
    }

    fn emit(&mut self, kind: T, start: usize, end: usize) {
        self.out.push(Token { kind, start, end });
        self.p = end;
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
            let before = self.p;
            self.step();
            if self.p <= before {
                // Never stall: every rule takes at least one character.
                self.p = before + 1;
            }
        }
        let kind = match self.state {
            State::AccTitle => T::AccTitleValue,
            State::AccDescr => T::AccDescrValue,
            State::AccDescrMultiline => T::AccDescrMultilineValue,
            State::Click => T::ClickId,
            State::Href => T::Href,
            State::CallbackName => T::CallbackName,
            State::CallbackArgs => T::CallbackArgs,
            State::Initial => T::Eof,
        };
        let len = self.len;
        self.out.push(Token {
            kind,
            start: len,
            end: len,
        });
        self.out
    }

    fn step(&mut self) {
        let p = self.p;
        let c = self.byte(p);
        match self.state {
            State::Initial => self.initial(),
            State::AccTitle | State::AccDescr => {
                let kind = if self.state == State::AccTitle {
                    T::AccTitleValue
                } else {
                    T::AccDescrValue
                };
                self.pop();
                let e = self.line_end(p);
                self.emit(kind, p, e);
            }
            State::AccDescrMultiline => {
                if c == b'}' {
                    self.pop();
                    self.emit(T::AccDescrMultilineEnd, p, p + 1);
                } else {
                    let e = self.until('}', p);
                    self.emit(T::AccDescrMultilineValue, p, e);
                }
            }
            State::Click => {
                if self.space_len(p) > 0 {
                    self.pop();
                    let e = self.char_end(p);
                    self.emit(T::ClickEnd, p, e);
                } else {
                    let mut e = p + 1;
                    while e < self.n && self.space_len(e) == 0 {
                        e += self.text[e..].chars().next().map_or(1, char::len_utf8);
                    }
                    self.emit(T::ClickId, p, e);
                }
            }
            State::Href => {
                if c == b'"' {
                    self.pop();
                    self.emit(T::HrefEnd, p, p + 1);
                } else {
                    let e = self.until('"', p);
                    self.emit(T::Href, p, e);
                }
            }
            State::CallbackName => {
                if c == b'(' {
                    let j = self.spaces(p + 1);
                    self.pop();
                    if self.byte(j) == b')' {
                        self.emit(T::CallbackEmptyArgs, p, j + 1);
                        return;
                    }
                    self.push(State::CallbackArgs);
                    self.emit(T::CallbackArgsOpen, p, p + 1);
                } else {
                    let e = self.until('(', p);
                    self.emit(T::CallbackName, p, e);
                }
            }
            State::CallbackArgs => {
                if c == b')' {
                    self.pop();
                    self.emit(T::CallbackArgsClose, p, p + 1);
                } else {
                    let e = self.until(')', p);
                    self.emit(T::CallbackArgs, p, e);
                }
            }
        }
    }

    fn initial(&mut self) {
        if self.skipped() || self.keywords() {
            return;
        }
        let p = self.p;
        if self.byte(p) == b':' {
            let e = self.values(p + 1, false);
            if e > p + 1 {
                self.emit(T::TaskData, p, e);
            } else {
                self.emit(T::Colon, p, p + 1);
            }
            return;
        }
        let b = self.text.as_bytes();
        let mut e = p + 1;
        while e < self.n && b[e] != b':' && b[e] != b'\n' {
            e += 1;
        }
        // Never end inside a character.
        while e < self.n && !self.text.is_char_boundary(e) {
            e += 1;
        }
        self.emit(T::TaskText, p, e);
    }

    fn skipped(&mut self) -> bool {
        let p = self.p;
        let c = self.byte(p);
        if c == b'%' && self.byte(p + 1) == b'%' && self.byte(p + 2) == b'{' {
            self.emit(T::OpenDirective, p, p + 3);
            let e = self.line_end(p + 3);
            self.emit(T::Error, p + 3, e);
            return true;
        }
        if c.eq_ignore_ascii_case(&b'a') && self.acc() {
            return true;
        }
        if c == b'%' {
            let mut e = self.line_end(p);
            if self.byte(p + 1) != b'%' {
                while self.byte(e) == b'\n' && e < self.n {
                    e += 1;
                }
            }
            self.p = e.max(p + 1);
            return true;
        }
        let q = self.char_end(p);
        if c != b'}' && self.byte(q) == b'%' {
            self.p = self.line_end(q);
            return true;
        }
        if c == b'\n' {
            let mut e = p + 1;
            while self.byte(e) == b'\n' && e < self.n {
                e += 1;
            }
            self.emit(T::Newline, p, e);
            return true;
        }
        if self.space_len(p) == 0 {
            return false;
        }
        self.p = self.spaces(p);
        true
    }

    fn keywords(&mut self) -> bool {
        let p = self.p;
        let c = self.byte(p);
        let l = c.to_ascii_lowercase();
        if l == b'h' {
            return self.href_keyword();
        }
        if l == b'c' {
            return self.opener("call", T::CallKeyword, State::CallbackName)
                || self.opener("click", T::ClickKeyword, State::Click);
        }
        if l == b'g' && self.keyword("gantt", p) {
            self.emit(T::Gantt, p, p + 5);
            return true;
        }
        if self.value_keyword(l) {
            return true;
        }
        if l == b'w' {
            return self.week();
        }
        if c.is_ascii_digit() {
            return self.date();
        }
        if l == b't' {
            return self.line("title", T::Title);
        }
        if l == b'a' {
            return self.acc_description();
        }
        if l == b's' {
            return self.line("section", T::Section);
        }
        false
    }

    fn href_keyword(&mut self) -> bool {
        let p = self.p;
        if !self.literal("href", p) {
            return false;
        }
        let j = self.spaces(p + 4);
        if j == p + 4 || self.byte(j) != b'"' {
            return false;
        }
        self.emit(T::HrefKeyword, p, j + 1);
        self.push(State::Href);
        true
    }

    fn opener(&mut self, word: &str, kind: T, state: State) -> bool {
        let p = self.p;
        if !self.literal(word, p) {
            return false;
        }
        let j = self.spaces(p + word.len());
        if j == p + word.len() {
            return false;
        }
        self.emit(kind, p, j);
        self.push(state);
        true
    }

    fn value_keyword(&mut self, l: u8) -> bool {
        let p = self.p;
        for (word, kind, hash) in VALUE_KEYWORDS {
            if word.as_bytes()[0] != l {
                continue;
            }
            if matches!(kind, T::InclusiveEndDates | T::TopAxis) {
                if !self.keyword(word, p) {
                    continue;
                }
                self.emit(kind, p, p + word.len());
                return true;
            }
            if !self.literal(word, p) {
                continue;
            }
            let Some(after) = self.space(p + word.len()) else {
                continue;
            };
            let e = self.values(after, hash);
            if e == after {
                continue;
            }
            self.emit(kind, p, e);
            return true;
        }
        false
    }

    fn week(&mut self) -> bool {
        let p = self.p;
        let weekday = self.literal("weekday", p);
        if !weekday && !self.literal("weekend", p) {
            return false;
        }
        let j = self.spaces(p + 7);
        if j == p + 7 {
            return false;
        }
        if weekday {
            for (i, day) in DAYS.iter().enumerate() {
                if self.keyword(day, j) {
                    self.emit(T::Weekday(i as u8), p, j + day.len());
                    return true;
                }
            }
        } else {
            for (day, friday) in [("friday", true), ("saturday", false)] {
                if self.keyword(day, j) {
                    self.emit(T::Weekend(friday), p, j + day.len());
                    return true;
                }
            }
        }
        false
    }

    fn date(&mut self) -> bool {
        let p = self.p;
        for k in 0..10 {
            let c = self.byte(p + k);
            let ok = if k == 4 || k == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            };
            if !ok {
                return false;
            }
        }
        if is_word(self.byte(p + 10)) {
            return false;
        }
        self.emit(T::Date, p, p + 10);
        true
    }

    fn line(&mut self, word: &str, kind: T) -> bool {
        let p = self.p;
        if !self.literal(word, p) {
            return false;
        }
        let Some(after) = self.space(p + word.len()) else {
            return false;
        };
        let e = self.line_end(after);
        if e == after {
            return false;
        }
        self.emit(kind, p, e);
        true
    }

    fn acc_description(&mut self) -> bool {
        let p = self.p;
        if !self.literal("accdescription", p) {
            return false;
        }
        let Some(after) = self.space(p + 14) else {
            return false;
        };
        let e = self.values(after, false);
        if e == after {
            return false;
        }
        self.emit(T::AccDescription, p, e);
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
            self.emit(if title { T::AccTitle } else { T::AccDescr }, p, e);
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
        self.out.push(Token {
            kind: T::AccDescrMultiline,
            start: p,
            end: j + 1,
        });
        self.p = self.spaces(j + 1);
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

/// `mergeTokens`.
fn merge_tokens(list: &mut Vec<String>, seen: &mut HashSet<String>, text: &str) {
    for t in text
        .to_lowercase()
        .split(|c: char| is_space(c) || c == ',')
        .filter(|t| !t.is_empty())
    {
        if seen.insert(t.to_string()) {
            list.push(t.to_string());
        }
    }
}

/// `^\s*tag\s*$`.
fn is_tag(part: &str, tag: &str) -> bool {
    js_trim(part) == tag
}

const TAGS: [(Tag, &str); 5] = [
    (Tag::Active, "active"),
    (Tag::Done, "done"),
    (Tag::Crit, "crit"),
    (Tag::Milestone, "milestone"),
    (Tag::Vert, "vert"),
];

/// `splitData`: the tags and the trimmed fields; `None` when only tags.
fn split_data(data: &str) -> Option<(Vec<Tag>, Vec<String>)> {
    let body = data.strip_prefix(':').unwrap_or(data);
    let parts: Vec<&str> = body.split(',').collect();
    let mut tags = Vec::new();
    let mut k = 0;
    let mut found = true;
    while found {
        found = false;
        for (tag, word) in TAGS {
            let part = parts.get(k)?;
            if !is_tag(part, word) {
                continue;
            }
            if !tags.contains(&tag) {
                tags.push(tag);
            }
            k += 1;
            found = true;
        }
    }
    if k >= parts.len() {
        return None;
    }
    let fields = parts[k..].iter().map(|p| js_trim(p).to_string()).collect();
    Some((tags, fields))
}

struct Parser<'a> {
    src: &'a str,
    view: &'a View,
    tokens: Vec<Token>,
    i: usize,
    limits: &'a Limits,
    m: GanttModel,
    seen_includes: HashSet<String>,
    seen_excludes: HashSet<String>,
    statements: usize,
    auto_ids: usize,
    task_ids: HashMap<String, usize>,
    sections: HashMap<String, usize>,
    title: Option<String>,
}

impl Parser<'_> {
    fn kind(&self) -> Option<T> {
        self.tokens.get(self.i).map(|t| t.kind)
    }

    fn next(&mut self) -> Token {
        let end = self.view.raw.len();
        let t = self.tokens.get(self.i).copied().unwrap_or(Token {
            kind: T::Eof,
            start: end,
            end,
        });
        self.i += 1;
        t
    }

    fn raw(&self, t: Token) -> String {
        // A value that runs to the end of the text ends on the appended line break.
        let end = t.end.min(self.view.raw.len());
        self.view.cook(t.start.min(end), end)
    }

    fn at(&self, i: usize) -> usize {
        self.view.source_offset(i, self.src.len())
    }

    fn fail(&self, at: usize, message: &str) -> crate::Error {
        syntax_error(self.src, self.at(at), message)
    }

    fn here(&self) -> usize {
        self.tokens
            .get(self.i)
            .map_or(self.view.raw.len(), |t| t.start)
    }

    fn statement_id(&mut self) -> String {
        self.statements += 1;
        format!("st:{}", self.statements)
    }

    fn check_nodes(&self) -> Result<()> {
        let count = self.m.sections.len() + self.m.tasks.len();
        if count > self.limits.max_nodes {
            return Err(limit_error(format!(
                "This gantt chart has more than {} sections and tasks (maxNodes)",
                self.limits.max_nodes
            )));
        }
        Ok(())
    }

    fn document(&mut self) -> Result<()> {
        if self.kind() != Some(T::Gantt) {
            return Err(self.fail(self.here(), "a gantt chart starts with `gantt`"));
        }
        self.next();
        self.statement_id();
        let mut eof = false;
        while let Some(k) = self.kind() {
            match k {
                T::Eof => {
                    eof = true;
                    self.next();
                }
                T::Newline => {
                    self.next();
                }
                _ => self.line(k)?,
            }
        }
        if !eof {
            return Err(self.fail(self.here(), "The text ends inside a value"));
        }
        Ok(())
    }

    fn line(&mut self, k: T) -> Result<()> {
        match k {
            T::DateFormat
            | T::AxisFormat
            | T::TickInterval
            | T::Includes
            | T::Excludes
            | T::TodayMarker => {
                let t = self.next();
                let raw = self.raw(t);
                let skip = match k {
                    T::DateFormat | T::AxisFormat => 10,
                    T::TickInterval => 12,
                    T::TodayMarker => 11,
                    _ => 8,
                };
                let value = after_keyword(&raw, skip);
                match k {
                    T::DateFormat => self.m.date_format = value,
                    T::AxisFormat => self.m.axis_format = value,
                    T::TickInterval => self.m.tick_interval = Some(value),
                    T::TodayMarker => self.m.today_marker = value,
                    T::Includes => {
                        merge_tokens(&mut self.m.includes, &mut self.seen_includes, &value)
                    }
                    _ => merge_tokens(&mut self.m.excludes, &mut self.seen_excludes, &value),
                }
                self.statement_id();
            }
            T::InclusiveEndDates | T::TopAxis => {
                self.next();
                if k == T::TopAxis {
                    self.m.top_axis = true;
                } else {
                    self.m.inclusive_end_dates = true;
                }
                self.statement_id();
            }
            T::Weekday(d) => {
                self.next();
                self.m.weekday = Some(DAYS[d as usize].to_string());
                self.statement_id();
            }
            T::Weekend(friday) => {
                self.next();
                self.m.weekend_friday = friday;
                self.statement_id();
            }
            T::Title => {
                let t = self.next();
                let text = after_keyword(&self.raw(t), 5);
                let id = self.statement_id();
                self.title = Some(text);
                self.m.title_ast = Some(id);
            }
            T::AccTitle | T::AccDescr => {
                let first = self.next();
                let value = self.next();
                if self.kind().is_none() {
                    return Err(self.fail(first.start, "The text ends without an accessible value"));
                }
                let raw = self.raw(value);
                let text = js_trim(&raw);
                if k == T::AccTitle {
                    self.m.acc_title = text.to_string();
                } else {
                    self.m.acc_descr = drop_indents(text);
                }
                self.statement_id();
            }
            T::AccDescrMultiline => {
                let open = self.next();
                if self.kind() == Some(T::AccDescrMultilineValue) {
                    let value = self.next();
                    if self.kind() != Some(T::AccDescrMultilineEnd) {
                        return Err(self.fail(open.start, "Unclosed description"));
                    }
                    let raw = self.raw(value);
                    self.m.acc_descr = drop_indents(js_trim(&raw));
                }
                if self.kind().is_some() {
                    self.next();
                }
                self.statement_id();
            }
            T::Section => {
                let t = self.next();
                let text = after_keyword(&self.raw(t), 7);
                let name = js_trim(&text).to_string();
                let n = self.sections.entry(name.clone()).or_insert(0);
                *n += 1;
                let id = format!("s:{}", esc_reserved(&name));
                let ast = if *n == 1 { id } else { format!("{id}@{n}") };
                self.m.sections.push(GanttSection { ast, text });
                self.check_nodes()?;
            }
            T::TaskText => self.task()?,
            T::ClickKeyword => self.click()?,
            T::Gantt => {
                return Err(self.fail(self.here(), "`gantt` starts the chart and comes only once"))
            }
            T::AccTitleValue
            | T::AccDescrValue
            | T::AccDescrMultilineValue
            | T::AccDescrMultilineEnd
            | T::ClickId
            | T::ClickEnd
            | T::Href
            | T::HrefEnd
            | T::CallbackName
            | T::CallbackEmptyArgs
            | T::CallbackArgsOpen
            | T::CallbackArgs
            | T::CallbackArgsClose => {
                self.next();
            }
            _ => {
                return Err(self.fail(
                    self.here(),
                    "expected a task, a section, a setting or a statement",
                ))
            }
        }
        Ok(())
    }

    fn task(&mut self) -> Result<()> {
        let text_at = self.next();
        if self.kind() != Some(T::TaskData) {
            return Err(self.fail(
                text_at.start,
                "a task is its text, `:` and its data, e.g. `Design :a1, 2024-01-01, 3d`",
            ));
        }
        let data_at = self.next();
        let text = self.raw(text_at);
        let data = self.raw(data_at);
        let Some((tags, fields)) = split_data(&data) else {
            return Err(self.fail(
                data_at.start,
                "A task needs a start, an end or a duration after its tags, e.g. `Design :done, 2024-01-01, 3d`.",
            ));
        };
        let many = fields.len() >= 3;
        let too_many = fields.len() > 3;
        let id = if !many {
            self.auto_ids += 1;
            format!("task{}", self.auto_ids)
        } else if !too_many {
            fields[0].clone()
        } else {
            String::new()
        };
        let prev = self.m.tasks.last();
        let prev_id = prev.filter(|p| p.fields.len() <= 3).map(|p| p.id.clone());
        let section = self.m.sections.len().checked_sub(1);
        let ast = if too_many {
            self.statement_id()
        } else {
            let n = self.task_ids.entry(id.clone()).or_insert(0);
            *n += 1;
            if *n == 1 {
                format!("t:{}", esc_reserved(&id))
            } else {
                format!("t:{}@{}", esc_reserved(&id), n)
            }
        };
        let end = fields[if many { 2 } else { fields.len() - 1 }].clone();
        let start = (fields.len() > 1).then(|| fields[if many { 1 } else { 0 }].clone());
        let range_start = self.at(text_at.start);
        self.m.tasks.push(GanttTask {
            ast,
            id,
            text,
            section,
            tags,
            fields,
            start,
            end,
            prev_id,
            range_start,
        });
        self.check_nodes()
    }

    fn click(&mut self) -> Result<()> {
        let first = self.next();
        let ok =
            matches!(self.tokens.get(self.i), Some(t) if t.kind == T::ClickId && t.end > t.start);
        if !ok {
            return Err(self.fail(
                first.start,
                "write `click <ids> href \"<url>\"` or `click <ids> call <function>()`",
            ));
        }
        let ids_at = self.next();
        let ids: Vec<String> = self.raw(ids_at).split(',').map(str::to_string).collect();
        if self.kind() == Some(T::ClickEnd) {
            self.next();
        }
        let mut href = None;
        let mut call = false;
        match self.kind() {
            Some(T::CallKeyword) => {
                self.callback()?;
                call = true;
                if self.kind() == Some(T::HrefKeyword) {
                    href = Some(self.link()?);
                }
            }
            Some(T::HrefKeyword) => {
                href = Some(self.link()?);
                if self.kind() == Some(T::CallKeyword) {
                    self.callback()?;
                    call = true;
                }
            }
            _ => {
                return Err(self.fail(
                    first.start,
                    "write `click <ids> href \"<url>\"` or `click <ids> call <function>()`",
                ))
            }
        }
        self.m.clicks.push(GanttClick {
            ids,
            href,
            call,
            range_start: self.at(first.start),
        });
        Ok(())
    }

    fn callback(&mut self) -> Result<()> {
        let keyword = self.next();
        if self.kind() != Some(T::CallbackName) {
            return Err(self.fail(keyword.start, "a callback is written `call <function>()`"));
        }
        self.next();
        match self.kind() {
            Some(T::CallbackEmptyArgs) => {
                self.next();
                Ok(())
            }
            Some(T::CallbackArgsOpen) => {
                let open = self.next();
                self.next();
                if self.kind() != Some(T::CallbackArgsClose) {
                    return Err(self.fail(open.start, "Unclosed callback arguments"));
                }
                self.next();
                Ok(())
            }
            _ => Err(self.fail(
                keyword.start,
                "The `call` has no `(` after its function name. Write it as `call <function>()`.",
            )),
        }
    }

    fn link(&mut self) -> Result<String> {
        let open = self.next();
        if self.kind() != Some(T::Href) {
            return Err(self.fail(open.start, "a link is written `href \"<url>\"`"));
        }
        let t = self.next();
        let url = self.raw(t);
        if self.kind() != Some(T::HrefEnd) {
            return Err(self.fail(open.start, "Unclosed link"));
        }
        self.next();
        Ok(url)
    }
}

/// `parseGantt`: the model (not yet scheduled), or the first error Mermaid 13 reports.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<GanttModel> {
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
        m: GanttModel::default(),
        seen_includes: HashSet::new(),
        seen_excludes: HashSet::new(),
        statements: 0,
        auto_ids: 0,
        task_ids: HashMap::new(),
        sections: HashMap::new(),
        title: None,
    };
    p.document()?;
    let mut model = p.m;
    let front = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    model.title = p.title.or(front);
    Ok(model)
}
