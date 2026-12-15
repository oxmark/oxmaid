use std::collections::{HashMap, HashSet};

use super::{
    Alignment, AlignmentDirection, Architecture, Direction, Edge, Group, Icon, Junction, Port,
    Service,
};
use crate::config::DiagramConfig;
use crate::purify::sanitize;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

/// Parses an Architecture diagram and validates group and node references.
pub fn parse(src: &str) -> Result<Architecture> {
    let split = source::split(src);
    let config = DiagramConfig::from_source(
        split.front_matter.as_deref(),
        &split.directives,
        "architecture",
    );
    let prepared = Prepared::new(src);
    let mut parser = Parser {
        src: &prepared,
        pos: 0,
    };
    parser.space();
    if !parser.take_keyword("architecture-beta") {
        return Err(parser.error("expected `architecture-beta` header"));
    }
    let mut diagram = Architecture {
        title: config.title.as_deref().map(sanitize),
        config,
        ..Architecture::default()
    };
    let (mut groups, mut services, mut junctions, mut edges, mut alignments) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    loop {
        parser.space();
        parser.comment();
        if parser.peek() == Some('\n') {
            parser.pos += 1;
            continue;
        }
        if parser.peek().is_none() {
            break;
        }
        let at = parser.pos;
        if parser.take_keyword("group") {
            let id = parser.id()?;
            let icon = parser.icon()?;
            let title = parser.title()?;
            let parent = parser.parent()?;
            groups.push(at);
            diagram.groups.push(Group {
                id,
                icon,
                title,
                parent,
            });
        } else if parser.take_keyword("service") {
            let id = parser.id()?;
            parser.space();
            let icon = match parser.peek() {
                Some('"' | '\'') => Some(Icon::Text(parser.quoted()?)),
                _ => parser.icon()?.map(Icon::Named),
            };
            let title = parser.title()?;
            let parent = parser.parent()?;
            services.push(at);
            diagram.services.push(Service {
                id,
                icon,
                title,
                parent,
            });
        } else if parser.take_keyword("junction") {
            let id = parser.id()?;
            let parent = parser.parent()?;
            junctions.push(at);
            diagram.junctions.push(Junction { id, parent });
        } else if parser.take_keyword("align") {
            parser.space();
            let direction = if parser.take_keyword("row") {
                AlignmentDirection::Row
            } else if parser.take_keyword("column") {
                AlignmentDirection::Column
            } else {
                return Err(parser.error("expected `row` or `column` after `align`"));
            };
            let mut members = Vec::new();
            loop {
                parser.space();
                if parser.peek() == Some('\n') || parser.peek().is_none() || parser.at("%%") {
                    break;
                }
                members.push(parser.id()?);
            }
            if members.len() < 2 {
                return Err(parser.error("alignment needs at least two members"));
            }
            alignments.push(at);
            diagram.alignments.push(Alignment { direction, members });
        } else if parser.take_keyword("accTitle") {
            parser.expect(":", "expected `:` after `accTitle`")?;
            diagram.acc_title = metadata(parser.line_text());
        } else if parser.take_keyword("accDescr") {
            parser.space();
            if parser.take(":") {
                diagram.acc_descr = metadata(parser.line_text());
            } else {
                parser.skip(char::is_whitespace);
                parser.expect("{", "expected `:` or `{` after `accDescr`")?;
                let start = parser.pos;
                parser.skip(|c| c != '}');
                let body = parser.string(start);
                parser.expect("}", "unclosed accessibility description")?;
                let lines = body
                    .lines()
                    .map(normalize)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                diagram.acc_descr = metadata(lines.join("\n"));
            }
        } else if parser.take_keyword("title") {
            let title = metadata(parser.line_text());
            if title.is_some() {
                diagram.title = title;
            }
        } else {
            edges.push(at);
            diagram.edges.push(parser.edge()?);
        }
        parser.end_of_line()?;
    }
    let mut order: Vec<(usize, String)> = services
        .iter()
        .zip(&diagram.services)
        .map(|(&at, s)| (at, s.id.clone()))
        .chain(
            junctions
                .iter()
                .zip(&diagram.junctions)
                .map(|(&at, j)| (at, j.id.clone())),
        )
        .collect();
    order.sort_by_key(|(at, _)| *at);
    diagram.node_order = order.into_iter().map(|(_, id)| id).collect();
    let mut registered = HashMap::new();
    for (group, at) in diagram.groups.iter().zip(groups) {
        register(&mut registered, &group.id, group.parent.as_deref(), true)
            .map_err(|msg| parser.error_at(at, msg))?;
    }
    for (service, at) in diagram.services.iter().zip(services) {
        register(
            &mut registered,
            &service.id,
            service.parent.as_deref(),
            false,
        )
        .map_err(|msg| parser.error_at(at, msg))?;
    }
    for (junction, at) in diagram.junctions.iter().zip(junctions) {
        register(
            &mut registered,
            &junction.id,
            junction.parent.as_deref(),
            false,
        )
        .map_err(|msg| parser.error_at(at, msg))?;
    }
    for (edge, at) in diagram.edges.iter().zip(edges) {
        let group = |port: &Port| {
            registered
                .get(port.node.as_str())
                .filter(|info| !info.is_group)
                .ok_or_else(|| {
                    parser.error_at(
                        at,
                        format!(
                            "edge endpoint `{}` must name a service or junction",
                            port.node
                        ),
                    )
                })
        };
        let (left, right) = (group(&edge.from)?, group(&edge.to)?);
        if (edge.from.group || edge.to.group)
            && left.parent.is_some()
            && left.parent == right.parent
        {
            return Err(parser.error_at(
                at,
                "a group boundary edge cannot connect nodes within the same group",
            ));
        }
    }
    for (alignment, at) in diagram.alignments.iter().zip(alignments) {
        let mut seen = HashSet::new();
        for member in &alignment.members {
            if !registered
                .get(member.as_str())
                .is_some_and(|node| !node.is_group)
                || !seen.insert(member)
            {
                return Err(parser.error_at(
                    at,
                    format!("invalid or repeated alignment member `{member}`"),
                ));
            }
        }
    }
    Ok(diagram)
}

