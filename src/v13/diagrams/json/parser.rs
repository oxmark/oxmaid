//! The JSON diagram parser: `packages/diagram-json/src/parser/` (`parser.ts`, `statements.ts`,
//! `styles.ts`, `path.ts`, `text.ts`) and `shared/src/parser/fold.ts` (`foldView`). Recursive
//! descent over [`super::lexer::lex`]'s tokens; the first problem rejects the source, as every
//! `JSON_PARSE` error does, and warnings are dropped.

use std::collections::{HashMap, HashSet};

use super::lexer::{lex, Token, T};
use super::model::{JsonModel, Node, Styled, Val};
use crate::v13::core::config::value::Value;
use crate::v13::core::layout::types::Dir;
use crate::v13::core::pipeline::syntax_error;
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::surrogates::{lone_surrogate, surrogate_char};
use crate::v13::core::svg::style::js_trim;
use crate::v13::shared::parser::common_values::{acc_descr_value, acc_title_value};
use crate::{Error, Result};

/// `MAX_JSON_DEPTH`.
pub(crate) const MAX_JSON_DEPTH: usize = 256;

/// `ROOT_PATH`.
pub(crate) const ROOT_PATH: &str = "$";

/// `IDENTIFIER`: a key a path writes bare.
fn is_identifier(key: &str) -> bool {
    let b = key.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_' || b[0] == b'$')
        && b[1..]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$')
}

/// `JSON.stringify(s)` of a string.
pub(crate) fn json_stringify(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => match lone_surrogate(c) {
                Some(u) => out.push_str(&format!("\\u{u:04x}")),
                None => out.push(c),
            },
        }
    }
    out.push('"');
    out
}

/// `keyPath`.
pub(crate) fn key_path(parent: &str, key: &str) -> String {
    let base = if parent == ROOT_PATH { "" } else { parent };
    if !is_identifier(key) || (base.is_empty() && key == ROOT_PATH) {
        return format!("{base}[{}]", json_stringify(key));
    }
    if base.is_empty() {
        key.to_string()
    } else {
        format!("{base}.{key}")
    }
}

/// `indexPath`.
pub(crate) fn index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}

/// `readString`: the text of a string token (quotes included), escapes decoded, or `None` on
/// its first problem.
fn read_string(image: &str) -> Option<String> {
    let b = image.as_bytes();
    let last = b.len().checked_sub(1)?;
    let mut out = String::new();
    let mut from = 1;
    let mut j = 1;
    // A high surrogate escape waiting for its low half.
    let mut high: Option<u32> = None;
    let flush = |out: &mut String, high: &mut Option<u32>| {
        if let Some(h) = high.take() {
            out.push(surrogate_char(h));
        }
    };
    while j < b.len() {
        let c = b[j];
        if c == b'"' && j == last {
            if j > from {
                flush(&mut out, &mut high);
            }
            out.push_str(&image[from..j]);
            flush(&mut out, &mut high);
            return Some(out);
        }
        if c < 0x20 {
            return None;
        }
        if c != b'\\' {
            j += 1;
            continue;
        }
        if j > from {
            flush(&mut out, &mut high);
            out.push_str(&image[from..j]);
        }
        let letter = *b.get(j + 1)?;
        if letter != b'u' {
            let ch = match letter {
                b'"' => '"',
                b'\\' => '\\',
                b'/' => '/',
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                _ => return None,
            };
            flush(&mut out, &mut high);
            out.push(ch);
            j += 2;
            from = j;
            continue;
        }
        let hex = image.get(j + 2..j + 6)?;
        if !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let unit = u32::from_str_radix(hex, 16).ok()?;
        match unit {
            0xD800..=0xDBFF => {
                flush(&mut out, &mut high);
                high = Some(unit);
            }
            0xDC00..=0xDFFF => match high.take() {
                Some(h) => out.push(
                    char::from_u32(0x10000 + ((h - 0xD800) << 10) + (unit - 0xDC00))
                        .unwrap_or('\u{fffd}'),
                ),
                None => out.push(surrogate_char(unit)),
            },
            _ => {
                flush(&mut out, &mut high);
                out.push(char::from_u32(unit).unwrap_or('\u{fffd}'));
            }
        }
        j += 6;
        from = j;
    }
    None
}

