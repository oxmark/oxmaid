//! The user journey lexer and parser. Ports `src/parser/{tokens,lexer,parser}.ts` of
//! `@mermaid-js/diagram-journey`: a state machine mirroring v12's `journey.jison` over the v12
//! source view, then recursive descent. The first error diagnostic rejects the diagram;
//! warnings are dropped.

use std::collections::HashMap;

use super::{JourneyModel, JourneySection, JourneyTask};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::charts_common::{esc_reserved, string_number};
use crate::v13::diagrams::charts_view::View;
use crate::Result;

/// Token kinds (`tokens.ts`); comments are not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Journey,
    Title,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultiline,
    AccDescrMultilineValue,
    AccDescrMultilineEnd,
    Section,
    TaskName,
    TaskData,
    Colon,
    /// jison's `EOF` terminal.
    Eof,
    Invalid,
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

/// `isAsciiWord`.
fn ascii_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Not in `[^#\n;]`.
fn line_stop(c: u8) -> bool {
    matches!(c, b'#' | b'\n' | b';')
}

/// Not in `[^#:\n;]`.
fn name_stop(c: u8) -> bool {
    line_stop(c) || c == b':'
}

struct Lexer<'a> {
    /// v12's text: the view with CRs as LFs and one line break appended.
    text: &'a str,
    /// The view as written (CRs kept).
    raw: &'a [u8],
    /// Length without the appended line break.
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
        self.text[q..].find('\n').map_or(self.n, |e| q + e)
    }

    fn literal(&self, word: &str, q: usize) -> bool {
        let b = self.text.as_bytes();
        q + word.len() <= self.n
            && word
                .bytes()
                .enumerate()
                .all(|(k, w)| b[q + k].to_ascii_lowercase() == w)
    }

    fn run_of(&self, q: usize, stop: fn(u8) -> bool) -> usize {
        let b = self.text.as_bytes();
        let mut j = q;
        while j < self.n && !stop(b[j]) {
            j += 1;
        }
        j
    }

    /// `q` plus the width of one v12 character there: a CRLF was one LF.
    fn one_char(&self, q: usize) -> usize {
        if self.raw.get(q) == Some(&b'\r') && self.raw.get(q + 1) == Some(&b'\n') {
            q + 2
        } else {
            q + self
                .text
                .get(q..)
                .and_then(|s| s.chars().next())
                .map_or(1, char::len_utf8)
        }
    }

    fn emit(&mut self, kind: T, start: usize, end: usize, next: usize) {
        self.out.push(Token { kind, start, end });
        self.p = next;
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
        let end = match self.state {
            State::AccTitle => Some(T::AccTitleValue),
            State::AccDescr => Some(T::AccDescrValue),
            State::AccDescrMultiline => Some(T::AccDescrMultilineValue),
            State::Initial => None,
        };
        let len = self.len;
        if let Some(kind) = end {
            self.emit(kind, len, len, len);
        }
        self.emit(T::Eof, len, len, len);
        self.out
    }

    fn pop(&mut self) {
        self.state = self.stack.pop().unwrap_or(State::Initial);
    }

    fn push(&mut self, s: State) {
        self.stack.push(self.state);
        self.state = s;
    }

    fn initial(&mut self) {
        let p = self.p;
        let c = self.byte(p);
        // `%(?!\{)[^\n]*`
        if c == b'%' && self.byte(p + 1) != b'{' {
            self.p = self.line_end(p);
            return;
        }
        // `[^\}]%%[^\n]*`
        if c != b'}' {
            let q = self.one_char(p);
            if self.byte(q) == b'%' && self.byte(q + 1) == b'%' {
                self.p = self.line_end(q);
                return;
            }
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
        if l == b'j' && self.literal("journey", p) && !ascii_word(self.byte(p + 7)) {
            self.emit(T::Journey, p, p + 7, p + 7);
            return;
        }
        if l == b't' && self.keyword_line("title", T::Title, line_stop) {
            return;
        }
        if l == b'a' && self.acc() {
            return;
        }
        if l == b's' && self.keyword_line("section", T::Section, name_stop) {
            return;
        }
        if !name_stop(c) {
            let e = self.run_of(p, name_stop);
            self.emit(T::TaskName, p, e, e);
            return;
        }
        if c == b':' {
            let e = self.run_of(p + 1, line_stop);
            if e > p + 1 {
                self.emit(T::TaskData, p, e, e);
            } else {
                self.emit(T::Colon, p, p + 1, p + 1);
            }
            return;
        }
        self.emit(T::Invalid, p, p + 1, p + 1);
    }

    fn keyword_line(&mut self, word: &str, kind: T, stop: fn(u8) -> bool) -> bool {
        let p = self.p;
        let q = p + word.len();
        if !self.literal(word, p) || self.space_len(q) == 0 {
            return false;
        }
        let after = self.one_char(q);
        let e = self.run_of(after, stop);
        if e == after {
            return false;
        }
        self.emit(kind, p, e, e);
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

/// `s.slice(k)` counted in UTF-16 units: `k - 1` ASCII bytes, then one character.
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

/// JavaScript's `.replace(/\n\s+/g, '\n')`.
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

/// One statement of the document.
enum Node {
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Section(JourneySection),
    Task(JourneyTask),
}

struct Parser<'a> {
    src: &'a str,
    view: &'a View,
    tokens: Vec<Token>,
    i: usize,
    nodes: Vec<Node>,
    sections: HashMap<String, usize>,
    mentions: HashMap<String, usize>,
    tasks: usize,
    items: usize,
    limits: &'a Limits,
}

impl Parser<'_> {
    fn kind(&self) -> Option<T> {
        self.tokens.get(self.i).map(|t| t.kind)
    }

    /// The next token's index, skipping the `accDescr {` opener and its `}`.
    fn skip(&mut self) {
        while matches!(
            self.kind(),
            Some(T::AccDescrMultiline | T::AccDescrMultilineEnd)
        ) {
            self.i += 1;
        }
    }

    fn next(&mut self) -> Token {
        let t = self.tokens[self.i];
        self.i += 1;
        self.skip();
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
                "This user journey has more than {} sections and tasks (maxNodes)",
                self.limits.max_nodes
            )));
        }
        Ok(())
    }

    fn document(&mut self) -> Result<()> {
        self.skip();
        if self.kind() != Some(T::Journey) {
            return Err(self.fail(self.here(), "a user journey starts with `journey`"));
        }
        self.next();
        while let Some(k) = self.kind() {
            match k {
                T::Newline => {
                    self.next();
                }
                T::Eof => {
                    self.next();
                }
                T::Title => {
                    let t = self.next();
                    let text = after_keyword(&self.raw(t), 5);
                    self.nodes.push(Node::Title(text));
                }
                T::AccTitle | T::AccDescr => self.accessibility(k)?,
                T::AccDescrMultilineValue => self.multiline()?,
                T::Section => {
                    let t = self.next();
                    let name = after_keyword(&self.raw(t), 7);
                    let n = self.sections.entry(name.clone()).or_insert(0);
                    *n += 1;
                    let id = format!("s:{}", esc_reserved(&name));
                    let ast = if *n == 1 { id } else { format!("{id}@{n}") };
                    self.nodes.push(Node::Section(JourneySection { ast, name }));
                    self.counted()?;
                }
                T::TaskName => self.task()?,
                _ => return Err(self.fail(self.here(), "Unexpected token in a user journey")),
            }
        }
        Ok(())
    }

    fn accessibility(&mut self, k: T) -> Result<()> {
        let first = self.next();
        let value = self.next();
        if value.start == value.end {
            return Err(self.fail(first.start, "The text ends without an accessible value"));
        }
        let raw = self.raw(value);
        let raw = js_trim(&raw);
        self.nodes.push(if k == T::AccTitle {
            Node::AccTitle(raw.to_string())
        } else {
            Node::AccDescr(drop_indents(raw))
        });
        Ok(())
    }

    fn multiline(&mut self) -> Result<()> {
        let j = self.i;
        let closed = self.tokens.get(j + 1).map(|t| t.kind) == Some(T::AccDescrMultilineEnd);
        if !closed {
            return Err(self.fail(self.tokens[j].start, "Unclosed description"));
        }
        let t = self.next();
        let raw = self.raw(t);
        self.nodes.push(Node::AccDescr(drop_indents(js_trim(&raw))));
        Ok(())
    }

    fn task(&mut self) -> Result<()> {
        let first = self.next();
        let name = self.raw(first);
        if self.kind() != Some(T::TaskData) {
            return Err(self.fail(self.here(), "a task is written `<name>: <score>: <actors>`"));
        }
        let j = self.next();
        let data = self.raw(j);
        let body = data.get(1..).unwrap_or("");
        let pieces: Vec<&str> = body.split(':').collect();
        let people: Vec<String> = if pieces.len() == 1 {
            Vec::new()
        } else {
            pieces[1]
                .split(',')
                .map(|s| js_trim(s).to_string())
                .collect()
        };
        let mut mentions = Vec::new();
        for p in &people {
            if p.is_empty() {
                continue;
            }
            let n = self.mentions.entry(p.clone()).or_insert(0);
            *n += 1;
            let id = format!("a:{}", esc_reserved(p));
            mentions.push(if *n == 1 { id } else { format!("{id}@{n}") });
        }
        self.tasks += 1;
        self.nodes.push(Node::Task(JourneyTask {
            ast: format!("t:{}", self.tasks),
            name,
            score: string_number(pieces[0]),
            people,
            mentions,
            section: String::new(),
            section_index: None,
        }));
        self.counted()
    }
}

/// `parseJourney`: the model, or the first error Mermaid 13 reports.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<JourneyModel> {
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
        nodes: Vec::new(),
        sections: HashMap::new(),
        mentions: HashMap::new(),
        tasks: 0,
        items: 0,
        limits,
    };
    p.document()?;
    let mut model = JourneyModel {
        sections: Vec::new(),
        tasks: Vec::new(),
        actors: Vec::new(),
        title: None,
        acc_title: String::new(),
        acc_descr: String::new(),
    };
    let mut seen = std::collections::HashSet::new();
    for node in p.nodes {
        match node {
            Node::Title(t) => model.title = Some(t),
            Node::AccTitle(t) => model.acc_title = t,
            Node::AccDescr(t) => model.acc_descr = t,
            Node::Section(s) => model.sections.push(s),
            Node::Task(mut t) => {
                if let Some(at) = model.sections.len().checked_sub(1) {
                    t.section = model.sections[at].name.clone();
                    t.section_index = Some(at);
                }
                for a in &t.people {
                    if seen.insert(a.clone()) {
                        model.actors.push(a.clone());
                    }
                }
                model.tasks.push(t);
            }
        }
    }
    model
        .actors
        .sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    if model.title.is_none() {
        model.title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    }
    Ok(model)
}
