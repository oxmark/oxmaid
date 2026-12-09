//! Railroad renderer ported from Mermaid 12.3.0's `railroadRenderer.ts` and
//! `styles.ts`: same element and attribute order, same arithmetic.
//! Copyright (c) 2014 - 2022 Knut Sveidqvist. Licensed under MIT (LICENSE-MERMAID).

use std::fmt::Write;

use super::{Dialect, Expression, Predicate, Railroad};
use crate::config::Value;
use crate::doc;
use crate::dom::{escape_text, js_num, Dom};
use crate::source::decode_entity_markers;
use crate::styles::{fill_with, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_bbox_width, svg_text_height, SvgFont};
use crate::theme::{Theme, V};
use crate::RenderOptions;

/// Mermaid's `getStyles` template for railroad diagrams, verbatim.
const STYLES: &str = r#"
  .railroad-diagram {
    font-family: ${fontFamily};
    font-size: ${fontSize}px;
  }

  .railroad-terminal rect {
    fill: ${terminalFill};
    stroke: ${terminalStroke};
    stroke-width: ${strokeWidth}px;
  }

  .railroad-terminal text {
    fill: ${terminalTextColor};
    font-family: ${fontFamily};
    font-size: ${fontSize}px;
    text-anchor: middle;
    dominant-baseline: middle;
  }

  .railroad-nonterminal rect {
    fill: ${nonTerminalFill};
    stroke: ${nonTerminalStroke};
    stroke-width: ${strokeWidth}px;
  }

  .railroad-nonterminal text {
    fill: ${nonTerminalTextColor};
    font-family: ${fontFamily};
    font-size: ${fontSize}px;
    text-anchor: middle;
    dominant-baseline: middle;
  }

  .railroad-line {
    stroke: ${lineColor};
    stroke-width: ${strokeWidth}px;
    fill: none;
  }

  .railroad-start circle,
  .railroad-end circle {
    fill: ${markerFill};
  }

  .railroad-comment ellipse {
    fill: ${commentFill};
    stroke: ${commentStroke};
    stroke-width: ${strokeWidth}px;
  }

  .railroad-comment text {
    fill: ${commentTextColor};
    font-style: italic;
    font-family: ${fontFamily};
    font-size: ${fontSize}px;
    text-anchor: middle;
    dominant-baseline: middle;
  }

  .railroad-special rect {
    fill: ${specialFill};
    stroke: ${specialStroke};
    stroke-width: ${strokeWidth}px;
    stroke-dasharray: 5,3;
  }

  .railroad-special text {
    fill: ${nonTerminalTextColor};
    font-family: ${fontFamily};
    font-size: ${fontSize}px;
    text-anchor: middle;
    dominant-baseline: middle;
  }

  .railroad-rule-name {
    font-weight: bold;
    fill: ${ruleNameColor};
    font-family: ${fontFamily};
    font-size: ${fontSize}px;
  }

  .railroad-group {
    /* Grouping container, no specific styles */
  }
"#;

