//! The requirement parser and model builder: `packages/diagram-requirement/src/parser/`
//! `{parser,builder,boxes,ids,markdown,syntax}.ts`.
//!
//! Recursive descent over the [`lexer`](super::lexer) tokens, rule for rule v12's
//! `requirementDiagram.jison` as the TypeScript ports it. Every error diagnostic rejects the
//! render, so the first one ends the parse (the TypeScript recovers to report more; the outcome
//! is the same). The builder replays v12's `RequirementDB` calls with its order and lookup rules
//! (requirement first, the first of duplicate definitions kept, `style` stopping at the first
//! unknown name, `classDef` reaching the boxes that have the class now) and the style-copy cap
//! (`MAX_STYLE_COPIES`, which the TypeScript turns into the layout's `LimitError`).

use std::collections::{HashMap, HashSet};

use super::lexer::{lex, Lexed, T};
use super::{BoxDef, Fields, MarkdownField, Relation, RequirementModel};
use crate::v13::core::layout::types::Dir;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::{is_js_space, js_trim};
use crate::v13::diagrams::erreq_kit::{escape_id_with, ID_RESERVED};
use crate::Result;

/// `MAX_STYLE_COPIES` (`codes.ts`).
const MAX_STYLE_COPIES: usize = 1_000_000;

const REQ_KINDS: &[T] = &[
    T::Requirement,
    T::FunctionalRequirement,
    T::InterfaceRequirement,
    T::PerformanceRequirement,
    T::PhysicalRequirement,
    T::DesignConstraint,
];
const RISKS: &[T] = &[T::LowRisk, T::MedRisk, T::HighRisk];
const METHODS: &[T] = &[
    T::VerifyAnalysis,
    T::VerifyDemonstration,
    T::VerifyInspection,
    T::VerifyTest,
];
const RELS: &[T] = &[
    T::Contains,
    T::Copies,
    T::Derives,
    T::Satisfies,
    T::Verifies,
    T::Refines,
    T::Traces,
];
const DIRECTIONS: &[T] = &[
    T::DirectionTB,
    T::DirectionBT,
    T::DirectionRL,
    T::DirectionLR,
];
const REQ_FIELDS: &[T] = &[T::Id, T::Text, T::Risk, T::VerifyMethod];
const ELEMENT_FIELDS: &[T] = &[T::Type, T::DocRef];
const NAME: &[T] = &[T::UnqString, T::Quote];
const ID_ITEM: &[T] = &[T::Alpha, T::UnqString, T::Quote];
const STYLE_PART: &[T] = &[T::Alpha, T::Colon, T::Brkt, T::Minus, T::Semicolon];
const NEWLINES: &[T] = &[T::Newline, T::NewlineAfterBlank];

/// `ENDS_BODY`.
fn ends_body(k: T) -> bool {
    REQ_KINDS.contains(&k)
        || DIRECTIONS.contains(&k)
        || matches!(
            k,
            T::Element
                | T::Style
                | T::ClassDef
                | T::Class
                | T::AccTitle
                | T::AccDescr
                | T::AccDescrOpen
                | T::Eof
                | T::End0
        )
}

/// `BOUNDARY`.
fn boundary(k: T) -> bool {
    matches!(
        k,
        T::End0 | T::Newline | T::NewlineAfterBlank | T::StyleEnd | T::Eof
    )
}

fn kind_of(k: T) -> &'static str {
    match k {
        T::FunctionalRequirement => "Functional Requirement",
        T::InterfaceRequirement => "Interface Requirement",
        T::PerformanceRequirement => "Performance Requirement",
        T::PhysicalRequirement => "Physical Requirement",
        T::DesignConstraint => "Design Constraint",
        _ => "Requirement",
    }
}

fn risk_of(k: T) -> &'static str {
    match k {
        T::LowRisk => "Low",
        T::MedRisk => "Medium",
        _ => "High",
    }
}

fn method_of(k: T) -> &'static str {
    match k {
        T::VerifyAnalysis => "Analysis",
        T::VerifyDemonstration => "Demonstration",
        T::VerifyInspection => "Inspection",
        _ => "Test",
    }
}

fn rel_of(k: T) -> &'static str {
    match k {
        T::Contains => "contains",
        T::Copies => "copies",
        T::Derives => "derives",
        T::Satisfies => "satisfies",
        T::Verifies => "verifies",
        T::Refines => "refines",
        _ => "traces",
    }
}

