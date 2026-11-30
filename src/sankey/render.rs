use std::fmt::Write;

use crate::config::Value;
use crate::svg::{esc, num, safe_css_value, Decimal};
use crate::text::{arial_width, layout_units, trebuchet_width, FontStyle};
use crate::RenderOptions;

use super::layout::{self, Alignment, Graph, Parameters};
use super::Sankey;

const TABLEAU: [&str; 10] = [
    "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab",
];

struct Label {
    x: f64,
    y: f64,
    anchor: &'static str,
    text: String,
}

/// Renders a Sankey diagram to SVG with horizontal links.
pub fn render(diagram: &Sankey, options: &RenderOptions) -> String {
    let config = &diagram.config;
    let lookup = |key| config.lookup("sankey", key);
    let number = |key, min, default| {
        lookup(key)
            .and_then(Value::as_f64)
            .filter(|n| *n >= min && *n <= 1_000_000.0)
            .unwrap_or(default)
    };
    let flag = |key, default| lookup(key).and_then(Value::as_bool).unwrap_or(default);
    let strings = |key, default| lookup(key).and_then(Value::as_str).unwrap_or(default);
    let width = number("width", 1.0, 600.0);
    let height = number("height", 1.0, 400.0);
    let node_width = number("nodeWidth", 0.0, 10.0).min(width);
    let show_values = flag("showValues", true);
    let outlined = strings("labelStyle", "legacy") == "outlined";
    let prefix = strings("prefix", "");
    let suffix = strings("suffix", "");
    let link_color = safe_css_value(strings("linkColor", "gradient")).unwrap_or("gradient");
    let alignment = match strings("nodeAlignment", "justify") {
        "left" => Alignment::Left,
        "right" => Alignment::Right,
        "center" => Alignment::Center,
        _ => Alignment::Justify,
    };
    let layout = Graph::new(diagram.nodes.len(), &diagram.links)
        .ok()
        .map(|graph| {
            layout::compute(
                graph,
                Parameters {
                    width,
                    height,
                    node_width,
                    padding: number("nodePadding", 0.0, 12.0)
                        + if show_values { 15.0 } else { 0.0 },
                    alignment,
                },
            )
        })
        .unwrap_or_default();
    let mut central_layer = 0;
    let mut largest = 0.0;
    for node in &layout.nodes {
        if node.value > largest {
            largest = node.value;
            central_layer = node.layer;
        }
    }
    let values = config
        .raw
        .as_ref()
        .and_then(|raw| raw.get("themeVariables"));
    let variable = |key| values.and_then(|v| v.get(key)).and_then(Value::as_str);
    let paint = |key, fallback| variable(key).and_then(safe_css_value).unwrap_or(fallback);
    let (default_font, default_ink, default_background) = match config.theme.as_deref() {
        Some("neo") => ("arial, sans-serif", "#333", "#fff"),
        Some("neo-dark") => ("arial, sans-serif", "#ccc", "#2a2020"),
        Some("redux" | "redux-color") => (
            "\"Recursive Variable\", arial, sans-serif",
            "#28253d",
            "#fff",
        ),
        Some("redux-dark" | "redux-dark-color") => (
            "\"Recursive Variable\", arial, sans-serif",
            "#ccc",
            "#111113",
        ),
        Some("dark") => (DEFAULT_FONT, "#ccc", "#1f2020"),
        Some("forest") => (DEFAULT_FONT, "#000", "#cde498"),
        Some("neutral") => (DEFAULT_FONT, "#000", "#eee"),
        Some("base") => (DEFAULT_FONT, "#333", "#fff4dd"),
        _ => (DEFAULT_FONT, "#333", "#ECECFF"),
    };
    let font = variable("fontFamily").unwrap_or(default_font);
    let ink = paint("textColor", default_ink);
    let outline_color = paint("mainBkg", paint("background", default_background));
    let id = esc(&options.id_prefix);
    let mut fallback_index = 0;
    let colors: Vec<&str> = diagram
        .nodes
        .iter()
        .map(|name| {
            lookup("nodeColors")
                .and_then(|colors| colors.get(name))
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or_else(|| {
                    let color = TABLEAU[fallback_index % TABLEAU.len()];
                    fallback_index += 1;
                    color
                })
        })
        .collect();

    let mut bounds = Bounds::new();
    let mut svg_nodes = String::new();
    let mut labels = Vec::new();
    let trebuchet = font.to_ascii_lowercase().contains("trebuchet ms");
    for (i, node) in layout.nodes.iter().enumerate() {
        let x = num(node.x);
        let y = num(node.y);
        let _ = write!(
            svg_nodes,
            r#"<g class="node" id="{id}-node-{i}" transform="translate({x},{y})" x="{x}" y="{y}"><rect height="{}" width="{}" fill="{}" shape-rendering="crispEdges"/></g>"#,
            num(node.height),
            num(node_width),
            colors[i]
        );
        bounds.add(node.x, node.y);
        bounds.add(node.x + node_width, node.y + node.height);
        let right = if outlined {
            node.layer >= central_layer
        } else {
            node.x < width / 2.0
        };
        let (x, anchor) = if right {
            (node.x + node_width + 6.0, "start")
        } else {
            (node.x - 6.0, "end")
        };
        let y = node.y + node.height / 2.0;
        let mut text = diagram.nodes[i].clone();
        if show_values {
            let _ = write!(text, "\n{prefix}{}{suffix}", value_text(node.value));
        }
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            let label_width = layout_units(if trebuchet {
                trebuchet_width(&collapsed, 14.0)
            } else {
                arial_width(&collapsed, 14.0, FontStyle::Regular)
            });
            let offset = if show_values { 0.0 } else { 4.9 };
            let (left, right) = if right {
                (x, x + label_width)
            } else {
                (x - label_width, x)
            };
            bounds.add(left, y + offset - 13.0);
            bounds.add(right, y + offset + 3.0);
        }
        labels.push(Label { x, y, anchor, text });
    }

    let mut svg_links = String::new();
    for (i, (link, position)) in diagram.links.iter().zip(&layout.links).enumerate() {
        let start_x = layout.nodes[link.source].x + node_width;
        let end_x = layout.nodes[link.target].x;
        let middle_x = (start_x + end_x) / 2.0;
        let stroke_width = num(position.width.max(1.0));
        bounds.add(start_x, position.from_y);
        bounds.add(end_x, position.to_y);
        svg_links.push_str(r#"<g class="link" style="mix-blend-mode: multiply;">"#);
        let gradient = format!("{id}-gradient-{i}");
        let paint = match link_color {
            "gradient" => {
                let _ = write!(
                    svg_links,
                    r#"<linearGradient id="{gradient}" gradientUnits="userSpaceOnUse" x1="{}" x2="{}"><stop offset="0%" stop-color="{}"/><stop offset="100%" stop-color="{}"/></linearGradient>"#,
                    num(start_x),
                    num(end_x),
                    colors[link.source],
                    colors[link.target]
                );
                format!("url(#{gradient})")
            }
            "source" => colors[link.source].to_owned(),
            "target" => colors[link.target].to_owned(),
            color => color.to_owned(),
        };
        let _ = write!(
            svg_links,
            r#"<path d="M{},{}C{},{},{},{},{},{}" stroke="{paint}" stroke-width="{stroke_width}"/></g>"#,
            position_text(start_x),
            position_text(position.from_y),
            position_text(middle_x),
            position_text(position.from_y),
            position_text(middle_x),
            position_text(position.to_y),
            position_text(end_x),
            position_text(position.to_y)
        );
    }
    if layout.nodes.is_empty() {
        bounds.add(0.0, 0.0);
        bounds.add(width, height);
    }
    let svg_width = num((bounds.right - bounds.left).max(1.0));
    let svg_height = num((bounds.bottom - bounds.top).max(1.0));
    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" role="graphics-document document" aria-roledescription="sankey" viewBox="{} {} {svg_width} {svg_height}" font-family="{}" fill="{ink}""#,
        num(bounds.left),
        num(bounds.top),
        esc(font)
    );
    if flag("useMaxWidth", true) {
        let _ = write!(svg, r#" width="100%" style="max-width: {svg_width}px;""#);
    } else {
        let _ = write!(svg, r#" width="{svg_width}" height="{svg_height}""#);
    }
    let title = config.title.as_deref().filter(|title| !title.is_empty());
    if title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    svg.push('>');
    if let Some(title) = title {
        let _ = write!(
            svg,
            r#"<title id="chart-title-{id}">{}</title>"#,
            esc(title)
        );
    }
    svg.push_str(r#"<g></g><g class="nodes">"#);
    svg.push_str(&svg_nodes);
    svg.push_str(r#"</g><g class="node-labels" font-size="14">"#);
    let dy = if show_values { "0em" } else { "0.35em" };
    if outlined {
        let background = format!(
            r#" class="sankey-label-bg" stroke="{outline_color}" stroke-width="4px" stroke-linejoin="round" paint-order="stroke""#
        );
        write_labels(&mut svg, &labels, dy, &background);
        write_labels(&mut svg, &labels, dy, r#" class="sankey-label-fg""#);
    } else {
        write_labels(&mut svg, &labels, dy, "");
    }
    svg.push_str(r#"</g><g class="links" fill="none" stroke-opacity="0.5">"#);
    svg.push_str(&svg_links);
    svg.push_str("</g></svg>");
    svg
}

const DEFAULT_FONT: &str = "\"trebuchet ms\", verdana, arial, sans-serif";

fn position_text(value: f64) -> Decimal {
    Decimal((value * 1000.0).round() / 1000.0)
}

fn value_text(value: f64) -> Decimal {
    if value <= f64::MAX / 100.0 {
        num(value)
    } else {
        Decimal(value)
    }
}

fn write_labels(svg: &mut String, labels: &[Label], dy: &str, style: &str) {
    for label in labels {
        let _ = write!(
            svg,
            r#"<text{style} x="{}" y="{}" dy="{dy}" text-anchor="{}">{}</text>"#,
            num(label.x),
            num(label.y),
            label.anchor,
            esc(&label.text)
        );
    }
}

struct Bounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

impl Bounds {
    fn new() -> Self {
        Self {
            left: f64::INFINITY,
            top: f64::INFINITY,
            right: f64::NEG_INFINITY,
            bottom: f64::NEG_INFINITY,
        }
    }

    fn add(&mut self, x: f64, y: f64) {
        self.left = self.left.min(x);
        self.top = self.top.min(y);
        self.right = self.right.max(x);
        self.bottom = self.bottom.max(y);
    }
}
