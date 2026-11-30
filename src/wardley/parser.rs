use std::collections::HashMap;

use crate::config::DiagramConfig;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

use super::{
    Annotation, Flow, Force, ForceKind, Link, Node, NodeKind, Note, Pipeline, Position, Stage,
    Strategy, Trend, Wardley,
};

const KEYWORDS: &[&str] = &[
    "wardley-beta",
    "size",
    "evolution",
    "anchor",
    "component",
    "label",
    "inertia",
    "evolve",
    "pipeline",
    "annotations",
    "annotation",
    "note",
    "accelerator",
    "deaccelerator",
    "build",
    "buy",
    "outsource",
    "market",
];

/// Parses a Mermaid Wardley map.
pub fn parse(src: &str) -> Result<Wardley> {
    let parts = source::split(src);
    let config = DiagramConfig::from_source(
        parts.front_matter.as_deref(),
        &parts.directives,
        "wardley-beta",
    );
    let mut p = Parser {
        input: Prepared::new(src),
        pos: 0,
    };
    p.newlines();
    if !p.take("wardley-beta") {
        return Err(p.error("expected a wardley-beta diagram header"));
    }
    let mut map = Wardley {
        title: config.title.clone(),
        acc_title: None,
        acc_descr: None,
        config,
        size: None,
        stages: Vec::new(),
        nodes: Vec::new(),
        links: Vec::new(),
        trends: Vec::new(),
        pipelines: Vec::new(),
        notes: Vec::new(),
        annotations_box: None,
        annotations: Vec::new(),
        forces: Vec::new(),
    };
    let mut components = Vec::new();
    let mut pipelines = Vec::new();
    let mut trends = Vec::new();
    p.newlines();
    while p.current().is_some() {
        let at = p.pos;
        match p.keyword() {
            Some("anchor") => map.nodes.push(p.node(NodeKind::Anchor)?),
            Some("component") => components.push(p.node(NodeKind::Component)?),
            Some("size") => {
                p.expect("[")?;
                let w = p.integer()?;
                p.expect(",")?;
                let h = p.integer()?;
                p.expect("]")?;
                map.size = Some((w, h));
            }
            Some("evolution") => map.stages = p.stages()?,
            Some("pipeline") => pipelines.push((at, p.pipeline()?)),
            Some("evolve") => {
                let name = p.name()?;
                let number_at = p.pos;
                trends.push((name, number_at, p.decimal()?));
            }
            Some("note") => {
                let text = p.quoted()?;
                let position = p.coordinates(false)?;
                map.notes.push(Note { text, position });
            }
            Some("annotations") => {
                let value = p.raw_coordinates(true)?;
                if map.annotations_box.is_none() {
                    map.annotations_box = Some(p.normalize_pair(value)?);
                }
            }
            Some("annotation") => {
                let number = p.integer()?;
                p.expect(",")?;
                let position = p.coordinates(true)?;
                let text = p.quoted()?;
                map.annotations.push(Annotation {
                    number,
                    text,
                    position,
                });
            }
            Some(kind @ ("accelerator" | "deaccelerator")) => {
                let name = p.name()?;
                let position = p.coordinates(false)?;
                let kind = if kind == "accelerator" {
                    ForceKind::Accelerator
                } else {
                    ForceKind::Deaccelerator
                };
                map.forces.push(Force {
                    name,
                    position,
                    kind,
                });
            }
            Some(_) => return Err(p.error_at(at, "unexpected Wardley keyword")),
            None if p.metadata("title") => {
                let title = p.metadata_line();
                map.title = (!title.is_empty())
                    .then(|| safe_metadata(&title))
                    .or_else(|| map.config.title.clone());
            }
            None if p.metadata("accTitle") => {
                p.expect(":")?;
                map.acc_title = Some(safe_metadata(&p.metadata_line()));
            }
            None if p.metadata("accDescr") => {
                map.acc_descr = Some(safe_metadata(&p.description()?));
            }
            None => map.links.push(p.link()?),
        }
        p.eol()?;
        p.newlines();
    }
    build(&p, &mut map, components, pipelines, trends)?;
    Ok(map)
}

