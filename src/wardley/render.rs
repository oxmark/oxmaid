//! A port of Mermaid 12.3's `wardleyRenderer.ts`: the same elements, in the
//! same order, with the same attributes and the same number arithmetic.
//!
//! The renderer starts with `svg.selectAll('*').remove()`, which also drops
//! the `<style>` element Mermaid inserted before drawing: a Wardley map has
//! no stylesheet, only presentation attributes.

use crate::browser_math::BrowserMath;
use std::collections::{HashMap, HashSet};

use crate::dom::{js_num, Dom, NodeId};
use crate::text::{svg_text_height, SvgFont};
use crate::theme::Theme;
use crate::RenderOptions;

use super::{Flow, ForceKind, Node, NodeKind, Strategy, Wardley};

const DEFAULT_STAGES: &[&str] = &["Genesis", "Custom Built", "Product", "Commodity"];

/// `getConfigValues()`.
struct Settings {
    width: f64,
    height: f64,
    padding: f64,
    radius: f64,
    label_offset: f64,
    axis_font: f64,
    label_font: f64,
    grid: bool,
    max_width: bool,
}

impl Settings {
    fn new(map: &Wardley) -> Self {
        // Mermaid's `sanitizeDirective` drops the `wardley-beta` section, so
        // this normally finds nothing and the defaults apply.
        let settings = map.config.raw.as_ref().and_then(|v| v.get("wardley-beta"));
        let number = |name, default| {
            settings
                .and_then(|v| v.get(name))
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        let boolean = |name, default| {
            settings
                .and_then(|v| v.get(name))
                .and_then(|v| v.as_bool())
                .unwrap_or(default)
        };
        let (width, height) = map
            .size
            .unwrap_or_else(|| (number("width", 900.0), number("height", 600.0)));
        Self {
            width,
            height,
            padding: number("padding", 48.0),
            radius: number("nodeRadius", 6.0),
            label_offset: number("nodeLabelOffset", 8.0),
            axis_font: number("axisFontSize", 12.0),
            label_font: number("labelFontSize", 10.0),
            grid: boolean("showGrid", false),
            max_width: boolean("useMaxWidth", true),
        }
    }

    fn chart_width(&self) -> f64 {
        self.width - self.padding * 2.0
    }

    fn chart_height(&self) -> f64 {
        self.height - self.padding * 2.0
    }

    fn x(&self, value: f64) -> f64 {
        self.padding + (value / 100.0) * self.chart_width()
    }

    fn y(&self, value: f64) -> f64 {
        self.height - self.padding - (value / 100.0) * self.chart_height()
    }

    fn square(&self) -> f64 {
        self.radius * 1.6
    }

    fn link_radius(&self, node: &Node) -> f64 {
        if node.pipeline_parent {
            self.square() / 2.0_f64.sqrt()
        } else {
            self.radius
        }
    }
}

/// `getTheme()`.
struct Colors {
    background: String,
    axis: String,
    axis_text: String,
    grid: String,
    component_fill: String,
    component_stroke: String,
    component_label: String,
    link: String,
    evolution: String,
}

impl Colors {
    fn new(theme: &Theme) -> Self {
        let wardley = theme.get("wardley");
        let pick = |key: &str, fallbacks: &[&str], default: &str| {
            std::iter::once(wardley.get(key))
                .chain(fallbacks.iter().map(|name| theme.get(name)))
                .find(|v| !v.is_nullish())
                .map_or_else(|| default.to_string(), |v| v.to_js_string())
        };
        Self {
            background: pick("backgroundColor", &["background"], "#fff"),
            axis: pick("axisColor", &[], "#000"),
            axis_text: pick("axisTextColor", &["primaryTextColor"], "#222"),
            grid: pick("gridColor", &[], "rgba(100, 100, 100, 0.2)"),
            component_fill: pick("componentFill", &[], "#fff"),
            component_stroke: pick("componentStroke", &[], "#000"),
            component_label: pick("componentLabelColor", &["primaryTextColor"], "#222"),
            link: pick("linkStroke", &[], "#000"),
            evolution: pick("evolutionStroke", &[], "#dc3545"),
        }
    }
}

#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

struct Scene<'a> {
    map: &'a Wardley,
    s: Settings,
    c: Colors,
    dom: Dom,
    root: NodeId,
    id: &'a str,
    positions: Vec<Point>,
    by_id: HashMap<&'a str, usize>,
}

