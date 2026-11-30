use super::{Journey, Task};
use crate::config::DiagramConfig;
use crate::source::{self, decode_entity_markers, Prepared};
use crate::{purify, Error, ErrorKind, Result};

/// Parses a Mermaid 12.3 User Journey source.
pub fn parse(src: &str) -> Result<Journey> {
    let parts = source::split(src);
    let config =
        DiagramConfig::from_source(parts.front_matter.as_deref(), &parts.directives, "journey");
    let prepared = Prepared::new(src);
    let mut p = Parser {
        src: &prepared,
        pos: 0,
    };
    p.skip_layout();
    if !p.starts("journey")
        || p.src
            .text
            .get(p.pos + "journey".len())
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
    {
        return Err(p.error("expected a Journey header"));
    }
    p.pos += "journey".len();
    let mut chart = Journey {
        title: config.title.as_deref().map(metadata),
        config,
        ..Journey::default()
    };

    loop {
        p.skip_layout();
        if p.current().is_none() {
            break;
        }
        if let Some(title) = p.statement("title", false) {
            chart.title = Some(metadata(&title));
        } else if let Some(section) = p.statement("section", true) {
            chart
                .sections
                .push(decode_entity_markers(&section).into_owned());
        } else if let Some(delimiter) = p.accessibility_marker("accTitle", false) {
            debug_assert_eq!(delimiter, ':');
            let title = p.take_until(&['\n']);
            chart.acc_title = Some(metadata(title.trim_matches(js_space)));
        } else if let Some(delimiter) = p.accessibility_marker("accDescr", true) {
            let descr = if delimiter == '{' {
                let descr = p.take_until(&['}']);
                if p.current() == Some('}') {
                    p.pos += 1;
                } else {
                    return Err(p.error("unterminated accessible description"));
                }
                descr
            } else {
                p.take_until(&['\n'])
            };
            let descr = descr
                .trim_matches(js_space)
                .split('\n')
                .map(|line| line.trim_start_matches(js_space))
                .collect::<Vec<_>>()
                .join("\n");
            chart.acc_descr = Some(metadata(&descr));
        } else {
            let start = p.pos;
            let label = p.take_until(&[':', '#', '\n', ';']);
            if label.is_empty() || p.current() != Some(':') {
                return Err(p.error_at(start, "expected a task name followed by a colon and score"));
            }
            p.pos += 1;
            let value = p.take_until(&['#', '\n', ';']);
            if value.is_empty() {
                return Err(p.error("expected a task score"));
            }
            let mut parts = value.split(':');
            let score = number(parts.next().unwrap_or_default());
            let actors = parts
                .next()
                .map(|part| {
                    part.split(',')
                        .map(|actor| {
                            decode_entity_markers(actor.trim_matches(js_space)).into_owned()
                        })
                        .collect()
                })
                .unwrap_or_default();
            chart.tasks.push(Task {
                label: decode_entity_markers(&label).into_owned(),
                section: chart.sections.len().checked_sub(1),
                score,
                actors,
            });
        }
    }
    Ok(chart)
}

fn metadata(s: &str) -> String {
    decode_entity_markers(&purify::sanitize(s)).into_owned()
}

fn number(text: &str) -> Option<f64> {
    let text = text.trim_matches(js_space);
    if text.is_empty() {
        return Some(0.0);
    }
    let radix = match text.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => return text.parse::<f64>().ok().filter(|v| v.is_finite()),
    };
    let digits = &text[2..];
    if digits.is_empty() {
        return None;
    }
    digits
        .chars()
        .try_fold(0.0, |sum, c| {
            c.to_digit(radix)
                .map(|digit| sum * f64::from(radix) + f64::from(digit))
        })
        .filter(|v| v.is_finite())
}

fn js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

struct Parser<'a> {
    src: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn current(&self) -> Option<char> {
        self.src.text.get(self.pos).copied()
    }

    fn starts(&self, keyword: &str) -> bool {
        let mut tail = self.src.text[self.pos..].iter();
        keyword.chars().all(|c| {
            tail.next()
                .is_some_and(|other| other.eq_ignore_ascii_case(&c))
        })
    }

    fn take_until(&mut self, stops: &[char]) -> String {
        let start = self.pos;
        while self.current().is_some_and(|c| !stops.contains(&c)) {
            self.pos += 1;
        }
        self.src.text[start..self.pos].iter().collect()
    }

    fn skip_layout(&mut self) {
        loop {
            while self.current().is_some_and(js_space) {
                self.pos += 1;
            }
            let tail = &self.src.text[self.pos..];
            let comment = tail.starts_with(&['#'])
                || (tail.starts_with(&['%', '%']) && !tail.starts_with(&['%', '%', '{']))
                || matches!(tail, [c, '%', '%', ..] if *c != '}');
            if !comment {
                break;
            }
            while !matches!(self.current(), None | Some('\n')) {
                self.pos += 1;
            }
        }
    }

    fn statement(&mut self, keyword: &str, section: bool) -> Option<String> {
        let postfix = self.src.text.get(self.pos + keyword.len()..)?;
        let (&first, rest) = postfix.split_first()?;
        let stop = |c| matches!(c, '#' | '\n' | ';') || section && c == ':';
        if !self.starts(keyword) || !js_space(first) || rest.first().copied().map_or(true, stop) {
            return None;
        }
        self.pos += keyword.len() + 1;
        let stops = if section {
            &['#', '\n', ';', ':'][..]
        } else {
            &['#', '\n', ';'][..]
        };
        Some(self.take_until(stops))
    }

    fn accessibility_marker(&mut self, keyword: &str, allow_block: bool) -> Option<char> {
        if !self.starts(keyword) {
            return None;
        }
        let start = self.pos;
        self.pos += keyword.len();
        while self.current().is_some_and(js_space) {
            self.pos += 1;
        }
        if let Some(c) = self
            .current()
            .filter(|&c| c == ':' || c == '{' && allow_block)
        {
            self.pos += 1;
            while self.current().is_some_and(js_space) {
                self.pos += 1;
            }
            return Some(c);
        }
        self.pos = start;
        None
    }

    fn error(&self, message: &'static str) -> Error {
        self.error_at(self.pos, message)
    }

    fn error_at(&self, pos: usize, message: &'static str) -> Error {
        let (line, column) = self.src.line_col(pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }
}