fn build(
    parser: &Parser,
    map: &mut Wardley,
    components: Vec<Node>,
    pipelines: Vec<(usize, (String, Vec<Node>))>,
    trends: Vec<(String, usize, f64)>,
) -> Result<()> {
    let mut by_id = HashMap::new();
    let anchors = std::mem::take(&mut map.nodes);
    for node in anchors.into_iter().chain(components) {
        add_node(&mut map.nodes, &mut by_id, node);
    }
    let mut pipeline_indices = HashMap::new();
    for (at, (parent, children)) in pipelines {
        let Some(&i) = by_id.get(&parent) else {
            return Err(parser.error_at(at, format!("pipeline {parent:?} needs an existing node")));
        };
        map.nodes[i].pipeline_parent = true;
        let visibility = map.nodes[i].position.visibility;
        let components = children
            .into_iter()
            .map(|mut child| {
                child.id = format!("{parent}_{}", child.label);
                child.position.visibility = visibility;
                let id = child.id.clone();
                add_node(&mut map.nodes, &mut by_id, child);
                id
            })
            .collect();
        let slot = pipeline_indices
            .entry(parent.clone())
            .or_insert(map.pipelines.len());
        let pipeline = Pipeline { parent, components };
        if *slot == map.pipelines.len() {
            map.pipelines.push(pipeline);
        } else {
            map.pipelines[*slot] = pipeline;
        }
    }
    let mut labels = HashMap::new();
    for node in &map.nodes {
        labels
            .entry(node.label.as_str())
            .or_insert(node.id.as_str());
    }
    for link in &mut map.links {
        for name in [&mut link.source, &mut link.target] {
            if !by_id.contains_key(name.as_str()) {
                if let Some(id) = labels.get(name.as_str()) {
                    *name = (*id).to_owned();
                }
            }
        }
    }
    let mut trend_indices = HashMap::new();
    for (node, at, target) in trends {
        if let Some(&i) = by_id.get(&node) {
            let target = Position {
                evolution: parser.percent(target, at)?,
                visibility: map.nodes[i].position.visibility,
            };
            let slot = trend_indices
                .entry(node.clone())
                .or_insert(map.trends.len());
            let trend = Trend { node, target };
            if *slot == map.trends.len() {
                map.trends.push(trend);
            } else {
                map.trends[*slot] = trend;
            }
        }
    }
    Ok(())
}

fn add_node(nodes: &mut Vec<Node>, indices: &mut HashMap<String, usize>, mut node: Node) {
    let &mut slot = indices.entry(node.id.clone()).or_insert(nodes.len());
    if slot == nodes.len() {
        nodes.push(node);
    } else {
        node.label_offset = node.label_offset.or(nodes[slot].label_offset);
        nodes[slot] = node;
    }
}

struct Parser {
    input: Prepared,
    pos: usize,
}

impl Parser {
    fn current(&self) -> Option<char> {
        self.input.text.get(self.pos).copied()
    }

    fn remaining(&self) -> &[char] {
        &self.input.text[self.pos..]
    }