fn direction_of(k: T) -> Dir {
    match k {
        T::DirectionBT => Dir::BT,
        T::DirectionRL => Dir::RL,
        T::DirectionLR => Dir::LR,
        _ => Dir::TB,
    }
}

/// A name or text as read (`RequirementText`).
struct Text {
    text: String,
    quoted: bool,
}

impl Text {
    /// `markdownString`: quoted, and the whole one pair of backticks with none inside.
    fn markdown(&self) -> bool {
        let t = &self.text;
        self.quoted
            && t.len() >= 2
            && t.starts_with('`')
            && t.ends_with('`')
            && !t[1..t.len() - 1].contains('`')
    }
}

/// A box of either kind, by its index in its list.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum BoxRef {
    Req(usize),
    El(usize),
}

/// `NameIds`: `<prefix>:<name>`, then `@2`, `@3`, …
#[derive(Default)]
struct NameIds {
    seen: HashMap<String, usize>,
}

impl NameIds {
    fn bump(&mut self, id: String) -> String {
        let n = self.seen.entry(id.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    fn named(&mut self, prefix: &str, name: &str) -> String {
        self.bump(format!("{prefix}:{}", escape_id_with(name, ID_RESERVED)))
    }

    fn relation(&mut self, src: &str, dst: &str) -> String {
        self.bump(format!(
            "relation:{}->{}",
            escape_id_with(src, ID_RESERVED),
            escape_id_with(dst, ID_RESERVED)
        ))
    }
}

/// A class's styles (`RequirementClass`); the text styles only count towards the cap.
struct Class {
    styles: Vec<String>,
}

/// v12's `RequirementDB` (`builder.ts`).
struct Builder<'a> {
    requirements: Vec<BoxDef>,
    req_index: HashMap<String, usize>,
    elements: Vec<BoxDef>,
    el_index: HashMap<String, usize>,
    relations: Vec<(&'static str, String, String, String)>,
    classes: HashMap<String, Class>,
    /// The boxes that have each class, in the order they got it.
    by_class: HashMap<String, (Vec<BoxRef>, HashSet<BoxRef>)>,
    boxes: usize,
    direction: Dir,
    acc_title: String,
    acc_descr: String,
    copies: usize,
    limits: &'a Limits,
}

fn overflow() -> crate::Error {
    limit_error(format!(
        "The requirement diagram's `style`, `class` and `classDef` statements copy more than \
         {MAX_STYLE_COPIES} styles and classes onto its boxes: each name in a `class` or `style` \
         list copies every style of every class named. Shorten the repeated name lists, or the \
         `classDef` style lists they apply."
    ))
}

impl Builder<'_> {
    fn add(&mut self, b: BoxDef, element: bool) -> Result<()> {
        let index = if element {
            &mut self.el_index
        } else {
            &mut self.req_index
        };
        if index.contains_key(&b.name) {
            return Ok(());
        }
        let list = if element {
            &mut self.elements
        } else {
            &mut self.requirements
        };
        let r = if element {
            BoxRef::El(list.len())
        } else {
            BoxRef::Req(list.len())
        };
        index.insert(b.name.clone(), list.len());
        list.push(b);
        self.boxes += 1;
        if self.boxes > self.limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {} requirements and elements (the limit of maxNodes).",
                self.limits.max_nodes
            )));
        }
        self.has(r, "default");
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<BoxRef> {
        if let Some(&i) = self.req_index.get(name) {
            return Some(BoxRef::Req(i));
        }
        self.el_index.get(name).map(|&i| BoxRef::El(i))
    }

    fn get(&mut self, r: BoxRef) -> &mut BoxDef {
        match r {
            BoxRef::Req(i) => &mut self.requirements[i],
            BoxRef::El(i) => &mut self.elements[i],
        }
    }

    fn has(&mut self, r: BoxRef, name: &str) {
        let (list, set) = self.by_class.entry(name.to_string()).or_default();
        if set.insert(r) {
            list.push(r);
        }
    }

    /// Counts `n` copies against the cap.
    fn count(&mut self, n: usize) -> Result<()> {
        if self.copies + n > MAX_STYLE_COPIES {
            return Err(overflow());
        }
        self.copies += n;
        Ok(())
    }

    fn add_relationship(
        &mut self,
        kind: &'static str,
        src: String,
        dst: String,
        ast: String,
    ) -> Result<()> {
        self.relations.push((kind, src, dst, ast));
        if self.relations.len() > self.limits.max_edges {
            return Err(limit_error(format!(
                "The diagram has more than {} relationships (the limit of maxEdges).",
                self.limits.max_edges
            )));
        }
        Ok(())
    }

    /// v12 `setCssStyle`: stops at the first id that names no box yet.
    fn set_css_style(&mut self, ids: &[String], styles: &[String]) -> Result<()> {
        for id in ids {
            let Some(r) = self.lookup(id) else {
                return Ok(());
            };
            for s in styles {
                let parts: Vec<&str> = s.split(',').collect();
                self.count(parts.len())?;
                let b = self.get(r);
                b.styles.extend(parts.iter().map(|p| p.to_string()));
            }
        }
        Ok(())
    }

    /// v12 `setClass`: skips an id that names no box yet.
    fn set_class(&mut self, ids: &[String], class_names: &[String]) -> Result<()> {
        for id in ids {
            let Some(r) = self.lookup(id) else {
                continue;
            };
            for name in class_names {
                self.count(1)?;
                self.get(r).classes.push(name.clone());
                self.has(r, name);
                let styles = self.classes.get(name).map(|c| c.styles.clone());
                if let Some(styles) = styles {
                    self.count(styles.len())?;
                    self.get(r).styles.extend(styles);
                }
            }
        }
        Ok(())
    }

    /// v12 `defineClass`.
    fn define_class(&mut self, ids: &[String], styles: &[String]) -> Result<()> {
        let split: Vec<String> = styles
            .iter()
            .flat_map(|s| s.split(','))
            .map(str::to_string)
            .collect();
        let text = styles.iter().filter(|s| s.contains("color")).count();
        for id in ids {
            self.count(text)?;
            self.count(styles.len())?;
            self.classes
                .entry(id.clone())
                .or_insert_with(|| Class { styles: Vec::new() })
                .styles
                .extend(styles.iter().cloned());
            let boxes = self
                .by_class
                .get(id)
                .map(|(l, _)| l.clone())
                .unwrap_or_default();
            for r in boxes {
                self.count(split.len())?;
                self.get(r).styles.extend(split.iter().cloned());
            }
        }
        Ok(())
    }

    fn model(mut self, title: Option<String>) -> RequirementModel {
        let n = self.requirements.len();
        for (k, r) in self.requirements.iter_mut().enumerate() {
            r.slot = k;
        }
        for (k, e) in self.elements.iter_mut().enumerate() {
            e.slot = n + k;
        }
        let resolve = |name: &str| -> Option<String> {
            match self.lookup(name)? {
                BoxRef::Req(i) => Some(self.requirements[i].ast.clone()),
                BoxRef::El(i) => Some(self.elements[i].ast.clone()),
            }
        };
        let relations = self
            .relations
            .iter()
            .map(|(kind, src, dst, ast)| Relation {
                ast: ast.clone(),
                kind,
                from: resolve(src),
                to: resolve(dst),
                src: src.clone(),
                dst: dst.clone(),
            })
            .collect();
        RequirementModel {
            requirements: self.requirements,
            elements: self.elements,
            relations,
            direction: self.direction,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            title,
        }
    }
}

