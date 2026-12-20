//! The C4 parser: the lexer's rules and the statements, then the model as v12's DB built it.
//!
//! Ports `src/parser/{lexer,tokens,parser,build,slots,mention-ids,limits}.ts` of
//! `@mermaid-js/diagram-c4` for what renders: a text with an error (any diagnostic of severity
//! error) is rejected with that first error's message, so the recovery paths are not ported.

use std::collections::HashMap;

use super::{Boundary, C4Model, Dir, Element, Fields, Relation, ELEMENT_KINDS};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::{is_space, Preprocessed};
use crate::v13::diagrams::charts_view::View;
use crate::v13::shared::parser::rule::escape_id;
use crate::Result;

// ---------------------------------------------------------------------------------------------
// Tokens.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum K {
    Dir(Dir),
    Title,
    AccDescription,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrBlockValue,
    AccDescrBlockEnd,
    Header,
    Macro(Macro),
    AttributeEmpty,
    Str,
    StrKey,
    StrValue,
    LBrace,
    RBrace,
    Eof,
    ArgsOpen,
    ArgsClose,
    QuoteOpen,
    QuoteClose,
    KeyStart,
    KeyEquals,
    ValueClose,
    Newline,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Macro {
    Element(&'static str, bool),
    Boundary(BoundaryMacro),
    Relation(&'static str, bool),
    ElementStyle,
    RelStyle,
    Layout,
}

/// `BoundaryMacro`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BoundaryMacro {
    ty: &'static str,
    splice: Option<&'static str>,
    node_kind: Option<&'static str>,
}

const fn bm(ty: &'static str, splice: Option<&'static str>, node: Option<&'static str>) -> Macro {
    Macro::Boundary(BoundaryMacro {
        ty,
        splice,
        node_kind: node,
    })
}

/// `KEYWORDS` with each macro's role (`MACROS`): element kinds and whether they take `techn`.
fn keyword(word: &str) -> Option<K> {
    let m = match word {
        "C4Context" | "C4Container" | "C4Component" | "C4Dynamic" | "C4Deployment" => {
            return Some(K::Header)
        }
        "Person_Ext" => Macro::Element("external_person", false),
        "Person" => Macro::Element("person", false),
        "SystemQueue_Ext" => Macro::Element("external_system_queue", false),
        "SystemDb_Ext" => Macro::Element("external_system_db", false),
        "System_Ext" => Macro::Element("external_system", false),
        "SystemQueue" => Macro::Element("system_queue", false),
        "SystemDb" => Macro::Element("system_db", false),
        "System" => Macro::Element("system", false),
        "Boundary" => bm("system", None, None),
        "Enterprise_Boundary" => bm("system", Some("ENTERPRISE"), None),
        "System_Boundary" => bm("system", Some("SYSTEM"), None),
        "ContainerQueue_Ext" => Macro::Element("external_container_queue", true),
        "ContainerDb_Ext" => Macro::Element("external_container_db", true),
        "Container_Ext" => Macro::Element("external_container", true),
        "ContainerQueue" => Macro::Element("container_queue", true),
        "ContainerDb" => Macro::Element("container_db", true),
        "Container" => Macro::Element("container", true),
        "Container_Boundary" => bm("container", Some("CONTAINER"), None),
        "ComponentQueue_Ext" => Macro::Element("external_component_queue", true),
        "ComponentDb_Ext" => Macro::Element("external_component_db", true),
        "Component_Ext" => Macro::Element("external_component", true),
        "ComponentQueue" => Macro::Element("component_queue", true),
        "ComponentDb" => Macro::Element("component_db", true),
        "Component" => Macro::Element("component", true),
        "Deployment_Node" | "Node" => bm("node", None, Some("node")),
        "Node_L" => bm("node", None, Some("nodeL")),
        "Node_R" => bm("node", None, Some("nodeR")),
        "Rel" => Macro::Relation("rel", false),
        "BiRel" => Macro::Relation("birel", false),
        "Rel_Up" | "Rel_U" => Macro::Relation("rel_u", false),
        "Rel_Down" | "Rel_D" => Macro::Relation("rel_d", false),
        "Rel_Left" | "Rel_L" => Macro::Relation("rel_l", false),
        "Rel_Right" | "Rel_R" => Macro::Relation("rel_r", false),
        "Rel_Back" => Macro::Relation("rel_b", false),
        "RelIndex" => Macro::Relation("rel", true),
        "UpdateElementStyle" => Macro::ElementStyle,
        "UpdateRelStyle" => Macro::RelStyle,
        "UpdateLayoutConfig" => Macro::Layout,
        _ => return None,
    };
    Some(K::Macro(m))
}

/// The longest keyword's length.
const KEYWORD_MAX: usize = 20;

#[derive(Debug, Clone, Copy)]
struct Tok {
    k: K,
    s: usize,
    e: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum S {
    Initial,
    Macro,
    Attribute,
    String,
    StringKv,
    StringKvKey,
    StringKvValue,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The C4 lexer over the view's text (`text` ends with the appended line break).
struct Lexer<'t> {
    t: &'t str,
    b: &'t [u8],
    /// The text's length without the appended line break.
    len: usize,
    n: usize,
    p: usize,
    state: S,
    stack: Vec<S>,
    out: Vec<Tok>,
}

impl Lexer<'_> {
    fn ch(&self, i: usize) -> Option<char> {
        self.t.get(i..).and_then(|s| s.chars().next())
    }

    fn space_at(&self, i: usize) -> bool {
        self.ch(i).is_some_and(is_space)
    }

    fn spaces(&self, mut q: usize) -> usize {
        while let Some(c) = self.ch(q).filter(|&c| is_space(c)) {
            q += c.len_utf8();
        }
        q
    }

    fn blanks(&self, mut q: usize) -> usize {
        while matches!(self.b.get(q), Some(b' ' | b'\t')) {
            q += 1;
        }
        q
    }

    fn space_run(&self, mut q: usize) -> usize {
        while self.b.get(q) == Some(&b' ') {
            q += 1;
        }
        q
    }

    fn find(&self, c: u8, q: usize) -> usize {
        self.b[q.min(self.n)..]
            .iter()
            .position(|&x| x == c)
            .map_or(self.n, |i| q + i)
    }

    fn line_end(&self, q: usize) -> usize {
        self.find(b'\n', q)
    }

    fn emit(&mut self, k: K, s: usize, e: usize) {
        self.out.push(Tok { k, s, e });
        self.p = e.max(s);
    }

    fn begin(&mut self, k: K, e: usize, state: S) {
        let s = self.p;
        self.emit(k, s, e);
        self.stack.push(self.state);
        self.state = state;
    }

    fn pop(&mut self, k: K, e: usize) {
        let s = self.p;
        self.emit(k, s, e);
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    fn starts_macro(&self, q: usize) -> bool {
        let s = self.blanks(q);
        let mut e = s;
        while e <= s + KEYWORD_MAX && self.b.get(e).copied().is_some_and(is_word_byte) {
            e += 1;
        }
        matches!(keyword(&self.t[s..e]), Some(K::Macro(_))) && self.b.get(e) == Some(&b'(')
    }

    fn string_end(&self, q: usize, end: usize) -> usize {
        let mut l = self.find(b'\n', q);
        while l < end && l < self.n {
            if self.starts_macro(l + 1) {
                return l;
            }
            l = self.find(b'\n', l + 1);
        }
        end
    }

    fn run(mut self) -> Vec<Tok> {
        self.p = self.spaces(self.p).min(self.len);
        while self.p < self.n {
            let before = self.p;
            self.step();
            if self.p <= before {
                // Never loop: a step that consumed nothing moves on by a character.
                self.p = before + self.ch(before).map_or(1, char::len_utf8);
            }
            if self.out.last().is_some_and(|t| t.k == K::Error) {
                break;
            }
        }
        match self.state {
            S::Initial => self.out.push(Tok {
                k: K::Eof,
                s: self.len,
                e: self.len,
            }),
            S::String => self.out.push(Tok {
                k: K::Str,
                s: self.len,
                e: self.len,
            }),
            _ => {}
        }
        self.out
    }

    fn step(&mut self) {
        let Some(c) = self.ch(self.p) else {
            self.p = self.n;
            return;
        };
        match self.state {
            S::Initial => self.initial(c),
            S::Macro => self.macro_(c),
            S::Attribute => self.attribute(c),
            S::String => self.string(c),
            S::StringKv => {
                let e = self.find(b'=', self.p);
                self.begin(K::StrKey, e, S::StringKvKey);
            }
            S::StringKvKey => self.kv_key(c),
            S::StringKvValue => self.kv_value(c),
            S::AccTitle => {
                let e = self.line_end(self.p);
                self.pop(K::AccTitleValue, e);
            }
            S::AccDescr => {
                let e = self.line_end(self.p);
                self.pop(K::AccDescrValue, e);
            }
            S::AccDescrMultiline => {
                if c == '}' {
                    let e = self.p + 1;
                    self.pop(K::AccDescrBlockEnd, e);
                } else {
                    let e = self.find(b'}', self.p);
                    let s = self.p;
                    self.emit(K::AccDescrBlockValue, s, e);
                }
            }
        }
    }

    fn direction(&mut self, p: usize) -> bool {
        if !self.t[p..].starts_with("direction") {
            return false;
        }
        let v = self.blanks(p + 9);
        if v == p + 9 || self.b.get(v + 2).copied().is_some_and(is_word_byte) {
            return false;
        }
        let d = match self.t.get(v..v + 2) {
            Some("TB") => Dir::TB,
            Some("BT") => Dir::BT,
            Some("RL") => Dir::RL,
            Some("LR") => Dir::LR,
            _ => return false,
        };
        self.emit(K::Dir(d), p, v + 2);
        true
    }

    fn title(&mut self, p: usize) -> bool {
        for (word, k) in [("title", K::Title), ("accDescription", K::AccDescription)] {
            let q = p + word.len();
            if !self.t[p..].starts_with(word) {
                continue;
            }
            if k == K::Title && self.b.get(q) == Some(&b'\n') {
                self.emit(k, p, q);
                return true;
            }
            if self.space_at(q) {
                let from = q + self.ch(q).map_or(1, char::len_utf8);
                let mut e = from;
                while e < self.n && !matches!(self.b[e], b'\n' | b';') {
                    e += 1;
                }
                if e > from {
                    self.emit(k, p, e);
                    return true;
                }
            }
        }
        false
    }

    fn accessibility(&mut self, p: usize) -> bool {
        let title = self.t[p..].starts_with("accTitle");
        if !title && !self.t[p..].starts_with("accDescr") {
            return false;
        }
        let b = self.spaces(p + 8);
        match self.b.get(b) {
            Some(b':') => {
                let e = self.spaces(b + 1);
                if title {
                    self.begin(K::AccTitle, e, S::AccTitle);
                } else {
                    self.begin(K::AccDescr, e, S::AccDescr);
                }
                true
            }
            Some(b'{') if !title => {
                let e = self.spaces(b + 1);
                // `AccDescrBlockStart` is skipped by the parser.
                self.p = e;
                self.stack.push(self.state);
                self.state = S::AccDescrMultiline;
                true
            }
            _ => false,
        }
    }

    fn initial(&mut self, c: char) {
        let p = self.p;
        if c == 'd' && self.direction(p) {
            return;
        }
        if (c == 't' || c == 'a') && self.title(p) {
            return;
        }
        if self.t[p..].starts_with("acc") && self.accessibility(p) {
            return;
        }
        if c == '%' && self.b.get(p + 1) == Some(&b'%') {
            // A comment: skipped.
            self.p = self.line_end(p + 2);
            return;
        }
        if is_space(c) {
            let b = self.spaces(p);
            match self.t[p..b].rfind('\n') {
                Some(l) => self.emit(K::Newline, p, p + l + 1),
                None => self.p = b,
            }
            return;
        }
        if c.is_ascii() && is_word_byte(c as u8) {
            let mut e = p + 1;
            while e < self.n && e <= p + KEYWORD_MAX && is_word_byte(self.b[e]) {
                e += 1;
            }
            if let Some(k) = keyword(&self.t[p..e]) {
                if k == K::Header {
                    self.emit(k, p, e);
                } else {
                    self.begin(k, e, S::Macro);
                }
                return;
            }
        }
        match c {
            '{' => self.emit(K::LBrace, p, p + 1),
            '}' => self.emit(K::RBrace, p, p + 1),
            _ => self.emit(K::Error, p, p + 1),
        }
    }

    fn macro_(&mut self, c: char) {
        let p = self.p;
        if c == '(' {
            let e = self.space_run(p + 1);
            if self.b.get(e) == Some(&b',') {
                self.begin(K::AttributeEmpty, e + 1, S::Attribute);
            } else {
                self.begin(K::ArgsOpen, p + 1, S::Attribute);
            }
        } else if c == ')' {
            self.close();
        } else {
            self.emit(K::Error, p, p + 1);
        }
    }

    fn close(&mut self) {
        let e = self.p + 1;
        self.pop(K::ArgsClose, e);
        self.state = self.stack.pop().unwrap_or(S::Initial);
    }

    fn leave_arguments(&mut self) {
        self.stack.clear();
        self.state = S::Initial;
    }

    fn attribute(&mut self, c: char) {
        let p = self.p;
        if c == ')' {
            self.close();
            return;
        }
        if c == ',' {
            if self.b.get(p + 1) == Some(&b',') {
                self.emit(K::AttributeEmpty, p, p + 2);
            } else {
                // A `Comma`, skipped by the parser.
                self.p = p + 1;
            }
            return;
        }
        let q = self.blanks(p);
        if self.b.get(q) == Some(&b'"') {
            if self.b.get(q + 1) == Some(&b'"') {
                self.emit(K::AttributeEmpty, p, q + 2);
            } else {
                self.begin(K::QuoteOpen, q + 1, S::String);
            }
            return;
        }
        let e = self.space_run(p);
        if self.b.get(e) == Some(&b'$') {
            self.begin(K::KeyStart, e + 1, S::StringKv);
            return;
        }
        if c == '\n' {
            self.leave_arguments();
            return;
        }
        let mut j = p + c.len_utf8();
        while j < self.n && !matches!(self.b[j], b',' | b')' | b'\n') {
            j += 1;
        }
        self.emit(K::Str, p, j);
    }

    fn string(&mut self, c: char) {
        if c == '"' {
            let e = self.p + 1;
            self.pop(K::QuoteClose, e);
            return;
        }
        let end = self.string_end(self.p, self.find(b'"', self.p));
        if end > self.p {
            let s = self.p;
            self.emit(K::Str, s, end);
        }
        if self.b.get(end) == Some(&b'\n') {
            self.leave_arguments();
        }
    }

    fn kv_key(&mut self, c: char) {
        let p = self.p;
        if c == '=' {
            let e = self.space_run(p + 1);
            if self.b.get(e) == Some(&b'"') {
                self.emit(K::KeyEquals, p, e + 1);
                self.state = S::StringKvValue;
                return;
            }
        }
        self.emit(K::Error, p, p + 1);
    }

    fn kv_value(&mut self, c: char) {
        if c == '"' {
            let e = self.p + 1;
            self.pop(K::ValueClose, e);
            self.state = self.stack.pop().unwrap_or(S::Initial);
            return;
        }
        let end = self.string_end(self.p, self.find(b'"', self.p));
        if end > self.p {
            let s = self.p;
            self.emit(K::StrValue, s, end);
        }
        if self.b.get(end) == Some(&b'\n') {
            self.leave_arguments();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Arguments and the builder (`build.ts`, `slots.ts`).

/// A parsed argument (`C4Argument`).
#[derive(Debug, Clone)]
struct Arg {
    name: Option<String>,
    value: String,
    markdown: bool,
}

/// What a named argument sets (`NamesOf`, `nameRoute`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemType {
    Element,
    Boundary,
    Relation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Offset,
    Structure,
    Again,
    Field,
    Extra,
}

const ELEMENT_FIELDS: &[&str] = &[
    "label",
    "descr",
    "techn",
    "type",
    "sprite",
    "tags",
    "link",
    "bgColor",
    "fontColor",
    "borderColor",
    "shadowing",
    "shape",
    "legendText",
    "legendSprite",
];
const RELATION_FIELDS: &[&str] = &[
    "label",
    "descr",
    "techn",
    "sprite",
    "tags",
    "link",
    "textColor",
    "lineColor",
];

/// The structural names each statement sets again after its arguments (`setAfter`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    None,
    Element,
    Boundary,
    Node,
    Relation,
}

impl Last {
    fn has(self, name: &str) -> bool {
        match self {
            Last::None => false,
            Last::Element => matches!(name, "typeC4Shape" | "parentBoundary" | "wrap"),
            Last::Boundary => matches!(name, "parentBoundary" | "wrap"),
            Last::Node => matches!(name, "parentBoundary" | "wrap" | "nodeType"),
            Last::Relation => name == "wrap",
        }
    }
}

fn name_route(item: ItemType, name: &str, last: Last) -> Route {
    if item == ItemType::Relation && matches!(name, "offsetX" | "offsetY") {
        return Route::Offset;
    }
    let structural = match item {
        ItemType::Element => matches!(name, "alias" | "parentBoundary" | "typeC4Shape" | "wrap"),
        ItemType::Boundary => matches!(name, "alias" | "parentBoundary" | "nodeType" | "wrap"),
        ItemType::Relation => matches!(name, "type" | "from" | "to" | "wrap"),
    };
    if structural {
        return if last.has(name) {
            Route::Again
        } else {
            Route::Structure
        };
    }
    let fields = if item == ItemType::Relation {
        RELATION_FIELDS
    } else {
        ELEMENT_FIELDS
    };
    if fields.contains(&name) {
        Route::Field
    } else {
        Route::Extra
    }
}

/// A slot: its field, whether it keeps v12's empty default, whether it is dropped.
#[derive(Clone, Copy)]
struct Slot {
    name: &'static str,
    blank: bool,
    dropped: bool,
}

const fn sl(name: &'static str) -> Slot {
    Slot {
        name,
        blank: false,
        dropped: false,
    }
}
const fn blank(name: &'static str) -> Slot {
    Slot {
        name,
        blank: true,
        dropped: false,
    }
}

const ELEMENT: &[Slot] = &[
    sl("alias"),
    sl("label"),
    blank("descr"),
    sl("sprite"),
    sl("tags"),
    sl("link"),
];
const TECHN_ELEMENT: &[Slot] = &[
    sl("alias"),
    sl("label"),
    blank("techn"),
    blank("descr"),
    sl("sprite"),
    sl("tags"),
    sl("link"),
];
const BOUNDARY: &[Slot] = &[sl("alias"), sl("label"), sl("type"), sl("tags"), sl("link")];
const NODE: &[Slot] = &[
    sl("alias"),
    sl("label"),
    sl("type"),
    blank("descr"),
    Slot {
        name: "sprite",
        blank: false,
        dropped: true,
    },
    sl("tags"),
    sl("link"),
];
const REL: &[Slot] = &[
    sl("from"),
    sl("to"),
    sl("label"),
    blank("techn"),
    blank("descr"),
    sl("sprite"),
    sl("tags"),
    sl("link"),
];
const ELEMENT_STYLE: &[Slot] = &[
    sl("elementName"),
    sl("bgColor"),
    sl("fontColor"),
    sl("borderColor"),
    sl("shadowing"),
    sl("shape"),
    sl("sprite"),
    sl("techn"),
    sl("legendText"),
    sl("legendSprite"),
];
const REL_STYLE: &[Slot] = &[
    sl("from"),
    sl("to"),
    sl("textColor"),
    sl("lineColor"),
    sl("offsetX"),
    sl("offsetY"),
];

/// JavaScript's `parseInt(text)` (no radix).
fn parse_int(text: &str) -> f64 {
    let t = text.trim_start_matches(is_space);
    let (neg, rest) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, digits) = if rest.len() >= 2 && (rest.starts_with("0x") || rest.starts_with("0X")) {
        (16, &rest[2..])
    } else {
        (10, rest)
    };
    let end = digits
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(digits.len());
    if end == 0 {
        return f64::NAN;
    }
    let mut v = 0.0f64;
    for c in digits[..end].chars() {
        v = v * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0));
    }
    if neg {
        -v
    } else {
        v
    }
}