    fn error_at(&self, at: usize, message: impl Into<String>) -> Error {
        let (line, column) = self.input.line_col(at);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn error(&self, message: &str) -> Error {
        self.error_at(self.pos, message)
    }

    fn at(&self, token: &str) -> bool {
        let mut rest = self.remaining().iter().copied();
        token.chars().all(|c| rest.next() == Some(c))
    }

    fn take(&mut self, token: &str) -> bool {
        if !self.at(token) {
            return false;
        }
        self.pos += token.len();
        true
    }

    fn space(&mut self) {
        while matches!(self.current(), Some(' ' | '\t')) {
            self.pos += 1;
        }
    }

    fn layout(&mut self) {
        self.space();
        if self.at("%%") {
            self.line_rest();
        }
    }

    fn newlines(&mut self) {
        self.layout();
        while self.take("\n") {
            self.layout();
        }
    }

    fn eol(&mut self) -> Result<()> {
        self.layout();
        if self.take("\n") || self.current().is_none() {
            Ok(())
        } else {
            Err(self.error("expected end of line"))
        }
    }

    fn symbol(&mut self, token: &str) -> bool {
        self.space();
        self.take(token)
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        if self.symbol(token) {
            Ok(())
        } else {
            Err(self.error_at(self.pos, format!("expected {token:?}")))
        }
    }

    fn keyword(&mut self) -> Option<&'static str> {
        self.space();
        KEYWORDS.iter().copied().find(|word| self.take(word))
    }

    fn metadata(&mut self, word: &str) -> bool {
        let next = self.remaining().get(word.len()).copied();
        if word == "title" && !matches!(next, None | Some(' ' | '\t' | '\n' | '%')) {
            return false;
        }
        self.take(word)
    }

    fn line_rest(&mut self) -> String {
        let start = self.pos;
        while !matches!(self.current(), None | Some('\n')) {
            self.pos += 1;
        }
        self.input.text[start..self.pos].iter().collect()
    }

    fn metadata_line(&mut self) -> String {
        let line = self.line_rest();
        let text = line.split("%%").next().unwrap_or("");
        compact_space(text)
    }

    fn description(&mut self) -> Result<String> {
        if self.symbol(":") {
            return Ok(self.metadata_line());
        }
        self.newlines();
        self.expect("{")?;
        let mut parts = Vec::new();
        let mut line = String::new();
        while let Some(c) = self.current() {
            self.pos += 1;
            if matches!(c, '\n' | '}') {
                let text = compact_space(&line);
                if !text.is_empty() {
                    parts.push(text);
                }
                line.clear();
                if c == '}' {
                    return Ok(parts.join("\n"));
                }
            } else {
                line.push(c);
            }
        }
        Err(self.error("unterminated accessibility description"))
    }

    fn quoted(&mut self) -> Result<String> {
        self.space();
        let start = self.pos;
        let Some(quote @ ('"' | '\'')) = self.current() else {
            return Err(self.error("expected quoted text"));
        };
        self.pos += 1;
        let mut text = String::new();
        while let Some(c) = self.current() {
            self.pos += 1;
            if c == quote {
                return Ok(text);
            }
            if c == '\\' {
                let Some(escaped) = self.current().filter(|&c| c != '\n') else {
                    break;
                };
                self.pos += 1;
                text.push(match escaped {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'v' => '\u{b}',
                    _ => escaped,
                });
            } else {
                text.push(c);
            }
        }
        Err(self.error_at(start, "unterminated quoted text"))
    }

