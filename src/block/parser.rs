use super::{Block, Direction, Edge, Node, Shape};
use crate::config::DiagramConfig;
use crate::source;
use crate::{Error, ErrorKind, Result};
use std::collections::BTreeMap;

/// Parses block grids, shape definitions, spans, nested blocks and connections.
pub fn parse(src: &str) -> Result<Block> {
    let split = source::split(src);
    let mut lines = split.lines.iter();
    let first = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let header_end = first
        .text
        .find(|ch: char| ch.is_whitespace() || ch == '%')
        .unwrap_or(first.text.len());
    if !matches!(&first.text[..header_end], "block" | "block-beta") {
        return Err(error(
            first.number,
            first.offset + 1,
            "expected `block` or `block-beta`",
        ));
    }
    let config =
        DiagramConfig::from_source(split.front_matter.as_deref(), &split.directives, "block");
    let mut diagram = Block {
        columns: None,
        nodes: Vec::new(),
        edges: Vec::new(),
        classes: BTreeMap::new(),
        config,
    };
    let mut stack = Vec::<usize>::new();
    let mut ids = BTreeMap::<String, usize>::new();
    let mut applied = Vec::new();
    let mut buffer = String::new();
    let mut positions = Vec::new();
    for (line, text) in std::iter::once((first, &first.text[header_end..]))
        .chain(lines.map(|line| (line, line.text)))
    {
        let offset = line.offset + line.text[..line.text.len() - text.len()].chars().count();
        positions.push((buffer.len(), line.number, offset));
        buffer.push_str(text);
        buffer.push('\n');
    }
    let mut cursor = Cursor {
        input: &buffer,
        offset: 0,
        positions: &positions,
    };
    while !cursor.done() {
        if cursor.keyword("end") {
            if stack.pop().is_none() {
                return Err(cursor.error("unexpected block end"));
            }
            continue;
        }
        if cursor.keyword("columns") {
            let mut count = None;
            if !cursor.keyword("auto") {
                count =
                    Some(cursor.positive().ok_or_else(|| {
                        cursor.error("expected a positive column count or `auto`")
                    })?);
            }
            if let Some(&index) = stack.last() {
                diagram.nodes[index].columns = count;
            } else {
                diagram.columns = count;
            }
            continue;
        }
        if cursor.keyword("classDef") {
            let ids = cursor.line_part();
            let (name, style) = ids
                .split_once(char::is_whitespace)
                .ok_or_else(|| cursor.error("expected class name and styles"))?;
            diagram
                .classes
                .entry(name.to_owned())
                .or_default()
                .extend(parse_styles(style));
            continue;
        }
        if cursor.keyword("class") {
            let (ids, class) = field_targets(cursor.line_part())
                .ok_or_else(|| cursor.error("expected block ids and a class"))?;
            applied.push((ids, Some(class.to_owned()), BTreeMap::new()));
            continue;
        }
        if cursor.keyword("style") {
            let (ids, style) = field_targets(cursor.line_part())
                .ok_or_else(|| cursor.error("expected block ids and styles"))?;
            applied.push((ids, None, parse_styles(style)));
            continue;
        }
        let parent = stack.last().copied();
        if cursor.take("block:") {
            let node = cursor.node(parent, true)?;
            let index = insert(&mut diagram, &mut ids, node, true);
            stack.push(index);
            continue;
        }
        if cursor.keyword("block") || cursor.keyword("block-beta") {
            let span = cursor.span()?;
            let index = diagram.nodes.len();
            diagram.nodes.push(Node {
                id: format!("block-{index}"),
                label: String::new(),
                shape: Shape::Composite,
                parent,
                span,
                columns: None,
                directions: Vec::new(),
                classes: Vec::new(),
                style: BTreeMap::new(),
            });
            stack.push(index);
            continue;
        }
        if cursor.keyword("space") {
            let span = cursor.span()?;
            diagram.nodes.push(Node {
                id: String::new(),
                label: String::new(),
                shape: Shape::Space,
                parent,
                span,
                columns: None,
                directions: Vec::new(),
                classes: Vec::new(),
                style: BTreeMap::new(),
            });
            continue;
        }
        let node = cursor.node(parent, false)?;
        let mut from = node.id.clone();
        insert(&mut diagram, &mut ids, node, false);
        while let Some(operator) = cursor.operator() {
            let mut label = None;
            let mut operator = operator.to_owned();
            cursor.whitespace();
            if cursor.input.starts_with('"') {
                label = Some(crate::purify::sanitize(&cursor.quote()?));
                cursor.whitespace();
                operator = cursor
                    .operator()
                    .ok_or_else(|| cursor.error("expected link tail after label"))?
                    .to_owned();
            }
            let to = cursor.node(parent, false)?;
            diagram.edges.push(Edge {
                from,
                to: to.id.clone(),
                label,
                operator,
            });
            from = to.id.clone();
            insert(&mut diagram, &mut ids, to, false);
        }
    }
    if !stack.is_empty() {
        return Err(cursor.error("unclosed `block`"));
    }
    if diagram.nodes.is_empty() {
        return Err(cursor.error("expected at least one block"));
    }
    for (targets, class, style) in applied {
        for target in targets {
            if let Some(&index) = ids.get(&target) {
                if let Some(class) = &class {
                    diagram.nodes[index].classes.push(class.clone());
                }
                diagram.nodes[index].style.extend(style.clone());
            }
        }
    }
    Ok(diagram)
}