/// The deepest group nesting accepted.
const MAX_GROUP_DEPTH: usize = 128;

struct Declaration<'a> {
    is_group: bool,
    parent: Option<&'a str>,
}

fn register<'a>(
    known: &mut HashMap<&'a str, Declaration<'a>>,
    id: &'a str,
    parent: Option<&'a str>,
    is_group: bool,
) -> std::result::Result<(), String> {
    if known.contains_key(id) {
        return Err(format!("architecture ID `{id}` is already in use"));
    }
    if let Some(parent) = parent {
        if !known.get(parent).is_some_and(|decl| decl.is_group) {
            return Err(format!(
                "parent `{parent}` of `{id}` must name an existing group"
            ));
        }
        // Like state composites: deeper groups only make layout slow.
        let mut depth = usize::from(is_group);
        let mut up = Some(parent);
        while let Some(group) = up {
            depth += 1;
            if depth > MAX_GROUP_DEPTH {
                return Err(format!(
                    "architecture groups can nest at most {MAX_GROUP_DEPTH} levels"
                ));
            }
            up = known.get(group).and_then(|decl| decl.parent);
        }
    }
    known.insert(id, Declaration { is_group, parent });
    Ok(())
}

struct Parser<'a> {
    src: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.src.text.get(self.pos).copied()
    }
    fn at(&self, text: &str) -> bool {
        self.src.text[self.pos..]
            .iter()
            .take(text.len())
            .copied()
            .eq(text.chars())
    }
    fn take(&mut self, text: &str) -> bool {
        if !self.at(text) {
            return false;
        }
        self.pos += text.len();
        true
    }
    fn take_keyword(&mut self, keyword: &str) -> bool {
        if !self.at(keyword)
            || self
                .src
                .text
                .get(self.pos + keyword.len())
                .is_some_and(|&c| id_char(c) || c == '-')
        {
            return false;
        }
        self.pos += keyword.len();
        true
    }
    fn skip(&mut self, predicate: impl Fn(char) -> bool) {
        self.pos += self.src.text[self.pos..]
            .iter()
            .take_while(|&&c| predicate(c))
            .count();
    }
    fn space(&mut self) {
        self.skip(|c| matches!(c, '\t' | ' '));
    }
    fn comment(&mut self) {
        if self.at("%%") {
            self.skip(|c| c != '\n');
        }
    }
    fn string(&self, start: usize) -> String {
        self.src.text[start..self.pos].iter().collect()
    }
    fn error(&self, text: impl Into<String>) -> Error {
        self.error_at(self.pos, text)
    }
    fn error_at(&self, pos: usize, text: impl Into<String>) -> Error {
        let (line, col) = self.src.line_col(pos);
        Error::new(ErrorKind::Syntax, line, col, text)
    }
    fn expect(&mut self, token: &str, message: &str) -> Result<()> {
        self.space();
        if self.take(token) {
            Ok(())
        } else {
            Err(self.error(message))
        }
    }
    fn end_of_line(&mut self) -> Result<()> {
        self.space();
        self.comment();
        if self.peek().is_none() || self.take("\n") {
            Ok(())
        } else {
            Err(self.error("expected end of line"))
        }
    }
    fn line_text(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| c != '\n') && !self.at("%%") {
            self.pos += 1;
        }
        normalize(&self.string(start))
    }
    fn id(&mut self) -> Result<String> {
        self.space();
        let start = self.pos;
        if !self.peek().is_some_and(id_char) {
            return Err(self.error("expected architecture identifier"));
        }
        self.skip(|c| id_char(c) || c == '-');
        while self.src.text[self.pos - 1] == '-' {
            self.pos -= 1;
        }
        let id = self.string(start);
        if [
            "group",
            "service",
            "junction",
            "align",
            "row",
            "column",
            "in",
            "title",
            "architecture-beta",
            "L",
            "R",
            "T",
            "B",
        ]
        .contains(&id.as_str())
        {
            return Err(self.error_at(start, format!("`{id}` is reserved")));
        }
        Ok(id)
    }
    fn parent(&mut self) -> Result<Option<String>> {
        self.space();
        if self.take_keyword("in") {
            self.id().map(Some)
        } else {
            Ok(None)
        }
    }
    fn icon(&mut self) -> Result<Option<String>> {
        self.space();
        if !self.take("(") {
            return Ok(None);
        }
        let start = self.pos;
        self.skip(|c| id_char(c) || c == '-' || c == ':');
        if self.pos == start || self.peek() != Some(')') {
            return Err(self.error("invalid icon name"));
        }
        let icon = self.string(start);
        self.pos += 1;
        Ok(Some(icon))
    }
    fn quoted(&mut self) -> Result<String> {
        let quote = self.peek().expect("quoted text has an opening quote");
        self.pos += 1;
        let mut text = String::new();
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == quote {
                return Ok(text);
            }
            if c != '\\' {
                text.push(c);
                continue;
            }
            let escaped = self
                .peek()
                .filter(|&c| c != '\n')
                .ok_or_else(|| self.error("incomplete escape in icon text"))?;
            self.pos += 1;
            text.push(match escaped {
                '0' => '\0',
                'b' => '\u{8}',
                't' => '\t',
                'n' => '\n',
                'v' => '\u{b}',
                'f' => '\u{c}',
                'r' => '\r',
                c => c,
            });
        }
        Err(self.error("unclosed icon text"))
    }
    fn title(&mut self) -> Result<Option<String>> {
        self.space();
        if !self.take("[") {
            return Ok(None);
        }
        let start = self.pos;
        // The quoted token allows embedded brackets. If it does not match, the
        // unquoted alternative still allows characters like literal quotes.
        if let Some(quote @ ('"' | '\'')) = self.peek() {
            self.pos += 1;
            while let Some(c) = self.peek().filter(|c| !matches!(c, '\n' | '\r')) {
                self.pos += 1;
                if c == quote {
                    if self.peek() == Some(']') {
                        self.pos += 1;
                        let raw = self.src.text[start + 1..self.pos - 2]
                            .iter()
                            .collect::<String>();
                        return Ok(Some(unescape_title(&raw)));
                    }
                    break;
                }
                if c == '\\' && self.peek().is_some_and(|c| !matches!(c, '\n' | '\r')) {
                    self.pos += 1;
                }
            }
            self.pos = start;
        }
        self.skip(|c| !matches!(c, '[' | ']' | '\n' | '\r'));
        if self.pos == start || self.peek() != Some(']') {
            return Err(self.error("expected a nonempty title ending with `]`"));
        }
        let title = self.string(start);
        self.pos += 1;
        let raw = title.trim();
        let value = raw
            .strip_prefix('"')
            .and_then(|r| r.strip_suffix('"'))
            .or_else(|| raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')));
        Ok(Some(value.map_or_else(|| raw.to_owned(), unescape_title)))
    }
    fn direction(&mut self) -> Result<Direction> {
        self.space();
        for (name, kind) in [
            ("L", Direction::Left),
            ("R", Direction::Right),
            ("T", Direction::Top),
            ("B", Direction::Bottom),
        ] {
            if self.at(name) && !self.src.text.get(self.pos + 1).is_some_and(|&c| id_char(c)) {
                self.pos += 1;
                return Ok(kind);
            }
        }
        Err(self.error("expected port direction L, R, T or B"))
    }
    fn arrow(&mut self) -> bool {
        self.space();
        self.take("<") || self.take(">")
    }
    fn group_marker(&mut self) -> bool {
        self.space();
        self.take("{group}")
    }
    fn edge(&mut self) -> Result<Edge> {
        let lhs = self.id()?;
        let lhs_group = self.group_marker();
        self.expect(":", "expected `:` before the left port")?;
        let lhs_dir = self.direction()?;
        let lhs_arrow = self.arrow();
        self.space();
        let title = if self.take("--") {
            None
        } else {
            self.expect("-", "expected `--` or `-[title]-`")?;
            let label = self
                .title()?
                .ok_or_else(|| self.error("expected an edge title"))?;
            self.expect("-", "expected `-` after the edge title")?;
            Some(label)
        };
        let rhs_arrow = self.arrow();
        let rhs_dir = self.direction()?;
        self.expect(":", "expected `:` after the right port")?;
        let rhs = self.id()?;
        let rhs_group = self.group_marker();
        Ok(Edge {
            from: Port {
                node: lhs,
                group: lhs_group,
                direction: lhs_dir,
                arrow: lhs_arrow,
            },
            to: Port {
                node: rhs,
                group: rhs_group,
                direction: rhs_dir,
                arrow: rhs_arrow,
            },
            title,
        })
    }
}

fn unescape_title(text: &str) -> String {
    text.replace("\\\"", "\"")
        .replace("\\'", "'")
        .trim()
        .to_owned()
}
fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn normalize(text: &str) -> String {
    let mut out = String::new();
    let mut space = None;
    for c in text.trim().chars() {
        if matches!(c, ' ' | '\t') {
            space = Some(if space.is_some() { ' ' } else { c });
        } else {
            out.extend(space.take());
            out.push(c);
        }
    }
    out
}
fn metadata(text: String) -> Option<String> {
    let text = sanitize(&text);
    (!text.is_empty()).then_some(text)
}