/// An item being built.
#[derive(Clone, Copy)]
enum Item {
    Element(usize),
    Boundary(usize),
    Relation(usize),
}

impl Item {
    fn ty(self) -> ItemType {
        match self {
            Item::Element(_) => ItemType::Element,
            Item::Boundary(_) => ItemType::Boundary,
            Item::Relation(_) => ItemType::Relation,
        }
    }
}

/// `MentionIds`.
#[derive(Default)]
struct MentionIds(HashMap<String, usize>);

impl MentionIds {
    fn next(&mut self, base: String) -> String {
        let n = self.0.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}@{n}")
        }
    }
}

/// `C4Builder`.
#[derive(Default)]
struct Builder {
    ids: MentionIds,
    elements: Vec<Element>,
    boundaries: Vec<Boundary>,
    relations: Vec<Relation>,
    shape_in_row: Option<f64>,
    boundary_in_row: Option<f64>,
    top_direction: Option<Dir>,
    element_index: HashMap<String, usize>,
    boundary_index: HashMap<String, usize>,
    relation_index: HashMap<(String, String), Vec<usize>>,
}

fn mark(markdown: &mut Vec<String>, field: &str, arg: Option<&Arg>) {
    let md = arg.is_some_and(|a| a.markdown);
    if markdown.is_empty() && !md {
        return;
    }
    markdown.retain(|f| f != field);
    if md {
        markdown.push(field.to_string());
    }
}

