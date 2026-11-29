//! Packet diagrams (`packet` and `packet-beta`).

use std::{borrow::Cow, fmt::Write};

use crate::config::{DiagramConfig, Value};
use crate::source::{self, decode_entity_markers, Prepared};
use crate::svg::{esc, safe_css_value};
use crate::{Error, ErrorKind, RenderOptions, Result};

const MAX_ROWS: u64 = 10_000;
// Mermaid parses bit positions as JavaScript numbers.
const MAX_BIT: u64 = 9_007_199_254_740_991;

/// A parsed packet diagram, with fields kept in declaration order.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Packet {
    pub fields: Vec<Field>,
    pub title: Option<String>,
    pub acc_title: Option<String>,
    pub acc_descr: Option<String>,
    pub config: DiagramConfig,
}

/// A contiguous field of bits. Both endpoints are inclusive.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Field {
    pub start: u64,
    pub end: u64,
    pub label: String,
}

/// Parses a Mermaid packet diagram.
pub fn parse(src: &str) -> Result<Packet> {
    let source = source::split(src);
    let config =
        DiagramConfig::from_source(source.front_matter.as_deref(), &source.directives, "packet");
    let input = Prepared::new(src);
    let mut parser = Parser { input, pos: 0 };
    if !(parser.take("packet-beta") || (parser.take("packet") && parser.word_end())) {
        return Err(parser.error_at(0, "expected a packet diagram header"));
    }
    let mut packet = Packet {
        fields: Vec::new(),
        title: config.title.clone(),
        acc_title: None,
        acc_descr: None,
        config,
    };
    let mut next_bit = 0;
    while parser.skip_layout() {
        if parser.take("title") {
            if !parser.word_end() {
                return Err(parser.error("expected whitespace after title"));
            }
            packet.title = parser
                .metadata_line()
                .or_else(|| packet.config.title.clone());
        } else if parser.take("accTitle") {
            parser.horizontal_space();
            if !parser.take(":") {
                return Err(parser.error("expected ':' after accTitle"));
            }
            packet.acc_title = parser.metadata_line();
        } else if parser.take("accDescr") {
            packet.acc_descr = parser.description()?;
        } else {
            let field = parser.field(next_bit)?;
            next_bit = field.end + 1;
            packet.fields.push(field);
        }
        parser.finish_line()?;
    }
    Ok(packet)
}

struct Parser {
    input: Prepared,
    pos: usize,
}

impl Parser {
    fn current(&self) -> Option<char> {
        self.input.text.get(self.pos).copied()
    }

    fn at(&self, text: &str) -> bool {
        let mut tail = self.input.text[self.pos..].iter().copied();
        text.chars().all(|c| tail.next() == Some(c))
    }

    fn take(&mut self, text: &str) -> bool {
        if self.at(text) {
            self.pos += text.chars().count();
            true
        } else {
            false
        }
    }

    fn word_end(&self) -> bool {
        matches!(self.current(), None | Some(' ' | '\t' | '\n')) || self.at("%%")
    }

    fn error_at(&self, at: usize, message: impl Into<String>) -> Error {
        let (line, column) = self.input.line_col(at);
        Error::new(ErrorKind::Syntax, line, column, message)
    }

    fn error(&self, message: &str) -> Error {
        self.error_at(self.pos, message)
    }

    fn horizontal_space(&mut self) {
        while matches!(self.current(), Some(' ' | '\t')) {
            self.pos += 1;
        }
    }

    fn skip_layout(&mut self) -> bool {
        loop {
            self.horizontal_space();
            if self.at("%%") {
                self.comment();
            }
            if !self.take("\n") {
                return self.current().is_some();
            }
        }
    }

    fn comment(&mut self) {
        while !matches!(self.current(), None | Some('\n')) {
            self.pos += 1;
        }
    }

    fn finish_line(&mut self) -> Result<()> {
        self.horizontal_space();
        if self.at("%%") {
            self.comment();
        }
        if self.take("\n") || self.current().is_none() {
            Ok(())
        } else {
            Err(self.error("expected end of line"))
        }
    }