struct Parser<'a> {
    src: &'a str,
    lexed: Lexed,
    pos: usize,
    db: Builder<'a>,
    ids: NameIds,
}

impl Parser<'_> {
    fn kind(&self) -> T {
        self.lexed.tokens[self.pos].kind
    }

    fn peek(&self) -> T {
        self.lexed
            .tokens
            .get(self.pos + 1)
            .map_or(T::End0, |t| t.kind)
    }

    fn next(&mut self) {
        if self.pos + 1 < self.lexed.tokens.len() {
            self.pos += 1;
        }
    }

    /// Consumes the token at the cursor; its text.
    fn consume(&mut self) -> (T, String) {
        let k = self.kind();
        let s = self.lexed.text(self.pos);
        self.next();
        (k, s)
    }

    fn fail<X>(&self, what: &str) -> Result<X> {
        let t = self.lexed.tokens[self.pos];
        let raw = self.lexed.at[t.start.min(self.lexed.at.len() - 1)];
        let at = self.lexed.view.source_offset(raw, self.src.len());
        Err(syntax_error(
            self.src,
            at,
            format!("Unexpected token in a requirement diagram: expected {what}"),
        ))
    }

    /// `skipSoft`.
    fn skip_soft(&mut self, newlines: bool) {
        loop {
            let k = self.kind();
            if k == T::StyleEnd || (k == T::NewlineAfterBlank && !newlines) {
                self.next();
            } else if k == T::AccDescrOpen && self.peek() == T::AccDescrClose {
                self.next();
                self.next();
            } else {
                return;
            }
        }
    }

    /// `in`.
    fn is_in(&mut self, kinds: &[T]) -> bool {
        self.skip_soft(false);
        kinds.contains(&self.kind())
    }

    fn take(&mut self, kinds: &[T], what: &str) -> Result<(T, String)> {
        if !self.is_in(kinds) {
            return self.fail(what);
        }
        Ok(self.consume())
    }

    fn newline(&mut self) -> Result<()> {
        self.skip_soft(true);
        if NEWLINES.contains(&self.kind()) {
            self.next();
            return Ok(());
        }
        self.fail("a line break")
    }

    fn parse(mut self, pre: &Preprocessed) -> Result<RequirementModel> {
        if !self.is_in(&[T::Rd]) {
            return self.fail("`requirementDiagram`");
        }
        self.next();
        if NEWLINES.contains(&self.kind()) {
            self.next();
        } else {
            self.newline()?;
        }
        let mut ended = false;
        loop {
            match self.kind() {
                T::End0 => break,
                T::NewlineAfterBlank | T::StyleEnd | T::Newline => self.next(),
                T::Eof => {
                    ended = true;
                    self.next();
                }
                _ => self.stmt()?,
            }
        }
        if !ended {
            return self.fail("the end of the text");
        }
        let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
        Ok(self.db.model(title))
    }

    fn stmt(&mut self) -> Result<()> {
        let k = self.kind();
        if REQ_KINDS.contains(&k) {
            return self.boxed(false);
        }
        if k == T::Element {
            return self.boxed(true);
        }
        if NAME.contains(&k) {
            return self.name_statement();
        }
        if DIRECTIONS.contains(&k) {
            return self.direction();
        }
        match k {
            T::AccTitle | T::AccDescr => self.accessible(k),
            T::AccDescrOpen => self.acc_descr_block(),
            T::Style | T::ClassDef => self.style_statement(k),
            T::Class => self.class_statement(),
            _ => self.fail("a statement"),
        }
    }

    fn name(&mut self) -> Result<Text> {
        if !self.is_in(NAME) {
            return self.fail("a name");
        }
        if self.kind() == T::UnqString {
            let (_, text) = self.consume();
            return Ok(Text {
                text,
                quoted: false,
            });
        }
        self.quoted()
    }

    fn quoted(&mut self) -> Result<Text> {
        self.next();
        if self.kind() != T::QString {
            return self.fail("a value in the quotes");
        }
        let (_, text) = self.consume();
        if self.kind() != T::Quote {
            return self.fail("a closing `\"`");
        }
        self.next();
        Ok(Text { text, quoted: true })
    }

    fn id_list(&mut self) -> Result<Vec<Text>> {
        let mut out = vec![self.id_item()?];
        while self.is_in(&[T::Comma]) {
            self.next();
            out.push(self.id_item()?);
        }
        Ok(out)
    }

    fn id_item(&mut self) -> Result<Text> {
        if !self.is_in(ID_ITEM) {
            return self.fail("a name");
        }
        if self.kind() == T::Alpha {
            let (_, text) = self.consume();
            return Ok(Text {
                text,
                quoted: false,
            });
        }
        self.name()
    }

    /// `requirement name { … }` (any of the six kinds) or `element name { … }`.
    fn boxed(&mut self, element: bool) -> Result<()> {
        let (keyword, _) = self.consume();
        let name = self.name()?;
        let mut class_names = None;
        if self.is_in(&[T::StyleSeparator]) {
            self.next();
            class_names = Some(names(self.id_list()?));
        }
        if !self.is_in(&[T::StructStart]) {
            return self.fail("`{`");
        }
        self.next();
        // The body: `{`, a line break, then field lines up to `}`.
        if self.kind() == T::StructStop {
            return self.fail("a line break");
        }
        self.newline()?;
        let own = if element { ELEMENT_FIELDS } else { REQ_FIELDS };
        let mut values: [Option<String>; 4] = Default::default();
        let mut markdown = Vec::new();
        if name.markdown() {
            markdown.push(MarkdownField::Name);
        }
        loop {
            let k = self.kind();
            if NEWLINES.contains(&k) || k == T::StyleEnd {
                self.next();
                continue;
            }
            if k == T::AccDescrOpen && self.peek() == T::AccDescrClose {
                self.skip_soft(true);
                continue;
            }
            if k == T::StructStop {
                self.next();
                break;
            }
            if ends_body(k) {
                return self.fail("`}`");
            }
            if !own.contains(&k) {
                return self.fail("a field or `}`");
            }
            self.next();
            self.take(&[T::ColonSep], "`:` and a value")?;
            let (slot, value, field) = match k {
                T::Risk => (2, risk_of(self.take(RISKS, "a risk")?.0).to_string(), None),
                T::VerifyMethod => (
                    3,
                    method_of(self.take(METHODS, "a method")?.0).to_string(),
                    None,
                ),
                _ => {
                    let v = self.name()?;
                    let (slot, field) = match k {
                        T::Id => (0, MarkdownField::RequirementId),
                        T::Text => (1, MarkdownField::Text),
                        T::Type => (0, MarkdownField::Type),
                        _ => (1, MarkdownField::DocRef),
                    };
                    let md = v.markdown();
                    (slot, v.text, md.then_some(field))
                }
            };
            if values[slot].is_none() {
                values[slot] = Some(value);
                if let Some(f) = field {
                    markdown.push(f);
                }
            }
            self.newline()?;
        }
        let [a, b, c, d] = values.map(Option::unwrap_or_default);
        let kind = if element { "element" } else { "requirement" };
        let ast = self.ids.named(kind, &name.text);
        let fields = if element {
            Fields::Element { ty: a, doc_ref: b }
        } else {
            Fields::Requirement {
                kind: kind_of(keyword),
                requirement_id: a,
                text: b,
                risk: static_of(&c, &["Low", "Medium", "High"]),
                verify_method: static_of(&d, &["Analysis", "Demonstration", "Inspection", "Test"]),
            }
        };
        let def = BoxDef {
            ast,
            name: name.text.clone(),
            classes: vec!["default".to_string()],
            styles: Vec::new(),
            slot: 0,
            markdown,
            fields,
        };
        self.db.add(def, element)?;
        if let Some(class_names) = class_names {
            self.db.set_class(&[name.text], &class_names)?;
        }
        Ok(())
    }

    /// `a - kind -> b`, `b <- kind - a` or `a:::class,…`.
    fn name_statement(&mut self) -> Result<()> {
        let a = self.name()?;
        if self.is_in(&[T::StyleSeparator]) {
            self.next();
            let class_names = names(self.id_list()?);
            return self.db.set_class(&[a.text], &class_names);
        }
        if !self.is_in(&[T::Line, T::EndArrowL]) {
            return self.fail("`-` or `<-` and a relationship, or `:::`");
        }
        let left = self.consume().0 == T::EndArrowL;
        let rel = self.take(RELS, "a relationship")?.0;
        if left {
            self.take(&[T::Line], "`-`")?;
        } else {
            self.take(&[T::EndArrowR], "`->`")?;
        }
        let b = self.name()?;
        let (src, dst) = if left {
            (b.text, a.text)
        } else {
            (a.text, b.text)
        };
        let ast = self.ids.relation(&src, &dst);
        self.db.add_relationship(rel_of(rel), src, dst, ast)
    }

    fn accessible(&mut self, k: T) -> Result<()> {
        let title = k == T::AccTitle;
        self.next();
        let t = self.lexed.tokens[self.pos];
        if t.start == t.end && t.end >= self.lexed.len {
            return self.fail("the accessible text");
        }
        let (_, v) = self.consume();
        let v = js_trim(&v);
        if title {
            self.db.acc_title = v.trim_start_matches(is_js_space).to_string();
        } else {
            self.db.acc_descr = acc_descr(v);
        }
        Ok(())
    }

    fn acc_descr_block(&mut self) -> Result<()> {
        self.next();
        let mut value = None;
        if self.kind() == T::AccDescrMultilineValue {
            value = Some(self.consume().1);
        }
        if self.kind() != T::AccDescrClose {
            return self.fail("`}` after the description");
        }
        self.next();
        if let Some(v) = value {
            self.db.acc_descr = acc_descr(js_trim(&v));
        }
        Ok(())
    }

    /// `direction LR`: a statement of its own line (D432).
    fn direction(&mut self) -> Result<()> {
        let (k, _) = self.consume();
        self.db.direction = direction_of(k);
        if boundary(self.kind()) {
            return Ok(());
        }
        self.fail("a line break after the direction")
    }

    fn style(&mut self) -> Result<String> {
        let mut s = self.take(STYLE_PART, "a style")?.1;
        while self.is_in(STYLE_PART) {
            s.push_str(&self.consume().1);
        }
        Ok(s)
    }

    fn styles(&mut self) -> Result<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.is_in(&[T::Comma]) {
            self.next();
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn style_statement(&mut self, k: T) -> Result<()> {
        self.next();
        let ids = names(self.id_list()?);
        let styles = self.styles()?;
        if k == T::Style {
            self.db.set_css_style(&ids, &styles)
        } else {
            if let Some(first) = ids.first() {
                self.ids.named("classDef", first);
            }
            self.db.define_class(&ids, &styles)
        }
    }

    fn class_statement(&mut self) -> Result<()> {
        self.next();
        let ids = names(self.id_list()?);
        let class_names = names(self.id_list()?);
        self.db.set_class(&ids, &class_names)
    }
}