/// `NUMBER`: `-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?`.
fn is_json_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'-'));
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    match b.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => i += digits(i),
        _ => return false,
    }
    if b.get(i) == Some(&b'.') {
        let n = digits(i + 1);
        if n == 0 {
            return false;
        }
        i += 1 + n;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let n = digits(i);
        if n == 0 {
            return false;
        }
        i += n;
    }
    i == b.len()
}

/// The end of the bare key at `at` (`BARE`), if one starts there.
fn bare_end(t: &[u8], at: usize) -> Option<usize> {
    let first = *t.get(at)?;
    if !(first.is_ascii_alphabetic() || first == b'_' || first == b'$') {
        return None;
    }
    let n = t[at + 1..]
        .iter()
        .take_while(|&&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$')
        .count();
    Some(at + 1 + n)
}

/// `quotedEnd`: after the closing quote of the key at `at`.
fn quoted_end(t: &[u8], at: usize) -> Option<usize> {
    let mut j = at + 1;
    while j < t.len() {
        match t[j] {
            b'"' => return Some(j + 1),
            b'\\' => j += 2,
            _ => j += 1,
        }
    }
    None
}

/// `readPath`: the path `text` names, as the model writes it.
pub(crate) fn read_path(text: &str) -> Option<String> {
    let t = text.as_bytes();
    let (mut path, mut end) =
        if t.first() == Some(&b'$') && matches!(t.get(1), None | Some(b'.' | b'[')) {
            (ROOT_PATH.to_string(), 1)
        } else if t.first() == Some(&b'[') {
            (ROOT_PATH.to_string(), 0)
        } else {
            let e = bare_end(t, 0)?;
            (key_path(ROOT_PATH, &text[..e]), e)
        };
    while end < t.len() {
        let i = end;
        if t[i] == b'.' {
            let e = bare_end(t, i + 1)?;
            path = key_path(&path, &text[i + 1..e]);
            end = e;
            continue;
        }
        if t[i] != b'[' {
            return None;
        }
        if t.get(i + 1) == Some(&b'"') {
            let e = quoted_end(t, i + 1)?;
            if t.get(e) != Some(&b']') {
                return None;
            }
            let key = read_string(&text[i + 1..e])?;
            path = key_path(&path, &key);
            end = e + 1;
            continue;
        }
        // `(?:0|[1-9][0-9]*)\]`.
        let n = t[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 || (n > 1 && t[i + 1] == b'0') || t.get(i + 1 + n) != Some(&b']') {
            return None;
        }
        let digits = &text[i + 1..i + 1 + n];
        // `Number(...)` then back to a string: the shortest form of the double.
        let index = digits.parse::<f64>().unwrap_or(f64::NAN);
        path = format!(
            "{path}[{}]",
            crate::v13::core::svg::escape::js_number(index)
        );
        end = i + 2 + n;
    }
    Some(path)
}

/// `foldView`: `collapsed` (true) or `expanded` (false), or `None`.
fn fold_view(data: &str) -> Option<bool> {
    if !data.starts_with("@{") || !data.ends_with('}') {
        return None;
    }
    let text = &data[1..];
    let value = crate::v13::core::preprocess::yaml::parse_yaml(text, 0, text.len(), "").ok()?;
    let Value::Obj(map) = value else {
        return None;
    };
    if map.len() != 1 {
        return None;
    }
    match map.get("view") {
        Some(Value::Str(s)) if s == "collapsed" => Some(true),
        Some(Value::Str(s)) if s == "expanded" => Some(false),
        _ => None,
    }
}

/// `CLASS_NAME`: `^[A-Za-z_][\w-]*$`.
fn is_class_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b[1..]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// `listEnd`: where the path from `from` of a `class` list ends.
fn list_end(t: &[u8], from: usize) -> usize {
    let mut quoted = false;
    let mut j = from;
    while j < t.len() {
        let ch = t[j];
        if quoted && ch == b'\\' {
            j += 1;
        } else if ch == b'"' {
            quoted = !quoted;
        } else if ch == b',' && !quoted {
            return j;
        }
        j += 1;
    }
    t.len()
}

/// A path a `class` or `style` statement named (`Named`).
struct Named {
    path: String,
    class_name: Option<String>,
    styles: Option<Vec<String>>,
}

/// One parse.
pub(super) struct Parser<'a> {
    /// `JSON` or `YAML`, for the errors.
    language: &'static str,
    src: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    pub nodes: Vec<Node>,
    direction: Dir,
    acc_title: String,
    acc_descr: String,
    defs: Vec<(String, Vec<String>)>,
    def_index: HashMap<String, usize>,
    named: Vec<Named>,
    /// The fold statements: the path and whether it collapses.
    folds: Vec<(String, bool)>,
}

impl<'a> Parser<'a> {
    pub(super) fn new(language: &'static str, src: &'a str, tokens: Vec<Token>) -> Self {
        Parser {
            language,
            src,
            tokens,
            pos: 0,
            nodes: Vec::new(),
            direction: Dir::LR,
            acc_title: String::new(),
            acc_descr: String::new(),
            defs: Vec::new(),
            def_index: HashMap::new(),
            named: Vec::new(),
            folds: Vec::new(),
        }
    }

    /// The header of a YAML diagram and the statements before its body.
    pub(super) fn before_yaml_body(&mut self) -> Result<()> {
        self.blank_lines();
        self.eat(T::Header);
        self.line_end()?;
        while self.eat(T::Newline) {
            self.blank_lines();
            if self.kind() == T::Eof {
                break;
            }
            if !self.statement()? {
                return Err(self.fail("expected a statement"));
            }
            self.line_end()?;
        }
        Ok(())
    }

    fn line_end(&self) -> Result<()> {
        if matches!(self.kind(), T::Newline | T::Eof) {
            Ok(())
        } else {
            Err(self.fail("expected the end of the line"))
        }
    }

    fn tok(&self) -> Token {
        self.tokens[self.pos]
    }

    fn kind(&self) -> T {
        self.tokens[self.pos].kind
    }

    fn text(&self) -> &'a str {
        let t = self.tok();
        &self.src[t.start..t.end]
    }

    fn next(&mut self) {
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
    }

    fn eat(&mut self, k: T) -> bool {
        if self.kind() == k {
            self.next();
            true
        } else {
            false
        }
    }

    fn fail(&self, message: &str) -> Error {
        self.fail_at(message, self.tok().start)
    }

    pub(super) fn fail_at(&self, message: &str, at: usize) -> Error {
        syntax_error(
            self.src,
            at,
            format!("Invalid {}: {message}.", self.language),
        )
    }

    fn blank_lines(&mut self) {
        while self.eat(T::Newline) {}
    }

    /// `{ NEWLINE } Header`, then a line break or the end.
    fn header(&mut self) -> Result<()> {
        self.blank_lines();
        if self.kind() != T::Header {
            return Err(self.fail("expected `json` or `json-beta`"));
        }
        self.next();
        if !matches!(self.kind(), T::Newline | T::Eof) {
            return Err(self.fail("the header stands alone on its line"));
        }
        Ok(())
    }

    fn document(&mut self) -> Result<usize> {
        let mut read: Option<usize> = None;
        loop {
            self.blank_lines();
            if self.kind() == T::Eof {
                return read.ok_or_else(|| self.fail("expected a JSON value"));
            }
            let statement = self.statement()?;
            if !statement {
                if read.is_some() {
                    return Err(self.fail("a JSON diagram holds one JSON value"));
                }
                read = Some(self.value(ROOT_PATH.to_string(), ROOT_PATH.to_string(), 0)?);
            }
            self.line_end()?;
        }
    }

    fn value(&mut self, path: String, ast: String, depth: usize) -> Result<usize> {
        let value = match self.kind() {
            T::LBrace => return self.object(path, ast, depth),
            T::LBracket => return self.array(path, ast, depth),
            T::Str => Val::Str(self.string()?),
            T::Num => {
                let text = self.text();
                if !is_json_number(text) {
                    return Err(self.fail("this is not a JSON number"));
                }
                self.next();
                Val::Num(text.to_string())
            }
            T::True | T::False => {
                let v = self.kind() == T::True;
                self.next();
                Val::Bool(v)
            }
            T::Null => {
                self.next();
                Val::Null
            }
            _ => return Err(self.fail("expected a value")),
        };
        Ok(self.push(path, ast, value))
    }

    fn push(&mut self, path: String, ast: String, value: Val) -> usize {
        self.nodes.push(Node { path, ast, value });
        self.nodes.len() - 1
    }

    fn string(&mut self) -> Result<String> {
        let text = read_string(self.text()).ok_or_else(|| self.fail("bad string"))?;
        self.next();
        Ok(text)
    }

    fn open(&mut self, depth: usize) -> Result<()> {
        if depth >= MAX_JSON_DEPTH {
            return Err(self.fail("the value is nested too deep"));
        }
        self.next();
        Ok(())
    }

    fn object(&mut self, path: String, ast: String, depth: usize) -> Result<usize> {
        self.open(depth)?;
        let mut members = Vec::new();
        let mut seen: HashMap<String, usize> = HashMap::new();
        if self.kind() != T::RBrace {
            loop {
                if self.kind() != T::Str {
                    return Err(self.fail("expected a key in double quotes"));
                }
                let key = self.string()?;
                if !self.eat(T::Colon) {
                    return Err(self.fail("expected `:` after the key"));
                }
                let n = seen.entry(key.clone()).or_insert(0);
                *n += 1;
                let n = *n;
                let child_path = key_path(&path, &key);
                let id = key_path(&ast, &key);
                let child_ast = if n == 1 { id } else { format!("{id}@{n}") };
                let v = self.value(child_path, child_ast, depth + 1)?;
                members.push((key, v));
                if !self.eat(T::Comma) {
                    break;
                }
            }
            if self.kind() != T::RBrace {
                return Err(self.fail("expected `,` or `}`"));
            }
        }
        self.next();
        Ok(self.push(path, ast, Val::Object(members)))
    }

    fn array(&mut self, path: String, ast: String, depth: usize) -> Result<usize> {
        self.open(depth)?;
        let mut items = Vec::new();
        if self.kind() != T::RBracket {
            loop {
                if self.kind() == T::RBracket {
                    return Err(self.fail("expected a value"));
                }
                let child_path = index_path(&path, items.len());
                let child_ast = index_path(&ast, items.len());
                items.push(self.value(child_path, child_ast, depth + 1)?);
                if !self.eat(T::Comma) {
                    break;
                }
            }
            if self.kind() != T::RBracket {
                return Err(self.fail("expected `,` or `]`"));
            }
        }
        self.next();
        Ok(self.push(path, ast, Val::Array(items)))
    }

    /// `StatementParser.statement`.
    fn statement(&mut self) -> Result<bool> {
        match self.kind() {
            T::Direction => {
                self.next();
                if self.kind() != T::DirectionValue {
                    return Err(self.fail("expected a direction after `direction`"));
                }
                self.direction = match self.text() {
                    "TB" | "TD" => Dir::TB,
                    "BT" => Dir::BT,
                    "RL" => Dir::RL,
                    _ => Dir::LR,
                };
                self.next();
            }
            T::ClassDef | T::Class | T::Style => self.style_statement()?,
            T::FoldPath => {
                let path = read_path(self.text()).ok_or_else(|| self.fail("not a path"))?;
                self.next();
                let view = fold_view(self.text()).ok_or_else(|| self.fail("bad `@{ … }`"))?;
                self.next();
                self.folds.push((path, view));
            }
            T::AccTitle | T::AccDescr => {
                let title = self.kind() == T::AccTitle;
                let image = self.text();
                if !title && !image.ends_with('}') && is_open_descr(image) {
                    return Err(self.fail("the `accDescr {` has no closing `}`"));
                }
                if title {
                    self.acc_title = acc_title_value(image);
                } else {
                    self.acc_descr = acc_descr_value(image);
                }
                self.next();
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn style_statement(&mut self) -> Result<()> {
        let kind = self.kind();
        self.next();
        if kind == T::ClassDef {
            let names = self.class_names(T::ClassNames)?;
            let styles = self.style_list()?;
            for name in names {
                match self.def_index.get(&name) {
                    Some(&i) => self.defs[i].1.extend(styles.iter().cloned()),
                    None => {
                        self.def_index.insert(name.clone(), self.defs.len());
                        self.defs.push((name, styles.clone()));
                    }
                }
            }
            return Ok(());
        }
        let paths = self.paths(if kind == T::Class { T::Paths } else { T::Path })?;
        if kind == T::Class {
            let class = self.class_names(T::ClassName)?.swap_remove(0);
            for path in paths {
                self.named.push(Named {
                    path,
                    class_name: Some(class.clone()),
                    styles: None,
                });
            }
        } else {
            let styles = self.style_list()?;
            for path in paths {
                self.named.push(Named {
                    path,
                    class_name: None,
                    styles: Some(styles.clone()),
                });
            }
        }
        Ok(())
    }

    fn class_names(&mut self, kind: T) -> Result<Vec<String>> {
        if self.kind() != kind {
            return Err(self.fail("expected a class name"));
        }
        let text = self.text();
        let names: Vec<String> = if kind == T::ClassName {
            vec![text.to_string()]
        } else {
            text.split(',').map(str::to_string).collect()
        };
        if !names.iter().all(|n| is_class_name(n)) {
            return Err(self.fail("not a class name"));
        }
        self.next();
        Ok(names)
    }

    fn paths(&mut self, kind: T) -> Result<Vec<String>> {
        if self.kind() != kind {
            return Err(self.fail("expected a path"));
        }
        let token = self.text();
        let t = token.as_bytes();
        let mut out = Vec::new();
        let mut from = 0;
        while from <= t.len() {
            let end = if kind == T::Paths {
                list_end(t, from)
            } else {
                t.len()
            };
            if kind == T::Path && list_end(t, from) < t.len() {
                return Err(self.fail("`style` names one path"));
            }
            let path = read_path(&token[from..end]).ok_or_else(|| self.fail("not a path"))?;
            out.push(path);
            from = end + 1;
        }
        self.next();
        Ok(out)
    }

    fn style_list(&mut self) -> Result<Vec<String>> {
        if self.kind() != T::Styles {
            return Err(self.fail("expected the styles"));
        }
        let styles = self
            .text()
            .split(',')
            .map(|s| js_trim(s).to_string())
            .collect();
        self.next();
        Ok(styles)
    }
}

/// `/^accDescr[\t ]*\{/`.
fn is_open_descr(image: &str) -> bool {
    image
        .strip_prefix("accDescr")
        .is_some_and(|r| r.trim_start_matches([' ', '\t']).starts_with('{'))
}

/// `valuesByPath`: the value of each path, the first of a repeated key.
fn values_by_path(nodes: &[Node], root: usize) -> HashMap<&str, usize> {
    let mut out = HashMap::new();
    let mut stack = vec![root];
    while let Some(i) = stack.pop() {
        let node = &nodes[i];
        out.entry(node.path.as_str()).or_insert(i);
        match &node.value {
            Val::Object(members) => {
                let mut seen = HashSet::new();
                for (key, v) in members {
                    if seen.insert(key.as_str()) {
                        stack.push(*v);
                    }
                }
            }
            Val::Array(items) => stack.extend(items.iter().copied()),
            _ => {}
        }
    }
    out
}

/// `parseJson`: the model of `src`, or its first error.
pub(crate) fn parse(src: &str, pre: &Preprocessed) -> Result<JsonModel> {
    let directives: Vec<_> = pre.directives.iter().map(|d| d.range.clone()).collect();
    let mut p = Parser::new("JSON", src, lex(src, pre.body_start, &directives));
    p.header()?;
    let root = p.document()?;
    Ok(p.model(root, pre))
}

impl Parser<'_> {
    /// `StatementParser.model` with `StyleStatements.resolve`: what the statements name, found
    /// in the document at `root`.
    pub(super) fn model(self, root: usize, pre: &Preprocessed) -> JsonModel {
        let p = self;
        let values = values_by_path(&p.nodes, root);
        let mut styled: Vec<Styled> = Vec::new();
        let mut styled_index: HashMap<&str, usize> = HashMap::new();
        for n in &p.named {
            let Some(&v) = values.get(n.path.as_str()) else {
                continue;
            };
            let ast = p.nodes[v].ast.as_str();
            let i = *styled_index.entry(ast).or_insert_with(|| {
                styled.push(Styled {
                    ast: ast.to_string(),
                    classes: Vec::new(),
                    styles: Vec::new(),
                });
                styled.len() - 1
            });
            if let Some(c) = &n.class_name {
                styled[i].classes.push(c.clone());
            }
            if let Some(s) = &n.styles {
                styled[i].styles.extend(s.iter().cloned());
            }
        }
        let mut views: Vec<(&str, bool)> = Vec::new();
        let mut view_index: HashMap<&str, usize> = HashMap::new();
        for (path, collapsed) in &p.folds {
            if *collapsed && path == ROOT_PATH {
                continue;
            }
            let Some(&v) = values.get(path.as_str()) else {
                continue;
            };
            let node = &p.nodes[v];
            if !node.nested() {
                continue;
            }
            match view_index.get(node.ast.as_str()) {
                Some(&i) => views[i].1 = *collapsed,
                None => {
                    view_index.insert(node.ast.as_str(), views.len());
                    views.push((node.ast.as_str(), *collapsed));
                }
            }
        }
        let pick = |want: bool| -> Vec<String> {
            views
                .iter()
                .filter(|(_, c)| *c == want)
                .map(|(a, _)| a.to_string())
                .collect()
        };
        let folded = pick(true);
        let expanded = pick(false);
        let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
        JsonModel {
            root: Some(root),
            aliased: p.nodes.iter().any(|n| matches!(n.value, Val::Alias { .. })),
            title,
            direction: p.direction,
            class_defs: p.defs,
            styled,
            folded,
            expanded,
            acc_title: p.acc_title,
            acc_descr: p.acc_descr,
            nodes: p.nodes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_read_as_headers_write_them() {
        assert_eq!(read_path("$").as_deref(), Some("$"));
        assert_eq!(
            read_path("fruits[0].details").as_deref(),
            Some("fruits[0].details")
        );
        assert_eq!(read_path("[\"fruits\"]").as_deref(), Some("fruits"));
        assert_eq!(
            read_path("[\"first name\"]").as_deref(),
            Some("[\"first name\"]")
        );
        assert_eq!(read_path("[\"$\"]").as_deref(), Some("[\"$\"]"));
        assert_eq!(read_path("$.a").as_deref(), Some("a"));
        assert_eq!(read_path("a[01]"), None);
        assert_eq!(read_path(""), None);
    }

    #[test]
    fn strings_decode_escapes() {
        assert_eq!(read_string("\"a\\u0041\\n\"").as_deref(), Some("aA\n"));
        assert_eq!(read_string("\"\\ud83d\\ude00\"").as_deref(), Some("😀"));
        assert_eq!(read_string("\"a"), None);
        assert_eq!(read_string("\"\\x\""), None);
        assert!(is_json_number("-0.5e+3"));
        assert!(!is_json_number("01"));
        assert!(!is_json_number("1."));
    }
}
