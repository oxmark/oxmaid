//! Sankey rendering, after Mermaid 12.3's `sankeyRenderer.ts` and
//! `styles.js`.

use super::layout::{self, Alignment, Graph, Layout, Parameters};
use super::Sankey;
use crate::config::Value;
use crate::doc;
use crate::dom::{js_num, Dom};
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::text::{arial_bbox_extent, arial_width, layout_units, FontStyle};
use crate::theme::Theme;
use crate::RenderOptions;

const STYLES: &str = r#"
  .label {
    font-family: ${options.fontFamily};
  }

  .node-labels {
    font-family: ${options.fontFamily};
  }

  /* Outlined label style - background stroke for better readability */
  .sankey-label-bg {
    stroke: ${options.mainBkg || options.background || '#fff'};
    stroke-width: 4px;
    stroke-linejoin: round;
    paint-order: stroke;
  }

  /* Foreground label text */
  .sankey-label-fg {
    fill: ${options.textColor};
  }

  /* Node styling */
  .node rect {
    shape-rendering: crispEdges;
  }

  /* Link styling */
  .link {
    fill: none;
    stroke-opacity: 0.5;
    mix-blend-mode: multiply;
  }
"#;

/// d3's `schemeTableau10`.
const TABLEAU: [&str; 10] = [
    "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab",
];

