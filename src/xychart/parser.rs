use super::{Axis, Domain, Orientation, Plot, PlotKind, Point, Position, XYChart};
use crate::config::{DiagramConfig, Value};
use crate::purify::sanitize;
use crate::source::{self, Prepared};
use crate::{Error, ErrorKind, Result};

/// Parses a Mermaid XY chart, including its optional chart configuration.
pub fn parse(src: &str) -> Result<XYChart> {
    let split = source::split(src);
    let config =
        DiagramConfig::from_source(split.front_matter.as_deref(), &split.directives, "xyChart");
    let source = Prepared::new(src);
    let mut parser = Parser {
        source: &source,
        pos: 0,
    };
    parser.spacing();
    if !parser.take("xychart-beta") && !parser.take("xychart") {
        return Err(parser.error("expected `xychart` or `xychart-beta` header"));
    }
    let mut chart = XYChart {
        orientation: if config
            .lookup("xyChart", "chartOrientation")
            .and_then(Value::as_str)
            == Some("horizontal")
        {
            Orientation::Horizontal
        } else {
            Orientation::Vertical
        },
        x_axis: Axis {
            title: String::new(),
            domain: Domain::Categories(Vec::new()),
        },
        y_axis: Axis {
            title: String::new(),
            domain: Domain::Range {
                min: f64::INFINITY,
                max: f64::NEG_INFINITY,
            },
        },
        title: config.title.as_deref().map(sanitize).unwrap_or_default(),
        acc_title: String::new(),
        acc_descr: String::new(),
        plots: Vec::new(),
        config,
    };
    let mut x_set = false;
    let mut y_set = false;
    loop {
        parser.horizontal_space();
        let begin = parser.pos;
        if parser.take("horizontal") {
            chart.orientation = if parser.string(begin) == "horizontal" {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            };
        } else if parser.take("vertical") {
            chart.orientation = Orientation::Vertical;
        }
        parser.spacing();
        if !parser.take("xychart-beta") && !parser.take("xychart") {
            break;
        }
    }
    loop {
        parser.spacing();
        if parser.peek().is_none() {
            break;
        }
        if parser.take("accTitle") {
            chart.acc_title = parser.metadata(false)?;
        } else if parser.take("accDescr") {
            chart.acc_descr = parser.metadata(true)?;
        } else if parser.take("title") {
            chart.title = parser
                .text(Context::Plain)?
                .ok_or_else(|| parser.error("expected a title"))?;
        } else if parser.take("x-axis") {
            let (title, data) = parser.axis(true)?;
            chart.x_axis.title = title;
            if let Some(data) = data {
                chart.x_axis.domain = data;
                x_set = true;
            }
        } else if parser.take("y-axis") {
            let (title, data) = parser.axis(false)?;
            chart.y_axis.title = title;
            if let Some(data) = data {
                chart.y_axis.domain = data;
                y_set = true;
            }
        } else {
            let kind = if parser.take("line") {
                PlotKind::Line
            } else if parser.take("bar") {
                PlotKind::Bar
            } else {
                return Err(parser.error("expected an axis, line, bar or title"));
            };
            let title = parser.text(Context::Plot)?.unwrap_or_default();
            let mut data = parser.plot_data(kind)?;
            if !x_set {
                chart.x_axis.domain = Domain::Range {
                    min: 1.0,
                    max: data.len() as f64,
                };
                x_set = true;
            }
            if let Domain::Categories(labels) = &chart.x_axis.domain {
                data.truncate(labels.len());
            }
            if !y_set {
                if let Domain::Range { min, max } = &mut chart.y_axis.domain {
                    for &(n, _) in &data {
                        *min = min.min(n);
                        *max = max.max(n);
                    }
                }
            }
            let intervals = data.len().saturating_sub(1);
            let points = data
                .into_iter()
                .enumerate()
                .map(|(i, (y, label))| {
                    let x = match &chart.x_axis.domain {
                        Domain::Categories(labels) => Position::Category(labels[i].clone()),
                        Domain::Range { min, .. } if intervals == 0 => Position::Number(*min),
                        Domain::Range { min, max } => {
                            Position::Number(min + i as f64 * ((max - min) / intervals as f64))
                        }
                    };
                    Point { x, y, label }
                })
                .collect();
            chart.plots.push(Plot {
                kind,
                title,
                points,
            });
        }
    }
    Ok(chart)
}

#[derive(Clone, Copy)]
enum Context {
    Plain,
    Axis,
    Plot,
    Category,
}

