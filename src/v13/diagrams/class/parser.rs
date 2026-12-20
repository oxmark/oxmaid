//! The class-diagram parser: `src/parser/parser.ts`, `src/parser/base.ts`, `src/parser/tables.ts`
//! and the `ClassBuilder` of `src/parser/model.ts`.
//!
//! Mermaid 13's class lexer runs v12's `classDiagram.jison` lexer rules on the text v12's lexer
//! saw, so the tokens come from oxmaid's port of that lexer ([`crate::class::parser::lex_all`])
//! over the same text ([`crate::source::Prepared`]). The statement rules are those of
//! `parser.ts`, which reads v12's grammar one rule at a time. Mermaid 13 reports every error
//! and recovers; any error rejects the render, so this parser stops at the first one.

use std::collections::HashMap;

use super::member::{read_member, MemberLine};
use super::{
    esc_id, split_class_name, ClassInterface, ClassMember, ClassModel, ClassNamespace, ClassNode,
    ClassNote, ClassRelation, ClassStyleClass, RelationEnd, RelationType,
};
use crate::class::parser::lex_all;
use crate::class::tables::sym;
use crate::jison::Token;
use crate::source::Prepared;
use crate::v13::core::layout::types::Dir;
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::chart_kit::decode_placeholders;
use crate::Result;

/// A token the grammar does not know (`EDGE_STATE`, `EOF_IN_STRUCT`, …).
const UNKNOWN: u16 = u16::MAX;

/// The nesting depth over which namespaces are refused (`maxDepth`).
type Fail = crate::Error;

struct Name {
    raw: String,
    id: String,
}

/// One open namespace body (`Frame`).
struct Frame {
    id: String,
    classes: Vec<String>,
    notes: Vec<String>,
    items: usize,
    need_separator: bool,
    leading_break: bool,
}

/// `ClassBuilder`.
#[derive(Default)]
struct Builder {
    classes: Vec<ClassNode>,
    class_index: HashMap<String, usize>,
    relations: Vec<ClassRelation>,
    namespaces: Vec<ClassNamespace>,
    ns_index: HashMap<String, usize>,
    ns_stack: Vec<String>,
    notes: Vec<ClassNote>,
    placed: HashMap<String, std::collections::HashSet<String>>,
    interfaces: Vec<ClassInterface>,
    style_classes: Vec<ClassStyleClass>,
    style_index: HashMap<String, usize>,
    member_count: HashMap<String, usize>,
    direction: Dir,
    acc_title: String,
    acc_descr: String,
}

/// `RE_MARKDOWN_STRING`: wholly in backticks, with none inside.
fn is_markdown(text: &str) -> bool {
    text.len() >= 2
        && text.starts_with('`')
        && text.ends_with('`')
        && !text[1..text.len() - 1].contains('`')
}