/// Renders a Sankey diagram to SVG, as Mermaid 12.3's `sankeyRenderer`.
pub fn render(diagram: &Sankey, options: &RenderOptions) -> String {
    let config = &diagram.config;
    let lookup = |key| config.lookup("sankey", key);
    let number = |key, default| {
        lookup(key)
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .unwrap_or(default)
    };
    let flag = |key, default| lookup(key).and_then(Value::as_bool).unwrap_or(default);
    let string = |key, default| lookup(key).and_then(Value::as_str).unwrap_or(default);
    let width = number("width", 600.0);
    let height = number("height", 400.0);
    let use_max_width = flag("useMaxWidth", true);
    let show_values = flag("showValues", true);
    let prefix = string("prefix", "");
    let suffix = string("suffix", "");
    let node_width = number("nodeWidth", 10.0);
    let node_padding = number("nodePadding", 12.0);
    let outlined = string("labelStyle", "legacy") == "outlined";
    let link_color = string("linkColor", "gradient");
    let alignment = match string("nodeAlignment", "justify") {
        "left" => Alignment::Left,
        "right" => Alignment::Right,
        "center" => Alignment::Center,
        _ => Alignment::Justify,
    };

    let id = options.id_prefix.as_str();
    let theme = Theme::resolve(config, "sankey");
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: config.look.as_deref().unwrap_or("classic"),
        svg_id: &svg_id,
    };
    // The only other expression: `options.mainBkg || options.background || '#fff'`.
    let diagram_css = fill(STYLES, &style_options, &mut |_| {
        ["mainBkg", "background"]
            .iter()
            .map(|k| theme.get(k))
            .find(|v| v.truthy())
            .map_or_else(|| "#fff".to_string(), |v| v.to_js_string())
    });
    let css = stylesheet(&style_options, &diagram_css, &user_styles(config));

    let Layout { nodes, links } = Graph::new(diagram.nodes.len(), &diagram.links)
        .map(|graph| {
            layout::compute(
                graph,
                Parameters {
                    width,
                    height,
                    node_width,
                    padding: node_padding + if show_values { 15.0 } else { 0.0 },
                    alignment,
                },
            )
        })
        .unwrap_or_default();

    // findCentralNodeLayer
    let (mut max_value, mut central_layer) = (0.0, 0);
    for node in &nodes {
        if node.value > max_value {
            max_value = node.value;
            central_layer = node.layer;
        }
    }

    // d3.scaleOrdinal(schemeTableau10), asked only for nodes without a color.
    let custom = lookup("nodeColors");
    let mut scheme: Vec<&str> = Vec::new();
    let mut colors: Vec<String> = Vec::with_capacity(nodes.len());
    for name in &diagram.nodes {
        let color = match custom.and_then(|c| c.get(name)) {
            Some(Value::Null) | None => {
                let i = match scheme.iter().position(|n| *n == name) {
                    Some(i) => i,
                    None => {
                        scheme.push(name);
                        scheme.len() - 1
                    }
                };
                TABLEAU[i % TABLEAU.len()].to_string()
            }
            Some(v) => value_string(v),
        };
        colors.push(color);
    }

    let mut uid = 0;
    let mut bbox = BBox::default();
    let mut dom = doc::root(id);
    let nodes_g = dom.append(Dom::ROOT, "g");
    dom.attr(nodes_g, "class", "nodes");
    for (i, node) in nodes.iter().enumerate() {
        let g = dom.append(nodes_g, "g");
        uid += 1;
        dom.attr(g, "class", "node")
            .attr(g, "id", format!("node-{uid}"))
            .attr(
                g,
                "transform",
                format!("translate({},{})", js_num(node.x0), js_num(node.y0)),
            )
            .num(g, "x", node.x0)
            .num(g, "y", node.y0);
        let rect = dom.append(g, "rect");
        let (h, w) = (node.y1 - node.y0, node.x1 - node.x0);
        dom.num(rect, "height", h)
            .num(rect, "width", w)
            .attr(rect, "fill", colors[i].clone());
        bbox.add_rect(f(node.x0) + 0.0, f(node.y0), f(w), f(h));
    }

    let labels = dom.append(Dom::ROOT, "g");
    dom.attr(labels, "class", "node-labels")
        .attr(labels, "font-size", "14");
    let label = |d: &layout::Node| -> (f64, &'static str) {
        let left = if outlined {
            d.layer < central_layer
        } else {
            d.x0 >= width / 2.0
        };
        if left {
            (d.x0 - 6.0, "end")
        } else {
            (d.x1 + 6.0, "start")
        }
    };
    let classes: &[Option<&'static str>] = if outlined {
        &[Some("sankey-label-bg"), Some("sankey-label-fg")]
    } else {
        &[None]
    };
    let dy = if show_values { 0.0 } else { 0.35 * 14.0 };
    for class in classes {
        for (i, node) in nodes.iter().enumerate() {
            let text = dom.append(labels, "text");
            if let Some(class) = class {
                dom.attr(text, "class", *class);
            }
            let (x, anchor) = label(node);
            let y = (node.y1 + node.y0) / 2.0;
            dom.num(text, "x", x)
                .num(text, "y", y)
                .attr(text, "dy", if show_values { "0em" } else { "0.35em" })
                .attr(text, "text-anchor", anchor);
            let content = if show_values {
                format!(
                    "{}\n{prefix}{}{suffix}",
                    diagram.nodes[i],
                    js_num(js_round(node.value * 100.0) / 100.0)
                )
            } else {
                diagram.nodes[i].clone()
            };
            bbox.add_text(&content, x, y, dy, anchor);
            dom.text(text, content);
        }
    }

    let links_g = dom.append(Dom::ROOT, "g");
    dom.attr(links_g, "class", "links")
        .attr(links_g, "fill", "none")
        .attr(links_g, "stroke-opacity", "0.5");
    for link in &links {
        let g = dom.append(links_g, "g");
        dom.attr(g, "class", "link")
            .style(g, "mix-blend-mode", "multiply");
        let (source, target) = (&nodes[link.source], &nodes[link.target]);
        let stroke = match link_color {
            "gradient" => {
                uid += 1;
                let gradient_id = format!("linearGradient-{uid}");
                let gradient = dom.append(g, "linearGradient");
                dom.attr(gradient, "id", gradient_id.clone())
                    .attr(gradient, "gradientUnits", "userSpaceOnUse")
                    .num(gradient, "x1", source.x1)
                    .num(gradient, "x2", target.x0);
                for (offset, node) in [("0%", link.source), ("100%", link.target)] {
                    let stop = dom.append(gradient, "stop");
                    dom.attr(stop, "offset", offset)
                        .attr(stop, "stop-color", colors[node].clone());
                }
                format!("url(#{gradient_id})")
            }
            "source" => colors[link.source].clone(),
            "target" => colors[link.target].clone(),
            color => color.to_string(),
        };
        let path = dom.append(g, "path");
        let (sx, tx) = (source.x1, target.x0);
        let mx = (sx + tx) / 2.0;
        dom.attr(
            path,
            "d",
            format!(
                "M{},{}C{},{},{},{},{},{}",
                r3(sx),
                r3(link.y0),
                r3(mx),
                r3(link.y0),
                r3(mx),
                r3(link.y1),
                r3(tx),
                r3(link.y1)
            ),
        )
        .attr(path, "stroke", stroke)
        .num(path, "stroke-width", js_max(1.0, link.width));
        bbox.add_points(&[(sx, link.y0), (tx, link.y1)]);
    }

    // setupGraphViewbox(undefined, svg, 0, useMaxWidth)
    let (x, y, w, h) = bbox.rect();
    doc::configure_size(&mut dom, js_num(h), js_num(w), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("{} {} {} {}", js_num(x), js_num(y), js_num(w), js_num(h)),
    );
    doc::finish(dom, id, "sankey", None, None, css)
}

