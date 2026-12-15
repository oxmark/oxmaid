use std::collections::{BTreeMap, HashMap};

use super::{
    Boundary, BoundaryKind, Element, ElementKind, Kind, Layout, Relationship, RelationshipKind,
    Shape, C4,
};
use crate::config::DiagramConfig;
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{purify, Error, ErrorKind, Result};

/// Parses a Mermaid 12.3 C4 diagram.
pub fn parse(src: &str) -> Result<C4> {
    let parts = source::split(src);
    let config = DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "c4");
    let prepared = Prepared::new(src);
    let mut p = Parser {
        source: &prepared,
        pos: 0,
    };
    p.blank();
    let header = p.word();
    let kind = match header.as_str() {
        "C4Context" => Kind::Context,
        "C4Container" => Kind::Container,
        "C4Component" => Kind::Component,
        "C4Dynamic" => Kind::Dynamic,
        "C4Deployment" => Kind::Deployment,
        _ => return Err(p.error("expected a C4 diagram header")),
    };
    p.inline();
    if p.current() != Some('\n') && !p.starts("%%") {
        return Err(p.error("expected a newline after the C4 header"));
    }

    let mut chart = C4 {
        kind,
        title: None,
        acc_descr: None,
        elements: Vec::new(),
        boundaries: Vec::new(),
        relationships: Vec::new(),
        layout: Layout::default(),
        config,
    };
    let mut scopes: Vec<String> = Vec::new();
    let mut elements = HashMap::<String, usize>::new();
    let mut boundaries = HashMap::<String, usize>::new();
    let mut relationships = HashMap::<(String, String), usize>::new();
    let mut seen_statement = false;
    let mut boundary_started = false;
    loop {
        p.blank();
        if p.current().is_none() {
            break;
        }
        if p.eat('}') {
            if boundary_started || scopes.pop().is_none() {
                return Err(p.error("expected a statement inside the boundary"));
            }
        } else if let Some(text) = p.metadata_line("title") {
            chart.title = Some(text);
        } else if let Some(text) = p.metadata_line("accDescription") {
            chart.acc_descr = Some(text);
        } else if let Some(text) = p.accessibility("accTitle", false)? {
            chart.title = Some(text);
        } else if let Some(text) = p.accessibility("accDescr", true)? {
            chart.acc_descr = Some(text);
        } else {
            boundary_started = false;
            let name = p.word();
            let args = p.args()?;
            if let Some((kind, shape, external)) = element_kind(&name) {
                let keys: &[&str] =
                    if matches!(kind, ElementKind::Container | ElementKind::Component) {
                        &["alias", "label", "techn", "descr", "sprite", "tags", "link"]
                    } else {
                        &["alias", "label", "descr", "sprite", "tags", "link"]
                    };
                let mut properties = args.values(keys);
                let alias = take(&mut properties, "alias");
                let label = take(&mut properties, "label");
                let boundary = scopes.last().cloned();
                if let Some(&i) = elements.get(&alias) {
                    let element = &mut chart.elements[i];
                    element.label = label;
                    element.kind = kind;
                    element.shape = shape;
                    element.external = external;
                    element.boundary = boundary;
                    element.attributes.extend(properties);
                } else {
                    elements.insert(alias.clone(), chart.elements.len());
                    chart.elements.push(Element {
                        alias,
                        label,
                        kind,
                        shape,
                        external,
                        boundary,
                        attributes: properties,
                    });
                }
            } else if let Some((ty, kind)) = boundary_kind(&name) {
                let keys: &[&str] = if kind.is_deployment() {
                    &["alias", "label", "type", "descr", "sprite", "tags", "link"]
                } else if name == "Boundary" {
                    &["alias", "label", "type", "tags", "link"]
                } else {
                    &["alias", "label", "tags", "link"]
                };
                let mut properties = args.values(keys);
                let alias = take(&mut properties, "alias");
                let label = take(&mut properties, "label");
                let boundary = scopes.last().cloned();
                properties.entry("type".into()).or_insert_with(|| ty.into());
                if scopes.contains(&alias) {
                    return Err(p.error("a boundary cannot contain itself"));
                }
                // The renderer's root boundary is `global` with parent `""`:
                // a boundary with either alias would contain itself (Mermaid
                // recurses until the stack overflows).
                if alias.is_empty() || alias == "global" {
                    return Err(p.error("a boundary needs an alias other than `global`"));
                }
                if let Some(&i) = boundaries.get(&alias) {
                    let group = &mut chart.boundaries[i];
                    group.label = label;
                    group.boundary = boundary;
                    group.attributes.extend(properties);
                    group.kind = kind;
                } else {
                    boundaries.insert(alias.clone(), chart.boundaries.len());
                    chart.boundaries.push(Boundary {
                        alias: alias.clone(),
                        label,
                        boundary,
                        kind,
                        attributes: properties,
                    });
                }
                p.inline();
                let newline_before = p.current() == Some('\n');
                p.blank();
                if !p.eat('{') {
                    return Err(p.error("expected an opening brace after the boundary"));
                }
                p.inline();
                if !newline_before && p.current() != Some('\n') && !p.starts("%%") {
                    return Err(p.error("expected a newline before the boundary contents"));
                }
                scopes.push(alias);
                boundary_started = true;
                seen_statement = true;
                continue;
            } else if let Some(kind) = relationship_kind(&name) {
                let keys: &[&str] = if name == "RelIndex" {
                    &[
                        "index", "from", "to", "label", "techn", "descr", "sprite", "tags", "link",
                    ]
                } else {
                    &[
                        "from", "to", "label", "techn", "descr", "sprite", "tags", "link",
                    ]
                };
                let mut properties = args.values(keys);
                if let (Some(from), Some(to), Some(label)) = (
                    properties.remove("from"),
                    properties.remove("to"),
                    properties.remove("label"),
                ) {
                    let index = properties.remove("index");
                    let pair = (from.clone(), to.clone());
                    if let Some(&i) = relationships.get(&pair) {
                        let rel = &mut chart.relationships[i];
                        rel.label = label;
                        rel.kind = kind;
                        rel.index = index;
                        rel.attributes.extend(properties);
                    } else {
                        relationships.insert(pair, chart.relationships.len());
                        chart.relationships.push(Relationship {
                            from,
                            to,
                            label,
                            kind,
                            index,
                            attributes: properties,
                        });
                    }
                }
            } else {
                match name.as_str() {
                    "UpdateElementStyle" => {
                        let mut props = args.values(&[
                            "alias",
                            "bgColor",
                            "fontColor",
                            "borderColor",
                            "shadowing",
                            "shape",
                            "sprite",
                            "techn",
                            "legendText",
                            "legendSprite",
                        ]);
                        let alias = take(&mut props, "alias");
                        if let Some(&i) = elements.get(&alias) {
                            chart.elements[i].attributes.extend(props);
                        } else if let Some(&i) = boundaries.get(&alias) {
                            chart.boundaries[i].attributes.extend(props);
                        }
                    }
                    "UpdateRelStyle" => {
                        let mut props = args.values(&[
                            "from",
                            "to",
                            "textColor",
                            "lineColor",
                            "offsetX",
                            "offsetY",
                        ]);
                        let pair = (take(&mut props, "from"), take(&mut props, "to"));
                        if let Some(&i) = relationships.get(&pair) {
                            chart.relationships[i].attributes.extend(props);
                        }
                    }
                    "UpdateLayoutConfig" => {
                        let props = args.values(&["c4ShapeInRow", "c4BoundaryInRow"]);
                        if let Some(n) = count(props.get("c4ShapeInRow")) {
                            chart.layout.shapes_in_row = Some(n);
                        }
                        if let Some(n) = count(props.get("c4BoundaryInRow")) {
                            chart.layout.boundaries_in_row = Some(n);
                        }
                    }
                    _ => return Err(p.error(format!("unknown C4 macro `{name}`"))),
                }
            }
        }
        seen_statement = true;
        p.inline();
        if !matches!(p.current(), None | Some('\n' | '}')) && !p.starts("%%") {
            return Err(p.error("expected the end of the C4 statement"));
        }
    }
    if !scopes.is_empty() {
        return Err(p.error("unterminated C4 boundary"));
    }
    if !seen_statement {
        return Err(p.error("expected a C4 statement"));
    }
    Ok(chart)
}

