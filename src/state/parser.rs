use std::collections::HashMap;

use super::{Node, Note, NoteSide, State, StateKind, Step, Transition};
use crate::config::DiagramConfig;
use crate::flowchart::{ClassDef, Direction, StyleProp};
use crate::{purify::sanitize, source::Prepared, Error, ErrorKind, Result};

/// Parses a Mermaid state diagram and resolves its implicit states and regions.
pub fn parse(src: &str) -> Result<State> {
    let options = crate::source::split(src);
    let config = DiagramConfig::from_source(
        options.front_matter.as_deref(),
        &options.directives,
        "state",
    );
    let source = Prepared::new(src);
    let mut parser = Parser {
        source: &source,
        pos: 0,
    };
    let (offset, header) = parser
        .next_line()
        .ok_or_else(|| parser.error(0, "expected state diagram header"))?;
    let header = header.trim_start();
    let suffix = keyword(header, "stateDiagram-v2")
        .or_else(|| keyword(header, "stateDiagram"))
        .ok_or_else(|| parser.error(offset, "expected state diagram header"))?;
    if !suffix.is_empty() && !suffix.starts_with("%%") {
        parser.pos = offset + header[..header.len() - suffix.len()].chars().count();
    }
    let document = parser.document(false, 0)?;
    let mut builder = Builder {
        chart: State {
            title: config.title.as_deref().map(sanitize),
            config,
            ..State::default()
        },
        ..Builder::default()
    };
    builder.add_document(document, None);
    if let Some(node) = builder
        .chart
        .nodes
        .iter()
        .find(|node| node.kind == StateKind::Composite && node.descriptions.len() > 1)
    {
        return Err(parser.error(
            builder.composite_pos[&node.id],
            format!("composite `{}` can only have one description", node.id),
        ));
    }
    Ok(builder.chart)
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn next_line(&mut self) -> Option<(usize, String)> {
        if self.pos >= self.source.text.len() {
            return None;
        }
        let start = self.pos;
        self.pos += self.source.text[start..]
            .iter()
            .take_while(|&&c| c != '\n')
            .count();
        let line = self.source.text[start..self.pos].iter().collect();
        self.pos += 1;
        Some((start, line))
    }

    fn error(&self, pos: usize, message: impl Into<String>) -> Error {
        let (line, column) = self.source.line_col(pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn document(&mut self, nested: bool, depth: usize) -> Result<Vec<Statement>> {
        if depth > 128 {
            return Err(self.error(self.pos, "state diagrams can nest at most 128 composites"));
        }
        let mut statements = Vec::new();
        while let Some((pos, raw)) = self.next_line() {
            let trimmed = raw.trim_start();
            let offset = pos + raw[..raw.len() - trimmed.len()].chars().count();
            let text = trim_comment(trimmed).trim_end();
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            if let Some(rest) = text.strip_prefix('}') {
                if !nested {
                    return Err(self.error(offset, "unexpected closing brace"));
                }
                if !rest.trim().is_empty() {
                    self.pos = offset + 1;
                }
                return Ok(statements);
            }
            if let Some(value) = keyword(text, "state") {
                let brace = find_unquoted(value, '{');
                let decl = brace.map_or(value, |b| value[..b].trim_end());
                if brace.is_none() && ignored_state_declaration(decl) {
                    continue;
                }
                let (endpoint, descriptions, kind) = declaration(decl)
                    .ok_or_else(|| self.error(offset, "invalid state declaration"))?;
                let body = brace
                    .map(|b| {
                        let start = text.len() - value.len() + b + 1;
                        offset + text[..start].chars().count()
                    })
                    .or_else(|| self.next_composite_body());
                let document = if let Some(body) = body {
                    if kind != StateKind::Normal {
                        return Err(
                            self.error(offset, "a special state cannot contain a composite body")
                        );
                    }
                    self.pos = body;
                    Some(self.document(true, depth + 1)?)
                } else {
                    None
                };
                statements.push(Statement::State {
                    endpoint,
                    descriptions,
                    kind,
                    document,
                    offset,
                });
                continue;
            }
            if text == "--" {
                if !nested {
                    return Err(
                        self.error(offset, "concurrency markers belong in a composite state")
                    );
                }
                statements.push(Statement::Divider);
            } else if let Some(value) = keyword(text, "direction") {
                let direction = value
                    .get(..2)
                    .and_then(|v| match v.to_ascii_uppercase().as_str() {
                        "TB" => Some(Direction::TopBottom),
                        "BT" => Some(Direction::BottomTop),
                        "LR" => Some(Direction::LeftRight),
                        "RL" => Some(Direction::RightLeft),
                        _ => None,
                    })
                    .ok_or_else(|| self.error(offset, "expected direction TB, BT, LR or RL"))?;
                statements.push(Statement::Direction(direction));
            } else if let Some(value) = keyword(text, "classDef") {
                let (name, style) = value
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| self.error(offset, "expected class name and styles"))?;
                if !class_name(name) {
                    return Err(self.error(offset, "invalid class name"));
                }
                statements.push(Statement::ClassDef(ClassDef {
                    name: name.to_owned(),
                    styles: styles(style),
                    style_text: Vec::new(),
                }));
            } else if let Some(value) = keyword(text, "class") {
                let (ids, class) = value
                    .rsplit_once(char::is_whitespace)
                    .ok_or_else(|| self.error(offset, "expected state IDs and a style class"))?;
                if !class_name(class) {
                    return Err(self.error(offset, "invalid class name"));
                }
                let ids = parse_ids(ids).ok_or_else(|| self.error(offset, "invalid state IDs"))?;
                statements.push(Statement::Class(ids, class.to_owned()));
            } else if let Some(value) = keyword(text, "style") {
                let (ids, style) = value
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| self.error(offset, "expected state IDs and styles"))?;
                let ids = parse_ids(ids).ok_or_else(|| self.error(offset, "invalid state IDs"))?;
                statements.push(Statement::Style(ids, styles(style)));
            } else if let Some(value) = keyword(text, "note") {
                if let Some((side, body)) = keyword(value, "left of")
                    .map(|body| (NoteSide::Left, body))
                    .or_else(|| keyword(value, "right of").map(|body| (NoteSide::Right, body)))
                {
                    let (id, note) = if let Some((id, note)) = body.split_once(':') {
                        (id.trim(), note.trim().to_owned())
                    } else {
                        (body.trim(), self.multiline_note(offset)?)
                    };
                    if !valid_id(id) {
                        return Err(self.error(offset, "invalid state note target"));
                    }
                    statements.push(Statement::Note(
                        id.to_owned(),
                        Note {
                            side,
                            text: sanitize(note.trim()),
                        },
                    ));
                } else if let Some((_, alias)) = quoted(value).and_then(|(_, tail)| {
                    keyword(tail.trim_start(), "as").map(|alias| (tail, alias))
                }) {
                    if !valid_id(alias) {
                        return Err(self.error(offset, "invalid floating note ID"));
                    }
                } else {
                    return Err(
                        self.error(offset, "expected `left of`, `right of` or a floating note")
                    );
                }
            } else if let Some(value) = key_value(text, "accTitle") {
                statements.push(Statement::AccTitle(
                    sanitize(value.trim()).trim_start().to_owned(),
                ));
            } else if let Some(value) = key_value(text, "accDescr") {
                statements.push(Statement::AccDescription(sanitize(value.trim())));
            } else if let Some(value) = keyword(text, "accDescr").and_then(|s| s.strip_prefix('{'))
            {
                let mut body = value.to_owned();
                if !body.contains('}') {
                    let end = self.source.text[self.pos..]
                        .iter()
                        .position(|&c| c == '}')
                        .map(|i| self.pos + i)
                        .ok_or_else(|| self.error(offset, "unclosed accessibility description"))?;
                    body.push('\n');
                    body.extend(self.source.text[self.pos..end].iter());
                    self.pos = end + 1;
                } else if let Some((value, _)) = body.split_once('}') {
                    body = value.to_owned();
                }
                let description = sanitize(body.trim())
                    .lines()
                    .map(str::trim_start)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                statements.push(Statement::AccDescription(description));
            } else if let Some(value) = keyword(text, "click") {
                let (id, rest) = value
                    .split_once(char::is_whitespace)
                    .ok_or_else(|| self.error(offset, "expected state ID and link"))?;
                let rest = rest.trim_start();
                let href = keyword(rest, "href");
                let (link, tail) = quoted(href.unwrap_or(rest))
                    .ok_or_else(|| self.error(offset, "expected a quoted state link"))?;
                let (tooltip, remaining) = if href.is_some() {
                    (None, tail)
                } else {
                    let (tooltip, remaining) = quoted(tail.trim_start())
                        .ok_or_else(|| self.error(offset, "expected a quoted tooltip"))?;
                    (Some(tooltip.to_owned()), remaining)
                };
                if !valid_id(id) || !remaining.trim().is_empty() {
                    return Err(self.error(offset, "invalid state link"));
                }
                statements.push(Statement::Link(id.to_owned(), link.to_owned(), tooltip));
            } else if text.eq_ignore_ascii_case("hide empty description") {
                statements.push(Statement::HideEmpty);
            } else if let Some(value) = keyword(text, "scale") {
                let value = value.strip_suffix("width").unwrap_or(value).trim();
                if value.parse::<u32>().is_err() {
                    return Err(self.error(offset, "expected a diagram scale"));
                }
            } else {
                // Inline composite bodies can end after a state or transition.
                let label = description_start(text);
                let brace = find_unquoted(text, '}').filter(|b| label.is_none_or(|d| *b < d));
                let statement = if let Some(brace) = brace {
                    self.pos = offset + text[..brace].chars().count();
                    text[..brace].trim_end()
                } else {
                    text
                };
                let (stem, description) = description_start(statement)
                    .map_or((statement, ""), |idx| {
                        (&statement[..idx], statement[idx + 1..].trim())
                    });
                if let Some((from, to)) = stem.split_once("-->") {
                    let from = endpoint(from.trim())
                        .ok_or_else(|| self.error(offset, "invalid transition source"))?;
                    let to = endpoint(to.trim())
                        .ok_or_else(|| self.error(offset, "invalid transition destination"))?;
                    statements.push(Statement::Transition(from, to, sanitize(description)));
                } else {
                    let endpoints: Vec<_> = if description.is_empty() && !stem.contains(":::") {
                        stem.split_whitespace().collect()
                    } else {
                        vec![stem.trim()]
                    };
                    for text in endpoints {
                        let endpoint =
                            endpoint(text).ok_or_else(|| self.error(offset, "invalid state ID"))?;
                        let descriptions = if description.is_empty() {
                            Vec::new()
                        } else {
                            vec![sanitize(description)]
                        };
                        statements.push(Statement::State {
                            endpoint,
                            descriptions,
                            kind: StateKind::Normal,
                            document: None,
                            offset,
                        });
                    }
                }
            }
        }
        if nested {
            return Err(self.error(self.pos, "unclosed composite state"));
        }
        Ok(statements)
    }

    fn next_composite_body(&mut self) -> Option<usize> {
        let saved = self.pos;
        let next = self.next_line();
        self.pos = saved;
        let (pos, line) = next?;
        let trimmed = line.trim_start();
        trimmed.starts_with('{').then(|| {
            let indent = line[..line.len() - trimmed.len()].chars().count();
            pos + indent + 1
        })
    }

    fn multiline_note(&mut self, start: usize) -> Result<String> {
        let mut lines = Vec::new();
        while let Some((_, line)) = self.next_line() {
            if line.trim().eq_ignore_ascii_case("end note") {
                return Ok(lines.join("\n"));
            }
            lines.push(line);
        }
        Err(self.error(start, "unclosed state note"))
    }
}

