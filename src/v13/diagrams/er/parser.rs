//! The ER parser and model builder: `packages/diagram-er/src/parser/{parser,model}.ts`.
//!
//! Recursive descent over the [`lexer`](super::lexer) tokens, rule for rule v12's
//! `erDiagram.jison` as the TypeScript ports it. Every error diagnostic rejects the render, so
//! the first one ends the parse (the TypeScript recovers to report more; the outcome is the
//! same). The builder replays v12's `ErDB` calls with its ordering and lookup rules.

use std::collections::{HashMap, HashSet};

use super::lexer::{lex, Lexed, T};
use super::{Attribute, Cardinality, Class, Dir, End, Entity, ErModel, Relationship, Subgraph};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::svg::style::js_trim;
use crate::v13::diagrams::chart_kit::decode_placeholders;
use crate::v13::diagrams::erreq_kit::{escape_id_with, ID_RESERVED};
use crate::Result;

const ENTITY_NAME: &[T] = &[
    T::EntityName,
    T::UnicodeText,
    T::Num,
    T::DecimalNum,
    T::EntityOne,
];
const CARDINALITY: &[T] = &[
    T::ZeroOrOne,
    T::ZeroOrMore,
    T::OneOrMore,
    T::OnlyOne,
    T::MdParent,
];
const REL_TYPE: &[T] = &[T::Identifying, T::NonIdentifying];
const ROLE: &[T] = &[T::Word, T::EntityName, T::UnicodeText];
const ID: &[T] = &[T::UnicodeText, T::StyleText];
const STYLE_PART: &[T] = &[T::StyleText, T::Num, T::Colon, T::Brkt];
const SEPARATOR: &[T] = &[T::Semi, T::Newline, T::Eof];
const DIRECTIONS: &[T] = &[
    T::DirectionTB,
    T::DirectionBT,
    T::DirectionRL,
    T::DirectionLR,
];