    fn metadata_line(&mut self) -> Option<String> {
        let start = self.pos;
        while !matches!(self.current(), None | Some('\n')) && !self.at("%%") {
            self.pos += 1;
        }
        let line: String = self.input.text[start..self.pos].iter().collect();
        normalize_metadata(line.trim())
    }

    fn description(&mut self) -> Result<Option<String>> {
        self.horizontal_space();
        if self.take(":") {
            return Ok(self.metadata_line());
        }
        while self.current().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
        if !self.take("{") {
            return Err(self.error("expected ':' or '{' after accDescr"));
        }
        let start = self.pos;
        while !matches!(self.current(), None | Some('}')) {
            self.pos += 1;
        }
        let description: String = self.input.text[start..self.pos].iter().collect();
        if !self.take("}") {
            return Err(self.error("unclosed accDescr block"));
        }
        let lines: Vec<String> = description
            .lines()
            .filter_map(|line| normalize_metadata(line.trim()))
            .collect();
        Ok((!lines.is_empty()).then(|| lines.join("\n")))
    }

    fn integer(&mut self) -> Result<u64> {
        let start = self.pos;
        match self.current() {
            Some('0') => {
                self.pos += 1;
                return Ok(0);
            }
            Some('1'..='9') => {}
            _ => return Err(self.error("expected an unsigned bit number")),
        }
        let mut n: u64 = 0;
        while let Some(c @ '0'..='9') = self.current() {
            n = n * 10 + u64::from(c as u8 - b'0');
            if n > MAX_BIT {
                return Err(self.error_at(start, "bit number exceeds the supported range"));
            }
            self.pos += 1;
        }
        Ok(n)
    }

    fn field(&mut self, next_bit: u64) -> Result<Field> {
        let position = self.pos;
        let relative = self.take("+");
        if relative {
            self.horizontal_space();
        }
        let number = self.integer()?;
        self.horizontal_space();
        let explicit_end = if !relative && self.take("-") {
            self.horizontal_space();
            self.integer()?
        } else {
            number
        };
        self.horizontal_space();
        if !self.take(":") {
            return Err(self.error("expected ':' before packet label"));
        }
        self.horizontal_space();
        let label = self.label()?;
        let (start, end) = if relative {
            if number == 0 {
                return Err(self.error_at(position, "cannot have a zero bit field"));
            }
            (next_bit, next_bit + number - 1)
        } else {
            (number, explicit_end)
        };
        if end > MAX_BIT {
            return Err(self.error_at(position, "bit number exceeds the supported range"));
        }
        if end < start {
            return Err(self.error_at(
                position,
                format!("packet block {start} - {end} is invalid: end must be at least start"),
            ));
        }
        if start != next_bit {
            return Err(self.error_at(
                position,
                format!("packet block {start} - {end} is not contiguous: expected {next_bit}"),
            ));
        }
        Ok(Field { start, end, label })
    }

    fn label(&mut self) -> Result<String> {
        let Some(quote @ ('"' | '\'')) = self.current() else {
            return Err(self.error("expected a quoted packet label"));
        };
        let start = self.pos;
        self.pos += 1;
        let mut label = String::new();
        while let Some(c) = self.current() {
            self.pos += 1;
            if c == quote {
                return Ok(decode_entity_markers(&label).into_owned());
            }
            if c != '\\' {
                label.push(c);
                continue;
            }
            let Some(escaped) = self
                .current()
                .filter(|c| !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
            else {
                break;
            };
            self.pos += 1;
            label.push(match escaped {
                'b' => '\u{8}',
                'f' => '\u{c}',
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'v' => '\u{b}',
                '0' => '\0',
                c => c,
            });
        }
        Err(self.error_at(start, "unclosed packet label"))
    }
}

fn normalize_metadata(text: &str) -> Option<String> {
    let mut normalized = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, ' ' | '\t') && matches!(chars.peek(), Some(' ' | '\t')) {
            while matches!(chars.peek(), Some(' ' | '\t')) {
                chars.next();
            }
            normalized.push(' ');
        } else {
            normalized.push(c);
        }
    }
    (!normalized.is_empty()).then(|| decode_entity_markers(&normalized).into_owned())
}

