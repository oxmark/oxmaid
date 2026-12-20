//! The kanban parser.
//!
//! Ports `src/parser/{parser,lexer,tokens,text,limits,detect}.ts` of `@mermaid-js/diagram-kanban`
//! with the indentation-tree lexer and statement rules it shares with mindmap
//! (`shared/src/parser/tree-lexer.ts`, `tree-parser.ts`). The lexer mirrors the start conditions
//! and rule order of v12's `kanban.jison` on the text v12 lexed (directives and comment lines cut
//! out, CRLF as LF, `#name;` as v12's placeholders); the grammar is
//!
//! ```text
//! start     = [ SPACELINE ( SPACELINE | NL )* ] KANBAN [ NL ] ( statement stop )+
//! stop      = ( NL | EOF | SPACELINE ) ( NL | EOF )*
//! statement = SPACELIST [ item | ICON | CLASS ] | SPACELINE | item | ICON | CLASS
//! item      = node [ SHAPE_DATA+ ]
//! node      = NODE_ID [ shape ] | shape ;   shape = NODE_DSTART NODE_DESCR NODE_DEND
//! ```
//!
//! Every error diagnostic rejects the render, so the first one found is returned.

use super::{KanbanColumn, KanbanItem, KanbanModel};
use crate::v13::core::config::value::Value;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::yaml::parse_yaml;
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::diagrams::chart_kit::{decode_placeholders, v12_holes, v12_text};
use crate::v13::shared::parser::common_values::{acc_descr_value, acc_title_value};
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum K {
    Keyword,
    SpaceLine,
    SpaceList,
    NodeId,
    NodeDStart,
    NodeDescr,
    NodeDEnd,
    IconStart,
    Icon,
    IconEnd,
    ClassStart,
    Class,
    ClassEnd,
    StringStart,
    StringEnd,
    MdStringStart,
    MdStringEnd,
    DataStart,
    Data,
    DataQuote,
    DataStr,
    DataEnd,
    Newline,
    Eof,
    AccTitle,
    AccDescr,
    Error,
}

/// The kinds the cursor passes over: the text jison matched without returning a token.
fn skipped(k: K) -> bool {
    matches!(
        k,
        K::IconStart
            | K::IconEnd
            | K::ClassStart
            | K::ClassEnd
            | K::StringStart
            | K::StringEnd
            | K::MdStringStart
            | K::MdStringEnd
            | K::DataEnd
    )
}

fn is_data(k: K) -> bool {
    matches!(k, K::DataStart | K::Data | K::DataQuote | K::DataStr)
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: K,
    start: usize,
    end: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Node,
    Nstr,
    Nstr2,
    Icon,
    Class,
    Data,
    DataStr,
}

/// `\s` as a JavaScript regex reads it.
fn is_js_space(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

/// One lex of the body: `text` is v12's text, tokens are offsets into it.
struct Lexer<'a> {
    text: &'a [char],
    n: usize,
    p: usize,
    stack: Vec<S>,
    out: Vec<Token>,
    /// Where a quoted run of shape data left open at the end of the text starts.
    open_run: Option<usize>,
}

impl<'a> Lexer<'a> {
    fn at(&self, q: usize) -> char {
        self.text.get(q).copied().unwrap_or('\0')
    }

    fn state(&self) -> S {
        self.stack.last().copied().unwrap_or(S::Initial)
    }

    fn emit(&mut self, kind: K, start: usize, end: usize) {
        self.out.push(Token { kind, start, end });
        self.p = end;
    }

    fn begin(&mut self, kind: K, end: usize, s: S) {
        let p = self.p;
        self.emit(kind, p, end);
        self.stack.push(s);
    }

    fn pop(&mut self, kind: K, end: usize) {
        let p = self.p;
        self.emit(kind, p, end);
        self.stack.pop();
    }

    /// The end of `.*` from `q`: the line end (LF, CR, U+2028, U+2029).
    fn dot_end(&self, mut q: usize) -> usize {
        while q < self.n && !matches!(self.text[q], '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            q += 1;
        }
        q
    }

    /// The text at `q` is `word` (lower case), without regard to ASCII case.
    fn literal(&self, word: &str, q: usize) -> bool {
        word.chars()
            .enumerate()
            .all(|(i, w)| self.at(q + i).to_ascii_lowercase() == w)
    }

