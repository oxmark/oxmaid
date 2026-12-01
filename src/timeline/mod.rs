//! Chronological timelines with optional sections and events.

mod render;
mod style;

use crate::config::DiagramConfig;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

pub use render::render;

/// The orientation of the timeline axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    LeftToRight,
    TopDown,
}

/// A parsed chronology. Sections and periods are kept in declaration order.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Timeline {
    pub direction: Direction,
    pub sections: Vec<String>,
    pub periods: Vec<Period>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}

/// A time period and its events, in source order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Period {
    pub label: String,
    pub section: Option<String>,
    pub events: Vec<String>,
}

/// Parses a Mermaid timeline.
pub fn parse(src: &str) -> Result<Timeline> {
    let source = source::split(src);
    let config = DiagramConfig::from_source(
        source.front_matter.as_deref(),
        &source.directives,
        "timeline",
    );
    let mut parser = Parser {
        input: Prepared::new(src),
        pos: 0,
    };
    if !parser.keyword("timeline") {
        return Err(parser.error("expected a timeline header"));
    }
    parser.pos += "timeline".len();
    let start = parser.pos;
    parser.advance_while(|c| matches!(c, ' ' | '\t'));
    let direction = if parser.pos > start && parser.keyword("td") {
        parser.pos += 2;
        Direction::TopDown
    } else {
        if parser.pos > start && parser.keyword("lr") {
            parser.pos += 2;
        }
        Direction::LeftToRight
    };
    let mut timeline = Timeline {
        direction,
        // Mermaid's timeline database has no `setDiagramTitle`, so a front
        // matter title is not drawn.
        title: None,
        acc_title: None,
        acc_descr: None,
        sections: Vec::new(),
        periods: Vec::new(),
        config,
    };
    while let Some(c) = parser.current() {
        if c.is_whitespace() {
            parser.advance_while(char::is_whitespace);
        } else if c == '#' || parser.comment_start() {
            parser.advance_while(|c| c != '\n');
        } else if let Some(title) = parser.statement("title", false) {
            timeline.title = Some(title);
        } else if let Some(value) = parser.accessibility("accTitle", false)? {
            timeline.acc_title = Some(value);
        } else if let Some(value) = parser.accessibility("accDescr", true)? {
            timeline.acc_descr = Some(value);
        } else if let Some(section) = parser.statement("section", true) {
            timeline.sections.push(section);
        } else if c == ':' {
            let Some(period) = timeline.periods.last_mut() else {
                return Err(parser.error("event must follow a time period"));
            };
            period.events.push(parser.event()?);
        } else {
            let start = parser.pos;
            parser.advance_while(|c| !matches!(c, '#' | ':' | '\n'));
            timeline.periods.push(Period {
                label: parser.text(start),
                section: timeline.sections.last().cloned(),
                events: Vec::new(),
            });
        }
    }
    Ok(timeline)
}

struct Parser {
    input: Prepared,
    pos: usize,
}

impl Parser {
    fn current(&self) -> Option<char> {
        self.input.text.get(self.pos).copied()
    }

    fn prefix(&self, literal: &str) -> bool {
        let mut tail = self.input.text[self.pos..].iter().copied();
        literal.chars().all(|c| {
            tail.next()
                .is_some_and(|next| next.eq_ignore_ascii_case(&c))
        })
    }

    fn keyword(&self, literal: &str) -> bool {
        self.prefix(literal)
            && !self
                .input
                .text
                .get(self.pos + literal.len())
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
    }

    fn advance_while(&mut self, predicate: impl Fn(char) -> bool) {
        self.pos += self.input.text[self.pos..]
            .iter()
            .take_while(|&&c| predicate(c))
            .count();
    }

    fn text(&self, start: usize) -> String {
        self.input.text[start..self.pos].iter().collect()
    }

    fn error(&self, message: &str) -> Error {
        let (line, column) = self.input.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn comment_start(&self) -> bool {
        let tail = &self.input.text[self.pos..];
        tail.starts_with(&['%', '%']) || (tail[0] != '}' && tail[1..].starts_with(&['%', '%']))
    }

    fn statement(&mut self, keyword: &str, stop_at_colon: bool) -> Option<String> {
        let start = self.pos + keyword.len() + 1;
        if !self.prefix(keyword)
            || !self
                .input
                .text
                .get(start - 1)
                .is_some_and(|c| c.is_whitespace())
            || !self
                .input
                .text
                .get(start)
                .is_some_and(|&c| c != '\n' && !(stop_at_colon && c == ':'))
        {
            return None;
        }
        self.pos = start;
        self.advance_while(|c| c != '\n' && !(stop_at_colon && c == ':'));
        Some(self.text(start))
    }

    fn accessibility(&mut self, keyword: &str, description: bool) -> Result<Option<String>> {
        if !self.prefix(keyword) {
            return Ok(None);
        }
        let before = self.pos;
        self.pos += keyword.len();
        self.advance_while(char::is_whitespace);
        let multiline = match self.current() {
            Some(':') => false,
            Some('{') if description => true,
            _ => {
                self.pos = before;
                return Ok(None);
            }
        };
        self.pos += 1;
        self.advance_while(char::is_whitespace);
        let start = self.pos;
        self.advance_while(|c| c != if multiline { '}' } else { '\n' });
        let value = self.text(start);
        if multiline {
            if self.current() != Some('}') {
                return Err(self.error("unclosed accDescr block"));
            }
            self.pos += 1;
        }
        let value = if description {
            value
                .trim()
                .lines()
                .map(str::trim_start)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            value.trim().to_owned()
        };
        Ok(Some(value))
    }

    fn event(&mut self) -> Result<String> {
        if !self
            .input
            .text
            .get(self.pos + 1)
            .is_some_and(|c| c.is_whitespace())
        {
            return Err(self.error("expected whitespace after ':'"));
        }
        self.pos += 2;
        let start = self.pos;
        while let Some(c) = self.current() {
            if c == '\n'
                || (c == ':'
                    && self
                        .input
                        .text
                        .get(self.pos + 1)
                        .is_some_and(|c| c.is_whitespace()))
            {
                break;
            }
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.error("expected an event after ':'"));
        }
        Ok(self.text(start))
    }
}