    fn name(&mut self) -> Result<String> {
        self.space();
        let start = self.pos;
        if matches!(self.current(), Some('"' | '\'')) {
            return self.quoted();
        }
        if self.keyword().is_some()
            || self.at("accTitle")
            || self.at("accDescr")
            || self.at("title ")
            || self.at("title\t")
        {
            return Err(self.error_at(start, "expected an identifier"));
        }
        match self.current() {
            Some(c) if c.is_ascii_alphabetic() => {
                self.pos += 1;
                loop {
                    while self
                        .current()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || "_()&".contains(c))
                        || self.current() == Some('-') && !self.at("->")
                    {
                        self.pos += 1;
                    }
                    let before_space = self.pos;
                    self.space();
                    if self.pos == before_space
                        || !self
                            .current()
                            .is_some_and(|c| c.is_ascii_alphabetic() || c == '(')
                    {
                        self.pos = before_space;
                        break;
                    }
                    self.pos += 1;
                }
            }
            Some('_') => {
                while self
                    .current()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    && !self.at("->")
                {
                    self.pos += 1;
                }
                while self.input.text.get(self.pos - 1) == Some(&'-') {
                    self.pos -= 1;
                }
            }
            _ => return Err(self.error("expected an identifier")),
        }
        Ok(self.input.text[start..self.pos].iter().collect())
    }

    fn integer(&mut self) -> Result<f64> {
        self.space();
        let start = self.pos;
        if !self.take("0") {
            self.digits();
        }
        if self.pos == start || self.current() == Some('.') {
            return Err(self.error_at(start, "expected an integer"));
        }
        self.number(start)
    }

    fn digits(&mut self) {
        while self.current().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
    }

    fn decimal(&mut self) -> Result<f64> {
        self.space();
        let start = self.pos;
        self.digits();
        if self.pos == start || !self.take(".") {
            return Err(self.error_at(start, "expected a decimal number"));
        }
        let digits = self.pos;
        self.digits();
        if self.pos == digits {
            return Err(self.error_at(start, "expected digits after the decimal point"));
        }
        self.number(start)
    }

    fn number(&self, start: usize) -> Result<f64> {
        self.input.text[start..self.pos]
            .iter()
            .collect::<String>()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| self.error_at(start, "number is out of range"))
    }

    fn percent(&self, number: f64, at: usize) -> Result<f64> {
        if number > 100.0 {
            Err(self.error_at(at, "coordinate must be between 0 and 100"))
        } else {
            Ok(if number <= 1.0 {
                number * 100.0
            } else {
                number
            })
        }
    }

    fn raw_coordinates(&mut self, integer: bool) -> Result<((f64, usize), (f64, usize))> {
        self.expect("[")?;
        let y = self.coordinate(integer)?;
        self.expect(",")?;
        let x = self.coordinate(integer)?;
        self.expect("]")?;
        Ok((y, x))
    }

    fn coordinate(&mut self, integer: bool) -> Result<(f64, usize)> {
        self.space();
        let at = self.pos;
        let integer_only = self.remaining().iter().find(|c| !c.is_ascii_digit()) != Some(&'.');
        let number = if integer && integer_only {
            self.integer()?
        } else {
            self.decimal()?
        };
        Ok((number, at))
    }

    fn normalize_pair(
        &self,
        ((y, y_at), (x, x_at)): ((f64, usize), (f64, usize)),
    ) -> Result<Position> {
        Ok(Position {
            evolution: self.percent(x, x_at)?,
            visibility: self.percent(y, y_at)?,
        })
    }

    fn coordinates(&mut self, integer: bool) -> Result<Position> {
        let pair = self.raw_coordinates(integer)?;
        self.normalize_pair(pair)
    }

    fn label_offset(&mut self) -> Result<Option<(f64, f64)>> {
        if !self.symbol("label") {
            return Ok(None);
        }
        self.expect("[")?;
        let nx = self.symbol("-");
        let x = self.integer()?;
        self.expect(",")?;
        let ny = self.symbol("-");
        let y = self.integer()?;
        self.expect("]")?;
        Ok(Some((if nx { -x } else { x }, if ny { -y } else { y })))
    }

    fn node(&mut self, kind: NodeKind) -> Result<Node> {
        let label = self.name()?;
        let position = if kind == NodeKind::PipelineComponent {
            self.expect("[")?;
            let (number, at) = self.coordinate(false)?;
            self.expect("]")?;
            Position {
                evolution: self.percent(number, at)?,
                visibility: 0.0,
            }
        } else {
            self.coordinates(false)?
        };
        let label_offset = if kind == NodeKind::Anchor {
            None
        } else {
            self.label_offset()?
        };
        let mut strategy = None;
        let mut inertia = false;
        if kind == NodeKind::Component {
            if self.symbol("(") {
                match self.keyword() {
                    Some("inertia") => inertia = true,
                    Some("build") => strategy = Some(Strategy::Build),
                    Some("buy") => strategy = Some(Strategy::Buy),
                    Some("outsource") => strategy = Some(Strategy::Outsource),
                    Some("market") => strategy = Some(Strategy::Market),
                    _ => return Err(self.error("expected a sourcing strategy or inertia")),
                }
                self.expect(")")?;
            }
            if !inertia {
                if strategy.is_some() && self.symbol("(") {
                    self.expect("inertia")?;
                    self.expect(")")?;
                    inertia = true;
                } else {
                    inertia = self.symbol("inertia");
                }
            }
        }
        Ok(Node {
            id: label.clone(),
            label,
            position,
            kind,
            label_offset,
            strategy,
            inertia,
            pipeline_parent: false,
        })
    }

    fn stages(&mut self) -> Result<Vec<Stage>> {
        let mut stages = vec![self.stage()?];
        while self.symbol("->") {
            stages.push(self.stage()?);
        }
        if stages.len() < 2 {
            return Err(self.error("expected two or more evolution stages"));
        }
        Ok(stages)
    }

    fn stage(&mut self) -> Result<Stage> {
        let mut name = self.name()?;
        let boundary = if self.symbol("@") {
            Some(self.decimal()?)
        } else {
            None
        };
        if self.symbol("/") {
            name = format!("{} / {}", name.trim(), self.name()?.trim());
        }
        Ok(Stage {
            name: name.trim().to_owned(),
            boundary,
        })
    }

    fn pipeline(&mut self) -> Result<(String, Vec<Node>)> {
        let parent = self.name()?;
        self.expect("{")?;
        self.layout();
        self.expect("\n")?;
        self.newlines();
        let mut children = Vec::new();
        while self.symbol("component") {
            children.push(self.node(NodeKind::PipelineComponent)?);
            self.eol()?;
            self.newlines();
        }
        if children.is_empty() {
            return Err(self.error("expected at least one pipeline component"));
        }
        self.expect("}")?;
        Ok((parent, children))
    }

    fn port(&mut self) -> Option<Flow> {
        [
            ("+<>", Flow::Bidirectional),
            ("+<", Flow::Backward),
            ("+>", Flow::Forward),
        ]
        .into_iter()
        .find_map(|(token, flow)| self.symbol(token).then_some(flow))
    }

    fn link(&mut self) -> Result<Link> {
        let source = self.name()?;
        let from_port = self.port();
        let mut flow = None;
        let mut label = None;
        let dashed = if self.symbol("-.->") {
            true
        } else {
            if !self.symbol("-->") && !self.symbol("->") && !self.symbol(">") && self.symbol("+") {
                self.expect("'")?;
                let start = self.pos;
                while !matches!(self.current(), None | Some('\'')) {
                    self.pos += 1;
                }
                let text: String = self.input.text[start..self.pos].iter().collect();
                self.expect("'")?;
                let direction = ["<>", "<", ">"]
                    .into_iter()
                    .find(|token| self.take(token))
                    .ok_or_else(|| self.error("expected a flow direction"))?;
                flow = Some(if text.contains("<>") || direction == "<>" {
                    Flow::Bidirectional
                } else if text.contains('<') || direction == "<" {
                    Flow::Backward
                } else {
                    Flow::Forward
                });
                label = Some(text);
            }
            false
        };
        let target = self.name()?;
        flow = from_port.or_else(|| self.port()).or(flow);
        // A source port wins, but the target port is still consumed.
        if from_port.is_some() {
            self.port();
        }
        if self.symbol(";") {
            let at = self.pos;
            let text = self.line_rest();
            if text.is_empty() {
                return Err(self.error_at(at, "expected a link label"));
            }
            if label.is_none() {
                label = Some(text.trim().to_owned());
            }
        }
        Ok(Link {
            source,
            target,
            dashed,
            flow,
            label,
        })
    }
}

fn compact_space(text: &str) -> String {
    text.trim()
        .split([' ', '\t'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn safe_metadata(text: &str) -> String {
    if text.contains('<') {
        crate::purify::sanitize(text)
    } else {
        text.replace('&', "&amp;")
    }
}