fn names(list: Vec<Text>) -> Vec<String> {
    list.into_iter().map(|t| t.text).collect()
}

/// The display form among `options` (`''` when unset).
fn static_of(value: &str, options: &[&'static str]) -> &'static str {
    options.iter().find(|o| **o == value).copied().unwrap_or("")
}

/// `setAccDescr`: `\n\s+` → `\n`.
fn acc_descr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars.peek().is_some_and(|&d| is_js_space(d)) {
                chars.next();
            }
        }
    }
    out
}

/// Parses a requirement diagram.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<RequirementModel> {
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (d.range.start, d.range.end))
        .collect();
    let lexed = lex(src, pre.body_start, &directives);
    let p = Parser {
        src,
        lexed,
        pos: 0,
        db: Builder {
            requirements: Vec::new(),
            req_index: HashMap::new(),
            elements: Vec::new(),
            el_index: HashMap::new(),
            relations: Vec::new(),
            classes: HashMap::new(),
            by_class: HashMap::new(),
            boxes: 0,
            direction: Dir::TB,
            acc_title: String::new(),
            acc_descr: String::new(),
            copies: 0,
            limits,
        },
        ids: NameIds::default(),
    };
    p.parse(pre)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v13::core::preprocess::preprocess;
    use crate::RenderOptions;

    fn parse_text(src: &str) -> Result<RequirementModel> {
        let pre = preprocess(src).unwrap();
        parse(src, &pre, &Limits::of(&RenderOptions::mermaid13()))
    }

    #[test]
    fn reads_boxes_and_relations() {
        let m = parse_text(
            "requirementDiagram\nrequirement r {\nid: 1\ntext: \"the text\"\nrisk: high\n}\nelement e {\ntype: sim\n}\ne - satisfies -> r\n",
        )
        .unwrap();
        assert_eq!(m.requirements[0].ast, "requirement:r");
        assert_eq!(m.elements[0].slot, 1);
        assert_eq!(m.relations[0].ast, "relation:e->r");
        assert_eq!(m.relations[0].to.as_deref(), Some("requirement:r"));
        match &m.requirements[0].fields {
            Fields::Requirement { text, risk, .. } => {
                assert_eq!(text, "the text");
                assert_eq!(*risk, "High");
            }
            Fields::Element { .. } => panic!("a requirement"),
        }
    }

    #[test]
    fn hostile_sources_never_panic() {
        let cases = [
            "requirementDiagram\n",
            "requirementDiagram",
            "requirementDiagram\nrequirement a {",
            "requirementDiagram\nrequirement a {\nid: \"",
            "requirementDiagram\nrequirement \"",
            "requirementDiagram\nelement e {}\n",
            "requirementDiagram\na - satisfies",
            "requirementDiagram\nb <- traces - ",
            "requirementDiagram\nstyle a fill:#f00,",
            "requirementDiagram\nclassDef",
            "requirementDiagram\nclass a",
            "requirementDiagram\naccDescr {",
            "requirementDiagram\naccTitle:",
            "requirementDiagram\ndirection LR x",
            "requirementDiagram\n\u{1F600} - contains -> #lt;",
            "requirementDiagram\nrequirement a:::b {\nrisk: x\n}",
        ];
        for c in cases {
            let _ = parse_text(c);
        }
        let mut many = String::from("requirementDiagram\nelement a {\n}\nclassDef c fill:red\n");
        many.push_str(&"class a c,c,c,c,c,c,c,c,c,c\n".repeat(60_000));
        assert!(parse_text(&many).is_err());
    }
}