    fn run(mut self) -> (Vec<Token>, Option<usize>) {
        while self.p < self.n {
            let before = self.p;
            match self.state() {
                S::Initial => self.initial(),
                S::Node => self.node(),
                S::Nstr => self.nstr(),
                S::Nstr2 => self.nstr2(),
                S::Icon => self.icon(),
                S::Class => self.class(),
                S::Data => self.data(),
                S::DataStr => self.data_str(),
            }
            if self.p == before {
                // Never stall: a character no rule takes is an error token.
                let p = self.p;
                self.emit(K::Error, p, p + 1);
            }
        }
        if self.state() == S::Initial {
            let n = self.n;
            self.out.push(Token {
                kind: K::Eof,
                start: n,
                end: n,
            });
        }
        (self.out, self.open_run)
    }

    fn initial(&mut self) {
        let p = self.p;
        let c = self.at(p);
        if c == '@' && self.at(p + 1) == '{' {
            self.begin(K::DataStart, p + 2, S::Data);
            return;
        }
        let mut b = p;
        while b < self.n && is_js_space(self.text[b]) {
            b += 1;
        }
        if self.at(b) == '%' && self.at(b + 1) == '%' {
            let e = self.dot_end(b + 2);
            self.emit(K::SpaceLine, p, e);
            return;
        }
        if c.eq_ignore_ascii_case(&'k') && self.literal("kanban", p) {
            let e = p + 6;
            let next = self.at(e);
            if !(next.is_ascii_alphanumeric() || next == '_') {
                self.emit(K::Keyword, p, e);
                return;
            }
        }
        if c == ':' {
            if self.at(p + 1) == ':' && self.at(p + 2) == ':' {
                self.begin(K::ClassStart, p + 3, S::Class);
                return;
            }
            if self.literal("::icon(", p) {
                self.begin(K::IconStart, p + 7, S::Icon);
                return;
            }
        }
        if is_js_space(c) {
            let mut l = b - 1;
            while l > p && self.text[l] != '\n' {
                l -= 1;
            }
            if l > p {
                self.emit(K::SpaceLine, p, l + 1);
            } else if c == '\n' {
                let mut e = p + 1;
                while self.at(e) == '\n' {
                    e += 1;
                }
                self.emit(K::Newline, p, e);
            } else {
                self.emit(K::SpaceList, p, b);
            }
            return;
        }
        let open = opener(c, self.at(p + 1));
        if open > 0 {
            self.begin(K::NodeDStart, p + open, S::Node);
            return;
        }
        if c.eq_ignore_ascii_case(&'a') && self.accessibility() {
            return;
        }
        let mut e = p;
        while e < self.n && !matches!(self.text[e], '(' | '[' | '\n' | ')' | '{' | '}' | '@') {
            e += 1;
        }
        if e > p {
            self.emit(K::NodeId, p, e);
        } else {
            self.emit(K::Error, p, p + 1);
        }
    }

    /// `accTitle: …`, `accDescr: …` or `accDescr { … }`, with only blanks before it on its line.
    fn accessibility(&mut self) -> bool {
        let p = self.p;
        let title = self.literal("acctitle", p);
        if !title && !self.literal("accdescr", p) {
            return false;
        }
        let mut b = p;
        while b > 0 && matches!(self.text[b - 1], ' ' | '\t') {
            b -= 1;
        }
        if b != 0 && self.text[b - 1] != '\n' {
            return false;
        }
        let mut r = p + 8;
        while matches!(self.at(r), ' ' | '\t') {
            r += 1;
        }
        let next = self.at(r);
        if next == ':' {
            let e = self.dot_end(r + 1);
            self.emit(if title { K::AccTitle } else { K::AccDescr }, p, e);
        } else if !title && next == '{' {
            let e = (r + 1..self.n)
                .find(|&q| self.text[q] == '}')
                .map_or(self.n, |q| q + 1);
            self.emit(K::AccDescr, p, e);
        } else {
            return false;
        }
        true
    }

    fn node(&mut self) {
        let p = self.p;
        let (c, d) = (self.at(p), self.at(p + 1));
        if c == '"' {
            if d == '`' {
                self.begin(K::MdStringStart, p + 2, S::Nstr2);
            } else {
                self.begin(K::StringStart, p + 1, S::Nstr);
            }
            return;
        }
        let close = closer(c, d);
        if close > 0 {
            self.pop(K::NodeDEnd, p + close);
            return;
        }
        if c != '}' {
            let mut e = p + 1;
            while e < self.n && !matches!(self.text[e], ')' | ']' | '(' | '}') {
                e += 1;
            }
            self.emit(K::NodeDescr, p, e);
            return;
        }
        let e = self.dot_end(p);
        self.emit(K::NodeDescr, p, e);
    }