fn keyword<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let token = line.get(..key.len())?;
    let rest = &line[key.len()..];
    (token.eq_ignore_ascii_case(key)
        && (rest.is_empty()
            || rest.starts_with(char::is_whitespace)
            || rest.starts_with([':', '{'])
            || rest.starts_with("%%")))
    .then(|| rest.trim_start())
}

fn trim_comment(text: &str) -> &str {
    let mut quote = false;
    for (i, c) in text.char_indices() {
        if c == '"' {
            quote = !quote;
        }
        if !quote && text[i..].starts_with("%%") {
            return &text[..i];
        }
    }
    text
}

fn description_start(text: &str) -> Option<usize> {
    let mut bytes = text.bytes().enumerate().peekable();
    while let Some((i, byte)) = bytes.next() {
        if byte == b':' {
            let mut count = 1;
            while matches!(bytes.peek(), Some((_, b':'))) {
                bytes.next();
                count += 1;
            }
            if count != 3 {
                return Some(i);
            }
        }
    }
    None
}

fn key_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    keyword(text, key)?.strip_prefix(':')
}

fn find_unquoted(text: &str, needle: char) -> Option<usize> {
    let mut quoted = false;
    for (i, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        }
        if !quoted && c == needle {
            return Some(i);
        }
    }
    None
}

