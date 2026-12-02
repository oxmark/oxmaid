use std::collections::BTreeMap;

use super::{Axis, Curve, Graticule, Options, Radar};
use crate::config::DiagramConfig;
use crate::purify;
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{Error, ErrorKind, Result};

// Mermaid draws every tick; this only guards against absurd counts.
const MAX_TICKS: f64 = 1000.0;

type NamedEntries = BTreeMap<String, f64>;

/// Parses a Mermaid 12.3 Radar source.
pub fn parse(src: &str) -> Result<Radar> {
    let parts = source::split(src);
    let config =
        DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "radar");
    let source = Prepared::new(src);
    let mut p = Parser {
        source: &source,
        pos: 0,
    };
    p.newlines();
    let mut chart = Radar {
        config,
        ..Radar::default()
    };
    if p.starts_with("radar-beta:") {
        p.pos += "radar-beta:".len();
    } else if p.starts_with("radar-beta") {
        p.pos += "radar-beta".len();
        if !matches!(p.current(), Some(c) if c.is_whitespace()) && !p.starts_with("%%") {
            return Err(p.error("expected a Radar header"));
        }
        p.eat(':');
    } else {
        return Err(p.error("expected a Radar header"));
    }

    let mut curves = Vec::new();
    loop {
        p.newlines();
        if p.current().is_none() {
            break;
        }
        if p.starts_with("title") {
            p.pos += "title".len();
            if matches!(p.current(), Some(c) if !matches!(c, ' ' | '\t' | '\n'))
                && !p.starts_with("%%")
            {
                return Err(p.error("expected whitespace after title"));
            }
            chart.title = p.line_text();
        } else if p.starts_with("accTitle") {
            p.pos += "accTitle".len();
            p.expect(':')?;
            chart.acc_title = p.line_text();
        } else if p.starts_with("accDescr") {
            p.pos += "accDescr".len();
            chart.acc_descr = p.description()?;
        } else {
            let start = p.pos;
            let keyword = p.word();
            match keyword.as_str() {
                "axis" => loop {
                    let (name, label) = p.name_and_label()?;
                    chart.axes.push(Axis { name, label });
                    if !p.eat(',') {
                        break;
                    }
                },
                "curve" => loop {
                    curves.push(p.curve()?);
                    if !p.eat(',') {
                        break;
                    }
                },
                option if is_option(option) => {
                    p.option(option, &mut chart.options)?;
                    while p.eat(',') {
                        let option = p.word();
                        p.option(&option, &mut chart.options)?;
                    }
                }
                _ => {
                    return Err(p.error_at(start, "expected an axis, curve, title or Radar option"))
                }
            }
        }
    }
    for (mut curve, named, start) in curves {
        if let Some(named) = named {
            if chart.axes.is_empty() {
                return Err(p.error_at(start, "named entries require axis declarations"));
            }
            for axis in &chart.axes {
                let value = named.get(&axis.name).ok_or_else(|| {
                    p.error_at(start, format!("missing entry for axis {}", axis.label))
                })?;
                curve.entries.push(*value);
            }
        }
        chart.curves.push(curve);
    }
    if chart.title.is_none() {
        chart.title = chart.config.title.as_deref().and_then(clean_text);
    }
    Ok(chart)
}