struct Parser<'a> {
    source: &'a Prepared,
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.source.text.get(self.pos).copied()
    }

    fn at(&self, value: &str) -> bool {
        self.source
            .text
            .get(self.pos..self.pos + value.len())
            .is_some_and(|text| {
                text.iter()
                    .zip(value.chars())
                    .all(|(a, b)| a.eq_ignore_ascii_case(&b))
            })
    }

    fn take(&mut self, value: &str) -> bool {
        let matches = self.at(value);
        if matches {
            self.pos += value.len();
        }
        matches
    }

    fn skip(&mut self, predicate: impl Fn(char) -> bool) {
        self.pos += self.source.text[self.pos..]
            .iter()
            .copied()
            .take_while(|&c| predicate(c))
            .count();
    }

    fn horizontal_space(&mut self) {
        self.skip(|c| c != '\n' && c.is_whitespace());
        if self.at("%%") {
            self.skip(|c| c != '\n');
        }
    }

    fn spacing(&mut self) {
        loop {
            let pos = self.pos;
            self.skip(|c| c == ';' || c.is_whitespace());
            if self.at("%%") {
                self.skip(|c| c != '\n');
            }
            if pos == self.pos {
                break;
            }
        }
    }

    fn error(&self, message: &str) -> Error {
        let (line, column) = self.source.line_col(self.pos);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn require(&mut self, value: &str, error: &str) -> Result<()> {
        if self.take(value) {
            Ok(())
        } else {
            Err(self.error(error))
        }
    }

    fn string(&self, start: usize) -> String {
        self.source.text[start..self.pos].iter().collect()
    }

    fn quoted(&mut self, markdown: bool) -> Result<Option<String>> {
        let start = self.pos;
        let terminator = if markdown { "`\"" } else { "\"" };
        while self.peek().is_some_and(|c| !markdown || c != '\n') && !self.at(terminator) {
            self.pos += 1;
        }
        let text = (self.pos > start).then(|| sanitize(self.string(start).trim()));
        self.require(terminator, "unclosed quoted text")?;
        Ok(text)
    }

    fn metadata(&mut self, allow_block: bool) -> Result<String> {
        self.skip(char::is_whitespace);
        let block = allow_block && self.take("{");
        if !block {
            self.require(":", "expected `:` after accessibility key")?;
        }
        self.skip(char::is_whitespace);
        let start = self.pos;
        self.skip(|c| c != if block { '}' } else { '\n' });
        let mut text = sanitize(self.string(start).trim());
        if block {
            self.require("}", "unclosed accessibility description")?;
        }
        if allow_block {
            text = text
                .split('\n')
                .map(str::trim_start)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
        }
        Ok(text)
    }

    fn text(&mut self, context: Context) -> Result<Option<String>> {
        loop {
            self.horizontal_space();
            let markdown = self.take("\"`");
            if !markdown && !self.take("\"") {
                break;
            }
            if let Some(text) = self.quoted(markdown)? {
                return Ok(Some(text));
            }
        }
        let mut text = String::new();
        loop {
            if [
                "title",
                "accTitle",
                "accDescr",
                "xychart",
                "horizontal",
                "vertical",
                "x-axis",
                "y-axis",
                "line",
                "bar",
            ]
            .iter()
            .any(|key| self.at(key))
            {
                break;
            }
            let start = self.pos;
            if matches!(context, Context::Axis) && self.number_token().is_some() {
                self.pos = start;
                break;
            }
            self.pos = start;
            match self.peek() {
                Some(c) if c.is_ascii_alphabetic() => self.skip(|c| c.is_ascii_alphabetic()),
                Some(c) if c.is_ascii_digit() => self.skip(|c| c.is_ascii_digit()),
                Some('&' | '+' | '=' | '*' | '.' | '#' | '-' | '_') if !self.at("-->") => {
                    self.pos += 1
                }
                _ => break,
            }
            text.push_str(&self.string(start));
            self.horizontal_space();
        }
        Ok((!text.is_empty()).then(|| sanitize(&text)))
    }

    fn number_token(&mut self) -> Option<String> {
        let start = self.pos;
        if matches!(self.peek(), Some('+' | '-')) {
            self.pos += 1;
        }
        let integer = self.pos;
        self.skip(|c| c.is_ascii_digit());
        let integer_digits = self.pos > integer;
        if self.peek() == Some('.')
            && self
                .source
                .text
                .get(self.pos + 1)
                .is_some_and(|c| c.is_ascii_digit())
        {
            self.pos += 1;
            self.skip(|c| c.is_ascii_digit());
        } else if !integer_digits {
            self.pos = start;
            return None;
        }
        Some(self.string(start))
    }

    fn number(&mut self) -> Result<f64> {
        self.horizontal_space();
        self.number_token()
            .and_then(|s| s.parse().ok())
            .filter(|n: &f64| n.is_finite())
            .ok_or_else(|| self.error("expected a finite decimal number"))
    }

    fn axis(&mut self, allow_categories: bool) -> Result<(String, Option<Domain>)> {
        let title = self.text(Context::Axis)?;
        self.horizontal_space();
        let domain = if allow_categories && self.take("[") {
            let categories = self.list(|parser| {
                parser
                    .text(Context::Category)?
                    .ok_or_else(|| parser.error("expected a category name"))
            })?;
            Some(Domain::Categories(categories))
        } else if title.is_none() || matches!(self.peek(), Some('+' | '-' | '.' | '0'..='9')) {
            let min = self.number()?;
            self.horizontal_space();
            self.require("-->", "expected `-->` in axis range")?;
            let max = self.number()?;
            Some(Domain::Range { min, max })
        } else {
            None
        };
        Ok((title.unwrap_or_default(), domain))
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut values = Vec::new();
        loop {
            values.push(item(self)?);
            self.horizontal_space();
            if self.take("]") {
                return Ok(values);
            }
            self.require(",", "expected `,` or `]` in list")?;
        }
    }

    fn plot_data(&mut self, kind: PlotKind) -> Result<Vec<(f64, String)>> {
        self.horizontal_space();
        self.require("[", "expected `[` before plot data")?;
        self.list(|parser| {
            let value = parser.number()?;
            parser.horizontal_space();
            let label = if parser.take("\"") {
                parser.quoted(false)?.unwrap_or_default()
            } else {
                String::new()
            };
            Ok((
                value,
                if kind == PlotKind::Line {
                    label
                } else {
                    String::new()
                },
            ))
        })
    }
}
