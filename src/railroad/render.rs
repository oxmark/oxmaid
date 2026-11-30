//! Railroad track geometry adapted from Mermaid 12.3.0's `railroadRenderer.ts`.
//! Copyright (c) 2014 - 2022 Knut Sveidqvist. Licensed under MIT (LICENSE-MERMAID).

use std::collections::HashMap;
use std::fmt::Write;

use super::{theme, Dialect, Expression, Predicate, Railroad};
use crate::config::Value;
use crate::dom::{escape_text, js_num};
use crate::source::decode_entity_markers;
use crate::svg::{esc, safe_css_value};
use crate::text::{
    arial_width, layout_units, svg_text_height, trebuchet_width, FontStyle, SvgFont,
};
use crate::RenderOptions;

/// Renders a Railroad diagram as standalone SVG.
pub fn render(chart: &Railroad, options: &RenderOptions) -> String {
    let config = Config::new(chart);
    let rolename = match chart.dialect {
        Dialect::Ir => "railroad",
        Dialect::Ebnf => "railroadEbnf",
        Dialect::Abnf => "railroadAbnf",
        Dialect::Peg => "railroadPeg",
    };
    let id = esc(&options.id_prefix);
    let render = Renderer { config: &config };
    let mut body = String::new();
    let mut y = config.padding;
    let mut widest = 0.0_f64;
    for rule in &chart.rules {
        let result = render.diagram(&rule.definition);
        let baseline = result.up.max(20.0);
        let name = format!("{} =", rule.name);
        let name_width = render.measure(&name).0 + 20.0;
        let definition_x = name_width + 20.0;
        let definition_y = baseline - result.up;
        let rule_end = definition_x + result.width;
        let end = rule_end + 10.0;
        let _ = write!(
            body,
            r#"<g class="railroad-rule" transform="translate(0, {})"><g transform="translate({}, {})">"#,
            js_num(y),
            js_num(definition_x),
            js_num(definition_y)
        );
        result.write(&mut body, None);
        body.push_str("</g>");
        let color = config.get("ruleNameColor");
        let yy = js_num(baseline);
        let _ = write!(
            body,
            r#"<g class="railroad-rule-name-group"><text class="railroad-rule-name" x="0" y="{yy}" fill="{color}" font-weight="bold">"#
        );
        svg_text(&mut body, &name);
        body.push_str("</text></g>");
        let radius = config.marker;
        if config.show_markers {
            let fill = config.get("markerFill");
            for (kind, x) in [("start", name_width), ("end", end)] {
                let _ = write!(
                    body,
                    r#"<g class="railroad-{kind}"><circle cx="{}" cy="{yy}" r="{radius}" fill="{fill}"></circle></g>"#,
                    js_num(x)
                );
            }
        }
        let marker = if config.show_markers { radius } else { 0.0 };
        render.line(
            &mut body,
            Path::start(name_width + marker, baseline).line(definition_x, baseline),
        );
        render.line(
            &mut body,
            Path::start(rule_end, baseline).line(end - marker, baseline),
        );
        body.push_str("</g>");
        widest = widest.max(end + marker);
        y += (definition_y + result.up + result.down + config.padding * 2.0).max(40.0)
            + config.vertical;
    }
    let (width, height) = if chart.rules.is_empty() {
        (200.0, 100.0)
    } else {
        (widest + 2.0 * config.padding, y + config.padding)
    };
    let (width, height) = (js_num(width), js_num(height));
    let dimensions = if config.max_width {
        format!(r#"width="100%" style="max-width: {width}px;""#)
    } else {
        format!(r#"width="{width}" height="{height}""#)
    };
    let mut svg = format!(
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" {dimensions} class="railroad-diagram" viewBox="0 0 {width} {height}" role="graphics-document document" aria-roledescription="{rolename}" font-family="{}" font-size="{}""#,
        esc(config.font),
        config.font_size
    );
    let desc = chart.acc_descr.as_deref().filter(|s| !s.is_empty());
    let title = chart.acc_title.as_deref().filter(|s| !s.is_empty());
    if desc.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    if title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    svg.push('>');
    if let Some(title) = title {
        let _ = write!(svg, r#"<title id="chart-title-{id}">"#);
        svg_text(&mut svg, title);
        svg.push_str("</title>");
    }
    if let Some(desc) = desc {
        let _ = write!(svg, r#"<desc id="chart-desc-{id}">"#);
        svg_text(&mut svg, desc);
        svg.push_str("</desc>");
    }
    svg.push_str(&body);
    svg.push_str("</svg>");
    svg
}

struct Config<'a> {
    font: &'a str,
    font_size: f64,
    padding: f64,
    vertical: f64,
    horizontal: f64,
    radius: f64,
    stroke: f64,
    marker: f64,
    show_markers: bool,
    max_width: bool,
    colors: HashMap<&'static str, &'a str>,
}

impl<'a> Config<'a> {
    fn new(chart: &'a Railroad) -> Self {
        let option = |name| chart.config.lookup("railroad", name);
        let variables = option("themeVariables");
        let defaults: HashMap<_, _> = theme::defaults(chart.config.theme.as_deref()).collect();
        let variable = |name| variables.and_then(|vars| vars.get(name));
        let style_number = |name, fallback| {
            option(name)
                .and_then(Value::as_f64)
                .filter(|n| (0.0..=100_000.0).contains(n))
                .unwrap_or(fallback)
        };
        let font = option("fontFamily")
            .or_else(|| variable("fontFamily"))
            .and_then(Value::as_str)
            .filter(|s| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || " _\"',.-".contains(c))
            })
            .unwrap_or(defaults["fontFamily"]);
        let default_size = defaults["fontSize"]
            .trim_end_matches("px")
            .parse()
            .unwrap_or(16.0);
        let font_size = variable("fontSize")
            .and_then(Value::as_f64)
            .filter(|n| *n > 0.0 && *n <= 100_000.0)
            .unwrap_or(default_size);
        let colors = theme::SOURCES
            .into_iter()
            .skip(2)
            .map(|(key, theme_keys)| {
                let color = option(key)
                    .and_then(Value::as_str)
                    .and_then(safe_css_value)
                    .or_else(|| {
                        theme_keys.iter().find_map(|name| {
                            variable(name)
                                .and_then(Value::as_str)
                                .and_then(safe_css_value)
                        })
                    })
                    .unwrap_or(defaults[key]);
                (key, color)
            })
            .collect();
        Self {
            font,
            font_size: style_number("fontSize", font_size),
            padding: style_number("padding", 10.0),
            vertical: style_number("verticalSeparation", 8.0),
            horizontal: style_number("horizontalSeparation", 10.0),
            radius: style_number("arcRadius", 10.0),
            stroke: style_number("strokeWidth", 2.0),
            marker: style_number("markerRadius", 5.0),
            show_markers: option("showMarkers")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            max_width: option("useMaxWidth")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            colors,
        }
    }

    fn get(&self, key: &str) -> &str {
        self.colors[key]
    }
}

struct Shape {
    class: &'static str,
    contents: String,
    width: f64,
    up: f64,
    down: f64,
}

impl Shape {
    fn write(&self, out: &mut String, offset: Option<(f64, f64)>) {
        let _ = write!(out, r#"<g class="railroad-{}""#, self.class);
        if let Some((x, y)) = offset {
            let _ = write!(
                out,
                r#" transform="translate({}, {})""#,
                js_num(x),
                js_num(y)
            );
        }
        out.push('>');
        out.push_str(&self.contents);
        out.push_str("</g>");
    }
}

struct Renderer<'a, 'b> {
    config: &'a Config<'b>,
}

impl Renderer<'_, '_> {
    fn measure(&self, text: &str) -> (f64, f64) {
        // The browser collapses whitespace before measuring a single SVG text run.
        let text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let size = self.config.font_size;
        let family = self.config.font;
        let (width, height) = if family.to_ascii_lowercase().contains("trebuchet ms") {
            (trebuchet_width(&text, size), (size * 1.1875).round())
        } else if family.to_ascii_lowercase().contains("monospace") {
            (
                text.chars().count() as f64 * size * 0.602,
                (size * 1.2).round(),
            )
        } else {
            (
                arial_width(&text, size, FontStyle::Regular),
                svg_text_height(&text, size, SvgFont::Arial),
            )
        };
        (layout_units(width), height)
    }

    fn line(&self, out: &mut String, path: Path) {
        let _ = write!(
            out,
            r#"<path class="railroad-line" d="{}" fill="none" stroke="{}" stroke-width="{}"></path>"#,
            path.0,
            self.config.get("lineColor"),
            self.config.stroke
        );
    }

    fn diagram(&self, node: &Expression) -> Shape {
        match node {
            Expression::Terminal(text) | Expression::Numeric(text) => {
                self.symbol(Symbol::Terminal, text)
            }
            Expression::NonTerminal(name) => self.symbol(Symbol::NonTerminal, name),
            Expression::Special(text) => self.symbol(Symbol::Special, &format!("? {text} ?")),
            Expression::Any => self.symbol(Symbol::Special, "? . ?"),
            Expression::Lookahead { predicate, element } => {
                let symbol = if *predicate == Predicate::And {
                    '&'
                } else {
                    '!'
                };
                self.symbol(
                    Symbol::Special,
                    &format!("? {symbol}{} ?", predicate_label(element)),
                )
            }
            Expression::Sequence(items) => {
                self.sequence(items.iter().map(|expr| self.diagram(expr)).collect())
            }
            Expression::Choice(items) => {
                self.choice(items.iter().map(|expr| self.diagram(expr)).collect())
            }
            Expression::Optional(expr) => self.looping(self.diagram(expr), true, false),
            Expression::Repetition { element, min, .. } => {
                self.looping(self.diagram(element), *min == 0, true)
            }
            Expression::Exception { included, excluded } => self.sequence(vec![
                self.diagram(included),
                self.symbol(Symbol::Terminal, "-"),
                self.diagram(excluded),
            ]),
        }
    }

    fn symbol(&self, kind: Symbol, text: &str) -> Shape {
        let (w, h) = self.measure(text);
        let width = w + self.config.padding * 2.0;
        let height = h + self.config.padding * 2.0;
        let (class, fill, stroke, color, extra) = match kind {
            Symbol::Terminal => (
                "terminal",
                "terminalFill",
                "terminalStroke",
                "terminalTextColor",
                " rx=\"10\" ry=\"10\"",
            ),
            Symbol::NonTerminal => (
                "nonterminal",
                "nonTerminalFill",
                "nonTerminalStroke",
                "nonTerminalTextColor",
                "",
            ),
            Symbol::Special => (
                "special",
                "specialFill",
                "specialStroke",
                "nonTerminalTextColor",
                " stroke-dasharray=\"5,3\"",
            ),
        };
        let mut contents = format!(
            r#"<rect x="0" y="0" width="{}" height="{}" fill="{}" stroke="{}" stroke-width="{}"{extra}></rect><text x="{}" y="{}" text-anchor="middle" dominant-baseline="middle" fill="{}">"#,
            js_num(width),
            js_num(height),
            self.config.get(fill),
            self.config.get(stroke),
            self.config.stroke,
            js_num(width / 2.0),
            js_num(height / 2.0),
            self.config.get(color)
        );
        svg_text(&mut contents, text);
        contents.push_str("</text>");
        Shape {
            class,
            contents,
            width,
            up: height / 2.0,
            down: height / 2.0,
        }
    }

    fn sequence(&self, parts: Vec<Shape>) -> Shape {
        let gap = self.config.horizontal;
        let up = parts.iter().map(|part| part.up).fold(0.0, f64::max);
        let down = parts.iter().map(|part| part.down).fold(0.0, f64::max);
        let mut x = 0.0;
        let mut contents = String::new();
        for (i, part) in parts.iter().enumerate() {
            part.write(&mut contents, Some((x, up - part.up)));
            x += part.width;
            if i + 1 < parts.len() {
                self.line(&mut contents, Path::start(x, up).line(x + gap, up));
                x += gap;
            }
        }
        Shape {
            class: "sequence",
            contents,
            width: x,
            up,
            down,
        }
    }

    fn choice(&self, alternatives: Vec<Shape>) -> Shape {
        let radius = self.config.radius;
        let max_width = alternatives
            .iter()
            .map(|item| item.width)
            .fold(0.0, f64::max);
        let width = max_width + 4.0 * radius;
        let height = alternatives
            .iter()
            .map(|item| item.down + item.up)
            .sum::<f64>()
            + alternatives.len().saturating_sub(1) as f64 * self.config.vertical;
        let center = height / 2.0;
        let mut y = 0.0;
        let mut contents = String::new();
        for item in alternatives {
            let entry = 2.0 * radius + (max_width - item.width) / 2.0;
            let exit = entry + item.width;
            let mid = y + item.up;
            item.write(&mut contents, Some((entry, y)));
            let below = mid > center;
            let r = if below { radius } else { -radius };
            let start = Path::start(0.0, center);
            let end = Path::start(exit, mid);
            let (start, end) = if center == mid {
                (start.line(entry, mid), end.line(width, center))
            } else {
                (
                    start
                        .arc(radius, below, radius, center + r)
                        .line(radius, mid - r)
                        .arc(radius, !below, 2.0 * radius, mid)
                        .line(entry, mid),
                    end.line(width - 2.0 * radius, mid)
                        .arc(radius, !below, width - radius, mid - r)
                        .line(width - radius, center + r)
                        .arc(radius, below, width, center),
                )
            };
            self.line(&mut contents, start);
            self.line(&mut contents, end);
            y += item.up + item.down + self.config.vertical;
        }
        Shape {
            class: "choice",
            contents,
            width,
            up: center,
            down: height - center,
        }
    }

    fn looping(&self, item: Shape, bypass: bool, loop_back: bool) -> Shape {
        let r = self.config.radius;
        let inset = 2.0 * r;
        let y = if bypass { inset } else { 0.0 };
        let up = y + item.up;
        let width = item.width + 2.0 * inset;
        let exit = inset + item.width;
        let mut contents = String::new();
        item.write(&mut contents, Some((inset, y)));
        self.line(&mut contents, Path::start(0.0, up).line(inset, up));
        self.line(&mut contents, Path::start(exit, up).line(width, up));
        if loop_back {
            let bottom = up + item.down + r;
            self.line(
                &mut contents,
                Path::start(exit, up)
                    .arc(r, true, exit + r, up + r)
                    .line(exit + r, bottom)
                    .arc(r, true, exit, bottom + r)
                    .line(inset, bottom + r)
                    .arc(r, true, r, bottom)
                    .line(r, up + r)
                    .arc(r, true, inset, up),
            );
        }
        if bypass {
            self.line(
                &mut contents,
                Path::start(0.0, up)
                    .arc(r, false, r, up - r)
                    .line(r, r)
                    .arc(r, true, inset, 0.0)
                    .line(exit, 0.0)
                    .arc(r, true, width - r, r)
                    .line(width - r, up - r)
                    .arc(r, false, width, up),
            );
        }
        Shape {
            class: if loop_back { "repetition" } else { "optional" },
            contents,
            width,
            up,
            down: item.down + if loop_back { inset } else { 0.0 },
        }
    }
}

enum Symbol {
    Terminal,
    NonTerminal,
    Special,
}

fn predicate_label(node: &Expression) -> String {
    match node {
        Expression::Terminal(text) => format!("\"{text}\""),
        Expression::NonTerminal(text) | Expression::Special(text) => text.clone(),
        Expression::Any => ".".into(),
        _ => "(...)".into(),
    }
}

fn svg_text(out: &mut String, text: &str) {
    escape_text(&decode_entity_markers(text), out);
}

struct Path(String);
impl Path {
    fn start(x: f64, y: f64) -> Self {
        Self(format!("M {} {}", js_num(x), js_num(y)))
    }
    fn line(mut self, x: f64, y: f64) -> Self {
        let _ = write!(self.0, " L {} {}", js_num(x), js_num(y));
        self
    }
    fn arc(mut self, radius: f64, sweep: bool, x: f64, y: f64) -> Self {
        let _ = write!(
            self.0,
            " A {radius} {radius} 0 0 {} {} {}",
            u8::from(sweep),
            js_num(x),
            js_num(y)
        );
        self
    }
}