/// `/^\d/`.
fn starts_with_digit(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

impl Builder {
    fn get(&self, id: &str) -> Option<usize> {
        self.class_index.get(id).copied()
    }

    /// `addClass`: the first declaration wins. Returns whether it created the class.
    fn add_class(&mut self, raw: &str) -> bool {
        let (id, ty) = split_class_name(raw);
        if self.class_index.contains_key(id) {
            return false;
        }
        self.class_index.insert(id.to_string(), self.classes.len());
        self.classes.push(ClassNode {
            id: id.to_string(),
            ast: format!("n:{}", esc_id(id)),
            label: id.to_string(),
            generic: ty.to_string(),
            classes: vec!["default".to_string()],
            ..ClassNode::default()
        });
        true
    }

    fn set_class_label(&mut self, raw: &str, label: &str) {
        if let Some(k) = self.get(split_class_name(raw).0) {
            let node = &mut self.classes[k];
            node.label = label.to_string();
            node.markdown = is_markdown(label);
        }
    }

    fn add_interface(&mut self, label: &str, class_id: &str, ast: String) -> String {
        let id = format!("interface{}", self.interfaces.len());
        self.interfaces.push(ClassInterface {
            id: id.clone(),
            ast,
            label: label.to_string(),
            class_id: class_id.to_string(),
        });
        id
    }

    fn add_annotation(&mut self, raw: &str, annotation: &str) -> std::result::Result<(), String> {
        let id = split_class_name(raw).0;
        match self.get(id) {
            Some(k) => {
                self.classes[k].annotations.push(annotation.to_string());
                Ok(())
            }
            None => Err(format!(
                "Unknown class `{id}`: declare it (for example `class {id}`) before giving it an annotation."
            )),
        }
    }

    /// `addMember`.
    fn add_member(&mut self, raw: &str, line: &str) -> std::result::Result<(), String> {
        self.add_class(raw);
        let id = split_class_name(raw).0;
        let Some(k) = self.get(id) else { return Ok(()) };
        match read_member(line) {
            MemberLine::Empty => {}
            MemberLine::Annotation(a) => self.classes[k].annotations.push(a),
            MemberLine::Invalid => return Err(
                "Invalid method: a method needs a name before its `(`, e.g. `+getName() String`."
                    .into(),
            ),
            MemberLine::Member(m) => {
                let n = self.member_count.entry(id.to_string()).or_insert(0);
                *n += 1;
                let member = ClassMember {
                    method: m.method,
                    visibility: m.visibility,
                    name: m.name,
                    parameters: m.parameters,
                    return_type: m.return_type,
                    classifier: m.classifier,
                    ast: format!("m:{}#{}", esc_id(id), n),
                };
                if member.method {
                    self.classes[k].methods.push(member);
                } else {
                    self.classes[k].attributes.push(member);
                }
            }
        }
        Ok(())
    }

    fn add_note(&mut self, text: &str, ast: String, class: Option<String>) -> String {
        let id = format!("note{}", self.notes.len());
        self.notes.push(ClassNote {
            id: id.clone(),
            ast,
            text: text.to_string(),
            markdown: is_markdown(text),
            class,
            parent: None,
        });
        id
    }

    fn css_target(&self, part: &str) -> Option<usize> {
        if starts_with_digit(part) {
            let lookup = format!("classId-{part}");
            self.get(split_class_name(&lookup).0)
        } else {
            self.get(split_class_name(part).0)
        }
    }

    fn set_css_class(&mut self, ids: &str, cls: &str) {
        for part in ids.split(',') {
            if let Some(k) = self.css_target(part) {
                self.classes[k].classes.push(cls.to_string());
            }
        }
    }

    fn define_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let k = match self.style_index.get(id) {
                Some(&k) => k,
                None => {
                    self.style_index
                        .insert(id.clone(), self.style_classes.len());
                    self.style_classes.push(ClassStyleClass {
                        id: id.clone(),
                        styles: Vec::new(),
                    });
                    self.style_classes.len() - 1
                }
            };
            self.style_classes[k].styles.extend(styles.iter().cloned());
            for node in &mut self.classes {
                if node.classes.join(" ").contains(id.as_str()) {
                    for s in styles {
                        node.styles.extend(s.split(',').map(str::to_string));
                    }
                }
            }
        }
    }

    fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for part in ids.split(',') {
            if let Some(k) = self.get(split_class_name(part).0) {
                self.classes[k].tooltip = Some(tooltip.to_string());
            }
        }
    }

    fn set_link(&mut self, ids: &str, url: &str, target: Option<&str>) {
        let trimmed = js_trim(url);
        for part in ids.split(',') {
            let Some(k) = self.css_target(part) else {
                continue;
            };
            let node = &mut self.classes[k];
            node.link = (!trimmed.is_empty()).then(|| trimmed.to_string());
            node.link_target = Some(target.unwrap_or("_blank").to_string());
        }
        self.set_css_class(ids, "clickable");
    }

    fn set_click_event(&mut self, ids: &str) {
        self.set_css_class(ids, "clickable");
    }

    fn set_css_style(&mut self, id: &str, styles: &[String]) {
        if let Some(k) = self.get(id) {
            for s in styles {
                self.classes[k]
                    .styles
                    .extend(s.split(',').map(str::to_string));
            }
        }
    }

    fn mark_ns_markdown(ns: &mut ClassNamespace, label: &str) {
        ns.markdown = is_markdown(label);
    }

    /// `addNamespace`.
    fn add_namespace(&mut self, id: &str, ast: String, label: Option<&str>) -> String {
        let qualified = match self.ns_stack.last() {
            Some(top) => format!("{top}.{id}"),
            None => id.to_string(),
        };
        self.ns_stack.push(qualified.clone());
        let label = label.filter(|l| !l.is_empty());
        if let Some(&k) = self.ns_index.get(&qualified) {
            let ns = &mut self.namespaces[k];
            ns.explicit = true;
            if ns.ast.is_none() {
                ns.ast = Some(ast);
            }
            if let Some(l) = label {
                ns.label = l.to_string();
                Self::mark_ns_markdown(ns, l);
            }
            return qualified;
        }
        let parts: Vec<&str> = qualified.split('.').collect();
        let mut current = String::new();
        for (i, part) in parts.iter().enumerate() {
            let parent = (i > 0).then(|| current.clone());
            if i > 0 {
                current.push('.');
            }
            current.push_str(part);
            let leaf = i == parts.len() - 1;
            match self.ns_index.get(&current) {
                None => {
                    let mut ns = ClassNamespace {
                        id: current.clone(),
                        ast: None,
                        label: match label {
                            Some(l) if leaf => l.to_string(),
                            _ => part.to_string(),
                        },
                        markdown: false,
                        parent: parent.clone(),
                        explicit: leaf,
                        classes: Vec::new(),
                        notes: Vec::new(),
                        children: Vec::new(),
                    };
                    if leaf {
                        ns.ast = Some(ast.clone());
                        if let Some(l) = label {
                            Self::mark_ns_markdown(&mut ns, l);
                        }
                    }
                    self.ns_index.insert(current.clone(), self.namespaces.len());
                    self.namespaces.push(ns);
                }
                Some(&k) => {
                    if leaf {
                        self.namespaces[k].explicit = true;
                    }
                }
            }
            if let Some(p) = parent {
                if let (Some(&pk), Some(&ck)) = (self.ns_index.get(&p), self.ns_index.get(&current))
                {
                    if !self.namespaces[pk].children.contains(&current) {
                        self.namespaces[pk].children.push(current.clone());
                    }
                    if self.namespaces[ck].parent.is_none() {
                        self.namespaces[ck].parent = Some(p);
                    }
                }
            }
        }
        qualified
    }

    fn add_classes_to_namespace(&mut self, id: &str, class_names: &[String], notes: &[String]) {
        let Some(&nk) = self.ns_index.get(id) else {
            return;
        };
        let seen = self.placed.entry(id.to_string()).or_default();
        for raw in class_names {
            let cid = split_class_name(raw).0;
            let Some(&k) = self.class_index.get(cid) else {
                continue;
            };
            self.classes[k].parent = Some(id.to_string());
            if seen.insert(format!("c{cid}")) {
                self.namespaces[nk].classes.push(cid.to_string());
            }
        }
        for nid in notes {
            let Some(k) = self.notes.iter().position(|n| &n.id == nid) else {
                continue;
            };
            self.notes[k].parent = Some(id.to_string());
            if seen.insert(format!("n{nid}")) {
                self.namespaces[nk].notes.push(nid.clone());
            }
        }
    }
}