fn cardinality_of(k: T) -> Cardinality {
    match k {
        T::ZeroOrOne => Cardinality::ZeroOrOne,
        T::ZeroOrMore => Cardinality::ZeroOrMore,
        T::OneOrMore => Cardinality::OneOrMore,
        T::OnlyOne => Cardinality::OnlyOne,
        _ => Cardinality::MdParent,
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

/// `RE_MARKDOWN_STRING`: `^"`[^`]*`"$`.
fn is_markdown_string(token: &str) -> bool {
    token.len() >= 4
        && token.starts_with("\"`")
        && token.ends_with("`\"")
        && !token[2..token.len() - 2].contains('`')
}

/// `nodeId(name)`.
fn node_id(name: &str) -> String {
    format!("n:{}", escape_id_with(name, ID_RESERVED))
}

/// `attributeId`.
fn attribute_id(entity: &str, name: &str, n: usize) -> String {
    const SET: &[char] = &['%', '>', '@', '#', '.'];
    let id = format!(
        "a:{}.{}",
        escape_id_with(entity, SET),
        escape_id_with(name, SET)
    );
    if n == 1 {
        id
    } else {
        format!("{id}#{n}")
    }
}

/// What a statement adds to the subgraph around it (v12's `$$`).
enum Item {
    Name(String),
    Dir(Dir),
}

struct Frame {
    id: String,
    name: String,
    title: String,
    title_markdown: bool,
    items: Vec<Item>,
}

struct Name {
    name: String,
    markdown: bool,
}

/// v12's `ErDB`.
#[derive(Default)]
struct Builder {
    entities: Vec<Entity>,
    entity_index: HashMap<String, usize>,
    relationships: Vec<Relationship>,
    classes: Vec<Class>,
    class_index: HashMap<String, usize>,
    subgraphs: Vec<Subgraph>,
    subgraph_by_id: HashMap<String, usize>,
    taken: HashSet<String>,
    direction: Option<Dir>,
    acc_title: String,
    acc_descr: String,
}

impl Builder {
    fn add_entity(
        &mut self,
        name: &str,
        alias: &str,
        name_md: bool,
        alias_md: bool,
        max_nodes: usize,
    ) -> Result<()> {
        if let Some(&i) = self.entity_index.get(name) {
            let e = &mut self.entities[i];
            if e.alias.is_empty() && !alias.is_empty() {
                e.alias = alias.to_string();
                if alias_md {
                    e.alias_markdown = true;
                }
            }
            return Ok(());
        }
        if self.entities.len() + 1 > max_nodes {
            return Err(limit_error(format!(
                "The diagram has more than {max_nodes} entities (the limit of maxNodes)."
            )));
        }
        self.entity_index
            .insert(name.to_string(), self.entities.len());
        self.entities.push(Entity {
            id: node_id(name),
            name: name.to_string(),
            name_markdown: name_md,
            alias: alias.to_string(),
            alias_markdown: !alias.is_empty() && alias_md,
            attributes: Vec::new(),
            classes: Vec::new(),
            styles: Vec::new(),
        });
        Ok(())
    }

    fn set_class(&mut self, ids: &[String], classes: &[String]) {
        for id in ids {
            if let Some(&i) = self.entity_index.get(id) {
                self.entities[i].classes.extend_from_slice(classes);
            }
            if let Some(&i) = self.subgraph_by_id.get(id) {
                self.subgraphs[i].classes.extend_from_slice(classes);
            }
        }
    }

    fn add_css_styles(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            if let Some(&i) = self.entity_index.get(id) {
                self.entities[i].styles.extend_from_slice(styles);
            }
            if let Some(&i) = self.subgraph_by_id.get(id) {
                self.subgraphs[i].styles.extend_from_slice(styles);
            }
        }
    }

    fn add_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let i = match self.class_index.get(id) {
                Some(&i) => i,
                None => {
                    self.class_index.insert(id.clone(), self.classes.len());
                    self.classes.push(Class {
                        name: id.clone(),
                        styles: Vec::new(),
                    });
                    self.classes.len() - 1
                }
            };
            self.classes[i].styles.extend_from_slice(styles);
        }
    }

    fn add_subgraph(&mut self, f: Frame) {
        let mut seen: HashSet<String> = HashSet::new();
        let mut members: Vec<String> = Vec::new();
        let mut direction = None;
        for item in f.items {
            match item {
                Item::Dir(d) => direction = Some(d),
                Item::Name(s) => {
                    let t = js_trim(&s);
                    if t.is_empty() || seen.contains(t) {
                        continue;
                    }
                    seen.insert(t.to_string());
                    if !self.taken.contains(&s) {
                        members.push(s);
                    }
                }
            }
        }
        for m in &members {
            self.taken.insert(m.clone());
        }
        self.subgraph_by_id
            .insert(f.name.clone(), self.subgraphs.len());
        self.subgraphs.push(Subgraph {
            id: f.id,
            title: js_trim(&f.title).to_string(),
            name: f.name,
            title_markdown: f.title_markdown,
            members,
            direction,
            classes: Vec::new(),
            styles: Vec::new(),
        });
    }

    fn model(self, title: Option<String>) -> ErModel {
        let ids: HashSet<&str> = self.subgraphs.iter().map(|s| s.name.as_str()).collect();
        let known = |m: &str| self.entity_index.contains_key(m) || ids.contains(m);
        let subgraphs: Vec<Subgraph> = self
            .subgraphs
            .iter()
            .map(|s| Subgraph {
                members: s.members.iter().filter(|m| known(m)).cloned().collect(),
                ..s.clone()
            })
            .collect();
        let entities = self
            .entities
            .iter()
            .filter(|e| !ids.contains(e.name.as_str()))
            .cloned()
            .collect();
        ErModel {
            direction: self.direction.unwrap_or(Dir::TB),
            entities,
            relationships: self.relationships,
            subgraphs,
            classes: self.classes,
            title,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
        }
    }
}

struct Parser<'a> {
    src: &'a str,
    lexed: Lexed,
    pos: usize,
    db: Builder,
    frames: Vec<Frame>,
    nodes_seen: HashMap<String, usize>,
    edges_seen: HashMap<(String, String), usize>,
    subgraphs_seen: HashMap<String, usize>,
    attribute_counts: HashMap<String, HashMap<String, usize>>,
    limits: &'a Limits,
}