fn quoted(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix('"')?.split_once('"')
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, ':' | '-' | '{' | '}' | '"'))
}

fn class_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn parse_ids(ids: &str) -> Option<Vec<String>> {
    ids.split(',')
        .map(|id| valid_id(id.trim()).then(|| id.trim().to_owned()))
        .collect()
}

/// Jison accepts these forms as bare tokens in the state-declaration lexer.
/// The database ignores the tokens, leaving any independently declared node alone.
fn ignored_state_declaration(text: &str) -> bool {
    if text.starts_with('"') {
        return false;
    }
    if let Some(colon) = description_start(text) {
        return endpoint(text[..colon].trim_end()).is_some();
    }
    let Some((name, marker)) = text.split_once("&lt;&lt;") else {
        return false;
    };
    matches!(
        marker.to_ascii_lowercase().as_str(),
        "fork&gt;&gt;" | "join&gt;&gt;" | "choice&gt;&gt;"
    ) && endpoint(name.trim_end()).is_some()
}

fn declaration(text: &str) -> Option<(Endpoint, Vec<String>, StateKind)> {
    if let Some((label, tail)) = quoted(text) {
        let rest = keyword(tail.trim_start(), "as")?;
        let (name, description) =
            description_start(rest).map_or((rest, None), |i| (&rest[..i], Some(&rest[i + 1..])));
        let mut descriptions = vec![sanitize(label.trim())];
        if let Some(description) = description {
            descriptions.push(sanitize(description));
        }
        return Some((endpoint(name.trim())?, descriptions, StateKind::Normal));
    }
    for (suffix, kind) in [
        ("fork", StateKind::Fork),
        ("join", StateKind::Join),
        ("choice", StateKind::Choice),
    ] {
        for (before, after) in [("<<", ">>"), ("[[", "]]")] {
            let marker = format!("{before}{suffix}{after}");
            let lower = text.to_ascii_lowercase();
            if lower.ends_with(&marker) {
                let name = text[..text.len() - marker.len()].trim_end();
                return Some((endpoint(name)?, Vec::new(), kind));
            }
        }
    }
    Some((endpoint(text)?, Vec::new(), StateKind::Normal))
}