    fn nstr(&mut self) {
        let p = self.p;
        if self.at(p) == '"' {
            self.pop(K::StringEnd, p + 1);
            return;
        }
        let e = (p..self.n).find(|&q| self.text[q] == '"').unwrap_or(self.n);
        self.emit(K::NodeDescr, p, e);
    }

    fn nstr2(&mut self) {
        let p = self.p;
        let c = self.at(p);
        if c != '`' && c != '"' {
            let mut e = p + 1;
            while e < self.n && !matches!(self.text[e], '`' | '"') {
                e += 1;
            }
            self.emit(K::NodeDescr, p, e);
        } else if c == '`' && self.at(p + 1) == '"' {
            self.pop(K::MdStringEnd, p + 2);
        } else {
            self.emit(K::Error, p, p + 1);
        }
    }

    fn icon(&mut self) {
        let p = self.p;
        if self.at(p) == ')' {
            self.pop(K::IconEnd, p + 1);
            return;
        }
        let e = (p..self.n).find(|&q| self.text[q] == ')').unwrap_or(self.n);
        self.emit(K::Icon, p, e);
    }

    fn data(&mut self) {
        let p = self.p;
        match self.at(p) {
            '"' => self.begin(K::DataQuote, p + 1, S::DataStr),
            '}' => self.pop(K::DataEnd, p + 1),
            '^' => self.emit(K::Error, p, p + 1),
            _ => {
                let mut e = p + 1;
                while e < self.n && !matches!(self.text[e], '}' | '^' | '"') {
                    e += 1;
                }
                self.emit(K::Data, p, e);
            }
        }
    }

    fn data_str(&mut self) {
        let p = self.p;
        if self.at(p) == '"' {
            self.pop(K::DataQuote, p + 1);
            return;
        }
        let e = (p..self.n).find(|&q| self.text[q] == '"');
        if e.is_none() {
            self.open_run = Some(p);
        }
        self.emit(K::DataStr, p, e.unwrap_or(self.n));
    }

    fn class(&mut self) {
        let p = self.p;
        let c = self.at(p);
        if !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            let e = self.dot_end(p);
            self.pop(K::Class, e);
        } else if c == '\n' {
            self.pop(K::ClassEnd, p + 1);
        } else {
            self.emit(K::Error, p, p + 1);
        }
    }
}

/// The length of the shape opener at `c d` (`-)`, `(-`, `))`, `)`, `((`, `{{`, `(`, `[`), or 0.
fn opener(c: char, d: char) -> usize {
    match c {
        '-' => usize::from(d == ')') * 2,
        '(' => 1 + usize::from(d == '-' || d == '('),
        ')' => 1 + usize::from(d == ')'),
        '{' => usize::from(d == '{') * 2,
        '[' => 1,
        _ => 0,
    }
}

/// The length of the shape closer at `c d` (`))`, `)`, `]`, `}}`, `(-`, `-)`, `((`, `(`), or 0.
fn closer(c: char, d: char) -> usize {
    match c {
        ')' => 1 + usize::from(d == ')'),
        ']' => 1,
        '}' => usize::from(d == '}') * 2,
        '(' => 1 + usize::from(d == '-' || d == '('),
        '-' => usize::from(d == ')') * 2,
        _ => 0,
    }
}

/// `esc` of `parser-kit/ast.ts`: `%`, `>`, `@` and `#` percent-encoded.
fn ast_name(name: &str) -> String {
    if !name.contains(['%', '>', '@', '#']) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 6);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out
}

