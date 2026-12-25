use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::{Agentflow, EdgeKind, NodeKind, ShapeDiagnostic};
use crate::config::{self, DiagramConfig, Value};
use crate::error::{Error, ErrorKind};
use crate::flowchart::{self, Arrow, Flowchart, NodeShape, Stroke};
use crate::{source, Result};

#[derive(Default)]
struct Adapter {
    statements: Vec<String>,
    containers: Vec<Container>,
    globals: Vec<(usize, usize, String)>,
    connectors: BTreeSet<String>,
    metadata: BTreeMap<String, Value>,
    metadata_lines: BTreeMap<String, usize>,
    prefix: String,
    flow_count: usize,
    /// IDs of the flows already closed: metadata on them goes to the flow.
    closed_flows: BTreeSet<String>,
}

struct Container {
    id: String,
    start: usize,
    anonymous: bool,
    global: Option<String>,
}

/// Parses Agentflow, using the shared Flowchart grammar for graph statements.
pub fn parse(src: &str) -> Result<Agentflow> {
    parse_limited(src, usize::MAX)
}

/// [`parse`], failing as soon as the source asks for more than `max_edges`
/// edges.
pub(crate) fn parse_limited(src: &str, max_edges: usize) -> Result<Agentflow> {
    let source = source::split(src);
    let mut adapter = Adapter::default();
    let mut prefix = "agentflowGlobal".to_string();
    while src.contains(&prefix) {
        prefix.push('_');
    }
    adapter.prefix = prefix;
    let first = source
        .lines
        .first()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let mut header = false;
    let mut statement = String::new();
    let mut scan = Scan::default();
    let mut start_line = first.number;
    for line in &source.lines {
        let mut chars = line.text.char_indices().peekable();
        if statement.is_empty() {
            start_line = line.number;
            if line.text.starts_with("accTitle:") || line.text.starts_with("accDescr:") {
                adapter.statements.push(line.text.to_string());
                continue;
            }
        }
        while let Some((i, c)) = chars.next() {
            if c == '%' && scan.is_top() && chars.peek().is_some_and(|(_, c)| *c == '%') {
                break;
            }
            if c == ';' && scan.is_top() {
                adapter.statement(&statement, start_line, &mut header)?;
                statement.clear();
                start_line = line.number;
                continue;
            }
            scan.push(c, line.text[..i].ends_with('@'));
            statement.push(c);
        }
        if scan.is_top() {
            adapter.statement(&statement, start_line, &mut header)?;
            statement.clear();
        } else {
            statement.push('\n');
            statement.extend(std::iter::repeat_n(' ', line.offset));
        }
    }
    if !scan.is_top() {
        return Err(syntax(start_line, "unclosed label or metadata block"));
    }
    if !adapter.containers.is_empty() {
        return Err(syntax(
            source.lines.last().map_or(start_line, |l| l.number),
            "unclosed Agentflow container",
        ));
    }
    let adapted = adapter.statements.join("\n");
    let mut graph = flowchart::parse_agentflow(&adapted, max_edges)?;
    graph.config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "agentflow",
    );
    graph.title = graph.config.title.clone();
    if graph
        .config
        .lookup("flowchart", "inheritDir")
        .and_then(Value::as_bool)
        == Some(true)
    {
        for flow in &mut graph.subgraphs {
            flow.direction.get_or_insert(graph.direction);
        }
    }

    let global = adapter.global_members()?;
    remove_global_containers(&mut graph, &global, &adapter.prefix);
    let edge_kinds = graph
        .edges
        .iter()
        .map(|edge| match (edge.stroke, edge.start, edge.end) {
            (Stroke::Normal, Arrow::None, Arrow::Point) => Ok(EdgeKind::Sequence),
            (Stroke::Dotted, Arrow::None, Arrow::None) => Ok(EdgeKind::Reference),
            (Stroke::Normal, Arrow::None, Arrow::Cross) => Ok(EdgeKind::Failure),
            _ => Err(syntax(
                first.number,
                "Agentflow edges use `-->`, `-.-`, or `--x`",
            )),
        })
        .collect::<Result<Vec<_>>>()?;
    let mut kinds = BTreeMap::new();
    let mut shape_diagnostics = Vec::new();
    for node in &mut graph.nodes {
        let data = adapter.metadata.get(&node.id);
        let requested = data.and_then(|m| m.get("shape"));
        let fallback = inline_shape(node.shape);
        let is_connector = adapter.connectors.contains(&node.id);
        let shape = if is_connector {
            None
        } else if let Some(requested) = requested {
            let line = adapter.metadata_lines[&node.id];
            match requested {
                Value::Null => fallback,
                Value::Str(name) if name.is_empty() => fallback,
                Value::Str(name) if name.contains('_') || name != &name.to_lowercase() => {
                    return Err(syntax(line, format!("shape names are lowercase: `{name}`")));
                }
                Value::Str(name)
                    if classify(Some(name)).1 != Some(false)
                        || NodeShape::from_name(name).is_some() =>
                {
                    Some(name.as_str())
                }
                Value::Str(name) => return Err(syntax(line, format!("no such shape: `{name}`"))),
                _ => return Err(syntax(line, "shape names must be strings")),
            }
        } else {
            fallback
        };
        let (kind, removed) = classify(shape);
        if let (Some(shape), Some(removed)) = (shape, removed) {
            shape_diagnostics.push(ShapeDiagnostic {
                node: node.id.clone(),
                shape: shape.to_string(),
                removed,
            });
        }
        let kind = if is_connector {
            NodeKind::Connector
        } else {
            kind
        };
        node.shape = kind.shape();
        kinds.insert(node.id.clone(), kind);
    }
    Ok(Agentflow {
        graph,
        kinds,
        metadata: adapter.metadata,
        global: global.into_iter().collect(),
        edge_kinds,
        shape_diagnostics,
    })
}