/// A config value as `String(value)` sets it as an attribute.
fn value_string(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        other => other.as_f64().map_or_else(String::new, js_num),
    }
}

/// `Math.round`.
fn js_round(v: f64) -> f64 {
    let floor = v.floor();
    if v - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `Math.max` of two numbers.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// A coordinate as d3-path writes it (Mermaid's d3-shape does not round).
fn r3(v: f64) -> String {
    js_num(v)
}

/// A value in Chromium's single precision geometry.
fn f(v: f64) -> f32 {
    v as f32
}

/// The union `getBBox()` computes over the diagram, in single precision.
#[derive(Default)]
struct BBox {
    rect: Option<(f32, f32, f32, f32)>,
}

impl BBox {
    fn unite(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.rect = Some(match self.rect {
            None => (x0, y0, x1, y1),
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
        });
    }

    /// Geometry with a NaN coordinate (zero flows) is invalid and ignored.
    fn add_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if [x, y, w, h].iter().any(|v| v.is_nan()) {
            return;
        }
        self.unite(x, y, x + w, y + h);
    }

    fn add_points(&mut self, points: &[(f64, f64)]) {
        if points.iter().any(|p| p.0.is_nan() || p.1.is_nan()) {
            return;
        }
        let xs = points.iter().map(|p| f(p.0));
        let ys = points.iter().map(|p| f(p.1));
        let (x0, x1) = xs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
        let (y0, y1) = ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), v| {
            (a.min(v), b.max(v))
        });
        self.unite(x0, y0, x1, y1);
    }

    /// An SVG `<text>` line at 14px Arial: its advance (anchored) and ink
    /// horizontally, the font's ascent and descent vertically.
    fn add_text(&mut self, text: &str, x: f64, y: f64, dy: f64, anchor: &str) {
        let (left, right) = arial_bbox_extent(text, 14.0);
        if right - left == 0.0 {
            return;
        }
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let advance = layout_units(arial_width(&line, 14.0, FontStyle::Regular));
        // An unparsable `y` attribute ("NaN") counts as 0.
        let y = if y.is_nan() { 0.0 } else { y };
        let start = if anchor == "end" { x - advance } else { x };
        self.add_rect(f(start + left), f(y) + f(dy) - 13.0, f(right - left), 16.0);
    }

    fn rect(&self) -> (f64, f64, f64, f64) {
        let (x0, y0, x1, y1) = self.rect.unwrap_or_default();
        (
            f64::from(x0),
            f64::from(y0),
            f64::from(x1 - x0),
            f64::from(y1 - y0),
        )
    }
}