fn insert(
    diagram: &mut Block,
    ids: &mut BTreeMap<String, usize>,
    node: Node,
    composite: bool,
) -> usize {
    if let Some(&index) = ids.get(&node.id) {
        let previous = &mut diagram.nodes[index];
        if composite || node.shape != Shape::Rect || node.label != node.id {
            previous.shape = node.shape;
            previous.label = node.label;
            previous.directions = node.directions;
        }
        return index;
    }
    let index = diagram.nodes.len();
    ids.insert(node.id.clone(), index);
    diagram.nodes.push(node);
    index
}

fn field_targets(text: &str) -> Option<(Vec<String>, &str)> {
    let mut last = 0;
    let mut targets = Vec::new();
    loop {
        let rest = text.get(last..)?.trim_start();
        let end = rest
            .find(|c: char| c.is_whitespace() || c == ',')
            .unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        targets.push(rest[..end].to_owned());
        let tail = rest[end..].trim_start();
        if let Some(after) = tail.strip_prefix(',') {
            last = text.len() - after.len();
        } else {
            return (!tail.is_empty()).then_some((targets, tail));
        }
    }
}

fn parse_styles(input: &str) -> BTreeMap<String, String> {
    let mut items = BTreeMap::new();
    let mut part = String::new();
    let mut depth = 0usize;
    let mut escaped = false;
    for ch in input.chars().chain(std::iter::once(';')) {
        if escaped {
            part.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '(' => {
                depth += 1;
                part.push(ch);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                part.push(ch);
            }
            ',' | ';' if depth == 0 => {
                if let Some((key, value)) = part.split_once(':') {
                    items.insert(key.trim().to_owned(), value.trim().to_owned());
                }
                part.clear();
            }
            _ => part.push(ch),
        }
    }
    items
}

struct Cursor<'a> {
    input: &'a str,
    offset: usize,
    positions: &'a [(usize, usize, usize)],
}

