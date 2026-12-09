//! Packet diagrams (`packet` and `packet-beta`).

use crate::config::{DiagramConfig, Value};
use crate::doc;
use crate::dom::{js_num, Dom};
use crate::source::{self, decode_entity_markers, Prepared};
use crate::styles::{fill_with, stylesheet, user_styles, StyleOptions};
use crate::theme::Theme;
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

const STYLES: &str = r#"
	.packetByte {
		font-size: ${options.byteFontSize};
	}
	.packetByte.start {
		fill: ${options.startByteColor};
	}
	.packetByte.end {
		fill: ${options.endByteColor};
	}
	.packetLabel {
		fill: ${options.labelColor};
		font-size: ${options.labelFontSize};
	}
	.packetTitle {
		fill: ${options.titleColor};
		font-size: ${options.titleFontSize};
	}
	.packetBlock {
		stroke: ${options.blockStrokeColor};
		stroke-width: ${options.blockStrokeWidth};
		fill: ${options.blockFillColor};
	}
	"#;

/// The style defaults of Mermaid's packet `styles.ts`, overridden by the
/// `packet` theme variable.
const STYLE_DEFAULTS: &[(&str, &str)] = &[
    ("byteFontSize", "10px"),
    ("startByteColor", "black"),
    ("endByteColor", "black"),
    ("labelColor", "black"),
    ("labelFontSize", "12px"),
    ("titleColor", "black"),
    ("titleFontSize", "14px"),
    ("blockStrokeColor", "black"),
    ("blockStrokeWidth", "1"),
    ("blockFillColor", "#efefef"),
];

/// Renders a packet diagram to SVG, as Mermaid 12.3's packet renderer.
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
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let theme = Theme::resolve(&packet.config, "packet");
    let style_options = StyleOptions {
        theme: &theme,
        look: packet.config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let overrides = theme.get("packet");
    let diagram_css = fill_with(STYLES, &mut |expr| {
        let key = expr.strip_prefix("options.").unwrap_or(expr);
        match overrides.get(key) {
            v if !v.is_nullish() => v.to_js_string(),
            _ => STYLE_DEFAULTS
                .iter()
                .find(|(k, _)| *k == key)
                .map_or_else(String::new, |(_, v)| (*v).to_string()),
        }
    });
    let css = stylesheet(&style_options, &diagram_css, &user_styles(&packet.config));

    let row_pitch = row_height + padding_y;
    let rows = packet.fields.last().map_or(0, |field| {
        (field.end.min(MAX_BIT) / bits_per_row).min(MAX_ROWS - 1) + 1
    });
    let title = packet.title.as_deref().unwrap_or("");
    let width = bit_width * bits_per_row as f64 + 2.0;
    let height = row_pitch * (rows as f64 + 1.0) - if title.is_empty() { row_height } else { 0.0 };
    let mut dom = doc::root(id);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(width), js_num(height)),
    );
    doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);

    let mut fields = packet.fields.iter().peekable();
    for row in 0..rows {
        let first = row * bits_per_row;
        let last = first + bits_per_row - 1;
        let y = row as f64 * row_pitch + padding_y;
        let g = dom.append(Dom::ROOT, "g");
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
            let rect = dom.append(g, "rect");
            dom.num(rect, "x", x)
                .num(rect, "y", y)
                .num(rect, "width", field_width)
                .num(rect, "height", row_height)
                .attr(rect, "class", "packetBlock");
            let label = dom.append(g, "text");
            dom.num(label, "x", x + field_width / 2.0)
                .num(label, "y", y + row_height / 2.0)
                .attr(label, "class", "packetLabel")
                .attr(label, "dominant-baseline", "middle")
                .attr(label, "text-anchor", "middle")
                .text(label, field.label.clone());
            if show_bits {
                let number_y = y - 2.0;
                let (leading, trailing) = if descending {
                    (end, start)
                } else {
                    (start, end)
                };
                let single = bits == 1;
                let t = dom.append(g, "text");
                dom.num(t, "x", x + if single { field_width / 2.0 } else { 0.0 })
                    .num(t, "y", number_y)
                    .attr(t, "class", "packetByte start")
                    .attr(t, "dominant-baseline", "auto")
                    .attr(t, "text-anchor", if single { "middle" } else { "start" })
                    .text(t, leading.to_string());
                if !single {
                    let t = dom.append(g, "text");
                    dom.num(t, "x", x + field_width)
                        .num(t, "y", number_y)
                        .attr(t, "class", "packetByte end")
                        .attr(t, "dominant-baseline", "auto")
                        .attr(t, "text-anchor", "end")
                        .text(t, trailing.to_string());
                }
            }
            if field.end > last {
                break;
            }
            fields.next();
        }
    }
    let t = dom.append(Dom::ROOT, "text");
    dom.text(t, title.to_string())
        .num(t, "x", width / 2.0)
        .num(t, "y", height - row_pitch / 2.0)
        .attr(t, "dominant-baseline", "middle")
        .attr(t, "text-anchor", "middle")
        .attr(t, "class", "packetTitle");
    doc::finish(
        dom,
        id,
        "packet",
        packet.acc_title.as_deref(),
        packet.acc_descr.as_deref(),
        css,
    )
}