fn syntax(line: usize, message: impl Into<String>) -> Error {
    Error::new(ErrorKind::Syntax, line, 1, message)
}

impl Adapter {
    fn statement(&mut self, source: &str, line: usize, header: &mut bool) -> Result<()> {
        let source = source.trim();
        if source.is_empty() {
            return Ok(());
        }
        let keyword = source.split_whitespace().next().unwrap_or_default();
        if !*header {
            if keyword != "agentflow" && keyword != "agentflow-beta" {
                return Err(syntax(line, "expected `agentflow`"));
            }
            self.statements
                .push(format!("flowchart{}", &source[keyword.len()..]));
            *header = true;
            return Ok(());
        }
        let rest = source[keyword.len()..].trim_start();
        let start = self.statements.len();
        let adapted = match keyword {
            "subgraph" | "graph" | "flowchart" => {
                return Err(syntax(
                    line,
                    format!("unexpected Agentflow keyword `{keyword}`"),
                ));
            }
            "global" => {
                if !rest.is_empty() {
                    return Err(syntax(
                        line,
                        "a `global` block cannot have a title or metadata",
                    ));
                }
                let id = format!("{}{}", self.prefix, start);
                self.containers.push(Container {
                    id: id.clone(),
                    start,
                    anonymous: false,
                    global: Some(id.clone()),
                });
                format!("subgraph {id}[\"\"]")
            }
            "flow" => {
                let (head, data) = self.container(rest, line)?;
                let anonymous = head.is_empty();
                self.containers.push(Container {
                    id: head
                        .split_once('[')
                        .map_or(head, |(id, _)| id)
                        .trim()
                        .to_string(),
                    start,
                    anonymous,
                    global: None,
                });
                if anonymous {
                    "subgraph".to_string()
                } else if data {
                    format!("subgraph {head}")
                } else {
                    format!("subgraph {head}[\"\"]")
                }
            }
            "connector" => {
                let (id, _) = self.container(rest, line)?;
                if id.is_empty() {
                    return Err(syntax(line, "expected a connector ID"));
                }
                let id = id
                    .split_once('[')
                    .map_or(id, |(id, _)| id)
                    .trim()
                    .to_string();
                self.connectors.insert(id);
                self.graph_statement(rest, line)?
            }
            "end" if rest.is_empty() => {
                let opened = self
                    .containers
                    .pop()
                    .ok_or_else(|| syntax(line, "`end` without a matching container"))?;
                if let Some(id) = opened.global {
                    self.globals.push((opened.start, start, id));
                } else {
                    if opened.anonymous {
                        self.statements[opened.start] =
                            format!("subgraph subGraph{}[\"\"]", self.flow_count);
                    } else {
                        self.closed_flows.insert(opened.id);
                    }
                    self.flow_count += 1;
                }
                "end".to_string()
            }
            "accDescr" if rest.starts_with('{') => source.to_string(),
            "style" | "class" | "classDef" | "linkStyle" | "click" => source.to_string(),
            _ => self.graph_statement(source, line)?,
        };
        self.statements.push(adapted);
        Ok(())
    }

