//! The architecture parser.
//!
//! Ports `src/parser/{parser,lexer,tokens,convert,normalise}.ts` of
//! `@mermaid-js/diagram-architecture`: v12's grammar read over the text v12's lexer saw
//! ([`v12_text`]), then `normalise`'s checks (duplicate ids, parents, edge ends, `{group}` ends,
//! alignments). Every error diagnostic rejects the render, so the first one is returned.

use super::{AlignDirection, Alignment, ArchitectureModel, Edge, Group, Junction, Service, Side};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::diagrams::chart_kit::{decode_placeholders, v12_holes, v12_text};
use crate::v13::shared::parser::common_values::{
    acc_descr_value, acc_title_value, is_markdown_string, title_value, unquote,
};
use crate::Result;
use std::collections::HashMap;

/// A label or text icon: its value and whether it was a markdown string.
type Text = (String, bool);

/// Parses an architecture diagram (`parseArchitecture`).
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<ArchitectureModel> {
    let (text, at) = v12_text(src, pre.body_start, &v12_holes(src, pre));
    let mut p = Parser {
        src,
        text: &text,
        at: &at,
        pos: 0,
        mentions: HashMap::new(),
    };
    p.space();
    if !p.take_keyword("architecture-beta") && !p.take_keyword("architecture") {
        return Err(p.error("Expected `architecture-beta`."));
    }
    let mut groups: Vec<(usize, Group)> = Vec::new();
    let mut services: Vec<(usize, Service)> = Vec::new();
    let mut junctions: Vec<(usize, Junction)> = Vec::new();
    let mut edges: Vec<(usize, Edge)> = Vec::new();
    let mut alignments: Vec<(usize, Alignment)> = Vec::new();
    let mut acc_title = String::new();
    let mut acc_descr = String::new();
    loop {
        p.space();
        p.comment();
        if p.peek() == Some('\n') {
            p.pos += 1;
            continue;
        }
        if p.peek().is_none() {
            break;
        }
        let at = p.pos;
        if p.take_keyword("group") {
            let id = p.id()?;
            let icon = p.icon()?;
            let title = p.title()?;
            let parent = p.parent()?;
            let ast = p.mention(format!("group:{id}"));
            groups.push((
                at,
                Group {
                    id,
                    icon,
                    title,
                    parent,
                    ast,
                },
            ));
        } else if p.take_keyword("service") {
            let id = p.id()?;
            p.space();
            let (icon, icon_text) = match p.peek() {
                Some('"' | '\'') => (None, Some(p.quoted()?)),
                _ => (p.icon()?, None),
            };
            let title = p.title()?;
            let parent = p.parent()?;
            let ast = p.mention(format!("service:{id}"));
            services.push((
                at,
                Service {
                    id,
                    icon,
                    icon_text,
                    title,
                    parent,
                    ast,
                },
            ));
        } else if p.take_keyword("junction") {
            let id = p.id()?;
            let parent = p.parent()?;
            let ast = p.mention(format!("junction:{id}"));
            junctions.push((at, Junction { id, parent, ast }));
        } else if p.take_keyword("align") {
            p.space();
            let direction = if p.take_keyword("row") {
                AlignDirection::Row
            } else if p.take_keyword("column") {
                AlignDirection::Column
            } else {
                return Err(p.error("Expected `row` or `column` after `align`."));
            };
            let mut members = Vec::new();
            loop {
                p.space();
                if p.peek() == Some('\n') || p.peek().is_none() || p.at("%%") {
                    break;
                }
                members.push(p.id()?);
            }
            alignments.push((at, Alignment { direction, members }));
        } else if p.at_keyword("accTitle") && p.after_keyword_is(':') {
            let line = p.line_raw();
            acc_title = acc_title_value(&line);
        } else if p.at_keyword("accDescr") && p.after_keyword_is(':') {
            let line = p.line_raw();
            acc_descr = acc_descr_value(&line);
        } else if p.at_keyword("accDescr") && p.after_keyword_is('{') {
            let start = p.pos;
            p.skip(|c| c != '}');
            if !p.take("}") {
                return Err(p.error("Expected `}` to close `accDescr {`."));
            }
            acc_descr = acc_descr_value(&p.string(start));
        } else if p.take_keyword("title") {
            p.pos = at;
            let _ = title_value(&p.line_raw());
        } else {
            let edge = p.edge()?;
            edges.push((at, edge));
        }
        p.end_of_line()?;
    }
    // `normalise`: every group, then services, junctions, edges and alignments.
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Node,
        Group,
    }
    let mut ids: HashMap<String, Kind> = HashMap::new();
    let mut parents: HashMap<String, Option<String>> = HashMap::new();
    let declare = |ids: &mut HashMap<String, Kind>,
                   kind: &str,
                   id: &str,
                   parent: Option<&str>,
                   group: bool|
     -> std::result::Result<(), String> {
        if let Some(known) = ids.get(id) {
            let by = if *known == Kind::Group {
                "group"
            } else {
                "node"
            };
            return Err(format!(
                "The {kind} id [{id}] is already in use by another {by}"
            ));
        }
        if let Some(parent) = parent {
            if parent == id {
                return Err(format!("The {kind} [{id}] cannot be placed within itself"));
            }
            match ids.get(parent) {
                None => {
                    return Err(format!(
                        "The {kind} [{id}]'s parent does not exist. Please make sure the parent is created before this {kind}"
                    ))
                }
                Some(Kind::Node) => {
                    return Err(format!("The {kind} [{id}]'s parent is not a group"))
                }
                Some(Kind::Group) => {}
            }
        }
        ids.insert(id.to_string(), if group { Kind::Group } else { Kind::Node });
        Ok(())
    };
    for (at, g) in &groups {
        declare(&mut ids, "group", &g.id, g.parent.as_deref(), true)
            .map_err(|m| p.error_at(*at, m))?;
    }
    for (at, s) in &services {
        declare(&mut ids, "service", &s.id, s.parent.as_deref(), false)
            .map_err(|m| p.error_at(*at, m))?;
        parents.insert(s.id.clone(), s.parent.clone());
    }
    for (at, j) in &junctions {
        declare(&mut ids, "junction", &j.id, j.parent.as_deref(), false)
            .map_err(|m| p.error_at(*at, m))?;
        parents.insert(j.id.clone(), j.parent.clone());
    }
    // Group nesting depth (`limits.ts`): deeper groups only make layout slow.
    let group_parent: HashMap<&str, Option<&str>> = groups
        .iter()
        .map(|(_, g)| (g.id.as_str(), g.parent.as_deref()))
        .collect();
    for (at, g) in &groups {
        let mut depth = 1;
        let mut up = g.parent.as_deref();
        while let Some(u) = up {
            depth += 1;
            if depth > limits.max_depth {
                return Err(p.error_at(
                    *at,
                    format!(
                        "Groups are nested {depth} deep here, over the limit of {}.",
                        limits.max_depth
                    ),
                ));
            }
            up = group_parent.get(u).copied().flatten();
        }
    }
    for (at, e) in &mut edges {
        for (side, id) in [("left", &e.lhs_id), ("right", &e.rhs_id)] {
            if !ids.contains_key(id.as_str()) {
                return Err(p.error_at(*at, format!("The {side}-hand id [{id}] does not yet exist. Please create the service/group before declaring an edge to it.")));
            }
        }
        for (side, id) in [("left", &e.lhs_id), ("right", &e.rhs_id)] {
            if ids.get(id.as_str()) == Some(&Kind::Group) {
                return Err(p.error_at(
                    *at,
                    format!(
                        "The {side}-hand id [{id}] is a group. Add {{group}} to a service inside it instead."
                    ),
                ));
            }
        }
        let a = parents.get(&e.lhs_id).cloned().flatten();
        let b = parents.get(&e.rhs_id).cloned().flatten();
        if a.is_some() && a == b {
            for (side, id, crosses) in [
                ("left", &e.lhs_id, e.lhs_group),
                ("right", &e.rhs_id, e.rhs_group),
            ] {
                if crosses {
                    return Err(p.error_at(*at, format!("The {side}-hand id [{id}] is modified to traverse the group boundary, but the edge does not pass through two groups.")));
                }
            }
        }
        // `{group}` on an end in no group is dropped (a warning).
        if e.lhs_group && a.is_none() {
            e.lhs_group = false;
        }
        if e.rhs_group && b.is_none() {
            e.rhs_group = false;
        }
    }
    for (at, a) in &alignments {
        let direction = match a.direction {
            AlignDirection::Row => "row",
            AlignDirection::Column => "column",
        };
        if a.members.len() < 2 {
            return Err(p.error_at(
                *at,
                format!(
                    "An align directive requires at least two members; got {}",
                    a.members.len()
                ),
            ));
        }
        let mut seen: Vec<&str> = Vec::new();
        for m in &a.members {
            if ids.get(m.as_str()) != Some(&Kind::Node) {
                return Err(p.error_at(
                    *at,
                    format!(
                        "align {direction} references [{m}], which is not a service or junction"
                    ),
                ));
            }
            if seen.contains(&m.as_str()) {
                return Err(
                    p.error_at(*at, format!("align {direction} lists [{m}] more than once"))
                );
            }
            seen.push(m);
        }
    }
    let nodes = services.len() + junctions.len();
    if nodes > limits.max_nodes {
        return Err(limit_error(format!(
            "The diagram has {nodes} nodes, over the limit of {}. The limit is set by the page or app that renders the diagram.",
            limits.max_nodes
        )));
    }
    if edges.len() > limits.max_edges {
        return Err(limit_error(format!(
            "The diagram has {} edges, over the limit of {}. The limit is set by the page or app that renders the diagram.",
            edges.len(),
            limits.max_edges
        )));
    }
    Ok(ArchitectureModel {
        groups: groups.into_iter().map(|(_, g)| g).collect(),
        services: services.into_iter().map(|(_, s)| s).collect(),
        junctions: junctions.into_iter().map(|(_, j)| j).collect(),
        edges: edges.into_iter().map(|(_, e)| e).collect(),
        alignments: alignments.into_iter().map(|(_, a)| a).collect(),
        acc_title,
        acc_descr,
    })
}