fn endpoint(text: &str) -> Option<Endpoint> {
    let (id, class) = text.split_once(":::").map_or((text, None), |(id, class)| {
        (id.trim_end(), Some(class.trim()))
    });
    if !valid_id(id) || class.is_some_and(|c| !class_name(c)) {
        return None;
    }
    Some(Endpoint {
        id: id.to_owned(),
        class: class.map(str::to_owned),
    })
}

fn styles(text: &str) -> Vec<StyleProp> {
    let mut nesting = 0usize;
    text.split(|c| match c {
        '(' => {
            nesting += 1;
            false
        }
        ')' => {
            nesting = nesting.saturating_sub(1);
            false
        }
        ',' | ';' if nesting == 0 => true,
        _ => false,
    })
    .filter_map(|pair| {
        let (name, value) = pair.trim().split_once(':')?;
        Some((name.trim().to_ascii_lowercase(), value.trim().to_owned()))
    })
    .collect()
}

struct Endpoint {
    id: String,
    class: Option<String>,
}

enum Statement {
    State {
        endpoint: Endpoint,
        descriptions: Vec<String>,
        kind: StateKind,
        document: Option<Vec<Statement>>,
        offset: usize,
    },
    Transition(Endpoint, Endpoint, String),
    Direction(Direction),
    Divider,
    ClassDef(ClassDef),
    Class(Vec<String>, String),
    Style(Vec<String>, Vec<StyleProp>),
    Note(String, Note),
    Link(String, String, Option<String>),
    AccTitle(String),
    AccDescription(String),
    HideEmpty,
}

#[derive(Default)]
struct Builder {
    chart: State,
    id_to_node: HashMap<String, usize>,
    composite_pos: HashMap<String, usize>,
    links: HashMap<String, (String, Option<String>)>,
    divider: usize,
    /// dataFetcher's `graphItemCount`.
    counter: usize,
}

impl Builder {
    fn add_document(&mut self, doc: Vec<Statement>, containing: Option<usize>) {
        if doc.iter().any(|s| matches!(s, Statement::Divider)) {
            let mut region = Vec::new();
            for s in doc {
                if matches!(s, Statement::Divider) {
                    self.add_region(std::mem::take(&mut region), containing);
                } else {
                    region.push(s);
                }
            }
            if !region.is_empty() {
                self.add_region(region, containing);
            }
        } else {
            for statement in doc {
                self.add_statement(statement, containing);
            }
        }
    }

    fn add_region(&mut self, doc: Vec<Statement>, containing: Option<usize>) {
        self.divider += 1;
        let node = self.add_node(format!("divider-id-{}", self.divider), containing);
        self.chart.nodes[node].kind = StateKind::Concurrent;
        self.chart.steps.push(Step::State(node));
        self.add_document(doc, Some(node));
    }