fn set_extra(extra: &mut Vec<(String, String)>, name: &str, value: &str) {
    match extra.iter_mut().find(|(n, _)| n == name) {
        Some(e) => e.1 = value.to_string(),
        None => extra.push((name.to_string(), value.to_string())),
    }
}

impl Builder {
    fn fields(&mut self, item: Item) -> Option<&mut Fields> {
        match item {
            Item::Element(i) => Some(&mut self.elements[i].f),
            Item::Boundary(i) => Some(&mut self.boundaries[i].f),
            Item::Relation(_) => None,
        }
    }

    /// Sets a field by name (`bag[name] = value`).
    fn set_field(&mut self, item: Item, name: &str, value: &str, arg: Option<&Arg>) {
        if let Item::Relation(i) = item {
            let r = &mut self.relations[i];
            let v = Some(value.to_string());
            match name {
                "label" => r.label = value.to_string(),
                "descr" => r.descr = v,
                "techn" => r.techn = v,
                "sprite" => r.sprite = v,
                "tags" => r.tags = v,
                "link" => r.link = v,
                "textColor" => r.text_color = v,
                "lineColor" => r.line_color = v,
                _ => {}
            }
            mark(&mut r.markdown, name, arg);
            return;
        }
        let Some(f) = self.fields(item) else {
            return;
        };
        let v = Some(value.to_string());
        match name {
            "label" => f.label = value.to_string(),
            "descr" => f.descr = v,
            "techn" => f.techn = v,
            "type" => f.ty = v,
            "sprite" => f.sprite = v,
            "tags" => f.tags = v,
            "link" => f.link = v,
            "bgColor" => f.bg_color = v,
            "fontColor" => f.font_color = v,
            "borderColor" => f.border_color = v,
            "shadowing" => f.shadowing = v,
            "shape" => f.shape = v,
            "legendText" => f.legend_text = v,
            "legendSprite" => f.legend_sprite = v,
            _ => {}
        }
        mark(&mut f.markdown, name, arg);
    }