/// Renders a Railroad diagram as standalone SVG.
pub fn render(chart: &Railroad, options: &RenderOptions) -> String {
    let theme = Theme::resolve(&chart.config, "railroad");
    let config = Config::new(chart, &theme);
    let rolename = match chart.dialect {
        Dialect::Ir => "railroad",
        Dialect::Ebnf => "railroadEbnf",
        Dialect::Abnf => "railroadAbnf",
        Dialect::Peg => "railroadPeg",
    };
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: chart.config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    let diagram_css = fill_with(STYLES, &mut |expr| config.css(expr));
    let css = stylesheet(&style_options, &diagram_css, &user_styles(&chart.config));

    let mut dom = doc::root(id);
    dom.attr(Dom::ROOT, "class", "railroad-diagram");
    let use_max_width = chart
        .config
        .raw
        .as_ref()
        .and_then(|r| r.path("railroad.useMaxWidth"))
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let (width, height) = if chart.rules.is_empty() {
        (200.0, 100.0)
    } else {
        let render = Renderer { config: &config };
        let mut body = String::new();
        let mut y = config.padding;
        let mut max_width = 0.0_f64;
        for rule in &chart.rules {
            let (h, w) = render.rule(&mut body, &rule.name, &rule.definition, y);
            y += h + config.vertical;
            max_width = max_width.max(w);
        }
        dom.append_raw(Dom::ROOT, body);
        (max_width + config.padding * 2.0, y + config.padding)
    };
    let (width, height) = (js_num(width), js_num(height));
    doc::configure_size(&mut dom, height.clone(), width.clone(), use_max_width);
    dom.attr(Dom::ROOT, "viewBox", format!("0 0 {width} {height}"));
    doc::finish(
        dom,
        id,
        rolename,
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

/// `DEFAULT_RAILROAD_CONFIG` colors, by option name.
const DEFAULT_COLORS: [(&str, &str); 14] = [
    ("terminalFill", "#FFFFC0"),
    ("terminalStroke", "#000000"),
    ("terminalTextColor", "#000000"),
    ("nonTerminalFill", "#FFFFFF"),
    ("nonTerminalStroke", "#000000"),
    ("nonTerminalTextColor", "#000000"),
    ("lineColor", "#000000"),
    ("markerFill", "#000000"),
    ("commentFill", "#E8E8E8"),
    ("commentStroke", "#888888"),
    ("commentTextColor", "#666666"),
    ("specialFill", "#F0E0FF"),
    ("specialStroke", "#8800CC"),
    ("ruleNameColor", "#000066"),
];

/// The theme variables each color option derives from (`a ?? b`).
const THEME_SOURCES: [(&str, &str, &str); 14] = [
    ("terminalFill", "secondBkg", "secondaryColor"),
    ("terminalStroke", "secondaryBorderColor", "lineColor"),
    ("terminalTextColor", "secondaryTextColor", "textColor"),
    ("nonTerminalFill", "mainBkg", "background"),
    ("nonTerminalStroke", "primaryBorderColor", "lineColor"),
    ("nonTerminalTextColor", "primaryTextColor", "textColor"),
    ("lineColor", "lineColor", "lineColor"),
    ("markerFill", "lineColor", "lineColor"),
    ("commentFill", "labelBackground", "tertiaryColor"),
    ("commentStroke", "tertiaryBorderColor", "lineColor"),
    ("commentTextColor", "tertiaryTextColor", "textColor"),
    ("specialFill", "tertiaryColor", "secondaryColor"),
    (
        "specialStroke",
        "tertiaryBorderColor",
        "secondaryBorderColor",
    ),
    ("ruleNameColor", "titleColor", "textColor"),
];

/// `buildRailroadStyleOptions()`: the theme's colors and font, overridden by
/// the `railroad` config section, each value sanitized.
struct Config {
    font_family: String,
    font_size: f64,
    padding: f64,
    vertical: f64,
    horizontal: f64,
    radius: f64,
    stroke: f64,
    marker: f64,
    colors: Vec<(&'static str, String)>,
}

impl Config {
    fn new(chart: &Railroad, active: &Theme) -> Self {
        // `{ ...getThemeVariables(), ...config.themeVariables }`: the default
        // theme's variables under the active theme's.
        let default = Theme::compute("default", None);
        let theme = Variables { active, default };
        let theme = &theme;
        let raw = chart.config.raw.as_ref();
        let option = |name: &str| raw.and_then(|r| r.path(&format!("railroad.{name}")));
        let theme_font = match theme.get("fontFamily") {
            V::Str(s) => sanitize_font_family(&s).unwrap_or("monospace").to_string(),
            _ => "monospace".to_string(),
        };
        let theme_size = match theme.get("fontSize") {
            V::Num(n) => Some(n),
            V::Str(s) => parse_float(&s),
            _ => None,
        }
        .filter(|n| n.is_finite() && *n > 0.0)
        .unwrap_or(14.0);
        let colors = THEME_SOURCES
            .iter()
            .map(|&(key, first, second)| {
                let v = match theme.get(first) {
                    v if v.is_nullish() => theme.get(second),
                    v => v,
                };
                let fallback = DEFAULT_COLORS
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map_or("", |(_, c)| c);
                let themed = match v {
                    V::Str(s) => sanitize_color(&s).unwrap_or(fallback).to_string(),
                    _ => fallback.to_string(),
                };
                let color = option(key)
                    .and_then(Value::as_str)
                    .and_then(sanitize_color)
                    .map_or(themed, str::to_string);
                (key, color)
            })
            .collect();
        let number = |name: &str, fallback: f64| {
            match option(name) {
                Some(Value::Num(n)) => Some(*n),
                Some(Value::Str(s)) => parse_float(s),
                _ => None,
            }
            .filter(|n| n.is_finite() && *n >= 0.0)
            .unwrap_or(fallback)
        };
        let font_family = option("fontFamily")
            .and_then(Value::as_str)
            .and_then(sanitize_font_family)
            .map_or(theme_font, str::to_string);
        Self {
            font_family,
            font_size: number("fontSize", theme_size),
            padding: number("padding", 10.0),
            vertical: number("verticalSeparation", 8.0),
            horizontal: number("horizontalSeparation", 10.0),
            radius: number("arcRadius", 10.0),
            stroke: number("strokeWidth", 2.0),
            marker: number("markerRadius", 5.0),
            colors,
        }
    }

    /// A `${name}` of the style template.
    fn css(&self, name: &str) -> String {
        match name {
            "fontFamily" => self.font_family.clone(),
            "fontSize" => js_num(self.font_size),
            "strokeWidth" => js_num(self.stroke),
            _ => self
                .colors
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, c)| c.clone())
                .unwrap_or_else(|| "undefined".into()),
        }
    }
}

/// The theme variables `buildRailroadStyleOptions` reads.
struct Variables<'a> {
    active: &'a Theme,
    default: Option<Theme>,
}