    fn add_node(&mut self, id: String, containing: Option<usize>) -> usize {
        if let Some(&i) = self.id_to_node.get(&id) {
            return i;
        }
        let index = self.chart.nodes.len();
        self.id_to_node.insert(id.clone(), index);
        let (link, tooltip) = self
            .links
            .remove(&id)
            .map_or((None, None), |(link, tip)| (Some(link), tip));
        self.chart.nodes.push(Node {
            id,
            parent: containing,
            link,
            tooltip,
            ..Node::default()
        });
        index
    }

    fn state_endpoint(
        &mut self,
        endpoint: Endpoint,
        containing: Option<usize>,
        from: bool,
    ) -> usize {
        let kind = if endpoint.id != "[*]" {
            StateKind::Normal
        } else if from {
            StateKind::Start
        } else {
            StateKind::End
        };
        let id = if kind == StateKind::Normal {
            endpoint.id
        } else {
            let scope = containing.map_or("root", |i| self.chart.nodes[i].id.as_str());
            format!("{scope}_{}", if from { "start" } else { "end" })
        };
        let i = self.add_node(id, containing);
        let item = &mut self.chart.nodes[i];
        if kind != StateKind::Normal {
            item.kind = kind;
        }
        if let Some(class) = endpoint.class {
            item.classes.push(class);
        }
        i
    }

    fn add_statement(&mut self, stmt: Statement, containing: Option<usize>) {
        match stmt {
            Statement::State {
                endpoint,
                descriptions,
                kind,
                document,
                offset,
            } => {
                let i = self.state_endpoint(endpoint, containing, true);
                self.chart.steps.push(Step::State(i));
                let node = &mut self.chart.nodes[i];
                node.dom_counter = self.counter;
                node.descriptions
                    .extend(descriptions.into_iter().filter(|s| !s.is_empty()));
                if kind != StateKind::Normal {
                    node.kind = kind;
                }
                if let Some(document) = document {
                    node.kind = StateKind::Composite;
                    if containing != Some(i) && node.parent.is_none() {
                        node.parent = containing;
                    }
                    self.composite_pos.insert(node.id.clone(), offset);
                    self.add_document(document, Some(i));
                }
            }
            Statement::Transition(from, to, label) => {
                let from = self.state_endpoint(from, containing, true);
                let to = self.state_endpoint(to, containing, false);
                self.chart.nodes[from].dom_counter = self.counter;
                self.chart.nodes[to].dom_counter = self.counter;
                self.chart.steps.push(Step::State(from));
                self.chart.steps.push(Step::State(to));
                self.chart
                    .steps
                    .push(Step::Transition(self.chart.transitions.len()));
                self.chart.transitions.push(Transition {
                    from,
                    to,
                    label,
                    counter: self.counter,
                });
                self.counter += 1;
            }
            Statement::ClassDef(def) => {
                if let Some(old) = self
                    .chart
                    .class_defs
                    .iter_mut()
                    .find(|c| c.name == def.name)
                {
                    old.styles.extend(def.styles);
                } else {
                    self.chart.class_defs.push(def);
                }
            }
            Statement::Class(ids, class) => {
                for id in ids {
                    let i = self.add_node(id, containing);
                    self.chart.nodes[i].classes.push(class.clone());
                }
            }
            Statement::Style(ids, styles) => {
                for id in ids {
                    let i = self.add_node(id, containing);
                    self.chart.nodes[i].styles = styles.clone();
                }
            }
            Statement::Direction(dir) => {
                if let Some(i) = containing {
                    self.chart.nodes[i].direction = dir;
                } else {
                    self.chart.direction = dir;
                }
            }
            Statement::Note(id, note) => {
                let i = self.add_node(id, containing);
                self.chart.nodes[i].dom_counter = self.counter;
                self.chart.steps.push(Step::Note {
                    node: i,
                    note: self.chart.nodes[i].notes.len(),
                    counter: self.counter,
                });
                self.counter += 1;
                self.chart.nodes[i].notes.push(note);
            }
            Statement::Link(id, link, tooltip) => {
                if let Some(&i) = self.id_to_node.get(&id) {
                    self.chart.nodes[i].link = Some(link);
                    self.chart.nodes[i].tooltip = tooltip;
                } else {
                    self.links.insert(id, (link, tooltip));
                }
            }
            Statement::AccTitle(value) => self.chart.acc_title = Some(value),
            Statement::AccDescription(value) => self.chart.acc_descr = Some(value),
            Statement::HideEmpty => self.chart.hide_empty_description = true,
            Statement::Divider => unreachable!("dividers are compiled by add_document"),
        }
    }
}