struct Parser<'a> {
    src: &'a str,
    /// Byte offset of the body in `src`.
    from: usize,
    /// Byte offset in `src` of each char of the prepared text's origin.
    origin: Vec<usize>,
    toks: Vec<Token>,
    i: usize,
    db: Builder,
    frames: Vec<Frame>,
    need_separator: bool,
    statement_count: usize,
    ended: bool,
    interfaces_seen: HashMap<String, usize>,
    edges_seen: HashMap<(String, String), usize>,
    subgraphs_seen: HashMap<String, usize>,
    note_count: usize,
    limits: &'a Limits,
}

fn is_alphanum(k: u16) -> bool {
    matches!(k, sym::UNICODE_TEXT | sym::NUM | sym::ALPHA | sym::MINUS)
}

fn is_name_part(k: u16) -> bool {
    is_alphanum(k) || k == sym::BQUOTE_STR
}

fn relation_type(k: u16) -> Option<RelationType> {
    Some(match k {
        sym::AGGREGATION => RelationType::Aggregation,
        sym::EXTENSION => RelationType::Extension,
        sym::COMPOSITION => RelationType::Composition,
        sym::DEPENDENCY => RelationType::Dependency,
        sym::LOLLIPOP => RelationType::Lollipop,
        _ => return None,
    })
}

fn is_style_part(k: u16) -> bool {
    matches!(
        k,
        sym::ALPHA
            | sym::NUM
            | sym::COLON
            | sym::SPACE
            | sym::BRKT
            | sym::STYLE
            | sym::PCT
            | sym::LABEL
    )
}

/// `cleanupLabel`: `: text` → `text`.
fn cleanup_label(label: &str) -> String {
    js_trim(label.strip_prefix(':').unwrap_or(label)).to_string()
}