fn is_option(word: &str) -> bool {
    matches!(word, "showLegend" | "ticks" | "max" | "min" | "graticule")
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.source.text.get(self.pos).copied()
    }

    fn starts_with(&self, s: &str) -> bool {
        let mut input = self.source.text[self.pos..].iter().copied();
        s.chars().all(|c| input.next() == Some(c))
    }

    fn eat_word(&mut self, word: &str) -> bool {
        self.spaces();
        if self.starts_with(word) {
            self.pos += word.len();
            true
        } else {
            false
        }
    }

    fn spaces(&mut self) {
        while matches!(self.current(), Some(' ' | '\t')) {
            self.pos += 1;
        }
        if self.starts_with("%%") {
            while !matches!(self.current(), None | Some('\n')) {
                self.pos += 1;
            }
        }
    }

    fn newlines(&mut self) {
        while self.eat('\n') {}
    }

    fn eat(&mut self, c: char) -> bool {
        self.spaces();
        if self.current() == Some(c) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.error(format!("expected `{c}`")))
        }
    }

    fn error(&self, message: impl Into<String>) -> Error {
        self.error_at(self.pos, message)
    }

    fn error_at(&self, pos: usize, message: impl Into<String>) -> Error {
        let (line, column) = self.source.line_col(pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn word(&mut self) -> String {
        self.spaces();
        let start = self.pos;
        while matches!(self.current(), Some(c) if c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        {
            self.pos += 1;
        }
        self.source.text[start..self.pos].iter().collect()
    }

    fn id(&mut self) -> Result<String> {
        self.spaces();
        let start = self.pos;
        let word = self.word();
        let mut tail = self.source.text[self.pos..].iter().copied();
        let next = tail.by_ref().find(|c| !matches!(c, ' ' | '\t'));
        let first_nonspace = next
            .filter(|c| !c.is_whitespace())
            .or_else(|| tail.find(|c| !c.is_whitespace()));
        let metadata = matches!(word.as_str(), "accTitle" | "accDescr") && next == Some(':')
            || word == "accDescr" && first_nonspace == Some('{');
        let reserved = ["title", "true", "false", "circle", "polygon"]
            .iter()
            .any(|prefix| word.starts_with(prefix));
        if !matches!(word.as_bytes().first(), Some(b) if b.is_ascii_alphabetic() || *b == b'_')
            || word.ends_with('-')
            || metadata
            || reserved
            || is_option(&word)
            || matches!(word.as_str(), "axis" | "curve" | "radar-beta")
        {
            return Err(self.error_at(start, "expected an axis or curve identifier"));
        }
        Ok(word)
    }

    fn name_and_label(&mut self) -> Result<(String, String)> {
        let name = self.id()?;
        let label = if self.eat('[') {
            let label = self.quoted()?;
            self.expect(']')?;
            label
        } else {
            name.clone()
        };
        Ok((name, label))
    }

    fn quoted(&mut self) -> Result<String> {
        self.spaces();
        let start = self.pos;
        let Some(quote @ ('"' | '\'')) = self.current() else {
            return Err(self.error("expected a quoted label"));
        };
        self.pos += 1;
        let mut label = String::new();
        while let Some(c) = self.current() {
            self.pos += 1;
            match c {
                c if c == quote => return Ok(decode_entity_markers(&label).into_owned()),
                '\\' => {
                    let Some(c) = self
                        .current()
                        .filter(|c| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
                    else {
                        break;
                    };
                    self.pos += 1;
                    label.push(match c {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '0' => '\0',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'v' => '\u{b}',
                        c => c,
                    });
                }
                c => label.push(c),
            }
        }
        Err(self.error_at(start, "unterminated quoted label"))
    }

    fn number(&mut self) -> Result<f64> {
        self.spaces();
        let start = self.pos;
        while matches!(self.current(), Some('0'..='9')) {
            self.pos += 1;
        }
        let digits = self.pos - start;
        let mut fraction = false;
        if digits > 0 && self.current() == Some('.') {
            self.pos += 1;
            let start_fraction = self.pos;
            while matches!(self.current(), Some('0'..='9')) {
                self.pos += 1;
            }
            fraction = self.pos > start_fraction;
            if !fraction {
                return Err(self.error("expected digits after the decimal point"));
            }
        }
        if digits > 1 && self.source.text[start] == '0' && !fraction {
            return Err(self.error_at(start + 1, "unexpected leading zero in integer"));
        }
        self.source.text[start..self.pos]
            .iter()
            .collect::<String>()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| self.error_at(start, "expected a finite nonnegative number"))
    }

    fn curve(&mut self) -> Result<(Curve, Option<NamedEntries>, usize)> {
        self.spaces();
        let start = self.pos;
        let (name, label) = self.name_and_label()?;
        self.expect('{')?;
        self.newlines();
        let mut entries = Vec::new();
        let mut named = if matches!(self.current(), Some('0'..='9')) {
            None
        } else {
            Some(NamedEntries::new())
        };
        loop {
            if let Some(named) = &mut named {
                let id = self.id()?;
                self.eat(':');
                let value = self.number()?;
                named.entry(id).or_insert(value);
            } else {
                entries.push(self.number()?);
            }
            if !self.eat(',') {
                break;
            }
            self.newlines();
        }
        self.newlines();
        self.expect('}')?;
        Ok((
            Curve {
                name,
                label,
                entries,
            },
            named,
            start,
        ))
    }

    fn option(&mut self, key: &str, options: &mut Options) -> Result<()> {
        match key {
            "showLegend" => {
                self.spaces();
                let start = self.pos;
                options.show_legend = if self.eat_word("true") {
                    true
                } else if self.eat_word("false") {
                    false
                } else {
                    return Err(self.error_at(start, "expected `true` or `false`"));
                };
            }
            "ticks" => options.ticks = self.number()?.min(MAX_TICKS),
            "max" => options.max = Some(self.number()?),
            "min" => options.min = self.number()?,
            "graticule" => {
                self.spaces();
                let start = self.pos;
                options.graticule = if self.eat_word("circle") {
                    Graticule::Circle
                } else if self.eat_word("polygon") {
                    Graticule::Polygon
                } else {
                    return Err(self.error_at(start, "expected `circle` or `polygon`"));
                };
            }
            _ => return Err(self.error("expected a Radar option after the comma")),
        }
        Ok(())
    }

    fn line_text(&mut self) -> Option<String> {
        let start = self.pos;
        while !matches!(self.current(), None | Some('\n')) && !self.starts_with("%%") {
            self.pos += 1;
        }
        clean_text(&normalize_text(
            &self.source.text[start..self.pos].iter().collect::<String>(),
        ))
    }

    fn description(&mut self) -> Result<Option<String>> {
        if self.eat(':') {
            return Ok(self.line_text());
        }
        self.newlines();
        self.expect('{')?;
        let start = self.pos;
        while !matches!(self.current(), None | Some('}')) {
            self.pos += 1;
        }
        let body: String = self.source.text[start..self.pos].iter().collect();
        self.expect('}')?;
        self.spaces();
        if !matches!(self.current(), None | Some('\n')) {
            return Err(self.error("expected a newline after the accessible description"));
        }
        let cleaned = body
            .lines()
            .map(normalize_text)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        Ok(clean_text(&cleaned))
    }
}

fn normalize_text(text: &str) -> String {
    let mut text = text.trim().chars().peekable();
    let mut out = String::new();
    while let Some(c) = text.next() {
        if matches!(c, ' ' | '\t') && matches!(text.peek(), Some(' ' | '\t')) {
            while matches!(text.peek(), Some(' ' | '\t')) {
                text.next();
            }
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

fn clean_text(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| decode_entity_markers(&purify::sanitize(text)).into_owned())
}