fn take(fields: &mut BTreeMap<String, String>, key: &str) -> String {
    fields.remove(key).unwrap_or_default()
}

fn metadata(value: &str) -> String {
    decode_entity_markers(&purify::sanitize(value)).into_owned()
}

fn count(value: Option<&String>) -> Option<usize> {
    let value = value?.trim_start_matches('+');
    let end = value.bytes().take_while(u8::is_ascii_digit).count();
    value[..end].parse::<usize>().ok().filter(|&n| n > 0)
}

fn element_kind(name: &str) -> Option<(ElementKind, Shape, bool)> {
    let (name, external) = name
        .strip_suffix("_Ext")
        .map_or((name, false), |n| (n, true));
    let (name, shape) = if let Some(base) = name.strip_suffix("Db") {
        (base, Shape::Database)
    } else if let Some(base) = name.strip_suffix("Queue") {
        (base, Shape::Queue)
    } else {
        (name, Shape::Rounded)
    };
    let kind = match name {
        "Person" if shape == Shape::Rounded => {
            return Some((ElementKind::Person, Shape::Person, external))
        }
        "System" => ElementKind::System,
        "Container" => ElementKind::Container,
        "Component" => ElementKind::Component,
        _ => return None,
    };
    Some((kind, shape, external))
}

fn boundary_kind(name: &str) -> Option<(&'static str, BoundaryKind)> {
    use BoundaryKind::*;
    Some(match name {
        "Boundary" => ("system", Generic),
        "Enterprise_Boundary" => ("ENTERPRISE", Enterprise),
        "System_Boundary" => ("SYSTEM", System),
        "Container_Boundary" => ("CONTAINER", Container),
        "Node" | "Deployment_Node" => ("node", Deployment),
        "Node_L" => ("node", DeploymentLeft),
        "Node_R" => ("node", DeploymentRight),
        _ => return None,
    })
}