impl Parser<'_> {
    fn kind(&self) -> u16 {
        self.toks
            .get(self.i)
            .map_or(sym::N_END, |t| t.symbol.unwrap_or(UNKNOWN))
    }

    fn val(&self, j: usize) -> String {
        self.toks
            .get(j)
            .map_or_else(String::new, |t| decode_placeholders(&t.text))
    }

    fn fail(&self, what: &str) -> Fail {
        let at = self
            .toks
            .get(self.i)
            .and_then(|t| self.origin.get(t.pos))
            .copied()
            .unwrap_or(self.src.len());
        let found = match self.kind() {
            sym::N_END | sym::EOF => "the end of the text".to_string(),
            sym::NEWLINE => "a line break".to_string(),
            _ => format!("`{}`", self.toks[self.i].text.trim()),
        };
        syntax_error(self.src, at, format!("Expected {what}, got {found}."))
    }

    fn error_here(&self, message: String) -> Fail {
        let at = self
            .toks
            .get(self.i.saturating_sub(1))
            .and_then(|t| self.origin.get(t.pos))
            .copied()
            .unwrap_or(self.from);
        syntax_error(self.src, at, message)
    }

    fn expect(&mut self, k: u16, what: &str) -> std::result::Result<usize, Fail> {
        if self.kind() != k {
            return Err(self.fail(what));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn check_nodes(&self) -> std::result::Result<(), Fail> {
        let max = self.limits.max_nodes;
        let count = self.db.classes.len();
        if count > max {
            return Err(limit_error(format!(
                "The diagram has more than {max} classes, the limit. The limit is set by the page or app that renders the diagram."
            )));
        }
        Ok(())
    }

    /// jison `className`.
    fn class_name(&mut self) -> std::result::Result<Name, Fail> {
        let mut raw = String::new();
        loop {
            let k = self.kind();
            if is_alphanum(k) {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                let n = self.kind();
                if n == sym::DOT {
                    raw.push('.');
                    self.i += 1;
                    continue;
                }
                if n == sym::GENERICTYPE {
                    raw.push('~');
                    raw.push_str(&self.val(self.i));
                    raw.push('~');
                    self.i += 1;
                    break;
                }
                if is_name_part(n) {
                    continue;
                }
                break;
            }
            if k == sym::BQUOTE_STR {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                if self.kind() == sym::GENERICTYPE {
                    raw.push('~');
                    raw.push_str(&self.val(self.i));
                    raw.push('~');
                    self.i += 1;
                }
                break;
            }
            return Err(self.fail("a class name"));
        }
        let id = split_class_name(&raw).0.to_string();
        Ok(Name { raw, id })
    }

    /// jison `namespaceName`.
    fn namespace_name(&mut self) -> std::result::Result<String, Fail> {
        let mut raw = String::new();
        loop {
            let k = self.kind();
            if is_alphanum(k) {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                let n = self.kind();
                if n == sym::DOT {
                    raw.push('.');
                    self.i += 1;
                    continue;
                }
                if is_name_part(n) {
                    continue;
                }
                break;
            }
            if k == sym::BQUOTE_STR {
                raw.push_str(&self.val(self.i));
                self.i += 1;
                break;
            }
            return Err(self.fail("a class name"));
        }
        Ok(raw)
    }

    fn alpha_num_token(&mut self) -> std::result::Result<String, Fail> {
        if !is_alphanum(self.kind()) {
            return Err(self.fail("a name"));
        }
        self.i += 1;
        Ok(self.val(self.i - 1))
    }

    fn str_value(&mut self) -> std::result::Result<String, Fail> {
        let j = self.expect(sym::STR, "a quoted string")?;
        Ok(self.val(j))
    }

    /// jison `classLabel`: `["text"]`.
    fn class_label(&mut self) -> std::result::Result<String, Fail> {
        self.i += 1;
        let text = self.str_value()?;
        self.expect(sym::SQE, "`]`")?;
        Ok(text)
    }

    /// jison `stylesOpt`.
    fn styles_opt(&mut self) -> std::result::Result<Vec<String>, Fail> {
        let mut out = Vec::new();
        loop {
            if !is_style_part(self.kind()) {
                return Err(self.fail("a style such as `fill:#f9f`"));
            }
            let mut s = self.val(self.i);
            self.i += 1;
            while is_style_part(self.kind()) {
                s.push_str(&self.val(self.i));
                self.i += 1;
            }
            out.push(s);
            if self.kind() != sym::COMMA {
                return Ok(out);
            }
            self.i += 1;
        }
    }

    fn interface_id(&mut self, name: &str) -> String {
        let n = self.interfaces_seen.entry(name.to_string()).or_insert(0);
        *n += 1;
        let id = format!("i:{}", esc_id(name));
        if *n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    fn edge_id(&mut self, from: &str, to: &str) -> String {
        let n = self
            .edges_seen
            .entry((from.to_string(), to.to_string()))
            .or_insert(0);
        *n += 1;
        let id = format!("e:{}>{}", esc_id(from), esc_id(to));
        if *n == 1 {
            id
        } else {
            format!("{id}#{n}")
        }
    }

    fn subgraph_id(&mut self, name: &str) -> String {
        let n = self.subgraphs_seen.entry(name.to_string()).or_insert(0);
        *n += 1;
        let id = format!("s:{}", esc_id(name));
        if *n == 1 {
            id
        } else {
            format!("{id}@{n}")
        }
    }

    /// A statement led by a class name.
    fn name_statement(&mut self) -> std::result::Result<(), Fail> {
        let first = self.class_name()?;
        let k = self.kind();
        if k == sym::STR || relation_type(k).is_some() || k == sym::LINE || k == sym::DOTTED_LINE {
            return self.relation_statement(first);
        }
        if k == sym::LABEL {
            let text = cleanup_label(&self.val(self.i));
            self.i += 1;
            let had = self.db.get(&first.id).is_some();
            self.db
                .add_member(&first.raw, &text)
                .map_err(|m| self.error_here(m))?;
            if !had {
                self.check_nodes()?;
            }
        }
        Ok(())
    }

    /// jison `relation`.
    fn relation(&mut self) -> std::result::Result<(RelationType, bool, RelationType), Fail> {
        let mut start = RelationType::None;
        if let Some(t) = relation_type(self.kind()) {
            start = t;
            self.i += 1;
        }
        let k = self.kind();
        if k != sym::LINE && k != sym::DOTTED_LINE {
            return Err(self.fail("a relationship such as `<|--` or `-->`"));
        }
        self.i += 1;
        let end = relation_type(self.kind());
        if end.is_some() {
            self.i += 1;
        }
        Ok((
            start,
            k == sym::DOTTED_LINE,
            end.unwrap_or(RelationType::None),
        ))
    }

    fn relation_statement(&mut self, first: Name) -> std::result::Result<(), Fail> {
        let start_label = if self.kind() == sym::STR {
            self.i += 1;
            Some(self.val(self.i - 1))
        } else {
            None
        };
        let (start_type, dotted, end_type) = self.relation()?;
        let end_label = if self.kind() == sym::STR {
            self.i += 1;
            Some(self.val(self.i - 1))
        } else {
            None
        };
        let second = self.class_name()?;
        let label = if self.kind() == sym::LABEL {
            self.i += 1;
            Some(cleanup_label(&self.val(self.i - 1)))
        } else {
            None
        };
        let ast = self.edge_id(&first.id, &second.id);
        let start_interface =
            start_type == RelationType::Lollipop && end_type == RelationType::None;
        let end_interface = end_type == RelationType::Lollipop && start_type == RelationType::None;
        let from_ast = start_interface.then(|| self.interface_id(&first.id));
        let to_ast = end_interface.then(|| self.interface_id(&second.id));
        let before = self.db.classes.len();
        let mut from = first.raw.clone();
        let mut to = second.raw.clone();
        let db = &mut self.db;
        if let Some(a) = from_ast {
            db.add_class(&to);
            from = db.add_interface(&from, &to, a);
        } else if let Some(a) = to_ast {
            db.add_class(&from);
            to = db.add_interface(&to, &from, a);
        } else {
            db.add_class(&from);
            db.add_class(&to);
        }
        let start = RelationEnd {
            id: split_class_name(&from).0.to_string(),
            kind: start_type,
            multiplicity: start_label.map(|s| js_trim(&s).to_string()),
        };
        let end = RelationEnd {
            id: split_class_name(&to).0.to_string(),
            kind: end_type,
            multiplicity: end_label.map(|s| js_trim(&s).to_string()),
        };
        db.relations.push(ClassRelation {
            ast,
            start,
            end,
            dotted,
            label,
        });
        if self.db.classes.len() > before {
            self.check_nodes()?;
        }
        let max = self.limits.max_edges;
        if self.db.relations.len() > max {
            return Err(limit_error(format!(
                "The diagram has more than {max} relationships, the limit. The limit is set by the page or app that renders the diagram."
            )));
        }
        Ok(())
    }

    /// jison `classStatement`: the class name as written.
    fn class_statement(&mut self) -> std::result::Result<String, Fail> {
        self.i += 1;
        let name = self.class_name()?;
        if self.db.add_class(&name.raw) {
            self.check_nodes()?;
        }
        let mut k = self.kind();
        if k == sym::SQS {
            let label = self.class_label()?;
            self.db.set_class_label(&name.raw, &label);
            k = self.kind();
        }
        if k == sym::STYLE_SEPARATOR {
            self.i += 1;
            let cls = self.alpha_num_token()?;
            self.db.set_css_class(&name.raw, &cls);
            if self.kind() == sym::STRUCT_START {
                self.body(&name, true)?;
            }
        } else if k == sym::STRUCT_START {
            self.body(&name, false)?;
        } else if k == sym::ANNOTATION_START {
            self.i += 1;
            let annotation = self.alpha_num_token()?;
            self.expect(sym::ANNOTATION_END, "`>>`")?;
            self.db
                .add_annotation(&name.raw, &annotation)
                .map_err(|m| self.error_here(m))?;
            if self.kind() == sym::STRUCT_START {
                self.body(&name, false)?;
            }
        }
        Ok(name.raw)
    }

    /// `{ MEMBER* }`.
    fn body(&mut self, name: &Name, need_members: bool) -> std::result::Result<(), Fail> {
        self.i += 1;
        let mut lines = Vec::new();
        loop {
            match self.kind() {
                sym::MEMBER => {
                    lines.push(self.i);
                    self.i += 1;
                }
                sym::STRUCT_STOP => {
                    if need_members && lines.is_empty() {
                        return Err(self.fail("a member line"));
                    }
                    self.i += 1;
                    break;
                }
                _ => {
                    return Err(self.error_here(format!(
                        "Unclosed class body: the `{{` of class `{}` has no closing `}}`.",
                        name.id
                    )))
                }
            }
        }
        for j in lines {
            let text = self.val(j);
            self.db
                .add_member(&name.raw, &text)
                .map_err(|m| self.error_here(m))?;
        }
        Ok(())
    }

    fn annotation_statement(&mut self) -> std::result::Result<(), Fail> {
        self.i += 1;
        let annotation = self.alpha_num_token()?;
        self.expect(sym::ANNOTATION_END, "`>>`")?;
        let name = self.class_name()?;
        self.db
            .add_annotation(&name.raw, &annotation)
            .map_err(|m| self.error_here(m))
    }

    fn note_statement(&mut self) -> std::result::Result<String, Fail> {
        let for_class = self.kind() == sym::NOTE_FOR;
        self.i += 1;
        let raw = if for_class {
            Some(self.class_name()?.raw)
        } else {
            None
        };
        let text = self.str_value()?;
        self.note_count += 1;
        let ast = format!("note:{}", self.note_count);
        Ok(self.db.add_note(&text, ast, raw))
    }

    fn click_statement(&mut self) -> std::result::Result<(), Fail> {
        let k = self.kind();
        self.i += 1;
        let name = self.class_name()?;
        let mut tooltip = None;
        if k == sym::CALLBACK {
            self.str_value()?;
            if self.kind() == sym::STR {
                tooltip = Some(self.val(self.i));
                self.i += 1;
            }
            self.db.set_click_event(&name.raw);
        } else if k == sym::LINK {
            let url = self.str_value()?;
            return self.link(&name, &url);
        } else {
            let a = self.kind();
            if a == sym::HREF {
                self.i += 1;
                let url = self.str_value()?;
                return self.link(&name, &url);
            }
            if a != sym::CALLBACK_NAME {
                return Err(self.fail("a callback such as `call fn()`"));
            }
            self.i += 1;
            if self.kind() == sym::CALLBACK_ARGS {
                self.i += 1;
            }
            if self.kind() == sym::STR {
                tooltip = Some(self.val(self.i));
                self.i += 1;
            }
            self.db.set_click_event(&name.raw);
        }
        if let Some(t) = tooltip {
            self.db.set_tooltip(&name.raw, &t);
        }
        Ok(())
    }

    fn link(&mut self, name: &Name, url: &str) -> std::result::Result<(), Fail> {
        let mut tooltip = None;
        if self.kind() == sym::STR {
            tooltip = Some(self.val(self.i));
            self.i += 1;
        }
        let mut target = None;
        if self.kind() == sym::LINK_TARGET {
            target = Some(self.val(self.i));
            self.i += 1;
        }
        self.db.set_link(&name.raw, url, target.as_deref());
        if let Some(t) = tooltip {
            self.db.set_tooltip(&name.raw, &t);
        }
        Ok(())
    }

    fn statement(&mut self) -> std::result::Result<(), Fail> {
        let t = self.kind();
        match t {
            sym::CLASS => {
                self.class_statement()?;
            }
            sym::NAMESPACE => self.namespace_header()?,
            sym::ANNOTATION_START => self.annotation_statement()?,
            sym::NOTE_FOR | sym::NOTE => {
                self.note_statement()?;
            }
            sym::MEMBER => self.i += 1,
            sym::CALLBACK | sym::LINK | sym::CLICK => self.click_statement()?,
            sym::STYLE => {
                self.i += 1;
                let j = self.expect(sym::ALPHA, "a class name")?;
                let id = self.val(j);
                let decls = self.styles_opt()?;
                self.db.set_css_style(&id, &decls);
            }
            sym::CSSCLASS => {
                self.i += 1;
                let list = self.str_value()?;
                let j = self.expect(sym::ALPHA, "a style class name")?;
                let cls = self.val(j);
                self.db.set_css_class(&list, &cls);
            }
            sym::CLASSDEF => {
                self.i += 1;
                let mut ids = Vec::new();
                loop {
                    let j = self.expect(sym::ALPHA, "a style class name")?;
                    ids.push(self.val(j));
                    if self.kind() != sym::COMMA {
                        break;
                    }
                    self.i += 1;
                }
                let decls = self.styles_opt()?;
                self.db.define_class(&ids, &decls);
            }
            sym::DIRECTION_TB | sym::DIRECTION_BT | sym::DIRECTION_RL | sym::DIRECTION_LR => {
                self.i += 1;
                self.db.direction = match t {
                    sym::DIRECTION_BT => Dir::BT,
                    sym::DIRECTION_RL => Dir::RL,
                    sym::DIRECTION_LR => Dir::LR,
                    _ => Dir::TB,
                };
            }
            sym::ACC_TITLE => {
                self.i += 1;
                let j = self.expect(sym::ACC_TITLE_VALUE, "text")?;
                let v = self.val(j);
                self.db.acc_title = js_trim(&v).to_string();
            }
            sym::ACC_DESCR => {
                self.i += 1;
                let j = self.expect(sym::ACC_DESCR_VALUE, "text")?;
                let v = self.val(j);
                self.db.acc_descr = acc_description(js_trim(&v));
            }
            sym::ACC_DESCR_MULTILINE_VALUE => {
                let v = self.val(self.i);
                self.i += 1;
                self.db.acc_descr = acc_description(js_trim(&v));
            }
            k if is_name_part(k) => self.name_statement()?,
            _ => {
                return Err(
                    self.fail("a statement such as `class`, `namespace`, `note` or a relationship")
                )
            }
        }
        Ok(())
    }

    /// jison `namespaceIdentifier STRUCT_START`.
    fn namespace_header(&mut self) -> std::result::Result<(), Fail> {
        self.i += 1;
        let name = self.namespace_name()?;
        let label = if self.kind() == sym::SQS {
            Some(self.class_label()?)
        } else {
            None
        };
        if self.kind() != sym::STRUCT_START {
            return Err(self.fail("`{`"));
        }
        self.i += 1;
        let qualified = match self.frames.last() {
            Some(outer) => format!("{}.{name}", outer.id),
            None => name.clone(),
        };
        let ast = self.subgraph_id(&qualified);
        self.db.add_namespace(&name, ast, label.as_deref());
        self.frames.push(Frame {
            id: qualified,
            classes: Vec::new(),
            notes: Vec::new(),
            items: 0,
            need_separator: false,
            leading_break: false,
        });
        let max = self.limits.max_depth;
        if self.frames.len() > max {
            return Err(limit_error(format!(
                "Namespaces are nested {} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram.",
                self.frames.len()
            )));
        }
        Ok(())
    }

    fn close_frame(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        self.db
            .add_classes_to_namespace(&frame.id, &frame.classes, &frame.notes);
        self.db.ns_stack.pop();
        match self.frames.last_mut() {
            Some(outer) => {
                outer.items += 1;
                outer.need_separator = true;
            }
            None => {
                self.statement_count += 1;
                self.need_separator = true;
            }
        }
    }

    fn namespace_item(&mut self) -> std::result::Result<(), Fail> {
        let k = self.kind();
        let Some(f) = self.frames.len().checked_sub(1) else {
            return Ok(());
        };
        if matches!(k, UNKNOWN | sym::EOF | sym::N_END) {
            let id = self.frames[f].id.clone();
            return Err(self.error_here(format!(
                "Unclosed namespace: the `{{` of namespace `{id}` has no closing `}}`."
            )));
        }
        if self.frames[f].need_separator {
            if k == sym::NEWLINE {
                self.i += 1;
                self.frames[f].need_separator = false;
                return Ok(());
            }
            if k != sym::STRUCT_STOP {
                return Err(self.fail("a line break"));
            }
            self.frames[f].need_separator = false;
        }
        let (items, leading) = (self.frames[f].items, self.frames[f].leading_break);
        if k == sym::STRUCT_STOP {
            if items == 0 {
                return Err(self.fail("a class, note or namespace"));
            }
            self.i += 1;
            self.close_frame();
            return Ok(());
        }
        if k == sym::NEWLINE && items == 0 && !leading {
            self.frames[f].leading_break = true;
            self.i += 1;
            return Ok(());
        }
        match k {
            sym::CLASS => {
                self.frames[f].items += 1;
                self.frames[f].need_separator = true;
                let raw = self.class_statement()?;
                self.frames[f].classes.push(raw);
            }
            sym::NOTE | sym::NOTE_FOR => {
                self.frames[f].items += 1;
                self.frames[f].need_separator = true;
                let id = self.note_statement()?;
                self.frames[f].notes.push(id);
            }
            sym::NAMESPACE => self.namespace_header()?,
            _ => return Err(self.fail("a class, note or namespace")),
        }
        Ok(())
    }

    fn top_item(&mut self) -> std::result::Result<(), Fail> {
        let k = self.kind();
        if self.need_separator {
            if k == sym::NEWLINE {
                self.i += 1;
                self.need_separator = false;
                return Ok(());
            }
            if k != sym::EOF {
                return Err(self.fail("a line break"));
            }
            self.need_separator = false;
        }
        if k == sym::EOF {
            if self.statement_count == 0 {
                return Err(self.fail("a statement: a class diagram needs at least one"));
            }
            self.i += 1;
            self.ended = true;
            return Ok(());
        }
        if k != sym::NAMESPACE {
            self.statement_count += 1;
            self.need_separator = true;
        }
        self.statement()
    }

    fn document(&mut self) -> std::result::Result<(), Fail> {
        if self.kind() != sym::CLASS_DIAGRAM {
            return Err(self.fail("`classDiagram`"));
        }
        self.i += 1;
        self.expect(sym::NEWLINE, "a line break")?;
        while self.kind() != sym::N_END {
            if !self.frames.is_empty() {
                self.namespace_item()?;
            } else if self.ended {
                self.i += 1;
            } else {
                self.top_item()?;
            }
        }
        if !self.frames.is_empty() {
            return Err(self.error_here("Unclosed namespace.".into()));
        }
        if !self.ended {
            return Err(self.fail("a statement"));
        }
        Ok(())
    }
}

/// `setAccDescription`: `\n` and the blanks after it as `\n`.
fn acc_description(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            if chars
                .peek()
                .is_some_and(|&d| crate::v13::core::svg::style::is_js_space(d))
            {
                while chars
                    .peek()
                    .is_some_and(|&d| crate::v13::core::svg::style::is_js_space(d))
                {
                    chars.next();
                }
            }
        }
    }
    out
}

