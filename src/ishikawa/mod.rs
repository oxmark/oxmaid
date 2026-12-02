//! Mermaid Ishikawa cause-and-effect diagrams.

mod bold;
mod render;

pub use render::render;

use crate::config::DiagramConfig;
use crate::source::{self, Line};
use crate::{Error, ErrorKind, Result};

/// An effect followed in source order by its causes and sub-causes.
#[derive(Debug, Clone, PartialEq)]
pub struct Ishikawa {
    pub nodes: Vec<Cause>,
    pub config: DiagramConfig,
}

/// An effect or cause. A cause's parent is an earlier node index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause {
    pub text: String,
    pub parent: Option<usize>,
}

/// Parses the effect and the indentation-based cause tree.
pub fn parse(src: &str) -> Result<Ishikawa> {
    let body = source::split(src);
    let mut lines = body.lines.iter();
    let header = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::Empty, 0, 0, "diagram is empty"))?;
    let end = header
        .text
        .find(|ch: char| ch.is_whitespace() || ch == '%')
        .unwrap_or(header.text.len());
    let name = &header.text[..end];
    if !name.eq_ignore_ascii_case("ishikawa") && !name.eq_ignore_ascii_case("ishikawa-beta") {
        return Err(error(header, "expected `ishikawa` or `ishikawa-beta`"));
    }
    let tail = &header.text[end..];
    let text = tail.trim_start();
    let inline = Line {
        text,
        offset: tail.len() - text.len(),
        number: header.number,
    };
    let config =
        DiagramConfig::from_source(body.front_matter.as_deref(), &body.directives, "ishikawa");
    let mut nodes = Vec::new();
    let mut stack = Vec::<(usize, usize)>::new();
    let mut base = None;
    for line in std::iter::once(&inline).chain(lines) {
        let text = line.text.trim();
        if text.is_empty() || text.starts_with("%%") {
            continue;
        }
        let parent = if nodes.is_empty() {
            stack.push((0, 0));
            None
        } else {
            let base = *base.get_or_insert(line.offset);
            let level = line.offset.saturating_sub(base) + 1;
            while stack.last().is_some_and(|entry| entry.0 >= level) {
                stack.pop();
            }
            let parent = stack.last().map_or(0, |entry| entry.1);
            stack.push((level, nodes.len()));
            Some(parent)
        };
        nodes.push(Cause {
            text: crate::purify::sanitize(text),
            parent,
        });
    }
    if nodes.is_empty() {
        return Err(error(header, "expected an effect after the header"));
    }
    Ok(Ishikawa { nodes, config })
}

fn error(line: &Line<'_>, message: &str) -> Error {
    Error::new(ErrorKind::Syntax, line.number, line.offset + 1, message)
}