/// A YAML value as JavaScript's `String()` writes it (`[x, y]` is `x,y`).
fn js_string(v: &Value) -> String {
    match v {
        Value::Arr(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_string(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Obj(_) => "[object Object]".into(),
        v => v.js_string().unwrap_or_default(),
    }
}

/// `entitiesBack`: v12's placeholders turned back into `&…;`, in every string and key.
fn from_placeholders(v: Value) -> Value {
    match v {
        Value::Str(s) => Value::Str(decode_placeholders(&s)),
        Value::Arr(a) => Value::Arr(a.into_iter().map(from_placeholders).collect()),
        Value::Obj(m) => {
            let mut out = crate::v13::core::config::value::Map::new();
            for (k, v) in m.iter() {
                out.insert(decode_placeholders(k), from_placeholders(v.clone()));
            }
            Value::Obj(out)
        }
        v => v,
    }
}

struct Parser<'a> {
    src: &'a str,
    text: Vec<char>,
    /// The source offset of each character of `text`.
    at: Vec<usize>,
    tokens: Vec<Token>,
    open_run: Option<usize>,
    pos: usize,
    max_nodes: usize,
    items: Vec<KanbanItem>,
    columns: Vec<KanbanColumn>,
    columns_by_id: std::collections::HashMap<String, usize>,
    active: Option<usize>,
    count: usize,
    base: usize,
    shallow: bool,
    /// The item the next decoration applies to.
    last: Option<usize>,
    ast_seen: std::collections::HashMap<String, usize>,
    acc_title: String,
    acc_descr: String,
}

/// The parts of one item statement.
struct Parts {
    node_id: Option<String>,
    text: String,
    has_shape: bool,
    markdown: bool,
    indent: usize,
    data: Option<crate::v13::core::config::value::Map>,
}

impl Parser<'_> {
    fn kind(&self) -> K {
        self.tokens.get(self.pos).map_or(K::Eof, |t| t.kind)
    }

    /// Moves past skipped tokens.
    fn settle(&mut self) {
        while self.pos < self.tokens.len() && skipped(self.tokens[self.pos].kind) {
            self.pos += 1;
        }
    }

    /// The current token's index, then moves to the next significant one.
    fn next(&mut self) -> usize {
        let j = self.pos;
        self.pos += 1;
        self.settle();
        j
    }

    fn at_end(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    fn source_at(&self, j: usize) -> usize {
        self.tokens
            .get(j)
            .and_then(|t| self.at.get(t.start))
            .copied()
            .unwrap_or(self.src.len())
    }

    fn error(&self, msg: &str) -> crate::Error {
        let at = if self.at_end() {
            self.src.len()
        } else {
            self.source_at(self.pos)
        };
        syntax_error(self.src, at, msg.to_string())
    }

    /// The characters of token `j`, as collected text (placeholders kept).
    fn chars(&self, j: usize) -> String {
        let t = self.tokens[j];
        self.text[t.start..t.end].iter().collect()
    }

    /// `Lexed.text`: the token's text with entities applied and the shape-data rewrites.
    fn raw(&self, j: usize) -> String {
        let t = self.tokens[j];
        if t.kind == K::DataStart {
            return String::new();
        }
        let text = decode_placeholders(&self.chars(j));
        if t.kind != K::DataStr {
            return text;
        }
        let text = if self.open_run == Some(t.start) {
            text + "\n"
        } else {
            text
        };
        br_runs(&text)
    }

    fn is_stop(k: K) -> bool {
        matches!(k, K::Newline | K::Eof | K::SpaceLine)
    }

    fn parse(&mut self) -> Result<()> {
        self.settle();
        if self.kind() == K::SpaceLine {
            self.next();
            while matches!(self.kind(), K::SpaceLine | K::Newline) {
                self.next();
            }
        }
        if self.kind() != K::Keyword {
            return Err(self.error("a kanban board starts with `kanban`"));
        }
        self.next();
        if self.kind() == K::Newline {
            self.next();
        }
        while !self.at_end() {
            self.statement()?;
            self.stop()?;
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        if Self::is_stop(self.kind()) && !self.at_end() {
            self.next();
            while matches!(self.kind(), K::Newline | K::Eof) && !self.at_end() {
                self.next();
            }
            return Ok(());
        }
        Err(self.error("Expected a line break"))
    }

    fn statement(&mut self) -> Result<()> {
        let kind = self.kind();
        if self.pos > 0 && self.tokens[self.pos - 1].kind == K::ClassEnd {
            return Err(self.error("Expected a line break after a bare `:::`"));
        }
        if kind == K::SpaceList {
            let j = self.next();
            let indent = self.chars(j).chars().count();
            let n = self.kind();
            if self.content(n, indent)? {
                return Ok(());
            }
            if Self::is_stop(n) {
                return Ok(());
            }
            return Err(self.error("Expected an item"));
        }
        if kind == K::SpaceLine {
            self.next();
            return Ok(());
        }
        if !self.content(kind, 0)? {
            return Err(self.error("Expected an item"));
        }
        Ok(())
    }

    fn content(&mut self, kind: K, indent: usize) -> Result<bool> {
        match kind {
            K::NodeId | K::NodeDStart => self.node(indent)?,
            K::Icon | K::Class => self.decoration()?,
            K::AccTitle | K::AccDescr => self.accessibility(),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn accessibility(&mut self) {
        let title = self.kind() == K::AccTitle;
        let j = self.next();
        let raw = self.raw(j);
        let word = if title { "accTitle" } else { "accDescr" };
        let image = format!("{word}{}", raw.get(word.len()..).unwrap_or(""));
        if title {
            self.acc_title = acc_title_value(&image);
        } else {
            self.acc_descr = acc_descr_value(&image);
        }
    }

    fn node(&mut self, indent: usize) -> Result<()> {
        let mut parts = Parts {
            node_id: None,
            text: String::new(),
            has_shape: false,
            markdown: false,
            indent,
            data: None,
        };
        if self.kind() == K::NodeId {
            let j = self.next();
            let id = self.raw(j);
            parts.text = id.clone();
            parts.node_id = Some(id);
        }
        if self.kind() == K::NodeDStart {
            self.next();
            if self.kind() != K::NodeDescr {
                return Err(self.error("Expected the text of the item"));
            }
            let j = self.next();
            parts.text = self.raw(j);
            parts.has_shape = true;
            parts.markdown = j > 0 && self.tokens[j - 1].kind == K::MdStringStart;
            if self.kind() != K::NodeDEnd {
                return Err(self.error("Expected a shape closer"));
            }
            self.next();
        }
        if is_data(self.kind()) {
            self.shape_data(&mut parts)?;
        }
        self.add_item(parts)
    }

    fn shape_data(&mut self, parts: &mut Parts) -> Result<()> {
        // The data as v12 read it, placeholders kept for the YAML read.
        let mut text = String::new();
        let mut closed = false;
        while is_data(self.kind()) {
            let j = self.pos;
            let t = self.tokens[j];
            match t.kind {
                K::DataStart => {}
                K::DataStr => {
                    let s: String = self.chars(j);
                    let s = if self.open_run == Some(t.start) {
                        s + "\n"
                    } else {
                        s
                    };
                    text.push_str(&br_runs(&s));
                }
                _ => text.push_str(&self.chars(j)),
            }
            self.pos += 1;
            closed = self
                .tokens
                .get(self.pos)
                .is_some_and(|t| t.kind == K::DataEnd);
            self.settle();
        }
        if !closed {
            return Err(self.error("Unclosed shape data: the `@{` has no closing `}`"));
        }
        let wrapped = if text.contains(['\n', '\r']) {
            text + "\n"
        } else {
            format!("{{\n{text}\n}}")
        };
        let value =
            parse_yaml(&wrapped, 0, wrapped.len(), "").map_err(|e| self.error(&e.message))?;
        let value = from_placeholders(value);
        let map = match value {
            Value::Null => return Err(self.error("The `@{ … }` data is empty or `null`")),
            Value::Obj(m) => m,
            _ => return Ok(()),
        };
        if let Some(shape) = map.get("shape").filter(|s| s.truthy()) {
            let ok = matches!(shape, Value::Str(s) if *s == s.to_lowercase() && !s.contains('_'));
            if !ok {
                return Err(self.error("No such shape"));
            }
        }
        parts.data = Some(map);
        Ok(())
    }

    fn ast_id(&mut self, name: &str) -> String {
        let n = self.ast_seen.entry(name.to_string()).or_insert(0);
        *n += 1;
        let id = format!("n:{}", ast_name(name));
        if *n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    fn add_item(&mut self, parts: Parts) -> Result<()> {
        let id = parts.node_id.clone().unwrap_or_else(|| parts.text.clone());
        let trimmed = crate::v13::core::svg::style::js_trim(&id).to_string();
        let ast = self.ast_id(&trimmed);
        let first = self.count == 0;
        if first {
            self.base = parts.indent;
        }
        if self.shallow {
            return Err(self.error("Items without section detected"));
        }
        self.count += 1;
        if self.count > self.max_nodes {
            return Err(limit_error(format!(
                "The board has more than {} items (columns and cards), the limit.",
                self.max_nodes
            )));
        }
        let is_column = first || parts.indent == self.base;
        let existing = if is_column {
            self.columns_by_id.get(&id).copied()
        } else {
            None
        };
        if let Some(col) = existing {
            let index = self.columns[col].item;
            let item = &mut self.items[index];
            if parts.has_shape {
                item.label = parts.text;
                item.markdown = parts.markdown;
            }
            if let Some(data) = &parts.data {
                apply_data(item, data);
            }
            self.last = Some(index);
            self.active = Some(col);
            return Ok(());
        }
        let mut item = KanbanItem {
            ast,
            label: parts.text,
            markdown: parts.markdown,
            ticket: None,
            assigned: None,
            priority: None,
            icon: None,
            classes: Vec::new(),
        };
        if let Some(data) = &parts.data {
            apply_data(&mut item, data);
        }
        if parts.indent < self.base {
            self.shallow = true;
        }
        let index = self.items.len();
        self.items.push(item);
        self.last = Some(index);
        if is_column {
            let col = self.columns.len();
            self.columns_by_id.insert(id, col);
            self.columns.push(KanbanColumn {
                item: index,
                cards: Vec::new(),
            });
            self.active = Some(col);
        } else if let Some(col) = self.active.and_then(|c| self.columns.get_mut(c)) {
            col.cards.push(index);
        }
        Ok(())
    }

    fn decoration(&mut self) -> Result<()> {
        let icon = self.kind() == K::Icon;
        let j = self.next();
        let text = self.raw(j);
        let Some(index) = self.last else {
            return Err(self
                .error("A decoration line decorates the item before it, and there is none here"));
        };
        let item = &mut self.items[index];
        if icon {
            item.icon = Some(text);
        } else {
            item.classes = text
                .split(['\t', '\n', '\u{c}', '\r', ' '])
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect();
        }
        Ok(())
    }
}

/// `<shapeDataStr>[^\"]+`'s action: each `\n\s*` as `<br/>`.
fn br_runs(text: &str) -> String {
    if !text.contains('\n') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\n' {
            out.push_str("<br/>");
            while it.peek().is_some_and(|&c| is_js_space(c)) {
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `applyData`: v12 `addNode`'s reading of the data onto `item`.
fn apply_data(item: &mut KanbanItem, doc: &crate::v13::core::config::value::Map) {
    let truthy = |k: &str| doc.get(k).filter(|v| v.truthy());
    if let Some(v) = truthy("label") {
        item.label = js_string(v);
        item.markdown = false;
    }
    if let Some(v) = truthy("icon") {
        item.icon = Some(js_string(v));
    }
    if let Some(v) = truthy("assigned") {
        item.assigned = Some(js_string(v));
    }
    if let Some(v) = truthy("ticket") {
        item.ticket = Some(js_string(v));
    }
    if let Some(v) = truthy("priority") {
        // A priority that is not a string is never drawn.
        item.priority = match v {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        };
    }
}

/// Parses a kanban board.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<KanbanModel> {
    let holes = v12_holes(src, pre);
    let (mut text, mut at) = v12_text(src, pre.body_start, &holes);
    // The lexer reads the body without v12's appended line break.
    text.pop();
    at.pop();
    let lexer = Lexer {
        text: &text,
        n: text.len(),
        p: 0,
        stack: Vec::new(),
        out: Vec::new(),
        open_run: None,
    };
    let (tokens, open_run) = lexer.run();
    if tokens.iter().any(|t| t.kind == K::Error) {
        let t = tokens.iter().find(|t| t.kind == K::Error).copied();
        let at = t
            .and_then(|t| at.get(t.start).copied())
            .unwrap_or(src.len());
        return Err(syntax_error(src, at, "Unexpected character".to_string()));
    }
    let mut p = Parser {
        src,
        text,
        at,
        tokens,
        open_run,
        pos: 0,
        max_nodes: limits.max_nodes,
        items: Vec::new(),
        columns: Vec::new(),
        columns_by_id: std::collections::HashMap::new(),
        active: None,
        count: 0,
        base: 0,
        shallow: false,
        last: None,
        ast_seen: std::collections::HashMap::new(),
        acc_title: String::new(),
        acc_descr: String::new(),
    };
    p.parse()?;
    Ok(KanbanModel {
        items: p.items,
        columns: p.columns,
        acc_title: p.acc_title,
        acc_descr: p.acc_descr,
    })
}