impl<'a> Cursor<'a> {
    fn advance(&mut self, count: usize) -> &'a str {
        let part = &self.input[..count];
        self.input = &self.input[count..];
        self.offset += count;
        part
    }
    fn whitespace(&mut self) {
        let chars = self.input.len() - self.input.trim_start().len();
        self.advance(chars);
    }
    fn done(&mut self) -> bool {
        loop {
            self.whitespace();
            if !self.input.starts_with("%%") {
                return self.input.is_empty();
            }
            self.line_part();
        }
    }
    fn line_part(&mut self) -> &'a str {
        let len = self.input.find('\n').unwrap_or(self.input.len());
        self.advance(len).trim()
    }
    fn take(&mut self, needle: &str) -> bool {
        if self.input.starts_with(needle) {
            self.advance(needle.len());
            true
        } else {
            false
        }
    }
    fn keyword(&mut self, word: &str) -> bool {
        let rest = self.input.strip_prefix(word);
        if rest.is_some_and(|tail| {
            tail.is_empty() || tail.starts_with(char::is_whitespace) || tail.starts_with(':')
        }) {
            self.advance(word.len());
            true
        } else {
            false
        }
    }
    fn span(&mut self) -> Result<usize> {
        if self.take(":") {
            self.positive()
                .ok_or_else(|| self.error("expected a positive block span"))
        } else {
            Ok(1)
        }
    }
    fn positive(&mut self) -> Option<usize> {
        self.whitespace();
        let len = self.input.bytes().take_while(u8::is_ascii_digit).count();
        self.advance(len).parse().ok().filter(|&n| n > 0)
    }
    fn quote(&mut self) -> Result<String> {
        let Some(body) = self.input.strip_prefix('"') else {
            return Err(self.error("expected a quoted label"));
        };
        let len = body
            .find('"')
            .ok_or_else(|| self.error("unclosed quoted label"))?;
        let text = &self.advance(len + 2)[1..len + 1];
        Ok(text
            .strip_prefix('`')
            .and_then(|s| s.strip_suffix('`'))
            .unwrap_or(text)
            .to_owned())
    }
    fn node(&mut self, parent: Option<usize>, composite: bool) -> Result<Node> {
        self.whitespace();
        let len = self
            .input
            .char_indices()
            .find_map(|(i, ch)| (ch.is_whitespace() || "([{<>=):-~\"%;".contains(ch)).then_some(i))
            .unwrap_or(self.input.len());
        if len == 0 {
            return Err(self.error("expected a block id"));
        }
        let id = self.advance(len).to_owned();
        let mut directions = Vec::new();
        let label;
        let shape;
        if self.take("<[") {
            label = self.quote()?;
            if !self.take("]>") {
                return Err(self.error("unclosed arrow block label"));
            }
            self.whitespace();
            if !self.take("(") {
                return Err(self.error("expected arrow block directions"));
            }
            let end = self
                .input
                .find(')')
                .ok_or_else(|| self.error("unclosed arrow directions"))?;
            let opts = self.advance(end + 1);
            for name in opts[..end]
                .split(|ch: char| ch == ',' || ch.is_whitespace())
                .filter(|name| !name.is_empty())
            {
                match name {
                    "left" => directions.push(Direction::Left),
                    "right" => directions.push(Direction::Right),
                    "up" => directions.push(Direction::Up),
                    "down" => directions.push(Direction::Down),
                    "x" => directions.extend([Direction::Left, Direction::Right]),
                    "y" => directions.extend([Direction::Up, Direction::Down]),
                    _ => return Err(self.error("unknown arrow block direction")),
                }
            }
            if directions.is_empty() {
                return Err(self.error("expected an arrow direction"));
            }
            shape = Shape::Arrow;
        } else if let Some((open, _, _)) = SHAPES
            .iter()
            .find(|(open, _, _)| self.input.starts_with(open))
        {
            self.advance(open.len());
            self.whitespace();
            label = self.quote()?;
            self.whitespace();
            let close = [
                ")))", "}}", "))", "])", "]]", "(-", "-)", "((", "\\]", "/]", ")]", "]>", "}", "(",
                ")", "]",
            ]
            .into_iter()
            .find(|close| self.input.starts_with(close))
            .ok_or_else(|| self.error("unclosed block shape"))?;
            self.advance(close.len());
            shape = SHAPES
                .iter()
                .find(|(start, end, _)| start == open && *end == close)
                .map_or(Shape::Rect, |(_, _, kind)| *kind);
        } else {
            shape = Shape::Rect;
            label = if composite { String::new() } else { id.clone() };
        }
        let span = self.span()?;
        Ok(Node {
            id,
            label: crate::purify::sanitize(&label),
            shape: if composite { Shape::Composite } else { shape },
            parent,
            span,
            columns: None,
            directions,
            classes: Vec::new(),
            style: BTreeMap::new(),
        })
    }
    fn operator(&mut self) -> Option<&'a str> {
        self.whitespace();
        let mut end = 0;
        let mut count = 0;
        for (i, c) in self.input.char_indices() {
            if "-~=<>.xo".contains(c) {
                end = i + c.len_utf8();
                if matches!(c, '-' | '=' | '~' | '.') {
                    count += 1;
                }
            } else {
                break;
            }
            if count >= 2 && matches!(c, '>' | 'o' | 'x') {
                break;
            }
        }
        (count >= 2).then(|| self.advance(end))
    }
    fn error(&self, message: &str) -> Error {
        let line = self
            .positions
            .partition_point(|&(offset, _, _)| offset <= self.offset)
            .saturating_sub(1);
        let (start, number, offset) = self.positions[line];
        error(number, offset + self.offset - start + 1, message)
    }
}

const SHAPES: [(&str, &str, Shape); 16] = [
    ("(((", ")))", Shape::DoubleCircle),
    ("((", "))", Shape::Circle),
    ("([", "])", Shape::Stadium),
    ("[[", "]]", Shape::Subroutine),
    ("[(", ")]", Shape::Cylinder),
    ("{{", "}}", Shape::Hexagon),
    ("[/", "/]", Shape::LeanRight),
    ("[/", "\\]", Shape::Trapezoid),
    ("[\\", "\\]", Shape::LeanLeft),
    ("[\\", "/]", Shape::InvertedTrapezoid),
    ("[", "]", Shape::Rect),
    ("(", ")", Shape::Round),
    ("{", "}", Shape::Diamond),
    (">", "]", Shape::Flag),
    ("(-", "-)", Shape::Round),
    (")", "(", Shape::Round),
];

fn error(line: usize, column: usize, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line, column, message)
}
