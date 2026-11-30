use std::collections::HashSet;

use super::{Pie, Section};
use crate::config::DiagramConfig;
use crate::purify;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

/// Parses a Mermaid 12.3 pie chart, including front matter and directives.
pub fn parse(src: &str) -> Result<Pie> {
    let split = source::split(src);
    let config =
        DiagramConfig::from_source(split.front_matter.as_deref(), &split.directives, "pie");
    let source = Prepared::new(src);
    let mut parser = Parser {
        source: &source,
        pos: 0,
    };
    parser.space();
    if !parser.keyword("pie") {
        return Err(parser.error("expected `pie` header"));
    }
    parser.space();
    let mut pie = Pie {
        show_data: parser.keyword("showData"),
        config,
        ..Pie::default()
    };
    let mut seen = HashSet::new();
    loop {
        parser.space();
        parser.comment();
        match parser.peek() {
            None => break,
            Some('\n') => parser.pos += 1,
            Some('"' | '\'') => {
                let label = parser.label()?;
                parser.space();
                parser.require(':', "expected `:` after slice label")?;
                parser.space();
                let value = parser.value()?;
                parser.end_of_line()?;
                if seen.insert(label.clone()) {
                    pie.sections.push(Section { label, value });
                }
            }
            _ if parser.take("accDescr") => {
                parser.space();
                let descr = if parser.peek() == Some(':') {
                    parser.pos += 1;
                    parser.line_text()
                } else {
                    parser.skip(char::is_whitespace);
                    parser.require('{', "expected `:` or `{` after `accDescr`")?;
                    let start = parser.pos;
                    parser.skip(|c| c != '}');
                    let body = parser.string(start);
                    parser.require('}', "expected `}` to close `accDescr`")?;
                    body.lines()
                        .map(normalize_text)
                        .filter(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                parser.end_of_line()?;
                pie.acc_descr = nonempty(descr);
            }
            _ if parser.take("accTitle") => {
                parser.space();
                parser.require(':', "expected `:` after `accTitle`")?;
                pie.acc_title = nonempty(parser.line_text());
                parser.end_of_line()?;
            }
            _ if parser.take("title") => {
                let title = match parser.peek() {
                    Some(' ' | '\t') => parser.line_text(),
                    _ => String::new(),
                };
                pie.title = nonempty(title);
                parser.end_of_line()?;
            }
            _ => return Err(parser.error("expected a slice, title, or accessibility description")),
        }
    }
    pie.title = pie
        .title
        .as_deref()
        .or(pie.config.title.as_deref())
        .map(purify::sanitize)
        .and_then(nonempty);
    pie.acc_title = pie
        .acc_title
        .as_deref()
        .map(|text| purify::sanitize(text).trim_start().to_owned())
        .and_then(nonempty);
    pie.acc_descr = pie
        .acc_descr
        .as_deref()
        .map(purify::sanitize)
        .and_then(nonempty);
    Ok(pie)
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.source.text.get(self.pos).copied()
    }

    fn take(&mut self, text: &str) -> bool {
        let len = text.chars().count();
        if self.source.text[self.pos..]
            .iter()
            .take(len)
            .copied()
            .eq(text.chars())
        {
            self.pos += len;
            true
        } else {
            false
        }
    }

    fn keyword(&mut self, text: &str) -> bool {
        let start = self.pos;
        if self.take(text) {
            if self.peek().map_or(true, char::is_whitespace) || self.starts_comment() {
                return true;
            }
            self.pos = start;
        }
        false
    }

    fn starts_comment(&self) -> bool {
        self.source.text[self.pos..].starts_with(&['%', '%'])
    }

    fn skip(&mut self, predicate: impl Fn(char) -> bool) {
        self.pos += self.source.text[self.pos..]
            .iter()
            .copied()
            .take_while(|&c| predicate(c))
            .count();
    }

    fn space(&mut self) {
        self.skip(|c| matches!(c, ' ' | '\t'));
    }

    fn comment(&mut self) {
        if self.starts_comment() {
            self.skip(|c| c != '\n');
        }
    }

    fn require(&mut self, expected: char, message: &str) -> Result<()> {
        if self.peek() != Some(expected) {
            return Err(self.error(message));
        }
        self.pos += 1;
        Ok(())
    }

    fn end_of_line(&mut self) -> Result<()> {
        self.space();
        self.comment();
        if self.peek().is_some() {
            self.require('\n', "expected end of line")?;
        }
        Ok(())
    }

    fn error(&self, message: impl Into<String>) -> Error {
        let (line, column) = self.source.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn string(&self, from: usize) -> String {
        self.source.text[from..self.pos].iter().collect()
    }

    fn line_text(&mut self) -> String {
        let start = self.pos;
        while self.peek().is_some_and(|c| c != '\n') && !self.starts_comment() {
            self.pos += 1;
        }
        normalize_text(&self.string(start))
    }

    fn label(&mut self) -> Result<String> {
        let quote = self.peek().expect("label starts with a quote");
        self.pos += 1;
        let mut label = String::new();
        while let Some(c) = self.peek() {
            self.pos += 1;
            if c == quote {
                return Ok(label);
            }
            if c == '\\' {
                let Some(escaped) = self
                    .peek()
                    .filter(|c| !matches!(c, '\n' | '\u{2028}' | '\u{2029}'))
                else {
                    break;
                };
                self.pos += 1;
                label.push(match escaped {
                    '0' => '\0',
                    'b' => '\u{8}',
                    't' => '\t',
                    'n' => '\n',
                    'v' => '\u{b}',
                    'f' => '\u{c}',
                    'r' => '\r',
                    other => other,
                });
            } else {
                label.push(c);
            }
        }
        Err(self.error("unterminated slice label"))
    }

    fn value(&mut self) -> Result<f64> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        let integer = self.pos;
        self.skip(|c| c.is_ascii_digit());
        if self.pos == integer {
            return Err(self.error("expected a slice value"));
        }
        if self.peek() == Some('.') {
            self.pos += 1;
            let fraction = self.pos;
            self.skip(|c| c.is_ascii_digit());
            if self.pos == fraction {
                return Err(self.error("expected digits after the decimal point"));
            }
        } else if self.pos > integer + 1 && self.source.text[integer] == '0' {
            return Err(self.error("integer slice values cannot start with zero"));
        }
        let value = self
            .string(start)
            .parse::<f64>()
            .map_err(|_| self.error("invalid slice value"))?;
        if value < 0.0 {
            let (line, column) = self.source.line_col(start);
            return Err(Error::new(
                ErrorKind::Syntax,
                line,
                column,
                "negative slice values are not allowed",
            ));
        }
        Ok(value)
    }
}

fn nonempty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

fn normalize_text(text: &str) -> String {
    let mut output = String::new();
    let mut spaces = None;
    for c in text.trim().chars() {
        if matches!(c, ' ' | '\t') {
            spaces = Some(if spaces.is_some() { ' ' } else { c });
        } else {
            output.extend(spaces.take());
            output.push(c);
        }
    }
    output
}
