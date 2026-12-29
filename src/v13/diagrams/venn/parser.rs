//! The venn lexer and parser. Ports `src/parser/{tokens,lexer,parser,text}.ts` of
//! `@mermaid-js/diagram-venn` over the v12 source view. The first error diagnostic rejects
//! the diagram; warnings are dropped.

use std::collections::{HashMap, HashSet};

use super::{js_sort, VennModel, VennStyle, VennSubset, VennTextNode};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::charts_view::View;
use crate::v13::shared::parser::common_values::is_markdown_string;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum T {
    Venn,
    Title,
    Set,
    Union,
    Text,
    Style,
    IndentText,
    IndentTextKeyword,
    QuotedLabel,
    Label,
    Numeric,
    HexColor,
    RgbaColor,
    RgbColor,
    Identifier,
    String,
    Comma,
    Colon,
    Newline,
    Eof,
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: T,
    start: usize,
    end: usize,
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn is_title_stop(c: u8) -> bool {
    matches!(c, b'#' | b'\n' | b';')
}

fn is_rgb_digit(c: u8) -> bool {
    c.is_ascii_digit() || c == b'.'
}

struct Lexer<'a> {
    text: &'a str,
    len: usize,
    n: usize,
    p: usize,
    bol: bool,
    indent: bool,
    started: bool,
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

    fn blanks(&self, q: usize) -> usize {
        let mut j = q;
        while matches!(self.byte(j), b' ' | b'\t') {
            j += 1;
        }
        j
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

    fn keyword(&self, word: &str, q: usize) -> bool {
        self.literal(word, q) && !is_word(self.byte(q + word.len()))
    }

    fn quote(&self, q: usize) -> Option<usize> {
        self.text.get(q..).and_then(|s| s.find('"')).map(|e| q + e)
    }

    fn emit(&mut self, kind: T, start: usize, end: usize) {
        self.out.push(Token { kind, start, end });
        self.p = end;
    }

    fn token(&mut self, kind: T, length: usize) -> bool {
        self.emit(kind, self.p, self.p + length);
        true
    }

    /// The tokens, or the offset of a character no rule takes.
    fn run(mut self) -> std::result::Result<Vec<Token>, usize> {
        while self.p < self.len && self.space_len(self.p) > 0 {
            self.p += self.space_len(self.p);
        }
        while self.p < self.n {
            let p = self.p;
            let c = self.byte(p);
            let d = self.byte(p + 1);
            if (c == b'%' && d == b'%' && self.byte(p + 2) != b'{')
                || (c != b'}' && d == b'%' && self.byte(p + 2) == b'%')
            {
                self.p = self.line_end(p + 1);
                continue;
            }
            if self.bol && self.at_bol(c) {
                continue;
            }
            if c == b'\n' {
                let mut e = p + 1;
                while self.byte(e) == b'\n' {
                    e += 1;
                }
                self.emit(T::Newline, p, e);
                self.bol = true;
                continue;
            }
            if c == b'%' && d == b'%' {
                self.p = self.line_end(p + 2);
                continue;
            }
            if c == b' ' || c == b'\t' {
                self.p = self.blanks(p);
                continue;
            }
            if !self.word(c) && !self.punctuation(c) {
                return Err(p);
            }
            self.started = true;
        }
        let len = self.len;
        self.out.push(Token {
            kind: T::Eof,
            start: len,
            end: len,
        });
        Ok(self.out)
    }

    fn at_bol(&mut self, c: u8) -> bool {
        let p = self.p;
        if c == b' ' || c == b'\t' {
            let b = self.blanks(p);
            if self.indent && self.keyword("text", b) {
                self.emit(T::IndentText, p, b);
                self.emit(T::IndentTextKeyword, b, b + 4);
                self.bol = false;
                return true;
            }
            self.p = b;
            return true;
        }
        if c == b'\n' {
            return false;
        }
        self.indent = false;
        self.bol = false;
        true
    }

    fn word(&mut self, c: u8) -> bool {
        let p = self.p;
        if self.keywords(c) {
            return true;
        }
        if c == b'[' {
            return self.label();
        }
        let num = self.numeric(c);
        if num > p {
            self.emit(T::Numeric, p, num);
            return true;
        }
        if c == b'#' {
            return self.hex();
        }
        if c.eq_ignore_ascii_case(&b'r') && self.rgb() {
            return true;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let mut e = p + 1;
            while is_word(self.byte(e)) || self.byte(e) == b'-' {
                e += 1;
            }
            self.emit(T::Identifier, p, e);
            return true;
        }
        false
    }

    fn keywords(&mut self, c: u8) -> bool {
        let p = self.p;
        let lc = c.to_ascii_lowercase();
        if lc == b't' && self.literal("title", p) {
            let sp = self.space_len(p + 5);
            let q = p + 5 + sp;
            if sp > 0 && q < self.n && !is_title_stop(self.byte(q)) {
                let mut e = q + self.text[q..].chars().next().map_or(1, char::len_utf8);
                while e < self.n && !is_title_stop(self.byte(e)) {
                    e += 1;
                }
                self.emit(T::Title, p, e);
                return true;
            }
        }
        if lc == b'v' {
            if self.keyword("venn-beta", p) {
                return self.token(T::Venn, 9);
            }
            if !self.started && self.keyword("venn", p) && self.byte(p + 4) != b'-' {
                return self.token(T::Venn, 4);
            }
        }
        if lc == b's' && self.keyword("set", p) {
            self.indent = true;
            return self.token(T::Set, 3);
        }
        if lc == b'u' && self.keyword("union", p) {
            self.indent = true;
            return self.token(T::Union, 5);
        }
        if lc == b't' && self.keyword("text", p) {
            return self.token(T::Text, 4);
        }
        if lc == b's' && self.keyword("style", p) {
            return self.token(T::Style, 5);
        }
        false
    }

    fn label(&mut self) -> bool {
        let p = self.p;
        if self.byte(p + 1) == b'"' {
            return match self.quote(p + 2) {
                Some(q) if self.byte(q + 1) == b']' => {
                    self.emit(T::QuotedLabel, p, q + 2);
                    true
                }
                _ => false,
            };
        }
        let b = self.text.as_bytes();
        let mut e = p + 1;
        while e < self.n && b[e] != b']' && b[e] != b'"' {
            e += 1;
        }
        if e == p + 1 || self.byte(e) != b']' {
            return false;
        }
        self.emit(T::Label, p, e + 1);
        true
    }

    fn hex(&mut self) -> bool {
        let p = self.p;
        let mut e = p + 1;
        while e < p + 9 && self.byte(e).is_ascii_hexdigit() {
            e += 1;
        }
        if e < p + 4 {
            return false;
        }
        self.emit(T::HexColor, p, e);
        true
    }

    fn rgb(&mut self) -> bool {
        let p = self.p;
        let four = self.literal("rgba(", p);
        if !four && !self.literal("rgb(", p) {
            return false;
        }
        let e = if four {
            self.numbers(p + 5, 4)
        } else {
            self.numbers(p + 4, 3)
        };
        let Some(e) = e else { return false };
        self.emit(if four { T::RgbaColor } else { T::RgbColor }, p, e);
        true
    }

    fn numbers(&self, from: usize, count: usize) -> Option<usize> {
        let mut q = from;
        for k in 0..count {
            q = self.spaces(q);
            if !is_rgb_digit(self.byte(q)) {
                return None;
            }
            while is_rgb_digit(self.byte(q)) {
                q += 1;
            }
            q = self.spaces(q);
            let sep = self.byte(q);
            if sep != if k == count - 1 { b')' } else { b',' } {
                return None;
            }
            q += 1;
        }
        Some(q)
    }

    fn digits(&self, from: usize) -> usize {
        let mut e = from;
        while self.byte(e).is_ascii_digit() {
            e += 1;
        }
        e
    }

    fn fraction(&self, at: usize) -> usize {
        if self.byte(at) == b'.' && self.byte(at + 1).is_ascii_digit() {
            self.digits(at + 2)
        } else {
            at
        }
    }

    fn numeric(&self, c: u8) -> usize {
        let p = self.p;
        let start = if c == b'+' || c == b'-' { p + 1 } else { p };
        if self.byte(start).is_ascii_digit() {
            return self.fraction(self.digits(start));
        }
        let e = self.fraction(start);
        if e > start {
            e
        } else {
            p
        }
    }

    fn punctuation(&mut self, c: u8) -> bool {
        let p = self.p;
        match c {
            b'"' => match self.quote(p + 1) {
                Some(q) => {
                    self.emit(T::String, p, q + 1);
                    true
                }
                None => false,
            },
            b',' => self.token(T::Comma, 1),
            b':' => self.token(T::Colon, 1),
            _ => false,
        }
    }
}

/// `esc` of `text.ts`: `%>@#+` and control characters as `%XX` (`%XXXX` from U+0080).
fn esc(name: &str) -> String {
    let needs = |c: char| {
        matches!(
            c,
            '%' | '>' | '@' | '#' | '+' | '\u{0b}' | '\u{0c}' | '\u{7f}' | '\u{fffe}' | '\u{ffff}'
        ) || ('\u{0}'..='\u{8}').contains(&c)
            || ('\u{e}'..='\u{1f}').contains(&c)
    };
    if !name.chars().any(needs) {
        return name.to_string();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        if needs(c) {
            let n = c as u32;
            if n < 0x80 {
                out.push_str(&format!("%{n:02X}"));
            } else {
                out.push_str(&format!("%{n:04X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `normalizeText`.
fn normalize_text(text: &str) -> String {
    let t = js_trim(text);
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

/// `titleText`.
fn title_text(text: &str) -> String {
    let t = js_trim(text);
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_string()
    } else {
        text.to_string()
    }
}

struct Name {
    name: String,
    start: usize,
    end: usize,
}

struct Tail {
    label: Option<String>,
    markdown: bool,
    size: Option<f64>,
}

struct Parser<'a> {
    src: &'a str,
    view: &'a View,
    t: Vec<Token>,
    i: usize,
    limits: &'a Limits,
    mentions: HashMap<String, usize>,
    model: VennModel,
    known_sets: HashSet<String>,
    current_sets: Option<Vec<String>>,
    title: Option<String>,
}

impl Parser<'_> {
    fn kind(&self) -> T {
        self.t.get(self.i).map_or(T::Eof, |t| t.kind)
    }

    fn at_end(&self) -> bool {
        match self.t.get(self.i) {
            None => true,
            Some(t) => t.kind == T::Eof || (t.kind == T::Newline && t.start == t.end),
        }
    }

    fn raw(&self, i: usize) -> String {
        let Some(t) = self.t.get(i) else {
            return String::new();
        };
        let text = self.view.cook(t.start, t.end);
        match t.kind {
            T::QuotedLabel => {
                let mut c = text.chars();
                c.next();
                c.next();
                c.next_back();
                c.next_back();
                c.as_str().to_string()
            }
            T::Label => {
                let mut c = text.chars();
                c.next();
                c.next_back();
                js_trim(c.as_str()).to_string()
            }
            _ => text,
        }
    }

    fn source(&self, at: usize) -> usize {
        self.view.source_offset(at, self.src.len())
    }

    fn fail(&self, message: &str) -> crate::Error {
        let at = self.t.get(self.i).map_or(self.src.len(), |t| t.start);
        syntax_error(self.src, self.source(at), message)
    }

    fn id(&mut self, base: String) -> String {
        let n = self.mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}@{n}")
        }
    }

    fn name(&mut self) -> Name {
        let t = self.t[self.i];
        let name = normalize_text(&self.raw(self.i));
        self.i += 1;
        Name {
            name,
            start: t.start,
            end: t.end,
        }
    }

    fn markdown_id(&self, n: &Name) -> bool {
        let (s, e) = (self.source(n.start), self.source(n.end));
        self.src.get(s..e).is_some_and(is_markdown_string)
    }

    fn ident(&mut self, message: &str) -> Result<Name> {
        if !matches!(self.kind(), T::Identifier | T::String) {
            return Err(self.fail(message));
        }
        Ok(self.name())
    }

    fn ids(&mut self, message: &str) -> Result<Vec<Name>> {
        let mut out = vec![self.ident(message)?];
        while self.kind() == T::Comma {
            self.i += 1;
            out.push(self.ident(message)?);
        }
        Ok(out)
    }

    fn label(&mut self) -> Tail {
        if !matches!(self.kind(), T::QuotedLabel | T::Label) {
            return Tail {
                label: None,
                markdown: false,
                size: None,
            };
        }
        let raw = self.raw(self.i);
        let t = self.t[self.i];
        self.i += 1;
        let (s, e) = (self.source(t.start), self.source(t.end));
        let quoted = self.src.get(s + 1..e.saturating_sub(1)).unwrap_or("");
        let markdown = is_markdown_string(quoted);
        if raw.is_empty() {
            return Tail {
                label: None,
                markdown: false,
                size: None,
            };
        }
        Tail {
            label: Some(normalize_text(&raw)),
            markdown,
            size: None,
        }
    }

    fn tail(&mut self) -> Result<Tail> {
        let mut tail = self.label();
        if self.kind() != T::Colon {
            return Ok(tail);
        }
        self.i += 1;
        if self.kind() != T::Numeric {
            return Err(self.fail("a size is a number, as in `set A:10` or `set A:2.5`"));
        }
        tail.size = Some(self.raw(self.i).parse::<f64>().unwrap_or(f64::NAN));
        self.i += 1;
        Ok(tail)
    }

    fn counted(&self) -> Result<()> {
        let count = self.model.subsets.len() + self.model.text_nodes.len();
        if count > self.limits.max_nodes {
            return Err(limit_error(format!(
                "This venn diagram has more than {} sets, unions and text nodes (maxNodes)",
                self.limits.max_nodes
            )));
        }
        Ok(())
    }

    fn add_subset(
        &mut self,
        ast: String,
        sets: Vec<String>,
        written: usize,
        tail: Tail,
        drawn: bool,
    ) -> Result<()> {
        self.current_sets = Some(sets.clone());
        self.model.subsets.push(VennSubset {
            ast,
            sets,
            size: tail.size.unwrap_or(10.0 / (written as f64).powi(2)),
            default_size: tail.size.is_none(),
            label: tail.label,
            markdown: drawn,
        });
        self.counted()
    }

    fn document(&mut self) -> Result<()> {
        while self.kind() == T::Newline && !self.at_end() {
            self.i += 1;
        }
        if self.kind() != T::Venn {
            return Err(self.fail("a venn diagram starts with `venn` (or `venn-beta`)"));
        }
        self.i += 1;
        loop {
            if self.at_end() {
                return Ok(());
            }
            match self.kind() {
                T::Newline => self.i += 1,
                T::Title => {
                    let text = self.raw(self.i);
                    self.i += 1;
                    let mut c = text.chars();
                    for _ in 0..6 {
                        c.next();
                    }
                    self.title = Some(c.as_str().to_string());
                    self.id("title".to_string());
                }
                T::Set => self.set()?,
                T::Union => self.union()?,
                T::Text => {
                    self.i += 1;
                    let members = self.ids("the sets of a text node, as in `text A t1`")?;
                    let mut sets: Vec<String> = members.into_iter().map(|m| m.name).collect();
                    js_sort(&mut sets);
                    self.text_tail(Some(sets))?;
                }
                T::IndentText => {
                    self.i += 1;
                    if self.kind() == T::IndentTextKeyword {
                        self.i += 1;
                    }
                    let sets = self.current_sets.clone();
                    self.text_tail(sets)?;
                }
                T::Style => self.style()?,
                T::Venn => {
                    return Err(
                        self.fail("`venn` (or `venn-beta`) starts the diagram and comes only once")
                    )
                }
                _ => {
                    return Err(self.fail("a statement: `set`, `union`, `text`, `style` or `title`"))
                }
            }
        }
    }

    fn set(&mut self) -> Result<()> {
        self.i += 1;
        let name = self.ident("a set id such as `A` or `\"A b\"`")?;
        let tail = self.tail()?;
        let ast = self.id(format!("set:{}", esc(&name.name)));
        self.known_sets.insert(name.name.clone());
        let drawn = if tail.label.is_none() {
            self.markdown_id(&name)
        } else {
            tail.markdown
        };
        self.add_subset(ast, vec![name.name], 1, tail, drawn)
    }

    fn union(&mut self) -> Result<()> {
        self.i += 1;
        let members = self.ids("a set id such as `A` or `\"A b\"`")?;
        let tail = self.tail()?;
        let mut sets: Vec<String> = members.iter().map(|m| m.name.clone()).collect();
        js_sort(&mut sets);
        let ast = self.id(format!(
            "union:{}",
            sets.iter().map(|s| esc(s)).collect::<Vec<_>>().join("+")
        ));
        self.current_sets = None;
        if members.len() < 2 {
            return Err(self.fail("union requires multiple identifiers"));
        }
        if members.iter().any(|m| !self.known_sets.contains(&m.name)) {
            return Err(self.fail("unknown set identifier"));
        }
        let drawn = tail.markdown;
        self.add_subset(ast, sets, members.len(), tail, drawn)
    }

    fn text_tail(&mut self, sets: Option<Vec<String>>) -> Result<()> {
        let number = self.kind() == T::Numeric;
        if !number && !matches!(self.kind(), T::Identifier | T::String) {
            return Err(self.fail("the id of the text node, such as `t1`, `\"t 1\"` or `12`"));
        }
        let name = self.name();
        let tail = if number {
            Tail {
                label: None,
                markdown: false,
                size: None,
            }
        } else {
            self.label()
        };
        let drawn = if tail.label.is_none() {
            !number && self.markdown_id(&name)
        } else {
            tail.markdown
        };
        let ast = self.id(format!("text:{}", esc(&name.name)));
        let Some(sets) = sets else { return Ok(()) };
        self.model.text_nodes.push(VennTextNode {
            ast,
            sets,
            id: name.name,
            label: tail.label,
            markdown: drawn,
        });
        self.counted()
    }

    fn style(&mut self) -> Result<()> {
        self.i += 1;
        let targets = self.ids("a set, overlap or text node id such as `A`")?;
        let mut properties: Vec<(String, String)> = Vec::new();
        loop {
            let (key, value) = self.field()?;
            match properties.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = value,
                None => properties.push((key, value)),
            }
            if self.kind() != T::Comma {
                break;
            }
            self.i += 1;
        }
        let mut targets: Vec<String> = targets.into_iter().map(|t| t.name).collect();
        js_sort(&mut targets);
        self.model.styles.push(VennStyle {
            targets,
            properties,
        });
        Ok(())
    }

    fn field(&mut self) -> Result<(String, String)> {
        const HINT: &str = "each style is `key: value`, and a `,` separates them";
        if self.kind() != T::Identifier {
            return Err(self.fail(HINT));
        }
        let key = self.raw(self.i);
        self.i += 1;
        if self.kind() != T::Colon {
            return Err(self.fail(HINT));
        }
        self.i += 1;
        if self.kind() == T::String {
            let value = normalize_text(&self.raw(self.i));
            self.i += 1;
            return Ok((key, value));
        }
        let is_value = |k: T| {
            matches!(
                k,
                T::Identifier | T::Numeric | T::HexColor | T::RgbColor | T::RgbaColor
            )
        };
        if !is_value(self.kind()) {
            return Err(self.fail("a value such as `red`, `#f00`, `2px` or `\"…\"`"));
        }
        let mut parts = Vec::new();
        while is_value(self.kind()) {
            parts.push(self.raw(self.i));
            self.i += 1;
        }
        Ok((key, normalize_text(&parts.join(" "))))
    }
}

/// `parseVenn`: the model, or the first error Mermaid 13 reports.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<VennModel> {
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
        len: n - 1,
        n,
        p: from,
        bol: false,
        indent: false,
        started: false,
        out: Vec::new(),
    };
    let tokens = lexer.run().map_err(|at| {
        syntax_error(
            src,
            view.source_offset(at, src.len()),
            "Unexpected character in a venn diagram",
        )
    })?;
    let mut p = Parser {
        src,
        view: &view,
        t: tokens,
        i: 0,
        limits,
        mentions: HashMap::new(),
        model: VennModel {
            subsets: Vec::new(),
            text_nodes: Vec::new(),
            styles: Vec::new(),
            title: None,
            title_markdown: false,
        },
        known_sets: HashSet::new(),
        current_sets: None,
        title: None,
    };
    p.document()?;
    let mut model = p.model;
    // Mermaid only counts the regions, but fitting them grows with the fifth
    // power of the sets: 500 pairs (32 sets) at most, and a tenth of `maxEdges` past 5,000.
    let pairs = crate::venn::fitted_pairs(model.subsets.iter().map(|s| s.sets.as_slice()));
    let max = limits.costly_edges();
    if pairs > max {
        return Err(limit_error(format!(
            "This venn diagram fits {pairs} pairs of sets, over the limit of {max}"
        )));
    }
    let in_text = p.title.as_deref().map(title_text).unwrap_or_default();
    if !in_text.is_empty() {
        model.title_markdown = p
            .title
            .as_deref()
            .is_some_and(|t| is_markdown_string(js_trim(t)));
        model.title = Some(in_text);
    } else if let Some(front) = pre.front_matter.as_ref().and_then(|f| f.title.clone()) {
        if !front.is_empty() {
            model.title = Some(front);
        }
    }
    Ok(model)
}
