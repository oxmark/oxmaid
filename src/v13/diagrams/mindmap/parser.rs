//! The mindmap parser.
//!
//! Ports `src/parser/{parser,lexer,tokens}.ts` of `@mermaid-js/diagram-mindmap` with the parts
//! of the shared indentation-tree lexer (`shared/src/parser/tree-{lexer,parser}.ts`) mindmap
//! uses: v12's `mindmap.jison` read over the text v12's lexer saw (directives and comment lines
//! cut out, line breaks as LF, entity codes as placeholders, leading blanks trimmed, a line break
//! appended; [`v12_text`]). The model is v12's DB (`mindmapDb.ts`), as `MindmapModel` keeps it.
//!
//! Every error diagnostic rejects the render, so the first one is returned.

use super::{MindmapModel, MindmapNode, Shape, SECTIONS};
use crate::v13::core::config::{ConfigExt, Map};
use crate::v13::core::pipeline::{limit_error, syntax_error, Limits};
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::diagrams::chart_kit::{decode_placeholders, v12_holes, v12_text};
use crate::v13::shared::parser::rule::escape_id;
use crate::Result;
use std::collections::HashMap;

/// Parses a mindmap (`parseMindmap`).
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    config: &Map,
    limits: &Limits,
) -> Result<MindmapModel> {
    let (text, at) = v12_text(src, pre.body_start, &v12_holes(src, pre));
    let mut p = Parser {
        src,
        text: &text,
        at: &at,
        pos: 0,
    };
    if !p.eat_ignore_case("mindmap") || p.current().is_some_and(word_char) {
        return Err(p.error(0, "Expected `mindmap`: a mindmap starts with `mindmap`."));
    }
    let header_end = p.pos;
    let _ = p.eat("\n");
    let mut nodes: Vec<MindmapNode> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut base_level = 0;
    let mut ids: HashMap<String, usize> = HashMap::new();
    while p.current().is_some() {
        let line_start = p.pos;
        p.horizontal_space();
        let start = p.pos;
        if p.eat("\n") {
            continue;
        }
        if p.current().is_none() {
            break;
        }
        if p.eat(":::") {
            let from = p.pos;
            p.scan_to(|c| c == '\n');
            if from == p.pos {
                return Err(p.error(start, "Expected a class name after `:::`."));
            }
            let text = p.string(from, p.pos);
            let node = nodes.last_mut().ok_or_else(|| {
                p.error(
                    start,
                    "A `:::class` line decorates the node before it, and there is none here.",
                )
            })?;
            node.classes = text
                .split(['\t', '\n', '\u{c}', '\r', ' '])
                .filter(|w| !w.is_empty())
                .map(str::to_string)
                .collect();
            let _ = p.eat("\n");
            continue;
        }
        if p.eat_ignore_case("::icon(") {
            let from = p.pos;
            p.scan_to(|c| c == ')');
            let icon = p.string(from, p.pos);
            if !p.eat(")") {
                return Err(p.error(start, "Expected `)` to close the `::icon(`."));
            }
            p.finish_line()?;
            if icon.is_empty() {
                return Err(p.error(start, "Expected an icon name in `::icon()`."));
            }
            let node = nodes.last_mut().ok_or_else(|| {
                p.error(
                    start,
                    "An `::icon(…)` line decorates the node before it, and there is none here.",
                )
            })?;
            node.icon = Some(icon);
            continue;
        }

        let parts = p.node()?;
        p.finish_line()?;
        let indent: usize = text[line_start..start].iter().map(|c| c.len_utf16()).sum();
        let first = nodes.is_empty();
        if first {
            base_level = indent;
        }
        let level = if first {
            0
        } else {
            indent as isize - base_level as isize
        };
        if !first && level <= 0 {
            return Err(p.error(
                start,
                format!(
                    "There can be only one root. No parent could be found for (\"{}\"). Indent it deeper than the first node, the root.",
                    parts.label
                ),
            ));
        }
        let level = level as usize;
        while open.last().is_some_and(|&i| nodes[i].level >= level) {
            open.pop();
        }
        let parent = open.last().copied();
        let index = nodes.len();
        let depth = parent.map_or(0, |i| {
            nodes[i].children.push(index);
            nodes[i].depth + 1
        });
        let id = parts.id.unwrap_or_else(|| parts.label.clone());
        let name = id.trim().to_string();
        let count = ids.entry(name).or_insert(0);
        *count += 1;
        let ast = if *count == 1 {
            format!("n:{}", escape_id(id.trim()))
        } else {
            format!("n:{}@{}", escape_id(id.trim()), count)
        };
        nodes.push(MindmapNode {
            ast,
            id,
            label: parts.label,
            markdown: parts.markdown,
            shape: parts.shape,
            level,
            depth,
            parent,
            children: Vec::new(),
            classes: Vec::new(),
            icon: None,
            section: None,
        });
        if nodes.len() > limits.max_nodes {
            return Err(limit_error(format!(
                "The diagram has {} nodes, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                nodes.len(),
                limits.max_nodes
            )));
        }
        if depth > limits.max_depth {
            return Err(limit_error(format!(
                "Nodes are nested {depth} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                limits.max_depth
            )));
        }
        open.push(index);
    }
    if nodes.is_empty() && text.len() == header_end + 1 {
        return Err(p.error(header_end, "Expected a node after `mindmap`."));
    }
    // `mindmapSections`.
    let by_depth = config.str("mindmap.colorBy") == Some("depth");
    let mut branch: isize = -1;
    for i in 0..nodes.len() {
        let n = &nodes[i];
        let section = match n.parent {
            None => None,
            Some(_) if by_depth => Some((n.depth - 1) % SECTIONS),
            Some(_) if n.depth == 1 => {
                branch += 1;
                Some(branch as usize % SECTIONS)
            }
            Some(p) => nodes[p].section,
        };
        nodes[i].section = section;
    }
    Ok(MindmapModel { nodes })
}