/// Parses a class diagram (`parseClass`).
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<ClassModel> {
    let from = pre.body_start.min(src.len());
    let body = &src[from..];
    let prepared = Prepared::new(body);
    let char_bytes: Vec<usize> = body.char_indices().map(|(i, _)| from + i).collect();
    let origin: Vec<usize> = prepared
        .origin
        .iter()
        .map(|&c| char_bytes.get(c).copied().unwrap_or(src.len()))
        .collect();
    let toks = match lex_all(&prepared.text) {
        Ok(t) => t,
        Err(p) => {
            let at = origin.get(p).copied().unwrap_or(src.len());
            let c = prepared.text.get(p).copied().unwrap_or(' ');
            return Err(syntax_error(
                src,
                at,
                format!("Unexpected character `{c}`."),
            ));
        }
    };
    let mut p = Parser {
        src,
        from,
        origin,
        toks,
        i: 0,
        db: Builder::default(),
        frames: Vec::new(),
        need_separator: false,
        statement_count: 0,
        ended: false,
        interfaces_seen: HashMap::new(),
        edges_seen: HashMap::new(),
        subgraphs_seen: HashMap::new(),
        note_count: 0,
        limits,
    };
    p.document()?;
    let db = p.db;
    let title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    Ok(ClassModel {
        direction: db.direction,
        title,
        acc_title: db.acc_title,
        acc_descr: db.acc_descr,
        classes: db.classes,
        relations: db.relations,
        namespaces: db.namespaces,
        notes: db.notes,
        interfaces: db.interfaces,
        style_classes: db.style_classes,
    })
}