    fn set(&mut self, item: Item, name: &str, value: &str, arg: Option<&Arg>, last: Last) {
        match name_route(item.ty(), name, last) {
            Route::Again | Route::Offset => {}
            Route::Structure => self.structure(item, name, value),
            Route::Field => self.set_field(item, name, value, arg),
            Route::Extra => match item {
                Item::Relation(i) => set_extra(&mut self.relations[i].extra, name, value),
                Item::Element(i) => set_extra(&mut self.elements[i].f.extra, name, value),
                Item::Boundary(i) => set_extra(&mut self.boundaries[i].f.extra, name, value),
            },
        }
    }

    fn structure(&mut self, item: Item, name: &str, value: &str) {
        if name == "wrap" {
            return;
        }
        match item {
            Item::Relation(i) => {
                if name == "type" {
                    self.relations[i].kind = value.to_string();
                } else {
                    let r = &self.relations[i];
                    let (from, to) = if name == "from" {
                        (value.to_string(), r.to.clone())
                    } else {
                        (r.from.clone(), value.to_string())
                    };
                    self.relation_ends(i, from, to);
                }
            }
            _ if name == "alias" => self.rename(item, value),
            _ if name == "parentBoundary" => {
                let parent = self
                    .boundary_index
                    .get(value)
                    .map(|&i| i as isize)
                    .or((value == "global").then_some(-1));
                if let Some(p) = parent {
                    match item {
                        Item::Element(i) => self.elements[i].parent = p,
                        Item::Boundary(i) => self.boundaries[i].parent = p,
                        Item::Relation(_) => {}
                    }
                }
            }
            Item::Element(i) => {
                if let Some(k) = ELEMENT_KINDS.iter().find(|&&k| k == value) {
                    self.elements[i].kind = k;
                }
            }
            Item::Boundary(i) => {
                if let Some(k) = ["node", "nodeL", "nodeR"].iter().find(|&&k| k == value) {
                    self.boundaries[i].node_kind = Some(k);
                }
            }
        }
    }