struct Geometry {
    bits_per_row: u64,
    bit_width: f64,
    row_height: f64,
    padding_x: f64,
    padding_y: f64,
    show_bits: bool,
    descending: bool,
    use_max_width: bool,
}

impl Geometry {
    fn new(config: &DiagramConfig) -> Self {
        let lookup = |key| config.lookup("packet", key);
        let number = |key, min, default| {
            lookup(key)
                .and_then(Value::as_f64)
                .filter(|n| *n >= min && *n <= f64::MAX / (4.0 * MAX_BIT as f64))
                .unwrap_or(default)
        };
        let bits_per_row = number("bitsPerRow", 1.0, 32.0);
        let show_bits = lookup("showBits").and_then(Value::as_bool).unwrap_or(true);
        Self {
            bits_per_row: if bits_per_row.fract() == 0.0 && bits_per_row <= MAX_BIT as f64 {
                bits_per_row as u64
            } else {
                32
            },
            bit_width: number("bitWidth", 1.0, 32.0),
            row_height: number("rowHeight", 1.0, 32.0),
            padding_x: number("paddingX", 0.0, 5.0),
            padding_y: number("paddingY", 0.0, 5.0) + if show_bits { 10.0 } else { 0.0 },
            show_bits,
            descending: lookup("bitOrder").and_then(Value::as_str) == Some("descending"),
            use_max_width: lookup("useMaxWidth")
                .and_then(Value::as_bool)
                .unwrap_or(true),
        }
    }
}

fn packet_style<'a>(config: &'a DiagramConfig, key: &str, default: &'a str) -> Cow<'a, str> {
    let variables = config
        .raw
        .as_ref()
        .and_then(|raw| raw.path("themeVariables.packet"));
    match variables.and_then(|style| style.get(key)) {
        Some(Value::Str(value)) => safe_css_value(value).unwrap_or(default).into(),
        Some(Value::Num(value)) if value.is_finite() => value.to_string().into(),
        _ => default.into(),
    }
}