impl Variables<'_> {
    fn get(&self, name: &str) -> V {
        match self.active.get(name) {
            V::Undef => self.default.as_ref().map_or(V::Undef, |d| d.get(name)),
            v => v,
        }
    }
}

/// `COLOR_VALUE_PATTERN` of `styles.ts`, applied to the trimmed value.
fn sanitize_color(value: &str) -> Option<&str> {
    let v = value.trim();
    let hex = v.strip_prefix('#').is_some_and(|h| {
        matches!(h.len(), 3 | 4 | 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit())
    });
    let function = v.find('(').is_some_and(|open| {
        let name = v[..open].to_ascii_lowercase();
        let inner = &v[open + 1..];
        [
            "rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklab", "oklch",
        ]
        .contains(&name.as_str())
            && inner.strip_suffix(')').is_some_and(|args| {
                !args.is_empty()
                    && args
                        .chars()
                        .all(|c| c.is_ascii_digit() || c.is_whitespace() || "%+,./-".contains(c))
            })
    });
    let word = !v.is_empty() && v.chars().all(|c| c.is_ascii_alphabetic());
    (hex || function || word).then_some(v)
}

/// `FONT_FAMILY_PATTERN` of `styles.ts`, applied to the trimmed value.
fn sanitize_font_family(value: &str) -> Option<&str> {
    let v = value.trim();
    (!v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || " _\"',.-".contains(c)))
    .then_some(v)
}

/// JavaScript's `Number.parseFloat`.
fn parse_float(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return Some(if b[0] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    let digits = |i: &mut usize| {
        let start = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i - start
    };
    let mut n = digits(&mut i);
    if b.get(i) == Some(&b'.') {
        let mut j = i + 1;
        let frac = digits(&mut j);
        if n + frac > 0 {
            i = j;
            n += frac;
        }
    }
    if n == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        if digits(&mut j) > 0 {
            i = j;
        }
    }
    t[..i].parse().ok()
}

