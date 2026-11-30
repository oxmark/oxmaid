//! Weighted flows written as three-column CSV records.

mod layout;
mod render;

use std::collections::BTreeMap;

use crate::config::DiagramConfig;
use crate::purify;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

pub use render::render;

/// A Sankey diagram. Nodes are interned in their first appearance order.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Sankey {
    pub nodes: Vec<String>,
    pub links: Vec<Link>,
    pub config: DiagramConfig,
}

/// A weighted link. Endpoints index the diagram's node list.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Link {
    pub source: usize,
    pub target: usize,
    pub value: f64,
}

/// Parses a Mermaid Sankey CSV diagram.
pub fn parse(src: &str) -> Result<Sankey> {
    let source = source::split(src);
    let config =
        DiagramConfig::from_source(source.front_matter.as_deref(), &source.directives, "sankey");
    let mut input = Prepared::new(src);
    let end = input
        .text
        .iter()
        .rposition(|c| !c.is_whitespace())
        .map_or(0, |i| i + 1);
    input.text.truncate(end);
    let mut csv = Csv { input, pos: 0 };
    while csv.current().is_some_and(|c| c != '\n') {
        csv.pos += 1;
    }
    let header: String = csv.input.text[..csv.pos].iter().collect();
    if !header.eq_ignore_ascii_case("sankey") && !header.eq_ignore_ascii_case("sankey-beta") {
        return Err(csv.error(0, "expected a sankey diagram header"));
    }
    csv.newlines();
    let mut nodes = Vec::new();
    let mut links = Vec::new();
    let mut record_starts = Vec::new();
    let mut by_name = BTreeMap::new();
    while csv.current().is_some() {
        let start = csv.pos;
        let from = csv.field()?;
        csv.comma()?;
        let to = csv.field()?;
        csv.comma()?;
        let value_at = csv.pos;
        let value = csv.field()?;
        let Some(value) = numeric_prefix(value.trim()).filter(|v| v.is_finite() && *v >= 0.0)
        else {
            return Err(csv.error(value_at, "flow weight must be finite and nonnegative"));
        };
        if !matches!(csv.current(), None | Some('\n')) {
            return Err(csv.error(csv.pos, "expected end of a three-field CSV record"));
        }
        let mut intern = |name: String| {
            let name = purify::sanitize(name.trim());
            *by_name.entry(name.clone()).or_insert_with(|| {
                let index = nodes.len();
                nodes.push(name);
                index
            })
        };
        links.push(Link {
            source: intern(from),
            target: intern(to),
            value,
        });
        record_starts.push(start);
        csv.newlines();
    }
    if links.is_empty() {
        return Err(csv.error(csv.pos, "expected at least one Sankey CSV record"));
    }
    match layout::Graph::new(nodes.len(), &links) {
        Ok(_) => Ok(Sankey {
            nodes,
            links,
            config,
        }),
        Err(layout::InvalidGraph::Cycle(link)) => {
            Err(csv.error(record_starts[link], "circular link"))
        }
        Err(layout::InvalidGraph::Weight(link)) => Err(csv.error(
            record_starts[link],
            "total flow exceeds the supported range",
        )),
        Err(layout::InvalidGraph::Endpoint) => unreachable!("links index interned nodes"),
    }
}

struct Csv {
    input: Prepared,
    pos: usize,
}

impl Csv {
    fn current(&self) -> Option<char> {
        self.input.text.get(self.pos).copied()
    }

    fn error(&self, pos: usize, message: &str) -> Error {
        let (line, column) = self.input.line_col(pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn newlines(&mut self) {
        while self.current() == Some('\n') {
            self.pos += 1;
        }
    }

    fn comma(&mut self) -> Result<()> {
        if self.current() != Some(',') {
            return Err(self.error(self.pos, "expected a comma between CSV fields"));
        }
        self.pos += 1;
        Ok(())
    }

    fn field(&mut self) -> Result<String> {
        let start = self.pos;
        let mut text = String::new();
        if self.current() == Some('"') {
            self.pos += 1;
            loop {
                match self.current() {
                    Some('"') => {
                        self.pos += 1;
                        if self.current() == Some('"') {
                            self.pos += 1;
                            text.push('"');
                        } else {
                            break;
                        }
                    }
                    Some('\n') => {
                        text.push('\n');
                        self.newlines();
                    }
                    Some(c) if (' '..='~').contains(&c) => {
                        text.push(c);
                        self.pos += 1;
                    }
                    _ => return Err(self.error(self.pos, "invalid or unclosed quoted CSV field")),
                }
            }
        } else {
            while let Some(c) = self
                .current()
                .filter(|c| (' '..='~').contains(c) && *c != '"' && *c != ',')
            {
                text.push(c);
                self.pos += 1;
            }
        }
        if text.is_empty() {
            Err(self.error(start, "expected a nonempty CSV field"))
        } else {
            Ok(text)
        }
    }
}

// Mermaid uses parseFloat, so characters after a numeric prefix do not change the weight.
fn numeric_prefix(text: &str) -> Option<f64> {
    let bytes = text.as_bytes();
    let digits = |start| -> usize {
        bytes[start..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(start);
    let mut end = start + whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits(end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return None;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let exponent = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let count = digits(exponent);
        if count > 0 {
            end = exponent + count;
        }
    }
    text[..end].parse().ok()
}