    fn rename(&mut self, item: Item, alias: &str) {
        let (index, i, old) = match item {
            Item::Element(i) => (&mut self.element_index, i, &mut self.elements[i].alias),
            Item::Boundary(i) => (&mut self.boundary_index, i, &mut self.boundaries[i].alias),
            Item::Relation(_) => return,
        };
        if index.get(old.as_str()) == Some(&i) {
            index.remove(old.as_str());
        }
        match index.get(alias) {
            Some(&other) if other <= i => {}
            _ => {
                index.insert(alias.to_string(), i);
            }
        }
        *old = alias.to_string();
    }

    fn relation_ends(&mut self, i: usize, from: String, to: String) {
        let r = &self.relations[i];
        if let Some(list) = self.relation_index.get_mut(&(r.from.clone(), r.to.clone())) {
            list.retain(|&x| x != i);
        }
        let r = &mut self.relations[i];
        r.from = from.clone();
        r.to = to.clone();
        let list = self.relation_index.entry((from, to)).or_default();
        let at = list.iter().position(|&o| o > i).unwrap_or(list.len());
        list.insert(at, i);
    }

    fn named(&mut self, item: Item, arg: &Arg, last: Last) {
        let name = arg.name.as_deref().unwrap_or("");
        if let (Route::Offset, Item::Relation(i)) = (name_route(item.ty(), name, last), item) {
            self.offset(i, name, &arg.value);
        } else {
            self.set(item, name, &arg.value, Some(arg), last);
        }
    }

    fn offset(&mut self, i: usize, field: &str, text: &str) {
        let n = parse_int(text);
        let n = if n.is_nan() { 0.0 } else { n };
        if field == "offsetX" {
            self.relations[i].offset_x = Some(n);
        } else {
            self.relations[i].offset_y = Some(n);
        }
    }

    fn label(&mut self, item: Item, arg: Option<&Arg>, last: Last) {
        self.set_field(item, "label", "", None);
        let Some(arg) = arg else {
            return;
        };
        if arg.name.is_none() {
            self.set_field(item, "label", &arg.value, Some(arg));
        } else {
            self.named(item, arg, last);
        }
    }

    fn slot(&mut self, item: Item, field: &str, arg: Option<&Arg>, last: Last) {
        let Some(arg) = arg else {
            return;
        };
        if arg.name.is_none() {
            self.set_field(item, field, &arg.value, Some(arg));
        } else {
            self.named(item, arg, last);
        }
    }

    fn text(&mut self, item: Item, field: &str, arg: Option<&Arg>, last: Last) {
        if arg.is_some() {
            return self.slot(item, field, arg, last);
        }
        match item {
            Item::Relation(i) => {
                let r = &mut self.relations[i];
                let slot = if field == "descr" {
                    &mut r.descr
                } else {
                    &mut r.techn
                };
                slot.get_or_insert_with(String::new);
            }
            _ => {
                if let Some(f) = self.fields(item) {
                    let slot = if field == "descr" {
                        &mut f.descr
                    } else {
                        &mut f.techn
                    };
                    slot.get_or_insert_with(String::new);
                }
            }
        }
    }

    fn rest(
        &mut self,
        item: Item,
        args: &[Arg],
        slots: &[Slot],
        from: usize,
        to: usize,
        last: Last,
    ) {
        for (k, s) in slots.iter().enumerate().take(to).skip(from) {
            if s.dropped {
                continue;
            }
            if s.blank {
                self.text(item, s.name, args.get(k), last);
            } else {
                self.slot(item, s.name, args.get(k), last);
            }
        }
    }

    fn alias(arg: Option<&Arg>) -> Option<String> {
        match arg {
            None => Some(String::new()),
            Some(a) if a.name.is_none() => Some(a.value.clone()),
            Some(_) => None,
        }
    }

