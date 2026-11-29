use std::collections::{BTreeMap, BTreeSet};

use crate::config::DiagramConfig;
use crate::flowchart::Direction;
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{Error, ErrorKind, Result};

use super::{
    json, ActorKind, Animation, Boundary, ElementStyle, Label, Marker, Node, NodeKind,
    Relationship, RelationshipKind, UseCase,
};

type Metadata = Vec<(String, MetaValue)>;

#[derive(Clone, PartialEq, Eq)]
enum MetaValue {
    String(String),
    Bool(bool),
}

/// Parses a Mermaid UML use case diagram.
pub fn parse(source: &str) -> Result<UseCase> {
    let parts = source::split(source);
    let config =
        DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "usecase");
    let mut parser = Parser {
        input: Prepared::new(source),
        pos: 0,
    };
    let mut draft = Draft::new(config);
    if !parser.take("usecase-beta") {
        return Err(parser.error("expected a usecase-beta header"));
    }
    parser.end_line()?;
    let mut boundary = None;
    while parser.next_statement() {
        let at = parser.pos;
        if parser.keyword("end") {
            if boundary.take().is_none() {
                return Err(parser.error_at(at, "end requires an open system boundary"));
            }
        } else if parser.keyword("actor") {
            let item = parser.entity(true)?;
            if parser.token(",") {
                draft.define(item, boundary.as_deref());
                loop {
                    draft.define(parser.entity(true)?, boundary.as_deref());
                    if !parser.token(",") {
                        break;
                    }
                }
            } else if let Some(tail) = parser.relation()? {
                if boundary.is_some() {
                    return Err(
                        parser.error_at(at, "relationships cannot appear inside a system boundary")
                    );
                }
                draft.link(item, tail, true);
            } else {
                draft.define(item, boundary.as_deref());
            }
        } else if boundary.is_some() {
            let item = parser.entity(false)?;
            draft.define(item, boundary.as_deref());
        } else if parser.keyword("systemBoundary") {
            let atom = parser.atom()?;
            let label = parser
                .optional_label()?
                .map_or(atom.label, |(label, _)| label);
            let metadata = parser.metadata()?;
            let classes = parser.classes()?;
            boundary = Some(atom.id.clone());
            draft.names.push((atom.id.clone(), at, Symbol::Boundary));
            draft.boundaries.push((
                Boundary {
                    id: atom.id,
                    label,
                    package: false,
                    members: Vec::new(),
                    style: ElementStyle {
                        classes,
                        declarations: Vec::new(),
                    },
                },
                atom.generated,
            ));
            if !metadata.is_empty() {
                draft
                    .metadata
                    .push((at, boundary.clone().expect("just opened"), metadata));
            }
        } else if parser.keyword("direction") {
            let direction = parser.identifier()?;
            draft.model.direction = match direction.as_str() {
                "TD" | "TB" => Direction::TopBottom,
                "BT" => Direction::BottomTop,
                "LR" => Direction::LeftRight,
                "RL" => Direction::RightLeft,
                _ => return Err(parser.error("direction must be TB, TD, BT, LR or RL")),
            };
        } else if parser.keyword("accTitle") {
            parser.require(":")?;
            draft.model.acc_title = Some(parser.line_label().trim().to_owned());
        } else if parser.keyword("accDescr") {
            let description = if parser.token("{") {
                let start = parser.pos;
                parser.skip_until(|c| c == '}');
                let value = parser.slice(start);
                parser.require("}")?;
                value
                    .trim()
                    .lines()
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                parser.require(":")?;
                parser.line_label().trim().to_owned()
            };
            draft.model.acc_descr = Some(description);
        } else if parser.keyword("note") {
            if !parser.keyword("for") {
                return Err(parser.error("expected note for an actor or use case"));
            }
            let target = parser.identifier()?;
            let label = parser.free_label()?;
            draft.notes.push((at, target, label));
        } else if parser.json_start() {
            parser.keyword("json");
            let id = parser.identifier()?;
            parser.require("@")?;
            let rows = json::parse_rows(&mut parser)?;
            let classes = parser.classes()?;
            draft.names.push((id.clone(), at, Symbol::Json));
            draft.json.push(Node {
                label: plain(id.clone()),
                id,
                kind: NodeKind::Json { rows },
                business: false,
                stereotype: None,
                boundary: None,
                style: ElementStyle {
                    classes,
                    declarations: Vec::new(),
                },
            });
        } else if parser.keyword("classDef") {
            let ids = parser.ids()?;
            let declarations = parser.styles()?;
            for id in ids {
                draft.model.class_defs.insert(id, declarations.clone());
            }
        } else if parser.keyword("class") {
            let ids = parser.ids()?;
            let classes = parser.ids()?;
            for id in ids {
                draft.classes.push((at, id, classes.clone()));
            }
        } else if parser.keyword("style") {
            let id = parser.identifier()?;
            let styles = parser.styles()?;
            draft.styles.push((at, id, styles));
        } else {
            let start = parser.pos;
            let atom = parser.atom()?;
            if matches!(
                atom.id.to_ascii_lowercase().as_str(),
                "allowmixing" | "newpage" | "package" | "rectangle" | "skinparam"
            ) && !atom.generated
            {
                return Err(parser.error_at(at, "unsupported PlantUML statement"));
            }
            if parser.check("@{") {
                let attrs = parser.metadata()?;
                draft.metadata.push((at, atom.id, attrs));
            } else {
                parser.pos = start;
                let item = parser.entity(false)?;
                if let Some(tail) = parser.relation()? {
                    draft.link(item, tail, false);
                } else {
                    draft.define(item, None);
                }
            }
        }
        parser.end_line()?;
    }
    if boundary.is_some() {
        return Err(parser.error("unclosed system boundary"));
    }
    draft.finish(&parser)
}