/// Renders a Mermaid Wardley map to SVG.
pub fn render(map: &Wardley, options: &RenderOptions) -> String {
    let s = Settings::new(map);
    let theme = Theme::resolve(&map.config, "wardley-beta");
    let c = Colors::new(&theme);
    let id = options.id_prefix.as_str();

    let mut dom = Dom::new("svg");
    dom.attr(Dom::ROOT, "id", id.to_string())
        .attr(Dom::ROOT, "width", "100%")
        .attr(Dom::ROOT, "xmlns", "http://www.w3.org/2000/svg");
    crate::doc::configure_size(&mut dom, js_num(s.height), js_num(s.width), s.max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!("0 0 {} {}", js_num(s.width), js_num(s.height)),
    );
    let root = dom.append(Dom::ROOT, "g");
    dom.attr(root, "class", "wardley-map");

    let mut scene = Scene {
        map,
        positions: map
            .nodes
            .iter()
            .map(|node| Point {
                x: s.x(node.position.evolution),
                y: s.y(node.position.visibility),
            })
            .collect(),
        by_id: map
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.id.as_str(), i))
            .collect(),
        s,
        c,
        dom,
        root,
        id,
    };
    scene.markers();
    scene.frame();
    scene.pipelines();
    scene.links();
    scene.trends();
    scene.nodes();
    scene.annotations();
    scene.notes();
    scene.forces();
    finish(scene.dom, id, map)
}

/// The accessibility attributes and elements Mermaid adds after drawing.
fn finish(mut dom: Dom, id: &str, map: &Wardley) -> String {
    dom.attr(Dom::ROOT, "role", "graphics-document document");
    dom.attr(Dom::ROOT, "aria-roledescription", "wardley");
    if let Some(d) = map.acc_descr.as_deref().filter(|d| !d.is_empty()) {
        dom.attr(Dom::ROOT, "aria-describedby", format!("chart-desc-{id}"));
        let n = dom.prepend(Dom::ROOT, "desc");
        dom.attr(n, "id", format!("chart-desc-{id}"));
        dom.text(n, d.to_string());
    }
    if let Some(t) = map.acc_title.as_deref().filter(|t| !t.is_empty()) {
        dom.attr(Dom::ROOT, "aria-labelledby", format!("chart-title-{id}"));
        let n = dom.prepend(Dom::ROOT, "title");
        dom.attr(n, "id", format!("chart-title-{id}"));
        dom.text(n, t.to_string());
    }
    let mut out = String::new();
    dom.serialize(Dom::ROOT, &mut out);
    out
}