    fn element(&mut self, kind: &'static str, techn: bool, args: &[Arg], parent: isize) {
        let slots = if techn { TECHN_ELEMENT } else { ELEMENT };
        let last = Last::Element;
        let written = Self::alias(args.first());
        let alias = written.clone().unwrap_or_default();
        let found = written
            .as_ref()
            .and_then(|_| self.element_index.get(&alias).copied());
        let first = found.is_none();
        let i = found.unwrap_or_else(|| {
            let i = self.elements.len();
            self.elements.push(Element {
                ast: String::new(),
                alias: alias.clone(),
                kind,
                parent: -1,
                f: Fields::default(),
            });
            if written.is_some() {
                self.element_index.insert(alias.clone(), i);
            }
            i
        });
        let item = Item::Element(i);
        let ast = self.ids.next(format!("element:{}", escape_id(&alias)));
        if first {
            self.elements[i].ast = ast;
        }
        if written.is_none() {
            if let Some(a) = args.first() {
                self.named(item, a, last);
            }
        }
        self.label(item, args.get(1), last);
        self.rest(item, args, slots, 2, slots.len(), last);
        self.elements[i].kind = kind;
        self.elements[i].parent = parent;
    }

    fn boundary(&mut self, m: BoundaryMacro, args: &[Arg], parent: isize) -> usize {
        let mut args = args.to_vec();
        if let Some(splice) = m.splice {
            let at = args.len().min(2);
            args.insert(
                at,
                Arg {
                    name: None,
                    value: splice.to_string(),
                    markdown: false,
                },
            );
        }
        let (slots, last) = if m.node_kind.is_none() {
            (BOUNDARY, Last::Boundary)
        } else {
            (NODE, Last::Node)
        };
        let name = Self::alias(args.first());
        let alias = name.clone().unwrap_or_default();
        let found = name
            .as_ref()
            .and_then(|_| self.boundary_index.get(&alias).copied());
        let first = found.is_none();
        let i = found.unwrap_or_else(|| {
            let i = self.boundaries.len();
            self.boundaries.push(Boundary {
                ast: String::new(),
                alias: alias.clone(),
                node_kind: None,
                parent: -1,
                direction: None,
                f: Fields::default(),
            });
            if name.is_some() {
                self.boundary_index.insert(alias.clone(), i);
            }
            i
        });
        let item = Item::Boundary(i);
        let ast = self.ids.next(format!("boundary:{}", escape_id(&alias)));
        if first {
            self.boundaries[i].ast = ast;
        }
        if name.is_none() {
            if let Some(a) = args.first() {
                self.named(item, a, last);
            }
        }
        self.label(item, args.get(1), last);
        if args.get(2).is_none() {
            self.boundaries[i].f.ty = Some(m.ty.to_string());
            mark(&mut self.boundaries[i].f.markdown, "type", None);
        }
        self.rest(item, &args, slots, 2, slots.len(), last);
        if let Some(k) = m.node_kind {
            self.boundaries[i].node_kind = Some(k);
        }
        self.boundaries[i].parent = parent;
        i
    }

    fn relation(&mut self, kind: &str, args: &[Arg]) {
        if args.len() < 3 {
            return;
        }
        let from_w = Self::alias(args.first());
        let to_w = Self::alias(args.get(1));
        let from = from_w.clone().unwrap_or_default();
        let to = to_w.clone().unwrap_or_default();
        let i = self.relations.len();
        let ast = self
            .ids
            .next(format!("rel:{}->{}", escape_id(&from), escape_id(&to)));
        self.relations.push(Relation {
            ast,
            kind: kind.to_string(),
            from: from.clone(),
            to: to.clone(),
            ..Relation::default()
        });
        if from_w.is_some() && to_w.is_some() {
            self.relation_index.entry((from, to)).or_default().push(i);
        }
        let item = Item::Relation(i);
        let last = Last::Relation;
        if from_w.is_none() {
            self.named(item, &args[0], last);
        }
        if to_w.is_none() {
            self.named(item, &args[1], last);
        }
        self.label(item, args.get(2), last);
        self.rest(item, args, REL, 3, REL.len(), last);
    }

    fn element_style(&mut self, args: &[Arg]) {
        let Some(target) = args.first().filter(|a| a.name.is_none()) else {
            return;
        };
        let item = if let Some(&i) = self.element_index.get(&target.value) {
            Item::Element(i)
        } else if let Some(&j) = self.boundary_index.get(&target.value) {
            Item::Boundary(j)
        } else {
            return;
        };
        self.rest(
            item,
            args,
            ELEMENT_STYLE,
            1,
            ELEMENT_STYLE.len(),
            Last::None,
        );
    }

    fn rel_style(&mut self, args: &[Arg]) {
        let (Some(from), Some(to)) = (args.first(), args.get(1)) else {
            return;
        };
        if from.name.is_some() || to.name.is_some() {
            return;
        }
        let list = self
            .relation_index
            .get(&(from.value.clone(), to.value.clone()))
            .cloned()
            .unwrap_or_default();
        for i in list {
            let item = Item::Relation(i);
            self.rest(item, args, REL_STYLE, 2, 4, Last::None);
            for (k, slot) in REL_STYLE.iter().enumerate().skip(4) {
                let Some(arg) = args.get(k) else {
                    continue;
                };
                match arg.name.as_deref() {
                    Some(n) if !matches!(n, "offsetX" | "offsetY") => {
                        self.named(item, arg, Last::None)
                    }
                    n => self.offset(i, n.unwrap_or(slot.name), &arg.value),
                }
            }
        }
    }