    /// A flow or connector header is an ID, an optional bracket label, and metadata.
    fn container<'a>(&mut self, source: &'a str, line: usize) -> Result<(&'a str, bool)> {
        let blocks = metadata_blocks(source);
        let head = blocks
            .first()
            .map_or(source, |&(at, _)| &source[..at])
            .trim_end();
        let bracket = head.find('[');
        let id = bracket.map_or(head, |i| &head[..i]).trim();
        if id
            .chars()
            .any(|c| matches!(c, ']' | '{' | '}' | '(' | ')' | '|' | '&'))
            || bracket.is_some_and(|_| !head.ends_with(']') || id.is_empty())
        {
            return Err(syntax(
                line,
                "invalid Agentflow container or connector header",
            ));
        }
        if let Some(&(start, end)) = blocks.first() {
            if blocks.len() != 1 || !source[end..].trim().is_empty() || id.is_empty() {
                return Err(syntax(line, "invalid metadata after an Agentflow header"));
            }
            self.attach(id, &source[start + 2..end - 1], line);
        }
        Ok((head, bracket.is_some()))
    }

    fn graph_statement(&mut self, source: &str, line: usize) -> Result<String> {
        let mut adapted = String::with_capacity(source.len());
        let mut start = 0;
        for (at, end) in metadata_blocks(source) {
            let id = attached_id(&source[..at])
                .ok_or_else(|| syntax(line, "metadata needs an element ID"))?;
            let data = self.attach(id, &source[at + 2..end - 1], line);
            adapted.push_str(&source[start..at]);
            // Mermaid stores metadata on a connector or a closed flow without
            // counting a vertex: only the bare ID statement counts.
            if self.connectors.contains(id) || self.closed_flows.contains(id) {
                adapted.extend(
                    source[at..end]
                        .bytes()
                        .filter(|&b| b == b'\n')
                        .map(|_| '\n'),
                );
                start = end;
                continue;
            }
            adapted.push_str("@{");
            let mut separator = "";
            for key in ["label", "labelType", "curve", "animation"] {
                if let Some(value) = data.get(key).and_then(Value::as_str) {
                    if !self.connectors.contains(id) || key.starts_with("anim") || key == "curve" {
                        write!(adapted, "{separator}{key}: ").unwrap();
                        quote(&mut adapted, value);
                        separator = ", ";
                    }
                }
            }
            if let Some(animate) = data.get("animate").and_then(Value::as_bool) {
                write!(adapted, "{separator}animate: {animate}").unwrap();
            }
            adapted.push('}');
            // Keep transformed lines aligned for syntax diagnostics.
            adapted.extend(
                source[at..end]
                    .bytes()
                    .filter(|&b| b == b'\n')
                    .map(|_| '\n'),
            );
            start = end;
        }
        adapted.push_str(&source[start..]);
        Ok(adapted)
    }

    fn attach(&mut self, id: &str, body: &str, line: usize) -> Value {
        let mut value = parse_metadata(body);
        sanitize_metadata(&mut value);
        if let Value::Map(keys) = &value {
            if keys.contains_key("shape") {
                self.metadata_lines.insert(id.to_string(), line);
            }
            let stored = self
                .metadata
                .entry(id.to_string())
                .or_insert_with(|| Value::Map(BTreeMap::new()));
            if let Value::Map(map) = stored {
                map.extend(keys.clone());
            }
        }
        value
    }

    fn global_members(&self) -> Result<BTreeSet<String>> {
        if self.globals.is_empty() {
            return Ok(BTreeSet::new());
        }
        // Parse globals before other flows in a second ownership projection.
        // The main graph keeps declaration order, including its nodes and edges.
        let mut shadow = "flowchart\n".to_string();
        for (start, end, _) in &self.globals {
            for stmt in &self.statements[*start..=*end] {
                shadow.push_str(stmt);
                shadow.push('\n');
            }
        }
        let all = self.statements.join("\n");
        for (i, stmt) in all.lines().enumerate() {
            if i != 0 {
                shadow.push_str(stmt);
                shadow.push('\n');
            }
        }
        let graph = flowchart::parse_agentflow(&shadow, usize::MAX)?;
        let is_global_parent = |i: usize| graph.subgraphs[i].id.starts_with(&self.prefix);
        let is_global_member = |p: Option<usize>| p.is_some_and(is_global_parent);
        Ok(graph
            .nodes
            .iter()
            .filter(|n| is_global_member(n.subgraph))
            .map(|n| n.id.clone())
            .chain(
                graph
                    .subgraphs
                    .iter()
                    .filter(|s| !s.id.starts_with(&self.prefix) && is_global_member(s.parent))
                    .map(|s| s.id.clone()),
            )
            .collect())
    }
}