/// Renders a packet diagram to SVG.
pub fn render(packet: &Packet, options: &RenderOptions) -> String {
    let geometry = Geometry::new(&packet.config);
    let Geometry {
        bits_per_row,
        bit_width,
        row_height,
        padding_x,
        padding_y,
        show_bits,
        descending,
        use_max_width,
    } = geometry;
    let row_pitch = row_height + padding_y;
    let rows = packet.fields.last().map_or(0, |field| {
        (field.end.min(MAX_BIT) / bits_per_row).min(MAX_ROWS - 1) + 1
    });
    let title = packet.title.as_deref().unwrap_or("");
    let width = bit_width * bits_per_row as f64 + 2.0;
    let height = row_pitch * rows as f64
        + if title.is_empty() {
            padding_y
        } else {
            row_pitch
        };
    let id = esc(&options.id_prefix);
    let theme = packet.config.theme.as_deref();
    let (ink, block_fill) = match theme {
        Some("dark") => ("#e0dfdf", "#333"),
        Some("forest") => ("#321b67", "#cde498"),
        _ => ("black", "#efefef"),
    };
    let style = |key, default| packet_style(&packet.config, key, default);
    let byte_size = style("byteFontSize", "10px");
    let start_color = style("startByteColor", ink);
    let end_color = style("endByteColor", ink);
    let label_color = style("labelColor", ink);
    let label_size = style("labelFontSize", "12px");
    let title_color = style("titleColor", ink);
    let title_size = style("titleFontSize", "14px");
    let block_stroke = style("blockStrokeColor", ink);
    let stroke_width = style("blockStrokeWidth", "1");
    let block_fill = style("blockFillColor", block_fill);
    let (default_font, default_font_size) = match theme {
        Some("neo" | "neo-dark") => ("arial, sans-serif", "14px"),
        Some("redux" | "redux-dark" | "redux-color" | "redux-dark-color") => {
            ("\"Recursive Variable\", arial, sans-serif", "14px")
        }
        _ => ("\"trebuchet ms\", verdana, arial, sans-serif", "16px"),
    };
    let variable = |name| packet.config.raw.as_ref()?.get("themeVariables")?.get(name);
    let font = variable("fontFamily")
        .or_else(|| packet.config.lookup("packet", "fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or(default_font);
    let font_size = variable("fontSize")
        .and_then(Value::as_str)
        .and_then(safe_css_value)
        .unwrap_or(default_font_size);
    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" role="graphics-document document" aria-roledescription="packet" viewBox="0 0 {width} {height}" font-family="{}" font-size="{font_size}""#,
        esc(font)
    );
    if use_max_width {
        let _ = write!(svg, r#" width="100%" style="max-width: {width}px;""#);
    } else {
        let _ = write!(svg, r#" width="{width}" height="{height}""#);
    }
    let acc_title = packet.acc_title.as_deref().filter(|text| !text.is_empty());
    let acc_descr = packet.acc_descr.as_deref().filter(|text| !text.is_empty());
    if acc_title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    if acc_descr.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    svg.push('>');
    if let Some(text) = acc_title {
        let _ = write!(svg, r#"<title id="chart-title-{id}">{}</title>"#, esc(text));
    }
    if let Some(text) = acc_descr {
        let _ = write!(svg, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(text));
    }
    svg.push_str("<g></g>");

    let mut fields = packet.fields.iter().peekable();
    for row in 0..rows {
        let first = row * bits_per_row;
        let last = first + bits_per_row - 1;
        let y = row as f64 * row_pitch + padding_y;
        let label_y = y + row_height / 2.0;
        svg.push_str("<g>");
        while let Some(field) = fields.peek().filter(|field| field.start <= last) {
            let start = field.start.max(first);
            let end = field.end.min(last);
            if end < start {
                fields.next();
                continue;
            }
            let bits = end - start + 1;
            let col = if descending {
                last - end
            } else {
                start - first
            };
            let x = col as f64 * bit_width + 1.0;
            let field_width = bits as f64 * bit_width - padding_x;
            let center = x + field_width / 2.0;
            let _ = write!(
                svg,
                r#"<rect x="{x}" y="{y}" width="{field_width}" height="{row_height}" class="packetBlock" stroke="{block_stroke}" stroke-width="{stroke_width}" fill="{block_fill}"></rect><text x="{center}" y="{label_y}" class="packetLabel" fill="{label_color}" font-size="{label_size}" dominant-baseline="middle" text-anchor="middle">{}</text>"#,
                esc(&field.label)
            );
            if show_bits {
                let number_y = y - 2.0;
                let (leading, trailing) = if descending {
                    (end, start)
                } else {
                    (start, end)
                };
                let (leading_x, anchor) = if bits == 1 {
                    (center, "middle")
                } else {
                    (x, "start")
                };
                let _ = write!(
                    svg,
                    r#"<text x="{leading_x}" y="{number_y}" class="packetByte start" fill="{start_color}" font-size="{byte_size}" dominant-baseline="auto" text-anchor="{anchor}">{leading}</text>"#
                );
                if bits > 1 {
                    let _ = write!(
                        svg,
                        r#"<text x="{}" y="{number_y}" class="packetByte end" fill="{end_color}" font-size="{byte_size}" dominant-baseline="auto" text-anchor="end">{trailing}</text>"#,
                        x + field_width
                    );
                }
            }
            if field.end > last {
                break;
            }
            fields.next();
        }
        svg.push_str("</g>");
    }
    let _ = write!(
        svg,
        r#"<text x="{}" y="{}" dominant-baseline="middle" text-anchor="middle" class="packetTitle" fill="{title_color}" font-size="{title_size}">{}</text></svg>"#,
        width / 2.0,
        height - row_pitch / 2.0,
        esc(title)
    );
    svg
}