type PResult<T> = Result<T>;

impl Parser<'_> {
    fn kind(&self) -> T {
        self.lexed.tokens[self.pos].kind
    }

    fn is(&self, kinds: &[T]) -> bool {
        kinds.contains(&self.kind())
    }

    fn at(&self, k: T) -> bool {
        self.kind() == k
    }

    fn next(&mut self) {
        if self.pos + 1 < self.lexed.tokens.len() {
            self.pos += 1;
        }
    }

    /// The current token's text as v12 read it.
    fn text(&self) -> String {
        let t = self.lexed.tokens[self.pos];
        decode_placeholders(&String::from_utf16_lossy(&self.lexed.text[t.start..t.end]))
    }

    fn fail<X>(&self, what: &str) -> PResult<X> {
        let t = self.lexed.tokens[self.pos];
        let at = self
            .lexed
            .at
            .get(t.start)
            .copied()
            .unwrap_or(self.src.len());
        Err(syntax_error(
            self.src,
            at,
            format!("Unexpected token in an ER diagram: expected {what}"),
        ))
    }

    fn take(&mut self, kinds: &[T], what: &str) -> PResult<String> {
        if !self.is(kinds) {
            return self.fail(what);
        }
        let s = self.text();
        self.next();
        Ok(s)
    }

    fn char(&mut self, ch: &str) -> bool {
        if self.kind() != T::Char || self.text() != ch {
            return false;
        }
        self.next();
        true
    }

    fn push_item(&mut self, item: Item) {
        if let Some(f) = self.frames.last_mut() {
            f.items.push(item);
        }
    }

    fn parse(mut self, pre: &Preprocessed) -> PResult<ErModel> {
        self.take(&[T::ErDiagram], "`erDiagram`")?;
        let mut ended = false;
        loop {
            match self.kind() {
                T::End0 => break,
                T::Newline => self.next(),
                T::Eof => {
                    ended = true;
                    self.next();
                }
                T::End => {
                    if self.frames.is_empty() {
                        return self.fail("a statement (`end` without a `subgraph`)");
                    }
                    self.close_subgraph();
                    self.next();
                }
                _ => self.stmt()?,
            }
        }
        if !self.frames.is_empty() {
            return self.fail("`end`");
        }
        if !ended {
            return self.fail("the end of the text");
        }
        let title = pre
            .front_matter
            .as_ref()
            .and_then(|f| f.title.clone())
            .filter(|t| !t.is_empty());
        Ok(self.db.model(title))
    }

    fn stmt(&mut self) -> PResult<()> {
        let k = self.kind();
        if self.is(ENTITY_NAME) {
            return self.entity_statement();
        }
        match k {
            T::AccTitle | T::AccDescr => self.accessible(k),
            T::AccDescrMultilineValue => {
                let t = self.lexed.tokens[self.pos];
                if t.start == t.end && t.start + 1 >= self.lexed.text.len() {
                    self.next();
                    return Ok(());
                }
                // An unclosed `accDescr {`: the value runs to the end of the text.
                let closed = self.lexed.text.get(t.end) == Some(&u16::from(b'}'));
                if !closed {
                    return self.fail("`}` after the description");
                }
                let v = js_trim(&self.text()).to_string();
                self.next();
                self.db.acc_descr = acc_descr(&v);
                self.push_item(Item::Name(v));
                Ok(())
            }
            _ if self.is(DIRECTIONS) => {
                self.next();
                let dir = direction_of(k);
                if self.frames.is_empty() {
                    self.db.direction = Some(dir);
                } else {
                    self.push_item(Item::Dir(dir));
                }
                Ok(())
            }
            T::Style | T::ClassDef => self.style_statement(k),
            T::Class => self.class_statement(),
            T::Subgraph => self.open_subgraph(),
            _ => self.fail("a statement"),
        }
    }

    fn accessible(&mut self, k: T) -> PResult<()> {
        self.next();
        let value_kind = if k == T::AccTitle {
            T::AccTitleValue
        } else {
            T::AccDescrValue
        };
        let v = self.take(&[value_kind], "a value")?;
        let v = js_trim(&v).to_string();
        if k == T::AccTitle {
            self.db.acc_title = v.trim_start_matches(is_space_char).to_string();
        } else {
            self.db.acc_descr = acc_descr(&v);
        }
        self.push_item(Item::Name(v));
        Ok(())
    }

    fn entity_name(&mut self) -> PResult<Name> {
        let kind = self.kind();
        let mut name = self.take(ENTITY_NAME, "an entity name")?;
        let mut markdown = false;
        if kind == T::EntityName {
            markdown = is_markdown_string(&name);
            name = name.replace('"', "");
        }
        Ok(Name { name, markdown })
    }

    fn mention(&mut self, name: &str) {
        *self.nodes_seen.entry(name.to_string()).or_insert(0) += 1;
    }

    fn id_list(&mut self) -> PResult<Vec<String>> {
        let mut out = vec![self.take(ID, "a name")?];
        while self.at(T::Comma) {
            self.next();
            out.push(self.take(ID, "a name")?);
        }
        Ok(out)
    }

    fn class_list(&mut self) -> PResult<Vec<String>> {
        self.take(&[T::StyleSeparator], "`:::`")?;
        self.id_list()
    }

    fn entity_statement(&mut self) -> PResult<()> {
        let a = self.entity_name()?;
        self.mention(&a.name);
        if self.at(T::Sqs) {
            self.next();
            let alias = self.entity_name()?;
            self.take(&[T::Sqe], "`]`")?;
            let classes = if self.at(T::StyleSeparator) {
                Some(self.class_list()?)
            } else {
                None
            };
            let attributes = if self.at(T::BlockStart) {
                Some(self.attributes(&a.name)?)
            } else {
                None
            };
            return self.end_entity(&a, &alias.name, alias.markdown, attributes, classes);
        }
        let classes = if self.at(T::StyleSeparator) {
            Some(self.class_list()?)
        } else {
            None
        };
        if self.is(CARDINALITY) {
            return self.relationship(a, classes);
        }
        let attributes = if self.at(T::BlockStart) {
            Some(self.attributes(&a.name)?)
        } else {
            None
        };
        self.end_entity(&a, "", false, attributes, classes)
    }

    fn end_entity(
        &mut self,
        a: &Name,
        alias: &str,
        alias_md: bool,
        attributes: Option<Vec<Attribute>>,
        classes: Option<Vec<String>>,
    ) -> PResult<()> {
        self.db
            .add_entity(&a.name, alias, a.markdown, alias_md, self.limits.max_nodes)?;
        if let Some(attrs) = attributes {
            if let Some(&i) = self.db.entity_index.get(&a.name) {
                self.db.entities[i].attributes.extend(attrs);
            }
        }
        if let Some(c) = classes {
            self.db.set_class(std::slice::from_ref(&a.name), &c);
        }
        self.push_item(Item::Name(a.name.clone()));
        Ok(())
    }

    fn cardinality(&mut self) -> PResult<Cardinality> {
        let k = self.kind();
        self.take(CARDINALITY, "a cardinality")?;
        Ok(cardinality_of(k))
    }

    fn relationship(&mut self, a: Name, classes_a: Option<Vec<String>>) -> PResult<()> {
        let card_a = self.cardinality()?;
        let identifying = self.at(T::Identifying);
        self.take(REL_TYPE, "a line such as `--` or `..`")?;
        let card_b = self.cardinality()?;
        let b = self.entity_name()?;
        self.mention(&b.name);
        let classes_b = if self.at(T::StyleSeparator) {
            Some(self.class_list()?)
        } else {
            None
        };
        self.take(&[T::Colon], "`:` and a label")?;
        let role_kind = self.kind();
        let role = self.take(ROLE, "a label")?;
        let label = if role_kind == T::UnicodeText {
            role.clone()
        } else {
            role.replace('"', "")
        };
        let max = self.limits.max_nodes;
        self.db.add_entity(&a.name, "", a.markdown, false, max)?;
        self.db.add_entity(&b.name, "", b.markdown, false, max)?;
        let n = self
            .edges_seen
            .entry((a.name.clone(), b.name.clone()))
            .or_insert(0);
        *n += 1;
        let base = format!(
            "e:{}>{}",
            escape_id_with(&a.name, ID_RESERVED),
            escape_id_with(&b.name, ID_RESERVED)
        );
        let id = if *n == 1 { base } else { format!("{base}#{n}") };
        if self.db.relationships.len() + 1 > self.limits.max_edges {
            return Err(limit_error(format!(
                "The diagram has more than {} relationships (the limit of maxEdges).",
                self.limits.max_edges
            )));
        }
        self.db.relationships.push(Relationship {
            id,
            from: End {
                name: a.name.clone(),
                cardinality: card_a,
            },
            to: End {
                name: b.name.clone(),
                cardinality: card_b,
            },
            identifying,
            label,
            label_markdown: is_markdown_string(&role),
        });
        if let Some(c) = classes_a {
            self.db.set_class(std::slice::from_ref(&a.name), &c);
        }
        if let Some(c) = classes_b {
            self.db.set_class(std::slice::from_ref(&b.name), &c);
        }
        self.push_item(Item::Name(a.name));
        self.push_item(Item::Name(b.name));
        Ok(())
    }

    fn attributes(&mut self, entity: &str) -> PResult<Vec<Attribute>> {
        self.take(&[T::BlockStart], "`{`")?;
        let mut out = Vec::new();
        while !self.at(T::BlockStop) {
            if !self.at(T::AttributeWord) {
                return self.fail("an attribute type or name, or `}`");
            }
            let mut ty = self.take(&[T::AttributeWord], "an attribute type")?;
            if self.char("?") {
                ty.push('?');
            }
            let name = self.take(&[T::AttributeWord], "an attribute name")?;
            let mut keys = Vec::new();
            if self.at(T::AttributeKey) {
                keys.push(self.take(&[T::AttributeKey], "a key")?);
                while self.char(",") {
                    keys.push(self.take(&[T::AttributeKey], "a key")?);
                }
            }
            if !keys.is_empty() && self.at(T::AttributeKey) {
                return self.fail("`,` between keys");
            }
            let mut comment = String::new();
            let mut comment_markdown = false;
            if self.at(T::AttributeComment) {
                let cm = self.take(&[T::AttributeComment], "a comment")?;
                comment = cm.replace('"', "");
                comment_markdown = is_markdown_string(&cm);
            }
            let seen = self.attribute_counts.entry(entity.to_string()).or_default();
            let n = seen.entry(name.clone()).or_insert(0);
            *n += 1;
            out.push(Attribute {
                id: attribute_id(entity, &name, *n),
                ty,
                name,
                keys,
                comment,
                comment_markdown,
            });
        }
        self.take(&[T::BlockStop], "`}`")?;
        Ok(out)
    }

    fn style(&mut self) -> PResult<String> {
        let mut s = self.take(STYLE_PART, "a style such as `fill:#f9f`")?;
        while self.is(STYLE_PART) {
            s.push_str(&self.take(STYLE_PART, "a style")?);
        }
        Ok(s)
    }

    /// The keyword at the current token as written (v12's `$$ = $STYLE`).
    fn keyword_word(&self) -> String {
        let t = self.lexed.tokens[self.pos];
        String::from_utf16_lossy(&self.lexed.text[t.start..t.end])
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect()
    }

    fn style_statement(&mut self, k: T) -> PResult<()> {
        let word = self.keyword_word();
        self.next();
        let ids = self.id_list()?;
        let mut styles = vec![self.style()?];
        while self.at(T::Comma) {
            self.next();
            styles.push(self.style()?);
        }
        self.take(SEPARATOR, "a line break or `;`")?;
        if k == T::Style {
            self.db.add_css_styles(&ids, &styles);
        } else {
            self.db.add_class(&ids, &styles);
        }
        self.push_item(Item::Name(word));
        Ok(())
    }

    fn class_statement(&mut self) -> PResult<()> {
        let word = self.keyword_word();
        self.next();
        let ids = self.id_list()?;
        let classes = self.id_list()?;
        self.db.set_class(&ids, &classes);
        self.push_item(Item::Name(word));
        Ok(())
    }

    fn open_subgraph(&mut self) -> PResult<()> {
        self.next();
        if self.frames.len() + 1 > self.limits.max_depth {
            return Err(limit_error(format!(
                "Subgraphs are nested {} deep here, over the limit of {}.",
                self.frames.len() + 1,
                self.limits.max_depth
            )));
        }
        let id = self.entity_name()?;
        let name = js_trim(&id.name).to_string();
        let mut title = id.name.clone();
        let mut title_markdown = id.markdown;
        if self.at(T::Sqs) {
            self.next();
            let mut parts = vec![self.entity_name()?];
            while self.is(ENTITY_NAME) {
                parts.push(self.entity_name()?);
            }
            self.take(&[T::Sqe], "`]`")?;
            title = parts
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            title_markdown = parts.len() == 1 && parts[0].markdown;
        }
        self.take(SEPARATOR, "a line break or `;`")?;
        let n = self.subgraphs_seen.entry(name.clone()).or_insert(0);
        *n += 1;
        let base = format!("s:{}", escape_id_with(&name, ID_RESERVED));
        let sid = if *n == 1 { base } else { format!("{base}@{n}") };
        self.frames.push(Frame {
            id: sid,
            name,
            title,
            title_markdown,
            items: Vec::new(),
        });
        Ok(())
    }

    fn close_subgraph(&mut self) {
        let Some(f) = self.frames.pop() else { return };
        let name = f.name.clone();
        self.db.add_subgraph(f);
        self.push_item(Item::Name(name));
    }
}