    fn layout(&mut self, args: &[Arg]) {
        let value = |a: Option<&Arg>| match a {
            None => f64::NAN,
            Some(a) if a.name.as_deref() == Some("__proto__") => f64::NAN,
            Some(a) => parse_int(&a.value),
        };
        let shapes = value(args.first());
        let bounds = value(args.get(1));
        if shapes >= 1.0 {
            self.shape_in_row = Some(shapes);
        }
        if bounds >= 1.0 {
            self.boundary_in_row = Some(bounds);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The parser (`parser.ts`).

struct Frame {
    boundary: isize,
    current: isize,
    count: usize,
    depth: usize,
}

struct Parser<'a> {
    src: &'a str,
    view: &'a View,
    from: usize,
    toks: Vec<Tok>,
    i: usize,
    b: Builder,
    title: Option<String>,
    acc_title: String,
    acc_descr: String,
    frames: Vec<Frame>,
    max_depth: usize,
    dynamic: bool,
}

/// A syntax error: the message, and the view offset it is at.
struct Fail(usize, String);

type P<T> = std::result::Result<T, Fail>;

impl Parser<'_> {
    fn kind(&self) -> K {
        self.toks.get(self.i).map_or(K::Eof, |t| t.k)
    }

    fn tok(&self) -> Tok {
        self.toks.get(self.i).copied().unwrap_or(Tok {
            k: K::Eof,
            s: self.view.raw.len(),
            e: self.view.raw.len(),
        })
    }

    fn text(&self, t: Tok) -> String {
        let e = t.e.min(self.view.raw.len());
        let s = t.s.min(e);
        self.view.cook(s, e)
    }

    fn fail<T>(&self, what: &str) -> P<T> {
        Err(Fail(self.tok().s, format!("Expected {what}")))
    }

    fn line_breaks(&mut self) -> bool {
        if self.kind() != K::Newline {
            return false;
        }
        while self.kind() == K::Newline {
            self.i += 1;
        }
        true
    }

    fn current(&self) -> isize {
        self.frames.last().map_or(-1, |f| f.current)
    }

    fn parse(&mut self) -> P<()> {
        while self.kind() == K::Newline {
            self.i += 1;
        }
        if self.kind() != K::Header {
            return self
                .fail("`C4Context`, `C4Container`, `C4Component`, `C4Dynamic` or `C4Deployment`");
        }
        self.dynamic = self.text(self.toks[self.i]) == "C4Dynamic";
        self.i += 1;
        if !self.line_breaks() {
            return self.fail("a line break");
        }
        if matches!(self.kind(), K::Eof) {
            return self.fail("a statement");
        }
        while self.kind() != K::Eof {
            let after = self.statement()?;
            self.separator(after)?;
        }
        if !self.frames.is_empty() {
            return Err(Fail(self.src.len(), "Unclosed boundary".into()));
        }
        Ok(())
    }

    fn separator(&mut self, after: u8) -> P<()> {
        if after == 2 || self.line_breaks() {
            return Ok(());
        }
        let k = self.kind();
        if k == K::Eof || (k == K::RBrace && !self.frames.is_empty()) {
            return Ok(());
        }
        if after == 1 && matches!(k, K::Macro(_)) {
            return Ok(());
        }
        self.fail("a line break")
    }

    fn statement(&mut self) -> P<u8> {
        let k = self.kind();
        if k == K::RBrace && !self.frames.is_empty() {
            let frame = self.frames.pop();
            if frame.is_some_and(|f| f.count == 0) {
                return self.fail("an element, relation or style in the boundary");
            }
            self.i += 1;
            return Ok(0);
        }
        if let K::Dir(d) = k {
            match self.frames.last() {
                None => self.b.top_direction = Some(d),
                Some(f) if f.boundary >= 0 => {
                    self.b.boundaries[f.boundary as usize].direction = Some(d)
                }
                Some(_) => {}
            }
            self.i += 1;
            return Ok(0);
        }
        if let Some(f) = self.frames.last_mut() {
            f.count += 1;
        }
        match k {
            K::Title | K::AccDescription | K::AccTitle | K::AccDescr | K::AccDescrBlockValue => {
                if self.frames.last().is_some_and(|f| f.count == 1) {
                    return self.fail("an element, a relation or a style first in the boundary");
                }
                self.other()?;
                Ok(1)
            }
            K::Macro(m) => self.macro_(m),
            _ => self.fail("a statement"),
        }
    }

    fn other(&mut self) -> P<()> {
        let t = self.tok();
        match t.k {
            K::Title => {
                let text = self.text(t);
                self.title = Some(js_trim(text.get(6..).unwrap_or("")).to_string());
                self.i += 1;
            }
            K::AccDescription => {
                let text = self.text(t);
                self.acc_descr = acc_text(text.get(15..).unwrap_or(""));
                self.i += 1;
            }
            K::AccDescrBlockValue => {
                if self.toks.get(self.i + 1).map(|t| t.k) != Some(K::AccDescrBlockEnd) {
                    return self.fail("`}`");
                }
                self.acc_descr = acc_text(js_trim(&self.text(t)));
                self.i += 2;
            }
            _ => {
                self.i += 1;
                let value = if t.k == K::AccTitle {
                    K::AccTitleValue
                } else {
                    K::AccDescrValue
                };
                if self.kind() != value
                    || self
                        .toks
                        .get(self.i + 1)
                        .is_none_or(|n| n.k == K::Eof && n.s >= self.view.raw.len())
                        && self.tok().e >= self.view.raw.len()
                {
                    return self.fail("the text of the line");
                }
                let text = js_trim(&self.text(self.tok())).to_string();
                if t.k == K::AccTitle {
                    self.acc_title = text;
                } else {
                    self.acc_descr = acc_text(&text);
                }
                self.i += 1;
            }
        }
        Ok(())
    }

    fn macro_(&mut self, m: Macro) -> P<u8> {
        self.i += 1;
        let args = self.args()?;
        match m {
            Macro::Element(kind, techn) => {
                let parent = self.current();
                self.b.element(kind, techn, &args, parent);
                Ok(0)
            }
            Macro::Boundary(bmac) => {
                let parent = self.current();
                let index = self.b.boundary(bmac, &args, parent);
                let depth = self.frames.last().map_or(0, |f| f.depth) + 1;
                if depth > self.max_depth {
                    return Err(Fail(
                        self.tok().s,
                        format!(
                            "The diagram nests deeper than {}, the limit.",
                            self.max_depth
                        ),
                    ));
                }
                if self.kind() == K::LBrace {
                    self.i += 1;
                    self.frames.push(Frame {
                        boundary: index as isize,
                        current: index as isize,
                        count: 0,
                        depth,
                    });
                    if !self.line_breaks() {
                        return self.fail("a line break");
                    }
                    return Ok(2);
                }
                if self.kind() == K::Newline
                    && self.toks.get(self.i + 1).map(|t| t.k) == Some(K::LBrace)
                {
                    self.i += 2;
                    self.frames.push(Frame {
                        boundary: index as isize,
                        current: index as isize,
                        count: 0,
                        depth,
                    });
                    self.line_breaks();
                    return Ok(2);
                }
                self.fail("`{`")
            }
            Macro::Relation(kind, index) => {
                let args = if index {
                    &args[1.min(args.len())..]
                } else {
                    &args[..]
                };
                self.b.relation(kind, args);
                Ok(0)
            }
            Macro::ElementStyle => {
                self.b.element_style(&args);
                Ok(0)
            }
            Macro::RelStyle => {
                self.b.rel_style(&args);
                Ok(0)
            }
            Macro::Layout => {
                self.b.layout(&args);
                Ok(0)
            }
        }
    }

    fn args(&mut self) -> P<Vec<Arg>> {
        let mut out = Vec::new();
        match self.kind() {
            K::AttributeEmpty => {
                out.push(Arg {
                    name: None,
                    value: String::new(),
                    markdown: false,
                });
                self.i += 1;
            }
            K::ArgsOpen => self.i += 1,
            _ => return self.fail("`(`"),
        }
        loop {
            let t = self.tok();
            match t.k {
                K::ArgsClose => {
                    if out.is_empty() {
                        return self.fail("an argument");
                    }
                    self.i += 1;
                    return Ok(out);
                }
                K::Str => {
                    out.push(Arg {
                        name: None,
                        value: js_trim(&self.text(t)).to_string(),
                        markdown: false,
                    });
                    self.i += 1;
                }
                K::AttributeEmpty => {
                    out.push(Arg {
                        name: None,
                        value: String::new(),
                        markdown: false,
                    });
                    self.i += 1;
                }
                K::QuoteOpen => {
                    self.i += 1;
                    let mut value = String::new();
                    if self.kind() == K::Str {
                        value = js_trim(&self.text(self.tok())).to_string();
                        self.i += 1;
                    }
                    if self.kind() != K::QuoteClose {
                        return self.fail("`\"`");
                    }
                    self.i += 1;
                    let markdown = is_markdown_string(&value);
                    out.push(Arg {
                        name: None,
                        value,
                        markdown,
                    });
                }
                K::KeyStart => {
                    self.i += 1;
                    if self.kind() != K::StrKey {
                        return self.fail("a name");
                    }
                    let name = js_trim(&self.text(self.tok())).to_string();
                    self.i += 1;
                    if self.kind() != K::KeyEquals {
                        return self.fail("`=\"`");
                    }
                    self.i += 1;
                    if self.kind() != K::StrValue {
                        return self.fail("a value");
                    }
                    let value = js_trim(&self.text(self.tok())).to_string();
                    self.i += 1;
                    if self.kind() != K::ValueClose {
                        return self.fail("`\"`");
                    }
                    self.i += 1;
                    let markdown = is_markdown_string(&value);
                    out.push(Arg {
                        name: Some(name),
                        value,
                        markdown,
                    });
                }
                _ => return self.fail("an argument or `)`"),
            }
        }
    }
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `accText`: a line break and the blanks after it as one line break.
fn acc_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            let mut ate = false;
            while chars.peek().is_some_and(|&n| is_space(n)) {
                chars.next();
                ate = true;
            }
            let _ = ate;
        }
    }
    out
}