fn remove_global_containers(graph: &mut Flowchart, global: &BTreeSet<String>, prefix: &str) {
    let mut next = 0;
    let remap: Vec<_> = graph
        .subgraphs
        .iter()
        .map(|s| {
            if s.id.starts_with(prefix) {
                None
            } else {
                next += 1;
                Some(next - 1)
            }
        })
        .collect();
    if next == graph.subgraphs.len() {
        return;
    }
    let owner = |p: Option<usize>, id: &str| {
        if global.contains(id) {
            None
        } else {
            p.and_then(|i| remap[i])
        }
    };
    graph.subgraphs.retain(|s| !s.id.starts_with(prefix));
    for flow in &mut graph.subgraphs {
        flow.parent = owner(flow.parent, &flow.id);
    }
    for node in &mut graph.nodes {
        node.subgraph = owner(node.subgraph, &node.id);
    }
    for edge in &mut graph.edges {
        for end in [&mut edge.from, &mut edge.to] {
            if let flowchart::EdgeEnd::Subgraph(i) = *end {
                *end = flowchart::EdgeEnd::Subgraph(
                    remap[i].expect("synthetic globals are never edge endpoints"),
                );
            }
        }
    }
}

fn parse_metadata(body: &str) -> Value {
    let mut value = config::parse_shape_data(body);
    if !body.contains('\n') {
        return value;
    }
    // The common block parser handles nested mappings and block lists. Parse
    // YAML flow lists separately when they occur as values in a block map.
    let mut parents = Vec::new();
    for line in body.lines() {
        let text = line.trim_start();
        let depth = line.len() - text.len();
        let Some((key, raw)) = text.split_once(':') else {
            continue;
        };
        let key = key.trim().trim_matches(&['\'', '"'][..]);
        while parents.last().is_some_and(|(indent, _)| *indent >= depth) {
            parents.pop();
        }
        let raw = raw.trim();
        if raw.is_empty() {
            parents.push((depth, key));
        } else if raw.starts_with('[') {
            let item = config::parse_shape_data(&format!("item: {raw}"));
            let Some(Value::List(items)) = item.get("item") else {
                continue;
            };
            let owner = parents
                .iter()
                .try_fold(&mut value, |value, (_, key)| match value {
                    Value::Map(map) => map.get_mut(*key),
                    _ => None,
                });
            if let Some(Value::Map(map)) = owner {
                map.insert(key.to_string(), Value::List(items.clone()));
            }
        }
    }
    value
}

fn sanitize_metadata(value: &mut Value) {
    match value {
        Value::Map(map) => {
            for key in ["__proto__", "constructor", "prototype"] {
                map.remove(key);
            }
            for value in map.values_mut() {
                sanitize_metadata(value);
            }
        }
        Value::List(items) => {
            for value in items {
                sanitize_metadata(value);
            }
        }
        _ => {}
    }
}

fn quote(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn inline_shape(shape: NodeShape) -> Option<&'static str> {
    match shape {
        NodeShape::Rect | NodeShape::Rounded => None,
        NodeShape::Subroutine => Some("subroutine"),
        NodeShape::Diamond => Some("diamond"),
        NodeShape::LeanRight => Some("lean-right"),
        NodeShape::LeanLeft => Some("lean-left"),
        NodeShape::Hexagon => Some("hexagon"),
        NodeShape::TrapezoidTop => Some("inv_trapezoid"),
        NodeShape::TrapezoidBottom => Some("trapezoid"),
        NodeShape::DoubleCircle => Some("doublecircle"),
        NodeShape::Cylinder => Some("cylinder"),
        _ => Some(shape.name()),
    }
}