fn is_space_char(c: char) -> bool {
    crate::v13::core::svg::style::is_js_space(c)
}

/// `setAccDescr`: `\n\s+` → `\n`.
fn acc_descr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars.peek().is_some_and(|&d| is_space_char(d)) {
                chars.next();
            }
        }
    }
    out
}

/// Parses an ER diagram.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<ErModel> {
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
        db: Builder::default(),
        frames: Vec::new(),
        nodes_seen: HashMap::new(),
        edges_seen: HashMap::new(),
        subgraphs_seen: HashMap::new(),
        attribute_counts: HashMap::new(),
        limits,
    };
    p.parse(pre)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v13::core::preprocess::preprocess;
    use crate::RenderOptions;

    fn parse_text(src: &str) -> Result<ErModel> {
        let pre = preprocess(src).unwrap();
        parse(src, &pre, &Limits::of(&RenderOptions::mermaid13()))
    }

    #[test]
    fn reads_entities_and_relationships() {
        let m = parse_text(
            "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER { string id PK \"the id\" }\n",
        )
        .unwrap();
        assert_eq!(m.entities.len(), 2);
        assert_eq!(m.relationships[0].id, "e:CUSTOMER>ORDER");
        assert_eq!(m.entities[1].attributes[0].keys, vec!["PK"]);
        assert_eq!(m.entities[1].attributes[0].comment, "the id");
    }

    #[test]
    fn hostile_sources_never_panic() {
        let cases = [
            "erDiagram\n",
            "erDiagram\nA {",
            "erDiagram\nA { string",
            "erDiagram\nsubgraph",
            "erDiagram\nsubgraph a\nsubgraph b\nend",
            "erDiagram\nstyle a fill:#f00;",
            "erDiagram\nA ||--|| B",
            "erDiagram\naccDescr {",
            "erDiagram\naccTitle:",
            "erDiagram\n\"\u{1F600}\" ||--o{ B : x\nstyle B \u{1F600}",
            "erDiagram\nA[\"`a`\"] { a~b~c d~ e PK, FK \"c\" }",
            "erDiagram\ndirection LR direction TB\nA",
            "erDiagram\n#lt; ||--|| B : #amp;",
        ];
        for c in cases {
            let _ = parse_text(c);
        }
        let deep = format!("erDiagram\n{}", "subgraph a\n".repeat(500));
        assert!(parse_text(&deep).is_err());
    }
}