struct Atom {
    id: String,
    label: Label,
    at: usize,
    generated: bool,
}

struct Entity {
    atom: Atom,
    actor: bool,
    shape: Option<bool>,
    attrs: Metadata,
    stereotype: Option<String>,
    classes: Vec<String>,
    boundary: Option<String>,
}

impl Entity {
    fn explicit(&self) -> bool {
        self.actor || self.shape.is_some() || !self.attrs.is_empty() || self.stereotype.is_some()
    }
}

struct Tail {
    id: Option<String>,
    target: Entity,
    direction: Arrow,
    label: Option<Label>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Arrow {
    len: usize,
    kind: RelationshipKind,
    start: Option<Marker>,
    end: Option<Marker>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Symbol {
    Actor,
    UseCase,
    Boundary,
    Json,
    Edge,
}

struct Draft {
    model: UseCase,
    nodes: Vec<Entity>,
    names: Vec<(String, usize, Symbol)>,
    references: Vec<(Atom, bool)>,
    boundaries: Vec<(Boundary, bool)>,
    json: Vec<Node>,
    notes: Vec<(usize, String, Label)>,
    edge_positions: Vec<usize>,
    metadata: Vec<(usize, String, Metadata)>,
    classes: Vec<(usize, String, Vec<String>)>,
    styles: Vec<(usize, String, Vec<String>)>,
    anonymous: usize,
}

impl Draft {
    fn new(config: DiagramConfig) -> Self {
        Self {
            model: UseCase {
                direction: Direction::LeftRight,
                nodes: Vec::new(),
                boundaries: Vec::new(),
                relationships: Vec::new(),
                class_defs: BTreeMap::new(),
                title: config.title.clone(),
                acc_title: None,
                acc_descr: None,
                config,
            },
            nodes: Vec::new(),
            names: Vec::new(),
            references: Vec::new(),
            boundaries: Vec::new(),
            json: Vec::new(),
            notes: Vec::new(),
            edge_positions: Vec::new(),
            metadata: Vec::new(),
            classes: Vec::new(),
            styles: Vec::new(),
            anonymous: 0,
        }
    }

    fn define(&mut self, mut entity: Entity, boundary: Option<&str>) {
        entity.boundary = boundary.map(str::to_owned);
        self.names.push((
            entity.atom.id.clone(),
            entity.atom.at,
            if entity.actor {
                Symbol::Actor
            } else {
                Symbol::UseCase
            },
        ));
        self.nodes.push(entity);
    }

    fn link(&mut self, source: Entity, tail: Tail, actor: bool) {
        let at = source.atom.at;
        let first = source.atom.id.clone();
        let last = tail.target.atom.id.clone();
        self.endpoint(source, actor);
        self.endpoint(tail.target, false);
        let explicit_id = tail.id.is_some();
        let id = tail.id.unwrap_or_else(|| {
            let id = format!("edge-{}", self.anonymous);
            self.anonymous += 1;
            id
        });
        if explicit_id {
            self.names.push((id.clone(), at, Symbol::Edge));
        }
        self.edge_positions.push(at);
        let arrow = tail.direction;
        self.model.relationships.push(Relationship {
            id,
            explicit_id,
            source: first,
            target: last,
            kind: arrow.kind,
            start_marker: arrow.start,
            end_marker: arrow.end,
            label: tail.label,
            min_len: arrow.len,
            animation: None,
            style: ElementStyle::default(),
        });
    }

    fn endpoint(&mut self, entity: Entity, actor: bool) {
        if entity.explicit() || actor {
            self.define(entity, None);
        } else {
            self.references
                .push((entity.atom, !entity.classes.is_empty()));
        }
    }

    fn finish(mut self, parser: &Parser) -> Result<UseCase> {
        let mut names = BTreeMap::<String, Symbol>::new();
        let mut first = BTreeMap::<String, usize>::new();
        for (name, at, kind) in self.names {
            if let Some(previous) = names.insert(name.clone(), kind) {
                if previous != kind || matches!(kind, Symbol::Json | Symbol::Edge) {
                    return Err(parser.error_at(at, "conflicting use case identifier"));
                }
            }
            record_first(&mut first, &name, at);
        }
        let mut entities = BTreeMap::<String, Entity>::new();
        let mut members = BTreeMap::<String, Vec<String>>::new();
        for mut entity in self.nodes {
            let id = entity.atom.id.clone();
            if let Some(parent) = &entity.boundary {
                push_unique(members.entry(parent.clone()).or_default(), [id.clone()]);
            }
            let Some(previous) = entities.get_mut(&id) else {
                entities.insert(id, entity);
                continue;
            };
            let at = entity.atom.at;
            let conflict = |message: &'static str| parser.error_at(at, message);
            if previous.atom.generated || entity.atom.generated {
                return Err(conflict(
                    "generated identifier collides with another declaration",
                ));
            }
            if previous.atom.label != entity.atom.label {
                return Err(conflict("conflicting labels for use case identifier"));
            }
            unify(
                &mut previous.shape,
                entity.shape,
                "conflicting use case shapes",
                conflict,
            )?;
            unify(
                &mut previous.stereotype,
                entity.stereotype,
                "conflicting stereotypes",
                conflict,
            )?;
            unify(
                &mut previous.boundary,
                entity.boundary,
                "element belongs to more than one system boundary",
                conflict,
            )?;
            push_unique(&mut previous.classes, entity.classes);
            for (property, value) in entity.attrs.drain(..) {
                if let Some((_, old)) = previous.attrs.iter().find(|(key, _)| key == &property) {
                    if old != &value {
                        return Err(conflict("conflicting element metadata"));
                    }
                } else {
                    previous.attrs.push((property, value));
                }
            }
        }
        for (atom, styled) in self.references {
            if styled {
                return Err(
                    parser.error_at(atom.at, "class suffix requires an endpoint declaration")
                );
            }
            record_first(&mut first, &atom.id, atom.at);
            if !names.contains_key(&atom.id) {
                names.insert(atom.id.clone(), Symbol::UseCase);
                entities.insert(
                    atom.id.clone(),
                    Entity {
                        atom,
                        actor: false,
                        shape: None,
                        attrs: Vec::new(),
                        stereotype: None,
                        classes: Vec::new(),
                        boundary: None,
                    },
                );
            }
        }
        for (edge, &at) in self.model.relationships.iter().zip(&self.edge_positions) {
            let from = names[&edge.source];
            let to = names[&edge.target];
            let message = if matches!(from, Symbol::Boundary | Symbol::Edge)
                || matches!(to, Symbol::Boundary | Symbol::Edge)
            {
                Some("invalid relationship endpoint")
            } else if matches!(
                edge.kind,
                RelationshipKind::Include | RelationshipKind::Extend
            ) && (from != Symbol::UseCase || to != Symbol::UseCase)
            {
                Some("include and extend require use-case endpoints")
            } else if edge.kind == RelationshipKind::Generalization
                && (from != to || !matches!(from, Symbol::Actor | Symbol::UseCase))
            {
                Some("generalization requires endpoints of the same actor or use-case kind")
            } else if (from == Symbol::Json || to == Symbol::Json)
                && (matches!(edge.start_marker, Some(Marker::Circle | Marker::Cross))
                    || matches!(edge.end_marker, Some(Marker::Circle | Marker::Cross)))
            {
                Some("invalid association marker for a JSON endpoint")
            } else {
                None
            };
            if let Some(message) = message {
                return Err(parser.error_at(at, message));
            }
        }
        let mut nodes: Vec<_> = entities.into_values().collect();
        nodes.sort_by_key(|item| (!item.actor, first[&item.atom.id]));
        let mut actor_details = BTreeMap::new();
        for item in nodes {
            let at = item.atom.at;
            let actor = item.actor;
            let mut node = Node {
                id: item.atom.id,
                label: item.atom.label,
                kind: if actor {
                    NodeKind::Actor(ActorKind::Normal)
                } else if item.shape == Some(true) {
                    NodeKind::Rectangle
                } else {
                    NodeKind::Ellipse
                },
                business: false,
                stereotype: item.stereotype,
                boundary: item.boundary,
                style: ElementStyle {
                    classes: item.classes,
                    declarations: Vec::new(),
                },
            };
            let mut detail = ActorDetails::default();
            for (key, value) in item.attrs {
                apply_node_metadata(&mut node, &mut detail, &key, value)
                    .map_err(|message| parser.error_at(at, message))?;
            }
            actor_details.insert(node.id.clone(), (at, detail));
            self.model.nodes.push(node);
        }
        self.json.sort_by_key(|node| first[&node.id]);
        self.model.nodes.extend(self.json);
        let mut seen = BTreeMap::<String, (usize, bool)>::new();
        for (mut boundary, generated) in self.boundaries {
            if let Some(&(index, prior_generated)) = seen.get(&boundary.id) {
                let prior = &mut self.model.boundaries[index];
                if prior_generated || generated || prior.label != boundary.label {
                    return Err(parser.error_at(
                        first[&boundary.id],
                        "conflicting system boundary declarations",
                    ));
                }
                push_unique(&mut prior.style.classes, boundary.style.classes);
                continue;
            }
            seen.insert(
                boundary.id.clone(),
                (self.model.boundaries.len(), generated),
            );
            boundary.members = members.remove(&boundary.id).unwrap_or_default();
            self.model.boundaries.push(boundary);
        }
        self.metadata.sort_by_key(|assignment| assignment.0);
        let index = Index::new(&self.model);
        let mut specific_animations = BTreeSet::new();
        for (at, id, metadata) in self.metadata {
            let invalid = |message| parser.error_at(at, message);
            for (key, value) in metadata {
                if let Some(&i) = index.nodes.get(&id) {
                    let (_, detail) = actor_details.entry(id.clone()).or_default();
                    apply_node_metadata(&mut self.model.nodes[i], detail, &key, value)
                        .map_err(invalid)?;
                } else if let Some(&i) = index.boundaries.get(&id) {
                    let ty = match &value {
                        MetaValue::String(value) => value.as_str(),
                        _ => "",
                    };
                    match (key.as_str(), ty) {
                        ("type", "package") => self.model.boundaries[i].package = true,
                        ("type", "rect") => self.model.boundaries[i].package = false,
                        _ => return Err(invalid("invalid system boundary metadata")),
                    }
                } else if let Some(&i) = index.edges.get(&id) {
                    let edge = &mut self.model.relationships[i];
                    match (key.as_str(), value) {
                        ("animate", MetaValue::Bool(true)) => {
                            edge.animation.get_or_insert(Animation::Fast);
                        }
                        ("animate", MetaValue::Bool(false)) => {
                            if !specific_animations.contains(&i) {
                                edge.animation = None;
                            }
                        }
                        ("animation", MetaValue::String(value)) if value == "fast" => {
                            specific_animations.insert(i);
                            edge.animation = Some(Animation::Fast)
                        }
                        ("animation", MetaValue::String(value)) if value == "slow" => {
                            specific_animations.insert(i);
                            edge.animation = Some(Animation::Slow)
                        }
                        _ => return Err(invalid("invalid relationship animation metadata")),
                    }
                } else {
                    return Err(invalid("unresolved metadata target"));
                }
            }
            if !index.nodes.contains_key(&id)
                && !index.boundaries.contains_key(&id)
                && !index.edges.contains_key(&id)
            {
                return Err(invalid("unresolved metadata target"));
            }
        }
        for node in &mut self.model.nodes {
            if let Some((at, details)) = actor_details.remove(&node.id) {
                if let NodeKind::Actor(ty) = &mut node.kind {
                    let base = details.kind.unwrap_or(ActorKind::Normal);
                    if let Some(icon) = details.icon.filter(|s| !s.is_empty()) {
                        if base != ActorKind::Normal {
                            return Err(
                                parser.error_at(at, "actor type cannot be combined with an icon")
                            );
                        }
                        *ty = ActorKind::Icon(icon);
                    } else {
                        *ty = base;
                    }
                    if node.business && matches!(ty, ActorKind::Icon(_) | ActorKind::Awesome) {
                        return Err(parser
                            .error_at(at, "business actors must have normal or hollow geometry"));
                    }
                } else if node.business && node.kind == NodeKind::Rectangle {
                    return Err(
                        parser.error_at(at, "a rectangular use case cannot be a business use case")
                    );
                }
            }
        }
        for (at, id, classes) in self.classes {
            let style = index
                .style(&mut self.model, &id)
                .ok_or_else(|| parser.error_at(at, "unresolved class target"))?;
            push_unique(&mut style.classes, classes);
        }
        for (at, id, styles) in self.styles {
            let style = index
                .style(&mut self.model, &id)
                .ok_or_else(|| parser.error_at(at, "unresolved style target"))?;
            style.declarations.extend(styles);
        }
        let json = self.model.nodes.split_off(
            self.model
                .nodes
                .iter()
                .position(|n| matches!(n.kind, NodeKind::Json { .. }))
                .unwrap_or(self.model.nodes.len()),
        );
        for (i, (at, target, label)) in self.notes.into_iter().enumerate() {
            if !matches!(names.get(&target), Some(Symbol::Actor | Symbol::UseCase)) {
                return Err(parser.error_at(at, "note target must be a declared actor or use case"));
            }
            self.model.nodes.push(Node {
                id: format!("note-{i}"),
                label,
                kind: NodeKind::Note { target },
                business: false,
                stereotype: None,
                boundary: None,
                style: ElementStyle::default(),
            });
        }
        self.model.nodes.extend(json);
        Ok(self.model)
    }
}

#[derive(Default)]
struct ActorDetails {
    kind: Option<ActorKind>,
    icon: Option<String>,
}

fn apply_node_metadata(
    node: &mut Node,
    detail: &mut ActorDetails,
    key: &str,
    value: MetaValue,
) -> std::result::Result<(), &'static str> {
    match (&node.kind, key, value) {
        (NodeKind::Actor(_), "type", MetaValue::String(value)) => {
            detail.kind = Some(match value.as_str() {
                "normal" => ActorKind::Normal,
                "hollow" => ActorKind::Hollow,
                "awesome" => ActorKind::Awesome,
                _ => return Err("invalid actor type"),
            });
        }
        (NodeKind::Actor(_), "icon", MetaValue::String(value)) => detail.icon = Some(value),
        (
            NodeKind::Actor(_) | NodeKind::Ellipse | NodeKind::Rectangle,
            "business",
            MetaValue::Bool(value),
        ) => node.business = value,
        _ => return Err("invalid actor or use-case metadata"),
    }
    Ok(())
}

struct Index {
    nodes: BTreeMap<String, usize>,
    boundaries: BTreeMap<String, usize>,
    edges: BTreeMap<String, usize>,
}

impl Index {
    fn new(model: &UseCase) -> Self {
        Self {
            nodes: model
                .nodes
                .iter()
                .enumerate()
                .map(|(i, item)| (item.id.clone(), i))
                .collect(),
            boundaries: model
                .boundaries
                .iter()
                .enumerate()
                .map(|(i, item)| (item.id.clone(), i))
                .collect(),
            edges: model
                .relationships
                .iter()
                .enumerate()
                .filter(|(_, item)| item.explicit_id)
                .map(|(i, item)| (item.id.clone(), i))
                .collect(),
        }
    }