/// `isMarkdownString`: wholly in backticks, none inside.
fn is_markdown_string(v: &str) -> bool {
    v.len() >= 2 && v.starts_with('`') && v.ends_with('`') && !v[1..v.len() - 1].contains('`')
}

/// Parses a C4 diagram (`parseC4`): the model, or the first error.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<C4Model> {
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
        t: &text,
        b: text.as_bytes(),
        len: n.saturating_sub(1),
        n,
        p: from,
        state: S::Initial,
        stack: Vec::new(),
        out: Vec::new(),
    };
    let toks = lexer.run();
    if let Some(t) = toks.iter().find(|t| t.k == K::Error) {
        let at = view.source_offset(t.s, src.len());
        return Err(syntax_error(src, at, "Unexpected character"));
    }
    let mut p = Parser {
        src,
        view: &view,
        from,
        toks,
        i: 0,
        b: Builder::default(),
        title: None,
        acc_title: String::new(),
        acc_descr: String::new(),
        frames: Vec::new(),
        max_depth: limits.max_depth,
        dynamic: false,
    };
    let _ = p.from;
    if let Err(Fail(at, message)) = p.parse() {
        let at = view.source_offset(at.min(view.raw.len()), src.len());
        return Err(syntax_error(src, at, message));
    }
    let b = p.b;
    // D457: a relation end that names nothing.
    for r in &b.relations {
        let known = |a: &str| b.element_index.contains_key(a) || b.boundary_index.contains_key(a);
        if !known(&r.from) || !known(&r.to) {
            return Err(syntax_error(
                src,
                0,
                format!(
                    "C4 rel \"{}\" -> \"{}\" references an unknown shape or boundary",
                    r.from, r.to
                ),
            ));
        }
    }
    let nodes = b.elements.len() + b.boundaries.len();
    if nodes > limits.max_nodes {
        return Err(limit_error(format!(
            "The diagram has more than {} elements and boundaries, the limit.",
            limits.max_nodes
        )));
    }
    if b.relations.len() > limits.max_edges {
        return Err(limit_error(format!(
            "The diagram has more than {} relations, the limit.",
            limits.max_edges
        )));
    }
    let title = p
        .title
        .or_else(|| pre.front_matter.as_ref().and_then(|f| f.title.clone()));
    Ok(C4Model {
        elements: b.elements,
        boundaries: b.boundaries,
        relations: b.relations,
        shape_in_row: b.shape_in_row,
        boundary_in_row: b.boundary_in_row,
        direction: b.top_direction,
        title,
        acc_title: p.acc_title,
        acc_descr: p.acc_descr,
        dynamic: p.dynamic,
    })
}