fn classify(shape: Option<&str>) -> (NodeKind, Option<bool>) {
    let kind = match shape.unwrap_or("") {
        "" | "task" | "rect" | "squareRect" | "roundedRect" | "round" | "collapsedGroup" => {
            NodeKind::Task
        }
        "tool" | "subroutine" | "subprocess" | "subproc" | "framed-rectangle" => NodeKind::Tool,
        "input" | "lean-right" | "lean_right" => NodeKind::Input,
        "decision" | "diamond" => NodeKind::Decision,
        "refdoc" | "lin-doc" | "lined-document" => NodeKind::Refdoc,
        "action" | "hexagon" | "hex" => NodeKind::Action,
        "connector" => NodeKind::Task,
        "doc"
        | "stadium"
        | "terminal"
        | "circle"
        | "trapezoid"
        | "inv_trapezoid"
        | "inv-trapezoid"
        | "doublecircle"
        | "double-circle"
        | "typeDeclaration"
        | "procs"
        | "lean_left"
        | "lean-left"
        | "in-out"
        | "cylinder"
        | "ellipse"
        | "odd"
        | "tag-rect"
        | "tagged-rectangle"
        | "delay"
        | "half-rounded-rectangle"
        | "lin-rect"
        | "lined-rectangle"
        | "win-pane"
        | "window-pane"
        | "curv-trap"
        | "curved-trapezoid" => return (NodeKind::Task, Some(true)),
        _ => return (NodeKind::Task, Some(false)),
    };
    (kind, None)
}

/// Tracks delimiters that protect statement separators and metadata markers.
#[derive(Default)]
struct Scan {
    brackets: Vec<char>,
    quote: Option<char>,
    escaped: bool,
    pipe: bool,
    in_metadata: bool,
}

impl Scan {
    fn is_top(&self) -> bool {
        self.quote.is_none() && self.brackets.is_empty() && !self.pipe
    }

    fn push(&mut self, c: char, after_at: bool) {
        if let Some(q) = self.quote {
            if self.escaped {
                self.escaped = false;
            } else if c == '\\' {
                self.escaped = true;
            } else if c == q {
                self.quote = None;
            }
            return;
        }
        if c == '"' || c == '\'' && self.in_metadata {
            self.quote = Some(c);
        } else if c == '|' && self.brackets.is_empty() {
            self.pipe = !self.pipe;
        } else if !self.pipe {
            if self.brackets.last() == Some(&c) {
                self.brackets.pop();
                if self.brackets.is_empty() {
                    self.in_metadata = false;
                }
            } else if let Some(close) = match c {
                '[' => Some(']'),
                '(' => Some(')'),
                '{' if after_at || !self.brackets.contains(&']') => Some('}'),
                _ => None,
            } {
                self.in_metadata |= after_at && c == '{' && self.brackets.is_empty();
                self.brackets.push(close);
            }
        }
    }
}

fn metadata_blocks(source: &str) -> Vec<(usize, usize)> {
    let mut scan = Scan::default();
    let mut opening = None;
    let mut blocks = Vec::new();
    for (i, c) in source.char_indices() {
        let after_at = source[..i].ends_with('@');
        if c == '{' && after_at && scan.is_top() {
            opening = Some(i - 1);
        }
        scan.push(c, after_at);
        if let Some(start) = opening {
            if scan.is_top() {
                blocks.push((start, i + 1));
                opening = None;
            }
        }
    }
    blocks
}

fn attached_id(prefix: &str) -> Option<&str> {
    let mut scan = Scan::default();
    let mut start = 0;
    let mut stop = None;
    let mut link_end = 0;
    for (i, c) in prefix.char_indices() {
        if i < link_end {
            continue;
        }
        if scan.is_top() {
            let rest = &prefix[i..];
            if rest.starts_with("--") || rest.starts_with("-.") || rest.starts_with("==") {
                let run = rest
                    .bytes()
                    .take_while(|b| matches!(b, b'-' | b'.' | b'='))
                    .count();
                let marker =
                    usize::from(matches!(rest.as_bytes().get(run), Some(b'>' | b'x' | b'o')));
                link_end = i + run + marker;
                start = link_end;
                stop = None;
                continue;
            }
            match c {
                c if c.is_whitespace() || matches!(c, '&' | '>') => {
                    start = i + c.len_utf8();
                    stop = None;
                }
                '[' | '{' | '(' => {
                    stop.get_or_insert(i);
                }
                _ => {}
            }
        }
        let before = scan.is_top();
        scan.push(c, prefix[..i].ends_with('@'));
        if c == '|' && !before && scan.is_top() {
            start = i + 1;
            stop = None;
        }
    }
    let id = prefix
        .get(start..stop.unwrap_or(prefix.len()))?
        .split(":::")
        .next()?
        .trim();
    (!id.is_empty()).then_some(id)
}