    fn style<'a>(&self, model: &'a mut UseCase, id: &str) -> Option<&'a mut ElementStyle> {
        if let Some(&i) = self.nodes.get(id) {
            return Some(&mut model.nodes[i].style);
        }
        if let Some(&i) = self.boundaries.get(id) {
            return Some(&mut model.boundaries[i].style);
        }
        self.edges
            .get(id)
            .map(|&i| &mut model.relationships[i].style)
    }
}

fn unify<T: Eq>(
    target: &mut Option<T>,
    value: Option<T>,
    message: &'static str,
    error: impl FnOnce(&'static str) -> Error,
) -> Result<()> {
    if let Some(new) = value {
        if let Some(old) = target {
            if new != *old {
                return Err(error(message));
            }
        } else {
            *target = Some(new);
        }
    }
    Ok(())
}

fn record_first(first: &mut BTreeMap<String, usize>, id: &str, at: usize) {
    let earlier = first.entry(id.to_owned()).or_insert(at);
    *earlier = (*earlier).min(at);
}

fn push_unique(list: &mut Vec<String>, values: impl IntoIterator<Item = String>) {
    for value in values {
        if !list.contains(&value) {
            list.push(value);
        }
    }
}

fn plain(text: String) -> Label {
    Label {
        text,
        markdown: false,
    }
}

pub(super) struct Parser {
    input: Prepared,
    pub(super) pos: usize,
}

impl Parser {
    pub(super) fn current(&self) -> Option<char> {
        self.input.text.get(self.pos).copied()
    }
    pub(super) fn at(&self, text: &str) -> bool {
        self.input.text[self.pos..]
            .iter()
            .copied()
            .zip(text.chars())
            .all(|(a, b)| a == b)
            && self.input.text.len() - self.pos >= text.chars().count()
    }
    pub(super) fn take(&mut self, text: &str) -> bool {
        if self.at(text) {
            self.pos += text.chars().count();
            true
        } else {
            false
        }
    }
    fn check(&mut self, text: &str) -> bool {
        self.space();
        self.at(text)
    }
    fn token(&mut self, text: &str) -> bool {
        self.space();
        self.take(text)
    }
    fn require(&mut self, text: &str) -> Result<()> {
        if self.token(text) {
            Ok(())
        } else {
            Err(self.error(&format!("expected '{text}'")))
        }
    }
    fn keyword(&mut self, keyword: &str) -> bool {
        self.space();
        if self
            .input
            .text
            .get(self.pos + keyword.len())
            .is_some_and(|&c| id_char(c))
        {
            return false;
        }
        self.take(keyword)
    }
    pub(super) fn error_at(&self, at: usize, message: &str) -> Error {
        let (line, column) = self.input.line_col(at);
        Error::new(ErrorKind::Syntax, line, column, message)
    }
    pub(super) fn error(&self, message: &str) -> Error {
        self.error_at(self.pos, message)
    }
    pub(super) fn skip_until(&mut self, stop: impl Fn(char) -> bool) {
        self.pos += self.input.text[self.pos..]
            .iter()
            .take_while(|&&c| !stop(c))
            .count();
    }
    pub(super) fn space(&mut self) {
        self.skip_until(|c| !matches!(c, ' ' | '\t'));
    }
    pub(super) fn whitespace(&mut self) {
        self.skip_until(|c| !c.is_whitespace());
    }
    pub(super) fn slice(&self, start: usize) -> String {
        self.input.text[start..self.pos].iter().collect()
    }
    fn end_line(&mut self) -> Result<()> {
        self.space();
        if self.take("\n") || self.current().is_none() {
            Ok(())
        } else {
            Err(self.error("expected end of use case statement"))
        }
    }
    fn next_statement(&mut self) -> bool {
        loop {
            self.whitespace();
            if self.at("%%") {
                self.skip_until(|c| c == '\n');
            } else {
                return self.current().is_some();
            }
        }
    }
    fn identifier(&mut self) -> Result<String> {
        self.space();
        let start = self.pos;
        self.skip_until(|c| !id_char(c));
        if self.pos == start {
            Err(self.error("expected an identifier"))
        } else {
            Ok(self.slice(start))
        }
    }
    fn line_label(&mut self) -> String {
        let start = self.pos;
        self.skip_until(|c| c == '\n');
        self.slice(start)
    }
    fn quotation(&mut self) -> Result<Label> {
        self.space();
        let markdown = self.at("\"\x60");
        let quote = self
            .current()
            .ok_or_else(|| self.error("expected a quoted label"))?;
        if !matches!(quote, '\'' | '"') {
            return Err(self.error("expected a quoted label"));
        }
        self.pos += if markdown { 2 } else { 1 };
        let start = self.pos;
        if markdown {
            while self.current().is_some() && !self.at("\x60\"") {
                self.pos += 1;
            }
        } else {
            self.skip_until(|c| c == quote || c == '\n');
        }
        let label = self.slice(start);
        if markdown {
            self.take("\x60\"")
                .then_some(())
                .ok_or_else(|| self.error("unclosed Markdown label"))?;
        } else if self.current() != Some(quote) {
            return Err(self.error("unclosed quoted label"));
        } else {
            self.pos += 1;
        }
        Ok(Label {
            text: decode_entity_markers(&label).into_owned(),
            markdown,
        })
    }
    fn atom(&mut self) -> Result<Atom> {
        self.space();
        let at = self.pos;
        if matches!(self.current(), Some('"' | '\'')) {
            let label = self.quotation()?;
            let id = label
                .text
                .encode_utf16()
                .map(|c| {
                    if c <= 127 && id_char(char::from(c as u8)) {
                        char::from(c as u8)
                    } else {
                        '_'
                    }
                })
                .collect();
            Ok(Atom {
                id,
                label,
                at,
                generated: true,
            })
        } else {
            let id = self.identifier()?;
            Ok(Atom {
                at,
                label: plain(id.clone()),
                id,
                generated: false,
            })
        }
    }
    fn free_label(&mut self) -> Result<Label> {
        self.space();
        if matches!(self.current(), Some('"' | '\'')) {
            return self.quotation();
        }
        let raw = self.line_label();
        if raw.trim().is_empty() {
            Err(self.error("expected label text"))
        } else {
            Ok(plain(decode_entity_markers(raw.trim()).into_owned()))
        }
    }
    fn optional_label(&mut self) -> Result<Option<(Label, bool)>> {
        self.space();
        let rect = match self.current() {
            Some('[') => true,
            Some('(') => false,
            _ => return Ok(None),
        };
        self.pos += 1;
        self.space();
        let end = if rect { ']' } else { ')' };
        let label = if matches!(self.current(), Some('"' | '\'')) {
            self.quotation()?
        } else {
            let start = self.pos;
            self.skip_until(|c| {
                c == end || c == '\n' || matches!(c, '"' | '\'' | '[' | ']' | '(' | ')' | '{' | '}')
            });
            let raw = self.slice(start);
            if raw.trim().is_empty() {
                return Err(self.error("expected use case label"));
            }
            plain(decode_entity_markers(raw.trim()).into_owned())
        };
        if !matches!(self.current(), Some(c) if c == end) {
            self.space();
        }
        if self.current() != Some(end) {
            return Err(self.error("unclosed use case label"));
        }
        self.pos += 1;
        Ok(Some((label, rect)))
    }
    fn ids(&mut self) -> Result<Vec<String>> {
        let mut ids = vec![self.identifier()?];
        while self.token(",") {
            ids.push(self.identifier()?);
        }
        Ok(ids)
    }
    fn classes(&mut self) -> Result<Vec<String>> {
        if self.token(":::") {
            self.ids()
        } else {
            Ok(Vec::new())
        }
    }
    fn metadata(&mut self) -> Result<Metadata> {
        if !self.token("@{") {
            return Ok(Vec::new());
        }
        self.whitespace();
        let mut metadata = Vec::new();
        while !self.take("}") {
            let key = if matches!(self.current(), Some('"' | '\'')) {
                self.quotation()?.text
            } else {
                self.identifier()?
            };
            self.require(":")?;
            self.space();
            let value = if matches!(self.current(), Some('"' | '\'')) {
                MetaValue::String(self.quotation()?.text)
            } else {
                match self.identifier()?.as_str() {
                    "true" => MetaValue::Bool(true),
                    "false" => MetaValue::Bool(false),
                    other => MetaValue::String(other.to_owned()),
                }
            };
            metadata.push((key, value));
            self.space();
            if self.take(",") {
                self.whitespace();
            } else if self.take("\n") {
                self.whitespace();
                self.take(",");
                self.whitespace();
            } else if !self.at("}") {
                return Err(self.error("expected a metadata separator"));
            }
        }
        Ok(metadata)
    }
    fn entity(&mut self, actor: bool) -> Result<Entity> {
        let mut atom = self.atom()?;
        let shape = if atom.generated {
            None
        } else if let Some((label, rect)) = self.optional_label()? {
            if actor && rect {
                return Err(self.error("actors require a parenthesized label"));
            }
            atom.label = label;
            Some(rect)
        } else {
            None
        };
        let attrs = self.metadata()?;
        let stereotype = if self.token("<<") {
            let start = self.pos;
            while !matches!(self.current(), None | Some('\n')) && !self.at(">>") {
                self.pos += 1;
            }
            let text = self.slice(start);
            if !self.take(">>") || text.trim().is_empty() {
                return Err(self.error("unclosed or empty stereotype"));
            }
            Some(text.trim().to_owned())
        } else {
            None
        };
        let classes = self.classes()?;
        Ok(Entity {
            atom,
            actor,
            shape,
            attrs,
            stereotype,
            classes,
            boundary: None,
        })
    }
    fn json_start(&mut self) -> bool {
        let start = self.pos;
        let result =
            self.keyword("json") && self.identifier().is_ok() && self.token("@") && self.check("{");
        self.pos = start;
        result
    }
    fn styles(&mut self) -> Result<Vec<String>> {
        let raw = self.line_label();
        let mut styles = Vec::new();
        let mut start = 0;
        let mut quoted = None;
        let mut escaped = false;
        let mut depth = 0usize;
        for (i, c) in raw.char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            if c == '\\' {
                escaped = true;
                continue;
            }
            if let Some(q) = quoted {
                if q == c {
                    quoted = None;
                }
                continue;
            }
            match c {
                '"' | '\'' => quoted = Some(c),
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    styles.push(
                        style(&raw[start..i])
                            .ok_or_else(|| self.error("invalid style declaration"))?,
                    );
                    start = i + 1;
                }
                _ => {}
            }
        }
        styles
            .push(style(&raw[start..]).ok_or_else(|| self.error("expected a style declaration"))?);
        Ok(styles)
    }
    fn relation(&mut self) -> Result<Option<Tail>> {
        self.space();
        let start = self.pos;
        let id = if let Ok(id) = self.identifier() {
            if self.token("@") {
                Some(id)
            } else {
                self.pos = start;
                None
            }
        } else {
            self.pos = start;
            None
        };
        let Some(mut direction) = self.arrow()? else {
            if id.is_some() {
                return Err(
                    self.error("edge ID must be followed by an association or relationship")
                );
            }
            self.pos = start;
            return Ok(None);
        };
        let mut label = None;
        let after_arrow = self.pos;
        if direction.kind == RelationshipKind::Association
            && direction.end.is_none()
            && direction.len == 1
        {
            self.space();
            let label_start = self.pos;
            let candidate = if matches!(self.current(), Some('"' | '\'')) {
                let quoted = self.quotation()?;
                self.space();
                Some(quoted)
            } else {
                while !matches!(
                    self.current(),
                    None | Some('\n' | '(' | '[' | '{' | '@' | '"' | '\'')
                ) && !self.arrow_prefix()
                {
                    self.pos += 1;
                }
                let text = self.slice(label_start);
                (!text.trim().is_empty())
                    .then(|| plain(decode_entity_markers(text.trim()).into_owned()))
            };
            if let Some(candidate) = candidate {
                if let Some(right) = self.arrow()? {
                    if right.kind == RelationshipKind::Association
                        && right.start.is_none()
                        && (direction.start.is_none() || right.end.is_none())
                    {
                        direction.end = right.end;
                        if !matches!(direction.start, Some(Marker::Circle | Marker::Cross)) {
                            direction.len = right.len;
                        }
                        label = Some(candidate);
                    }
                }
            }
            if label.is_none() {
                self.pos = after_arrow;
            }
        }
        let target = self.entity(false)?;
        Ok(Some(Tail {
            id,
            target,
            direction,
            label,
        }))
    }
    fn arrow_prefix(&self) -> bool {
        ["--", "<--", "o--", "x--", "..>"]
            .iter()
            .any(|s| self.at(s))
    }
    fn arrow(&mut self) -> Result<Option<Arrow>> {
        self.space();
        if self.take("..>") {
            self.require(":")?;
            let kind = match self.identifier()?.to_ascii_lowercase().as_str() {
                "include" => RelationshipKind::Include,
                "extend" => RelationshipKind::Extend,
                _ => return Err(self.error("dependency must be include or extend")),
            };
            return Ok(Some(Arrow {
                kind,
                len: 1,
                start: None,
                end: Some(Marker::Point),
            }));
        }
        if self.take("--|>") {
            return Ok(Some(Arrow {
                kind: RelationshipKind::Generalization,
                len: 1,
                start: None,
                end: Some(Marker::Extension),
            }));
        }
        let start_marker = if self.at("<--") {
            Some(Marker::Point)
        } else if self.at("o--") {
            Some(Marker::Circle)
        } else if self.at("x--") {
            Some(Marker::Cross)
        } else if self.at("--") {
            None
        } else {
            return Ok(None);
        };
        if start_marker.is_some() {
            self.pos += 1;
        }
        let start = self.pos;
        self.skip_until(|c| c != '-');
        let length = self.pos - start;
        let end = if start_marker.is_none() {
            if self.take(">") {
                Some(Marker::Point)
            } else if length == 2 && self.take("o") {
                Some(Marker::Circle)
            } else if length == 2 && self.take("x") {
                Some(Marker::Cross)
            } else {
                None
            }
        } else {
            None
        };
        let len = if matches!(start_marker, Some(Marker::Circle | Marker::Cross)) {
            1
        } else {
            length - 1
        };
        Ok(Some(Arrow {
            len,
            kind: RelationshipKind::Association,
            start: start_marker,
            end,
        }))
    }
}

fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn style(raw: &str) -> Option<String> {
    let (key, value) = raw.trim().split_once(':')?;
    (!key.trim().is_empty() && !value.trim().is_empty())
        .then(|| format!("{}:{}", key.trim(), value.trim().replace("\\,", ",")))
}