/// A rendered element: its markup (a `<g>` whose `transform` is set when it
/// is placed) and `RenderResult.dimensions`.
struct Shape {
    class: &'static str,
    contents: String,
    width: f64,
    height: f64,
    up: f64,
    down: f64,
}

impl Shape {
    fn write(&self, out: &mut String, x: f64, y: f64) {
        let _ = write!(
            out,
            r#"<g class="railroad-{}" transform="translate({}, {})">"#,
            self.class,
            js_num(x),
            js_num(y)
        );
        out.push_str(&self.contents);
        out.push_str("</g>");
    }
}

struct Renderer<'a> {
    config: &'a Config,
}

impl Renderer<'_> {
    /// `measureText`: the `getBBox()` of a `<text>` with the configured font.
    /// The text still holds Mermaid's entity markers, which are only decoded
    /// in the final SVG.
    fn measure(&self, text: &str) -> (f64, f64) {
        let size = self.config.font_size;
        if text.chars().all(|c| c.is_ascii_whitespace()) {
            return (0.0, 0.0);
        }
        // Monospaced fonts Chromium falls back to here: Liberation Mono for
        // Courier, DejaVu Sans Mono for the generic family.
        let mono = |advance: f64, ascent: f64, descent: f64| {
            let n = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
            let width = n.chars().count() as f64 * advance / 2048.0 * size;
            let s = size / 2048.0;
            (
                (width * 64.0 - 1e-6).ceil() / 64.0,
                (ascent * s).round() + (descent * s).round(),
            )
        };
        for family in self.config.font_family.split(',') {
            let family = family
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_ascii_lowercase();
            match family.as_str() {
                "arial" | "helvetica" | "liberation sans" | "sans-serif" => break,
                "courier new" | "courier" | "liberation mono" => {
                    return mono(1229.0, 1705.0, 615.0)
                }
                "monospace" | "dejavu sans mono" => return mono(1233.0, 1901.0, 483.0),
                _ => {}
            }
        }
        (
            arial_bbox_width(text, size),
            svg_text_height(text, size, SvgFont::Arial),
        )
    }

    fn line(&self, out: &mut String, path: Path) {
        let _ = write!(out, r#"<path class="railroad-line" d="{}"></path>"#, path.0);
    }

    /// `renderRule`: returns the rule's height and width.
    fn rule(&self, out: &mut String, name: &str, definition: &Expression, y: f64) -> (f64, f64) {
        let c = self.config;
        let _ = write!(
            out,
            r#"<g class="railroad-rule" transform="translate(0, {})">"#,
            js_num(y)
        );
        let rule_name = format!("{name} =");
        let name_width = self.measure(&rule_name).0 + 20.0;
        let definition_x = name_width + 20.0;
        let result = self.expression(definition);
        let baseline = result.up.max(20.0);
        let definition_y = baseline - result.up;
        let _ = write!(
            out,
            r#"<g transform="translate({}, {})">"#,
            js_num(definition_x),
            js_num(definition_y)
        );
        out.push_str(r#"<g class="railroad-"#);
        out.push_str(result.class);
        out.push_str(r#"">"#);
        out.push_str(&result.contents);
        out.push_str("</g></g>");
        let base = js_num(baseline);
        let _ = write!(
            out,
            r#"<g class="railroad-rule-name-group"><text class="railroad-rule-name" x="0" y="{base}">"#
        );
        svg_text(out, &rule_name);
        out.push_str("</text></g>");
        let r = js_num(c.marker);
        let end_x = definition_x + result.width + 10.0;
        let _ = write!(
            out,
            r#"<g class="railroad-start"><circle cx="{}" cy="{base}" r="{r}"></circle></g><g class="railroad-end"><circle cx="{}" cy="{base}" r="{r}"></circle></g>"#,
            js_num(name_width),
            js_num(end_x)
        );
        self.line(
            out,
            Path::start(name_width + c.marker, baseline).line(definition_x, baseline),
        );
        self.line(
            out,
            Path::start(definition_x + result.width, baseline)
                .line(definition_x + result.width + 10.0 - c.marker, baseline),
        );
        out.push_str("</g>");
        (
            (definition_y + result.height + c.padding * 2.0).max(40.0),
            definition_x + result.width + 10.0 + c.marker,
        )
    }

    fn expression(&self, node: &Expression) -> Shape {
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
                self.sequence(items.iter().map(|expr| self.expression(expr)).collect())
            }
            Expression::Choice(items) => {
                self.choice(items.iter().map(|expr| self.expression(expr)).collect())
            }
            Expression::Optional(expr) => self.optional(self.expression(expr)),
            Expression::Repetition { element, min, .. } => {
                self.repetition(self.expression(element), *min == 0)
            }
            Expression::Exception { included, excluded } => self.sequence(vec![
                self.expression(included),
                self.symbol(Symbol::Terminal, "-"),
                self.expression(excluded),
            ]),
        }
    }

    /// `renderTerminal`, `renderNonTerminal` and `renderSpecial`.
    fn symbol(&self, kind: Symbol, text: &str) -> Shape {
        let (w, h) = self.measure(text);
        let width = w + self.config.padding * 2.0;
        let height = h + self.config.padding * 2.0;
        let (class, corners) = match kind {
            Symbol::Terminal => ("terminal", r#" rx="10" ry="10""#),
            Symbol::NonTerminal => ("nonterminal", ""),
            Symbol::Special => ("special", ""),
        };
        let mut contents = format!(
            r#"<rect x="0" y="0" width="{}" height="{}"{corners}></rect><text x="{}" y="{}">"#,
            js_num(width),
            js_num(height),
            js_num(width / 2.0),
            js_num(height / 2.0),
        );
        svg_text(&mut contents, text);
        contents.push_str("</text>");
        Shape {
            class,
            contents,
            width,
            height,
            up: height / 2.0,
            down: height / 2.0,
        }
    }

    fn sequence(&self, parts: Vec<Shape>) -> Shape {
        let gap = self.config.horizontal;
        let mut total_width = 0.0;
        let mut up = 0.0_f64;
        let mut down = 0.0_f64;
        for part in &parts {
            total_width += part.width;
            up = up.max(part.up);
            down = down.max(part.down);
        }
        total_width += (parts.len() as f64 - 1.0) * gap;
        let mut x = 0.0;
        let mut contents = String::new();
        for (i, part) in parts.iter().enumerate() {
            part.write(&mut contents, x, up - part.up);
            if i + 1 < parts.len() {
                let x1 = x + part.width;
                self.line(&mut contents, Path::start(x1, up).line(x1 + gap, up));
            }
            x += part.width + gap;
        }
        Shape {
            class: "sequence",
            contents,
            width: total_width,
            height: up + down,
            up,
            down,
        }
    }

    fn choice(&self, alternatives: Vec<Shape>) -> Shape {
        let radius = self.config.radius;
        let mut max_width = 0.0_f64;
        let mut height = 0.0;
        for item in &alternatives {
            max_width = max_width.max(item.width);
            height += item.height;
        }
        height += (alternatives.len() as f64 - 1.0) * self.config.vertical;
        let width = max_width + radius * 4.0;
        let center = height / 2.0;
        let mut y = 0.0;
        let mut contents = String::new();
        for item in &alternatives {
            let mid = y + item.up;
            let entry = radius * 2.0 + (max_width - item.width) / 2.0;
            item.write(&mut contents, entry, y);
            let below = mid > center;
            let r = if below { radius } else { -radius };
            let left = Path::start(0.0, center);
            let left = if mid == center {
                left.line(entry, mid)
            } else {
                left.arc(radius, below, radius, center + r)
                    .line(radius, mid - r)
                    .arc(radius, !below, radius * 2.0, mid)
                    .line(entry, mid)
            };
            self.line(&mut contents, left);
            let exit = entry + item.width;
            let lane = width - radius * 2.0;
            let right = Path::start(exit, mid);
            let right = if mid == center {
                right.line(width, center)
            } else {
                right
                    .line(lane, mid)
                    .arc(radius, !below, width - radius, mid - r)
                    .line(width - radius, center + r)
                    .arc(radius, below, width, center)
            };
            self.line(&mut contents, right);
            y += item.height + self.config.vertical;
        }
        Shape {
            class: "choice",
            contents,
            width,
            height,
            up: center,
            down: height - center,
        }
    }

    /// The bypass track above an element, shared by `?` and `*`.
    fn bypass(&self, width: f64, center: f64) -> Path {
        let r = self.config.radius;
        Path::start(0.0, center)
            .arc(r, false, r, center - r)
            .line(r, r)
            .arc(r, true, r * 2.0, 0.0)
            .line(width - r * 2.0, 0.0)
            .arc(r, true, width - r, r)
            .line(width - r, center - r)
            .arc(r, false, width, center)
    }

    fn optional(&self, inner: Shape) -> Shape {
        let r = self.config.radius;
        let arc_height = r * 2.0;
        let width = inner.width + r * 4.0;
        let height = inner.height + arc_height;
        let elem_x = r * 2.0;
        let elem_y = arc_height;
        let mut contents = String::new();
        inner.write(&mut contents, elem_x, elem_y);
        let center = elem_y + inner.up;
        self.line(
            &mut contents,
            Path::start(0.0, center).line(r * 2.0, center),
        );
        self.line(
            &mut contents,
            Path::start(elem_x + inner.width, center).line(width, center),
        );
        self.line(&mut contents, self.bypass(width, center));
        Shape {
            class: "optional",
            contents,
            width,
            height,
            up: center,
            down: height - center,
        }
    }

    fn repetition(&self, inner: Shape, has_bypass: bool) -> Shape {
        let r = self.config.radius;
        let arc_height = r * 2.0;
        let width = inner.width + r * 4.0;
        let height = inner.height + arc_height + if has_bypass { arc_height } else { 0.0 };
        let elem_x = r * 2.0;
        let elem_y = if has_bypass { arc_height } else { 0.0 };
        let mut contents = String::new();
        inner.write(&mut contents, elem_x, elem_y);
        let center = elem_y + inner.up;
        self.line(
            &mut contents,
            Path::start(0.0, center).line(r * 2.0, center),
        );
        let exit = elem_x + inner.width;
        self.line(&mut contents, Path::start(exit, center).line(width, center));
        let loop_y = elem_y + inner.height + r;
        self.line(
            &mut contents,
            Path::start(exit, center)
                .arc(r, true, exit + r, center + r)
                .line(exit + r, loop_y)
                .arc(r, true, exit, loop_y + r)
                .line(r * 2.0, loop_y + r)
                .arc(r, true, r, loop_y)
                .line(r, center + r)
                .arc(r, true, r * 2.0, center),
        );
        if has_bypass {
            self.line(&mut contents, self.bypass(width, center));
        }
        Shape {
            class: "repetition",
            contents,
            width,
            height,
            up: center,
            down: height - center,
        }
    }
}

enum Symbol {
    Terminal,
    NonTerminal,
    Special,
}

/// `nodeToLabel` of Mermaid's PEG parser.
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

/// Mermaid's `PathBuilder`.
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
        let r = js_num(radius);
        let _ = write!(
            self.0,
            " A {r} {r} 0 0 {} {} {}",
            u8::from(sweep),
            js_num(x),
            js_num(y)
        );
        self
    }
}