struct Parser<'a> {
    src: &'a str,
    text: &'a [char],
    at: &'a [usize],
    pos: usize,
    mentions: HashMap<String, usize>,
}

impl Parser<'_> {
    /// `base`, then `base@2`, `base@3`, … for later mentions.
    fn mention(&mut self, base: String) -> String {
        let n = self.mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}@{n}")
        }
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.pos).copied()
    }

    fn at(&self, text: &str) -> bool {
        (self.pos..)
            .zip(text.chars())
            .all(|(i, c)| self.text.get(i) == Some(&c))
    }

    fn take(&mut self, text: &str) -> bool {
        if !self.at(text) {
            return false;
        }
        self.pos += text.chars().count();
        true
    }

    fn at_keyword(&self, keyword: &str) -> bool {
        self.at(keyword)
            && !self
                .text
                .get(self.pos + keyword.len())
                .is_some_and(|&c| id_char(c) || c == '-')
    }

    /// The first character after `keyword` (at the cursor) and blanks is `c`.
    fn after_keyword_is(&self, c: char) -> bool {
        let mut i = self.pos;
        while self.text.get(i).is_some_and(|&d| id_char(d)) {
            i += 1;
        }
        while self.text.get(i).is_some_and(|&d| matches!(d, ' ' | '\t')) {
            i += 1;
        }
        self.text.get(i) == Some(&c)
    }

    fn take_keyword(&mut self, keyword: &str) -> bool {
        if !self.at_keyword(keyword) {
            return false;
        }
        self.pos += keyword.len();
        true
    }

    fn skip(&mut self, predicate: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&predicate) {
            self.pos += 1;
        }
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
        decode_placeholders(&self.text[start..self.pos].iter().collect::<String>())
    }

    fn error(&self, text: impl Into<String>) -> crate::Error {
        self.error_at(self.pos, text)
    }

    fn error_at(&self, pos: usize, text: impl Into<String>) -> crate::Error {
        let at = self.at.get(pos).copied().unwrap_or(self.src.len());
        syntax_error(self.src, at, text)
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
            Err(self.error("Unexpected text: write each statement on a line of its own."))
        }
    }

    /// The rest of the line from the cursor, up to a `%%` comment.
    fn line_raw(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| c != '\n') && !self.at("%%") {
            self.pos += 1;
        }
        self.string(start)
    }

    fn id(&mut self) -> Result<String> {
        self.space();
        let start = self.pos;
        if !self.peek().is_some_and(id_char) {
            return Err(self.error("Expected an id."));
        }
        self.skip(|c| id_char(c) || c == '-');
        while self.text[self.pos - 1] == '-' {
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
            return Err(self.error_at(start, format!("`{id}` is a keyword, not an id.")));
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
        if !self.at("(") {
            return Ok(None);
        }
        let open = self.pos;
        self.pos += 1;
        let start = self.pos;
        self.skip(|c| id_char(c) || c == '-' || c == ':');
        if self.pos == start || self.peek() != Some(')') {
            self.pos = open;
            return Err(self.error("Expected an icon name such as `(server)`."));
        }
        let icon = self.string(start);
        self.pos += 1;
        Ok(Some(icon))
    }

    /// A `STRING` text icon: its value and whether it is a markdown string.
    fn quoted(&mut self) -> Result<Text> {
        let quote = self.peek().unwrap_or('"');
        let start = self.pos;
        self.pos += 1;
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == quote {
                let raw = self.string(start);
                return Ok((unquote(&raw), is_markdown_string(&raw)));
            }
            if c == '\\' {
                if self.peek().is_none_or(|c| c == '\n') {
                    break;
                }
                self.pos += 1;
            } else if c == '\n' {
                break;
            }
        }
        Err(self.error_at(start, "Expected the closing quote of the string."))
    }

    /// An `ARCH_TITLE` (`[…]`): `labelValue` and whether it is a markdown string.
    fn title(&mut self) -> Result<Option<Text>> {
        self.space();
        if !self.at("[") {
            return Ok(None);
        }
        let open = self.pos;
        self.pos += 1;
        let start = self.pos;
        if let Some(quote @ ('"' | '\'')) = self.peek() {
            self.pos += 1;
            while let Some(c) = self.peek().filter(|c| *c != '\n') {
                self.pos += 1;
                if c == quote {
                    if self.peek() == Some(']') {
                        self.pos += 1;
                        return Ok(Some(self.label_value(open)));
                    }
                    break;
                }
                if c == '\\' && self.peek().is_some_and(|c| c != '\n') {
                    self.pos += 1;
                }
            }
            self.pos = start;
        }
        self.skip(|c| !matches!(c, '[' | ']' | '\n'));
        if self.pos == start || self.peek() != Some(']') {
            self.pos = open;
            return Err(self.error("Expected a label such as `[text]`."));
        }
        self.pos += 1;
        Ok(Some(self.label_value(open)))
    }

    /// `labelValue` and `isMarkdownString` of the token from `open` to the cursor.
    fn label_value(&self, open: usize) -> Text {
        let raw = self.string(open);
        let inner = &raw[1..raw.len() - 1];
        let trimmed = inner.trim();
        let mut result = trimmed.to_string();
        if result.len() >= 2
            && ((result.starts_with('"') && result.ends_with('"'))
                || (result.starts_with('\'') && result.ends_with('\'')))
        {
            result = result[1..result.len() - 1]
                .replace("\\\"", "\"")
                .replace("\\'", "'");
        }
        let markdown = markdown_string(raw.trim()) || markdown_string(trimmed);
        (result.trim().to_string(), markdown)
    }

    fn direction(&mut self) -> Result<Side> {
        self.space();
        for (name, kind) in [
            ("L", Side::L),
            ("R", Side::R),
            ("T", Side::T),
            ("B", Side::B),
        ] {
            if self.at(name) && !self.text.get(self.pos + 1).is_some_and(|&c| id_char(c)) {
                self.pos += 1;
                return Ok(kind);
            }
        }
        Err(self.error("Expected a side: L, R, T or B."))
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
        self.expect(":", "Expected `:` before the left side.")?;
        let lhs_dir = self.direction()?;
        let lhs_into = self.arrow();
        self.space();
        let title = if self.take("--") {
            None
        } else {
            self.expect("-", "Expected `--` or `-[label]-`.")?;
            let label = self
                .title()?
                .ok_or_else(|| self.error("Expected the edge's label."))?;
            self.expect("-", "Expected `-` after the edge's label.")?;
            Some(label)
        };
        let rhs_into = self.arrow();
        let rhs_dir = self.direction()?;
        self.expect(":", "Expected `:` after the right side.")?;
        let rhs = self.id()?;
        let rhs_group = self.group_marker();
        let ast = self.mention(format!("edge:{lhs}->{rhs}"));
        Ok(Edge {
            lhs_id: lhs,
            lhs_dir,
            lhs_into,
            lhs_group,
            rhs_id: rhs,
            rhs_dir,
            rhs_into,
            rhs_group,
            title,
            ast,
        })
    }
}

/// `RE_MARKDOWN_STRING`: `^"`[^`]*`"$`.
fn markdown_string(s: &str) -> bool {
    s.len() >= 4 && s.starts_with("\"`") && s.ends_with("`\"") && !s[2..s.len() - 2].contains('`')
}

fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
