use super::{Mindmap, Node, Shape};
use crate::config::DiagramConfig;
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{Error, ErrorKind, Result};

/// Parses a Mermaid 12.3 mindmap.
pub fn parse(src: &str) -> Result<Mindmap> {
    let parts = source::split(src);
    let config =
        DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "mindmap");
    let text = Prepared::new(src);
    let mut p = Parser {
        text: &text,
        pos: 0,
    };
    if !p.eat("mindmap") || p.current().is_some_and(word_char) {
        return Err(p.error(0, "expected mindmap header"));
    }
    let header_end = p.pos;
    let _ = p.eat("\n");
    let mut nodes: Vec<Node> = Vec::new();
    let mut ancestors: Vec<usize> = Vec::new();
    let mut base_level = 0;
    while p.current().is_some() {
        let line_start = p.pos;
        p.horizontal_space();
        let start = p.pos;
        if p.eat("\n") {
            continue;
        }
        if p.eat("%%") {
            p.line_end();
            continue;
        }
        if p.current().is_none() {
            break;
        }
        if p.eat(":::") {
            let from = p.pos;
            p.scan_to(|c| c == '\n');
            if from == p.pos {
                return Err(p.error(start, "expected a CSS class after :::"));
            }
            let node = nodes
                .last_mut()
                .ok_or_else(|| p.error(start, "class requires a preceding node"))?;
            node.class = Some(p.string(from, p.pos));
            let _ = p.eat("\n");
            continue;
        }
        if p.eat_ignore_case("::icon(") {
            let from = p.pos;
            p.scan_to(|c| c == ')');
            let icon = p.string(from, p.pos);
            if !p.eat(")") {
                return Err(p.error(start, "unterminated icon"));
            }
            p.finish_line()?;
            if !icon.is_empty() {
                let node = nodes
                    .last_mut()
                    .ok_or_else(|| p.error(start, "icon requires a preceding node"))?;
                node.icon = Some(icon);
            }
            continue;
        }

        let (id, label, shape) = p.node()?;
        p.finish_line()?;
        let indent = text.text[line_start..start]
            .iter()
            .map(|c| c.len_utf16())
            .sum();
        if nodes.is_empty() {
            base_level = indent;
        }
        let level = indent.saturating_sub(base_level);
        while ancestors.last().is_some_and(|&i| nodes[i].level >= level) {
            ancestors.pop();
        }
        let parent = ancestors.last().copied();
        if parent.is_none() && !nodes.is_empty() {
            return Err(p.error(
                start,
                format!("there can be only one root; no parent could be found for {label:?}"),
            ));
        }
        let index = nodes.len();
        let depth = parent.map_or(0, |i| {
            nodes[i].children.push(index);
            nodes[i].depth + 1
        });
        nodes.push(Node {
            id,
            label,
            shape,
            level,
            depth,
            parent,
            children: Vec::new(),
            class: None,
            icon: None,
        });
        ancestors.push(index);
    }
    if nodes.is_empty() && text.text.len() == header_end + 1 {
        return Err(p.error(header_end, "expected a mindmap node or a blank line"));
    }
    Ok(Mindmap { nodes, config })
}

struct Parser<'a> {
    text: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.text.text.get(self.pos).copied()
    }

    fn at(&self, token: &str) -> bool {
        self.text.text[self.pos..]
            .iter()
            .copied()
            .zip(token.chars())
            .all(|(a, b)| a == b)
            && self.text.text.len() - self.pos >= token.len()
    }

    fn eat(&mut self, token: &str) -> bool {
        if !self.at(token) {
            return false;
        }
        self.pos += token.len();
        true
    }

    fn at_ignore_case(&self, token: &str) -> bool {
        let remaining = &self.text.text[self.pos..];
        remaining.len() >= token.len()
            && remaining
                .iter()
                .zip(token.chars())
                .all(|(c, expected)| c.eq_ignore_ascii_case(&expected))
    }

    fn eat_ignore_case(&mut self, token: &str) -> bool {
        if !self.at_ignore_case(token) {
            return false;
        }
        self.pos += token.len();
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

    fn line_end(&mut self) {
        self.scan_to(|c| c == '\n');
        let _ = self.eat("\n");
    }

    fn finish_line(&mut self) -> Result<()> {
        self.horizontal_space();
        if self.eat("%%") {
            self.line_end();
        } else if self.current().is_some() && !self.eat("\n") {
            return Err(self.error(self.pos, "expected the end of the mindmap statement"));
        }
        Ok(())
    }

    fn string(&self, start: usize, end: usize) -> String {
        decode_entity_markers(&self.text.text[start..end].iter().collect::<String>()).into_owned()
    }

    fn delimiter(&self, candidates: &'static [&'static str]) -> Option<&'static str> {
        candidates
            .iter()
            .copied()
            .find(|delimiter| self.at(delimiter))
    }

    fn node(&mut self) -> Result<(String, String, Shape)> {
        const OPEN: &[&str] = &["-)", "(-", "))", ")", "((", "{{", "(", "["];
        const CLOSE: &[&str] = &["))", ")", "]", "}}", "(-", "-)", "((", "("];
        let start = self.pos;
        if self.at_ignore_case("mindmap")
            && !self
                .text
                .text
                .get(self.pos + "mindmap".len())
                .copied()
                .is_some_and(word_char)
        {
            return Err(self.error(start, "expected a node label, found the mindmap header"));
        }
        if self.delimiter(OPEN).is_none() {
            self.scan_to(|c| matches!(c, '(' | '[' | '\n' | ')' | '{' | '}'));
        }
        let id = self.string(start, self.pos);
        let Some(open) = self.delimiter(OPEN) else {
            if id.is_empty() {
                return Err(self.error(start, "expected a mindmap node"));
            }
            return Ok((id.clone(), id, Shape::Default));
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
            return Err(self.error(label_start, "expected a nonempty mindmap label"));
        }
        let close = self
            .delimiter(CLOSE)
            .ok_or_else(|| self.error(self.pos, "expected a mindmap shape delimiter"))?;
        self.pos += close.len();
        let shape = match (open, close) {
            ("[", _) => Shape::Square,
            ("(", ")") => Shape::Rounded,
            ("(" | ")", _) => Shape::Cloud,
            ("((", _) => Shape::Circle,
            ("))", _) => Shape::Bang,
            ("{{", _) => Shape::Hexagon,
            _ => Shape::Default,
        };
        let label = if label.contains("<br") {
            label.replace("<br/>", "<br>").replace("<br />", "<br>")
        } else {
            label
        };
        let id = if id.is_empty() { label.clone() } else { id };
        Ok((id, label, shape))
    }

    fn error(&self, pos: usize, message: impl Into<String>) -> Error {
        let (line, col) = self.text.line_col(pos);
        Error::new(ErrorKind::Syntax, line, col, message)
    }
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