impl Scene<'_> {
    fn markers(&mut self) {
        let defs = self.dom.append(Dom::ROOT, "defs");
        for (name, ref_x, size, orient, d, fill) in [
            (
                "arrow",
                "9",
                "6",
                "auto-start-reverse",
                "M 0 0 L 10 5 L 0 10 z",
                &self.c.evolution,
            ),
            (
                "link-arrow-end",
                "9",
                "5",
                "auto",
                "M 0 0 L 10 5 L 0 10 z",
                &self.c.link,
            ),
            (
                "link-arrow-start",
                "1",
                "5",
                "auto",
                "M 10 0 L 0 5 L 10 10 z",
                &self.c.link,
            ),
        ] {
            let marker = self.dom.append(defs, "marker");
            self.dom
                .attr(marker, "id", format!("{name}-{}", self.id))
                .attr(marker, "viewBox", "0 0 10 10")
                .attr(marker, "refX", ref_x)
                .attr(marker, "refY", "5")
                .attr(marker, "markerWidth", size)
                .attr(marker, "markerHeight", size)
                .attr(marker, "orient", orient);
            let path = self.dom.append(marker, "path");
            self.dom
                .attr(path, "d", d)
                .attr(path, "fill", fill.clone())
                .attr(path, "stroke", "none");
        }
    }

    /// Background, title, axes, stages and grid.
    fn frame(&mut self) {
        let s = &self.s;
        let (width, height, padding) = (s.width, s.height, s.padding);
        let (chart_width, chart_height) = (s.chart_width(), s.chart_height());
        let root = self.root;
        let dom = &mut self.dom;
        let c = &self.c;

        let rect = dom.append(root, "rect");
        dom.attr(rect, "class", "wardley-background")
            .num(rect, "width", width)
            .num(rect, "height", height)
            .attr(rect, "fill", c.background.clone());

        if let Some(title) = self.map.title.as_deref().filter(|t| !t.is_empty()) {
            let text = dom.append(root, "text");
            dom.attr(text, "class", "wardley-title")
                .num(text, "x", width / 2.0)
                .num(text, "y", padding / 2.0)
                .attr(text, "fill", c.axis_text.clone())
                .num(text, "font-size", s.axis_font * 1.05)
                .attr(text, "font-weight", "bold")
                .attr(text, "text-anchor", "middle")
                .attr(text, "dominant-baseline", "middle")
                .text(text, title.to_string());
        }

        let axes = dom.append(root, "g");
        dom.attr(axes, "class", "wardley-axes");
        for (x1, x2, y1, y2) in [
            (padding, width - padding, height - padding, height - padding),
            (padding, padding, padding, height - padding),
        ] {
            let line = dom.append(axes, "line");
            dom.num(line, "x1", x1)
                .num(line, "x2", x2)
                .num(line, "y1", y1)
                .num(line, "y2", y2)
                .attr(line, "stroke", c.axis.clone())
                .attr(line, "stroke-width", "1");
        }
        let text = dom.append(axes, "text");
        dom.attr(text, "class", "wardley-axis-label wardley-axis-label-x")
            .num(text, "x", padding + chart_width / 2.0)
            .num(text, "y", height - padding / 4.0)
            .attr(text, "fill", c.axis_text.clone())
            .num(text, "font-size", s.axis_font)
            .attr(text, "font-weight", "bold")
            .attr(text, "text-anchor", "middle")
            .text(text, "Evolution");
        let (yx, yy) = (padding / 3.0, padding + chart_height / 2.0);
        let text = dom.append(axes, "text");
        dom.attr(text, "class", "wardley-axis-label wardley-axis-label-y")
            .num(text, "x", yx)
            .num(text, "y", yy)
            .attr(text, "fill", c.axis_text.clone())
            .num(text, "font-size", s.axis_font)
            .attr(text, "font-weight", "bold")
            .attr(text, "text-anchor", "middle")
            .attr(
                text,
                "transform",
                format!("rotate(-90 {} {})", js_num(yx), js_num(yy)),
            )
            .text(text, "Visibility");

        let stages = &self.map.stages;
        let names: Vec<&str> = if stages.is_empty() {
            DEFAULT_STAGES.to_vec()
        } else {
            stages.iter().map(|stage| stage.name.as_str()).collect()
        };
        let boundaries: Vec<f64> = stages.iter().filter_map(|stage| stage.boundary).collect();
        let spans: Vec<(f64, f64)> = if !stages.is_empty() && boundaries.len() == names.len() {
            let mut previous = 0.0;
            boundaries
                .iter()
                .map(|&end| {
                    let span = (previous, end);
                    previous = end;
                    span
                })
                .collect()
        } else {
            let stage_width = 1.0 / names.len() as f64;
            (0..names.len())
                .map(|i| (i as f64 * stage_width, (i + 1) as f64 * stage_width))
                .collect()
        };
        let group = dom.append(root, "g");
        dom.attr(group, "class", "wardley-stages");
        for (i, (name, (start, end))) in names.iter().zip(spans).enumerate() {
            let start_x = padding + start * chart_width;
            let end_x = padding + end * chart_width;
            let center = (start_x + end_x) / 2.0;
            if i > 0 {
                let line = dom.append(group, "line");
                dom.num(line, "x1", start_x)
                    .num(line, "x2", start_x)
                    .num(line, "y1", padding)
                    .num(line, "y2", height - padding)
                    .attr(line, "stroke", "#000")
                    .attr(line, "stroke-width", "1")
                    .attr(line, "stroke-dasharray", "5 5")
                    .attr(line, "opacity", "0.8");
            }
            let text = dom.append(group, "text");
            dom.attr(text, "class", "wardley-stage-label")
                .num(text, "x", center)
                .num(text, "y", height - padding / 1.5)
                .attr(text, "fill", c.axis_text.clone())
                .num(text, "font-size", s.axis_font - 2.0)
                .attr(text, "text-anchor", "middle")
                .text(text, name.to_string());
        }

        if s.grid {
            let group = dom.append(root, "g");
            dom.attr(group, "class", "wardley-grid");
            for i in 1..4 {
                let ratio = f64::from(i) / 4.0;
                let x = padding + chart_width * ratio;
                let y = height - padding - chart_height * ratio;
                for (x1, x2, y1, y2) in [
                    (x, x, padding, height - padding),
                    (padding, width - padding, y, y),
                ] {
                    let line = dom.append(group, "line");
                    dom.num(line, "x1", x1)
                        .num(line, "x2", x2)
                        .num(line, "y1", y1)
                        .num(line, "y2", y2)
                        .attr(line, "stroke", c.grid.clone())
                        .attr(line, "stroke-dasharray", "2 6");
                }
            }
        }
    }

    fn pipelines(&mut self) {
        if self.map.pipelines.is_empty() {
            return;
        }
        let boxes = self.dom.append(self.root, "g");
        self.dom.attr(boxes, "class", "wardley-pipelines");
        let links = self.dom.append(self.root, "g");
        self.dom.attr(links, "class", "wardley-pipeline-links");
        for pipeline in &self.map.pipelines {
            if pipeline.components.is_empty() {
                continue;
            }
            let mut sorted: Vec<usize> = pipeline
                .components
                .iter()
                .filter_map(|id| self.by_id.get(id.as_str()).copied())
                .collect();
            // `Array.prototype.sort` is stable; NaN-free coordinates compare totally.
            sorted.sort_by(|&a, &b| {
                let d = self.map.nodes[a].position.evolution - self.map.nodes[b].position.evolution;
                d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
            });
            for pair in sorted.windows(2) {
                let (a, b) = (self.positions[pair[0]], self.positions[pair[1]]);
                let line = self.dom.append(links, "line");
                self.dom
                    .attr(line, "class", "wardley-pipeline-evolution-link")
                    .num(line, "x1", a.x)
                    .num(line, "y1", a.y)
                    .num(line, "x2", b.x)
                    .num(line, "y2", b.y)
                    .attr(line, "stroke", self.c.link.clone())
                    .attr(line, "stroke-width", "1")
                    .attr(line, "stroke-dasharray", "4 4");
            }
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut y = 0.0;
            for id in &pipeline.components {
                if let Some(&i) = self.by_id.get(id.as_str()) {
                    let pos = self.positions[i];
                    min_x = min_x.min(pos.x);
                    max_x = max_x.max(pos.x);
                    y = pos.y;
                }
            }
            if min_x != f64::INFINITY && max_x != f64::NEG_INFINITY {
                let padding = 15.0;
                let height = self.s.radius * 4.0;
                let top = y - height / 2.0;
                if let Some(&parent) = self.by_id.get(pipeline.parent.as_str()) {
                    self.positions[parent] = Point {
                        x: (min_x + max_x) / 2.0,
                        y: top - self.s.square() / 6.0,
                    };
                }
                let rect = self.dom.append(boxes, "rect");
                self.dom
                    .attr(rect, "class", "wardley-pipeline-box")
                    .num(rect, "x", min_x - padding)
                    .num(rect, "y", top)
                    .num(rect, "width", max_x - min_x + padding * 2.0)
                    .num(rect, "height", height)
                    .attr(rect, "fill", "none")
                    .attr(rect, "stroke", self.c.axis.clone())
                    .attr(rect, "stroke-width", "1.5")
                    .attr(rect, "rx", "4")
                    .attr(rect, "ry", "4");
            }
        }
    }

    fn links(&mut self) {
        let group = self.dom.append(self.root, "g");
        self.dom.attr(group, "class", "wardley-links");
        let mut hidden = HashSet::new();
        for pipeline in &self.map.pipelines {
            for child in &pipeline.components {
                hidden.insert((child.as_str(), pipeline.parent.as_str()));
            }
        }
        let valid: Vec<_> = self
            .map
            .links
            .iter()
            .filter_map(|link| {
                let from = *self.by_id.get(link.source.as_str())?;
                let to = *self.by_id.get(link.target.as_str())?;
                (!hidden.contains(&(link.source.as_str(), link.target.as_str())))
                    .then_some((link, from, to))
            })
            .collect();
        for &(link, from, to) in &valid {
            let a = self.positions[from];
            let b = self.positions[to];
            let ra = self.s.link_radius(&self.map.nodes[from]);
            let rb = self.s.link_radius(&self.map.nodes[to]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let distance = (dx * dx + dy * dy).sqrt();
            let (bdx, bdy) = (a.x - b.x, a.y - b.y);
            let back = (bdx * bdx + bdy * bdy).sqrt();
            let line = self.dom.append(group, "line");
            let class = if link.dashed {
                "wardley-link wardley-link--dashed"
            } else {
                "wardley-link"
            };
            self.dom
                .attr(line, "class", class)
                .num(line, "x1", a.x + (dx / distance) * ra)
                .num(line, "y1", a.y + (dy / distance) * ra)
                .num(line, "x2", b.x + (bdx / back) * rb)
                .num(line, "y2", b.y + (bdy / back) * rb)
                .attr(line, "stroke", self.c.link.clone())
                .attr(line, "stroke-width", "1");
            if link.dashed {
                self.dom.attr(line, "stroke-dasharray", "6 6");
            }
            if matches!(link.flow, Some(Flow::Forward | Flow::Bidirectional)) {
                self.dom.attr(
                    line,
                    "marker-end",
                    format!("url(#link-arrow-end-{})", self.id),
                );
            }
            if matches!(link.flow, Some(Flow::Backward | Flow::Bidirectional)) {
                self.dom.attr(
                    line,
                    "marker-start",
                    format!("url(#link-arrow-start-{})", self.id),
                );
            }
        }
        for &(link, from, to) in &valid {
            let Some(label) = link.label.as_deref().filter(|l| !l.is_empty()) else {
                continue;
            };
            let a = self.positions[from];
            let b = self.positions[to];
            let mid_x = (a.x + b.x) / 2.0;
            let mid_y = (a.y + b.y) / 2.0;
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let distance = (dx * dx + dy * dy).sqrt();
            let offset = 8.0;
            let x = mid_x + (dy / distance) * offset;
            let y = mid_y + (-dx / distance) * offset;
            let mut angle = (dy.browser_atan2(dx) * 180.0) / std::f64::consts::PI;
            if !(-90.0..=90.0).contains(&angle) {
                angle += 180.0;
            }
            let text = self.dom.append(group, "text");
            self.dom
                .attr(text, "class", "wardley-link-label")
                .num(text, "x", x)
                .num(text, "y", y)
                .attr(text, "fill", self.c.axis_text.clone())
                .num(text, "font-size", self.s.label_font)
                .attr(text, "text-anchor", "middle")
                .attr(text, "dominant-baseline", "middle")
                .attr(
                    text,
                    "transform",
                    format!("rotate({} {} {})", js_num(angle), js_num(x), js_num(y)),
                )
                .text(text, label.to_string());
        }
    }

    fn trends(&mut self) {
        let group = self.dom.append(self.root, "g");
        self.dom.attr(group, "class", "wardley-trends");
        for trend in &self.map.trends {
            let Some(&i) = self.by_id.get(trend.node.as_str()) else {
                continue;
            };
            let origin = self.positions[i];
            let target_x = self.s.x(trend.target.evolution);
            let target_y = self.s.y(trend.target.visibility);
            let dx = target_x - origin.x;
            let dy = target_y - origin.y;
            let distance = (dx * dx + dy * dy).sqrt();
            let shorten = self.s.radius + 2.0;
            let (x2, y2) = if distance > shorten {
                (
                    target_x - (dx / distance) * shorten,
                    target_y - (dy / distance) * shorten,
                )
            } else {
                (target_x, target_y)
            };
            let line = self.dom.append(group, "line");
            self.dom
                .attr(line, "class", "wardley-trend")
                .num(line, "x1", origin.x)
                .num(line, "y1", origin.y)
                .num(line, "x2", x2)
                .num(line, "y2", y2)
                .attr(line, "stroke", self.c.evolution.clone())
                .attr(line, "stroke-width", "1")
                .attr(line, "stroke-dasharray", "4 4")
                .attr(line, "marker-end", format!("url(#arrow-{})", self.id));
        }
    }

    fn circle(
        &mut self,
        parent: NodeId,
        class: Option<&'static str>,
        p: Point,
        r: f64,
        (fill, stroke, width): (String, String, &'static str),
    ) {
        let circle = self.dom.append(parent, "circle");
        if let Some(class) = class {
            self.dom.attr(circle, "class", class);
        }
        self.dom
            .num(circle, "cx", p.x)
            .num(circle, "cy", p.y)
            .num(circle, "r", r)
            .attr(circle, "fill", fill)
            .attr(circle, "stroke", stroke)
            .attr(circle, "stroke-width", width);
    }

    fn nodes(&mut self) {
        let group = self.dom.append(self.root, "g");
        self.dom.attr(group, "class", "wardley-nodes");
        for (i, node) in self.map.nodes.iter().enumerate() {
            let p = self.positions[i];
            self.node(group, node, p);
        }
    }

    fn node(&mut self, parent: NodeId, node: &Node, p: Point) {
        let radius = self.s.radius;
        let square = self.s.square();
        let stroke = self.c.component_stroke.clone();
        let anchor = node.kind == NodeKind::Anchor;
        let g = self.dom.append(parent, "g");
        let kind = match node.kind {
            NodeKind::Anchor => "anchor",
            NodeKind::Component => "component",
            NodeKind::PipelineComponent => "pipeline-component",
        };
        self.dom
            .attr(g, "class", format!("wardley-node wardley-node--{kind}"));
        if let Some(strategy) = node.strategy {
            let (class, fill, stroke) = match strategy {
                Strategy::Outsource => ("wardley-outsource-overlay", "#666", stroke.clone()),
                Strategy::Buy => ("wardley-buy-overlay", "#ccc", stroke.clone()),
                Strategy::Build => ("wardley-build-overlay", "#eee", "#000".to_string()),
                Strategy::Market => ("wardley-market-overlay", "white", stroke.clone()),
            };
            self.circle(
                g,
                Some(class),
                p,
                radius * 2.0,
                (fill.to_string(), stroke, "1"),
            );
        }
        let market = node.strategy == Some(Strategy::Market);
        if !node.pipeline_parent && !market && !anchor {
            let fill = self.c.component_fill.clone();
            self.circle(g, None, p, radius, (fill, stroke.clone(), "1"));
        }
        if market {
            let triangle = radius * 1.2;
            let cos = triangle * (std::f64::consts::PI / 6.0).browser_cos();
            let sin = triangle * (std::f64::consts::PI / 6.0).browser_sin();
            let top = Point {
                x: p.x,
                y: p.y - triangle,
            };
            let left = Point {
                x: p.x - cos,
                y: p.y + sin,
            };
            let right = Point {
                x: p.x + cos,
                y: p.y + sin,
            };
            for (a, b) in [(top, left), (left, right), (right, top)] {
                let line = self.dom.append(g, "line");
                self.dom
                    .attr(line, "class", "wardley-market-line")
                    .num(line, "x1", a.x)
                    .num(line, "y1", a.y)
                    .num(line, "x2", b.x)
                    .num(line, "y2", b.y)
                    .attr(line, "stroke", stroke.clone())
                    .attr(line, "stroke-width", "1");
            }
            for dot in [top, left, right] {
                self.circle(
                    g,
                    Some("wardley-market-dot"),
                    dot,
                    radius * 0.7,
                    ("white".into(), stroke.clone(), "2"),
                );
            }
        }
        if node.pipeline_parent {
            let rect = self.dom.append(g, "rect");
            self.dom
                .num(rect, "x", p.x - square / 2.0)
                .num(rect, "y", p.y - square / 2.0)
                .num(rect, "width", square)
                .num(rect, "height", square)
                .attr(rect, "fill", self.c.component_fill.clone())
                .attr(rect, "stroke", stroke.clone())
                .attr(rect, "stroke-width", "1");
        }
        if node.inertia {
            let mut offset = if node.pipeline_parent {
                square / 2.0 + 15.0
            } else {
                radius + 15.0
            };
            if node.strategy.is_some() {
                offset += radius + 10.0;
            }
            let height = if node.pipeline_parent {
                square
            } else {
                radius * 2.0
            };
            let line = self.dom.append(g, "line");
            self.dom
                .attr(line, "class", "wardley-inertia")
                .num(line, "x1", p.x + offset)
                .num(line, "y1", p.y - height / 2.0)
                .num(line, "x2", p.x + offset)
                .num(line, "y2", p.y + height / 2.0)
                .attr(line, "stroke", stroke)
                .attr(line, "stroke-width", "6");
        }
        let offset_x = node.label_offset.map(|(x, _)| x);
        let offset_y = node.label_offset.map(|(_, y)| y);
        let (x, y) = if anchor {
            (
                offset_x.map_or(p.x, |dx| p.x + dx),
                offset_y.map_or(p.y - 3.0, |dy| p.y + dy),
            )
        } else {
            let mut default_x = self.s.label_offset;
            let mut default_y = -self.s.label_offset;
            if node.strategy.is_some() && offset_x.is_none() {
                default_x += 10.0;
            }
            if node.strategy.is_some() && offset_y.is_none() {
                default_y -= 10.0;
            }
            (
                p.x + offset_x.unwrap_or(default_x),
                p.y + offset_y.unwrap_or(default_y),
            )
        };
        let text = self.dom.append(g, "text");
        self.dom
            .num(text, "x", x)
            .num(text, "y", y)
            .attr(text, "class", "wardley-node-label")
            .attr(
                text,
                "fill",
                if anchor {
                    "#000".to_string()
                } else {
                    self.c.component_label.clone()
                },
            )
            .num(text, "font-size", self.s.label_font)
            .attr(text, "font-weight", if anchor { "bold" } else { "normal" })
            .attr(text, "text-anchor", if anchor { "middle" } else { "start" })
            .attr(
                text,
                "dominant-baseline",
                if anchor { "middle" } else { "auto" },
            )
            .text(text, node.label.clone());
    }

    fn annotations(&mut self) {
        if self.map.annotations.is_empty() {
            return;
        }
        let group = self.dom.append(self.root, "g");
        self.dom.attr(group, "class", "wardley-annotations");
        for annotation in &self.map.annotations {
            let p = Point {
                x: self.s.x(annotation.position.evolution),
                y: self.s.y(annotation.position.visibility),
            };
            let g = self.dom.append(group, "g");
            self.dom.attr(g, "class", "wardley-annotation");
            let (axis, axis_text) = (self.c.axis.clone(), self.c.axis_text.clone());
            self.circle(g, None, p, 10.0, ("white".into(), axis, "1.5"));
            let text = self.dom.append(g, "text");
            self.dom
                .num(text, "x", p.x)
                .num(text, "y", p.y)
                .attr(text, "text-anchor", "middle")
                .attr(text, "dominant-baseline", "central")
                .attr(text, "font-size", "10")
                .attr(text, "fill", axis_text)
                .attr(text, "font-weight", "bold")
                .text(text, js_num(annotation.number));
        }
        let Some(position) = self.map.annotations_box else {
            return;
        };
        let mut box_x = self.s.x(position.evolution);
        let mut box_y = self.s.y(position.visibility);
        let padding = 10.0;
        let line_height = 16.0;
        let box_group = self.dom.append(group, "g");
        self.dom.attr(box_group, "class", "wardley-annotations-box");
        let mut sorted: Vec<_> = self
            .map
            .annotations
            .iter()
            .filter(|a| !a.text.is_empty())
            .collect();
        sorted.sort_by(|a, b| {
            (a.number - b.number)
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if sorted.is_empty() {
            return;
        }
        let lines: Vec<String> = sorted
            .iter()
            .map(|a| format!("{}. {}", js_num(a.number), a.text))
            .collect();
        // The text has no font family: the browser's default serif face.
        let max_width = lines
            .iter()
            .map(|t| computed_text_length(t))
            .fold(0.0, f64::max);
        let max_height = lines
            .iter()
            .map(|t| svg_text_height(t, 11.0, SvgFont::Times))
            .fold(0.0, f64::max);
        let box_width = max_width + padding * 2.0 + 105.0;
        let box_height = lines.len() as f64 * line_height + padding * 2.0 + max_height / 2.0;
        let min_x = self.s.padding;
        let max_x = self.s.width - self.s.padding - box_width;
        let min_y = self.s.padding;
        let max_y = self.s.height - self.s.padding - box_height;
        box_x = min_x.max(box_x.min(max_x));
        box_y = min_y.max(box_y.min(max_y));
        let rect = self.dom.append(box_group, "rect");
        self.dom
            .num(rect, "x", box_x)
            .num(rect, "y", box_y)
            .num(rect, "width", box_width)
            .num(rect, "height", box_height)
            .attr(rect, "fill", "white")
            .attr(rect, "stroke", self.c.axis.clone())
            .attr(rect, "stroke-width", "1.5")
            .attr(rect, "rx", "4")
            .attr(rect, "ry", "4");
        for (i, line) in lines.into_iter().enumerate() {
            let text = self.dom.append(box_group, "text");
            self.dom
                .num(text, "x", box_x + padding)
                .num(text, "y", box_y + padding + (i + 1) as f64 * line_height)
                .attr(text, "font-size", "11")
                .attr(text, "fill", self.c.axis_text.clone())
                .attr(text, "text-anchor", "start")
                .attr(text, "dominant-baseline", "middle")
                .text(text, line);
        }
    }

    fn notes(&mut self) {
        if self.map.notes.is_empty() {
            return;
        }
        let group = self.dom.append(self.root, "g");
        self.dom.attr(group, "class", "wardley-notes");
        for note in &self.map.notes {
            let text = self.dom.append(group, "text");
            self.dom
                .num(text, "x", self.s.x(note.position.evolution))
                .num(text, "y", self.s.y(note.position.visibility))
                .attr(text, "text-anchor", "start")
                .attr(text, "font-size", "11")
                .attr(text, "fill", self.c.axis_text.clone())
                .attr(text, "font-weight", "bold")
                .text(text, note.text.clone());
        }
    }

    fn forces(&mut self) {
        for (kind, class) in [
            (ForceKind::Accelerator, "wardley-accelerators"),
            (ForceKind::Deaccelerator, "wardley-deaccelerators"),
        ] {
            let forces: Vec<_> = self.map.forces.iter().filter(|f| f.kind == kind).collect();
            if forces.is_empty() {
                continue;
            }
            let group = self.dom.append(self.root, "g");
            self.dom.attr(group, "class", class);
            for force in forces {
                let x = self.s.x(force.position.evolution);
                let y = self.s.y(force.position.visibility);
                let (width, height, head) = (60.0, 30.0, 20.0);
                let points = if kind == ForceKind::Accelerator {
                    [
                        (x, y - height / 2.0),
                        (x + width - head, y - height / 2.0),
                        (x + width - head, y - height / 2.0 - 8.0),
                        (x + width, y),
                        (x + width - head, y + height / 2.0 + 8.0),
                        (x + width - head, y + height / 2.0),
                        (x, y + height / 2.0),
                    ]
                } else {
                    [
                        (x + width, y - height / 2.0),
                        (x + head, y - height / 2.0),
                        (x + head, y - height / 2.0 - 8.0),
                        (x, y),
                        (x + head, y + height / 2.0 + 8.0),
                        (x + head, y + height / 2.0),
                        (x + width, y + height / 2.0),
                    ]
                };
                // A template literal over several lines; the browser keeps
                // the inner line breaks and indentation.
                let mut d = String::new();
                for (i, (px, py)) in points.into_iter().enumerate() {
                    let command = if i == 0 { "M" } else { "\n        L" };
                    d.push_str(&format!("{command} {} {}", js_num(px), js_num(py)));
                }
                d.push_str("\n        Z");
                let path = self.dom.append(group, "path");
                self.dom
                    .attr(path, "d", d)
                    .attr(path, "fill", "white")
                    .attr(path, "stroke", self.c.component_stroke.clone())
                    .attr(path, "stroke-width", "1");
                let text = self.dom.append(group, "text");
                self.dom
                    .num(text, "x", x + width / 2.0)
                    .num(text, "y", y + height / 2.0 + 15.0)
                    .attr(text, "text-anchor", "middle")
                    .attr(text, "font-size", "10")
                    .attr(text, "fill", self.c.axis_text.clone())
                    .attr(text, "font-weight", "bold")
                    .text(text, force.name.clone());
            }
        }
    }
}

/// `getComputedTextLength()` of an 11px line in the default serif face
/// (Liberation Serif): the sum of advances and kerning, not ink bounds.
fn computed_text_length(text: &str) -> f64 {
    use crate::font_metrics_svg::{TIMES_ADVANCE, TIMES_EXTRA, TIMES_KERN};
    use crate::text::layout_units;

    let mut previous = None;
    let mut units = 0.0;
    for (i, word) in text.split_ascii_whitespace().enumerate() {
        for ch in (i != 0).then_some(' ').into_iter().chain(word.chars()) {
            let code = ch as u32;
            let advance = code
                .checked_sub(32)
                .and_then(|i| TIMES_ADVANCE.get(i as usize))
                .copied()
                .or_else(|| {
                    TIMES_EXTRA
                        .binary_search_by_key(&code, |e| e.0)
                        .ok()
                        .map(|i| TIMES_EXTRA[i].1)
                })
                .unwrap_or(if code >= 0x2e80 { 2048 } else { 1024 });
            units += f64::from(advance);
            let byte = u8::try_from(code).ok();
            if let Some(pair) = previous.zip(byte) {
                if let Ok(index) = TIMES_KERN.binary_search_by_key(&pair, |&(a, b, _)| (a, b)) {
                    units += f64::from(TIMES_KERN[index].2);
                }
            }
            previous = byte;
        }
    }
    layout_units(units * 11.0 / 2048.0)
}