fn relationship_kind(name: &str) -> Option<RelationshipKind> {
    use RelationshipKind::*;
    Some(match name {
        "Rel" | "RelIndex" => Forward,
        "BiRel" => Both,
        "Rel_Back" => Back,
        "Rel_U" | "Rel_Up" => Up,
        "Rel_D" | "Rel_Down" => Down,
        "Rel_L" | "Rel_Left" => Left,
        "Rel_R" | "Rel_Right" => Right,
        _ => return None,
    })
}

#[derive(Default)]
struct Args(Vec<(Option<String>, String)>);

impl Args {
    fn values(self, fields: &[&str]) -> BTreeMap<String, String> {
        self.0
            .into_iter()
            .enumerate()
            .filter_map(|(i, (name, value))| {
                let name = name.or_else(|| fields.get(i).map(|s| s.to_string()))?;
                Some((name, value))
            })
            .collect()
    }
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.source.text.get(self.pos).copied()
    }

    fn starts(&self, word: &str) -> bool {
        let mut tail = self.source.text[self.pos..].iter().copied();
        word.chars().all(|c| tail.next() == Some(c))
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.current() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn take(&mut self, accepts: impl Fn(char) -> bool) -> String {
        let start = self.pos;
        while self.current().is_some_and(&accepts) {
            self.pos += 1;
        }
        self.source.text[start..self.pos].iter().collect()
    }

    fn word(&mut self) -> String {
        self.take(|c| c.is_ascii_alphanumeric() || c == '_')
    }

    fn blank(&mut self) {
        loop {
            self.space(true);
            if !self.starts("%%") {
                break;
            }
            while !matches!(self.current(), Some('\n') | None) {
                self.pos += 1;
            }
        }
    }

    fn inline(&mut self) {
        self.space(false);
    }

    fn space(&mut self, allow_newline: bool) {
        while self
            .current()
            .is_some_and(|c| c.is_whitespace() && (allow_newline || c != '\n'))
        {
            self.pos += 1;
        }
    }

    fn expect(&mut self, expected: char) -> Result<()> {
        self.eat(expected)
            .then_some(())
            .ok_or_else(|| self.error(format!("expected `{expected}`")))
    }

    fn args(&mut self) -> Result<Args> {
        self.expect('(')?;
        let mut args = Args::default();
        loop {
            let start = self.pos;
            self.space(true);
            if self.current() == Some(')') {
                if self.pos != start {
                    return Err(self.error("expected a quoted final argument"));
                }
                if args.0.is_empty() {
                    return Err(self.error("expected at least one C4 argument"));
                }
                self.pos += 1;
                return Ok(args);
            }
            let name = if self.eat('$') {
                let name = self.word();
                self.inline();
                self.expect('=')?;
                self.inline();
                if name.is_empty() || self.current() != Some('"') {
                    return Err(self.error("expected a named C4 argument with a quoted value"));
                }
                Some(name)
            } else {
                None
            };
            let quoted = self.eat('"');
            let value = if quoted {
                let value = self.take(|c| c != '"');
                self.expect('"')?;
                if name.is_some() && value.is_empty() {
                    return Err(self.error("expected a nonempty named argument"));
                }
                value
            } else {
                self.take(|c| !matches!(c, ',' | ')' | '(' | '\n' | '{' | '}'))
            };
            args.0
                .push((name, decode_entity_markers(value.trim()).into_owned()));
            self.inline();
            if !self.eat(',') {
                if !quoted {
                    return Err(self.error("expected a quoted final argument"));
                }
                self.expect(')')?;
                return Ok(args);
            }
        }
    }

    fn metadata_line(&mut self, keyword: &str) -> Option<String> {
        if !self.starts(keyword)
            || !self
                .source
                .text
                .get(self.pos + keyword.len())
                .is_some_and(|c| c.is_whitespace())
        {
            return None;
        }
        let start = self.pos;
        self.pos += keyword.len() + 1;
        let value = self.take(|c| !matches!(c, '#' | '\n' | ';'));
        if value.is_empty() {
            self.pos = start;
            None
        } else {
            Some(metadata(&value))
        }
    }

    fn accessibility(&mut self, key: &str, block: bool) -> Result<Option<String>> {
        if !self.starts(key) {
            return Ok(None);
        }
        let start = self.pos;
        self.pos += key.len();
        self.space(true);
        let value = if self.eat(':') {
            self.space(true);
            self.take(|c| c != '\n')
        } else if block && self.eat('{') {
            self.space(true);
            let value = self.take(|c| c != '}');
            self.expect('}')?;
            value
        } else {
            self.pos = start;
            return Ok(None);
        };
        let trimmed = value
            .trim()
            .lines()
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n");
        Ok(Some(metadata(&trimmed)))
    }

    fn error(&self, message: impl Into<String>) -> Error {
        let (line, column) = self.source.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }
}