struct NodeParts {
    id: Option<String>,
    label: String,
    shape: Shape,
    markdown: bool,
}

struct Parser<'a> {
    src: &'a str,
    text: &'a [char],
    at: &'a [usize],
    pos: usize,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.text.get(self.pos).copied()
    }

    fn at(&self, token: &str) -> bool {
        (self.pos..)
            .zip(token.chars())
            .all(|(i, c)| self.text.get(i) == Some(&c))
    }

    fn eat(&mut self, token: &str) -> bool {
        if !self.at(token) {
            return false;
        }
        self.pos += token.chars().count();
        true
    }

    fn at_ignore_case(&self, token: &str) -> bool {
        (self.pos..)
            .zip(token.chars())
            .all(|(i, c)| self.text.get(i).is_some_and(|t| t.eq_ignore_ascii_case(&c)))
    }

    fn eat_ignore_case(&mut self, token: &str) -> bool {
        if !self.at_ignore_case(token) {
            return false;
        }
        self.pos += token.chars().count();
        true
    }

    fn scan_to(&mut self, stop: impl Fn(char) -> bool) {
        while self.current().is_some_and(|c| !stop(c)) {
            self.pos += 1;
        }
    }

    fn horizontal_space(&mut self) {
        self.scan_to(|c| c == '\n' || !c.is_whitespace());
    }

    fn finish_line(&mut self) -> Result<()> {
        self.horizontal_space();
        if self.eat("%%") {
            self.scan_to(|c| c == '\n');
            let _ = self.eat("\n");
        } else if self.current().is_some() && !self.eat("\n") {
            return Err(self.error(
                self.pos,
                "Unexpected text after the node: each node goes on a line of its own.",
            ));
        }
        Ok(())
    }

    fn string(&self, start: usize, end: usize) -> String {
        decode_placeholders(&self.text[start..end].iter().collect::<String>())
    }

    fn delimiter(&self, candidates: &'static [&'static str]) -> Option<&'static str> {
        candidates.iter().copied().find(|d| self.at(d))
    }

    fn node(&mut self) -> Result<NodeParts> {
        const OPEN: &[&str] = &["-)", "(-", "))", ")", "((", "{{", "(", "["];
        const CLOSE: &[&str] = &["))", ")", "]", "}}", "(-", "-)", "((", "("];
        let start = self.pos;
        if self.at_ignore_case("mindmap")
            && !self
                .text
                .get(self.pos + "mindmap".len())
                .copied()
                .is_some_and(word_char)
        {
            return Err(self.error(start, "`mindmap` starts the diagram and comes only once."));
        }
        if self.delimiter(OPEN).is_none() {
            self.scan_to(|c| matches!(c, '(' | '[' | '\n' | ')' | '{' | '}'));
        }
        let id = self.string(start, self.pos);
        let Some(open) = self.delimiter(OPEN) else {
            if id.is_empty() {
                return Err(self.error(start, "Expected a node such as `root` or `id[text]`."));
            }
            return Ok(NodeParts {
                id: Some(id.clone()),
                label: id,
                shape: Shape::Default,
                markdown: false,
            });
        };
        self.pos += open.len();
        let quote = if self.eat("\"`") {
            Some("`\"")
        } else if self.eat("\"") {
            Some("\"")
        } else {
            None
        };
        let label_start = self.pos;
        if let Some(quote) = quote {
            self.scan_to(|c| c == '"' || (quote == "`\"" && c == '`'));
        } else {
            self.scan_to(|c| matches!(c, ')' | ']' | '(' | '}'));
        }
        let label = self.string(label_start, self.pos);
        if label.is_empty() || quote.is_some_and(|token| !self.eat(token)) {
            return Err(self.error(label_start, "Expected the text of the node."));
        }
        let close = self
            .delimiter(CLOSE)
            .ok_or_else(|| self.error(self.pos, "Expected the end of the node's shape."))?;
        self.pos += close.len();
        let shape = match (open, close) {
            ("[", _) => Shape::Rect,
            ("(", ")") => Shape::Rounded,
            ("(" | ")", _) => Shape::Cloud,
            ("((", _) => Shape::Circle,
            ("))", _) => Shape::Bang,
            ("{{", _) => Shape::Hexagon,
            _ => Shape::Default,
        };
        Ok(NodeParts {
            id: (!id.is_empty()).then_some(id),
            label,
            shape,
            markdown: quote == Some("`\""),
        })
    }

    fn error(&self, pos: usize, message: impl Into<String>) -> crate::Error {
        let at = self.at.get(pos).copied().unwrap_or(self.src.len());
        syntax_error(self.src, at, message)
    }
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
