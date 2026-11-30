use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use crate::source::decode_entity_markers;
use crate::svg::{esc, safe_css_value, Decimal};
use crate::text::{layout_units, svg_text_height, SvgFont};
use crate::RenderOptions;

use super::{Flow, ForceKind, Node, NodeKind, Position, Strategy, Wardley};

const DEFAULT_STAGES: &[&str] = &["Genesis", "Custom Built", "Product", "Commodity"];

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
        let settings = map.config.raw.as_ref().and_then(|v| v.get("wardley-beta"));
        let number = |name, default, minimum| {
            settings
                .and_then(|v| v.get(name))
                .and_then(|v| v.as_f64())
                .filter(|v| v.is_finite() && *v >= minimum)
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
            .unwrap_or_else(|| (number("width", 900.0, 1.0), number("height", 600.0, 1.0)));
        Self {
            width,
            height,
            padding: number("padding", 48.0, 0.0),
            radius: number("nodeRadius", 6.0, 0.0),
            label_offset: number("nodeLabelOffset", 8.0, 0.0),
            axis_font: number("axisFontSize", 12.0, 0.0),
            label_font: number("labelFontSize", 10.0, 0.0),
            grid: boolean("showGrid", false),
            max_width: boolean("useMaxWidth", true),
        }
    }

    fn x(&self, percent: f64) -> f64 {
        self.padding + percent / 100.0 * (self.width - self.padding * 2.0)
    }

    fn y(&self, percent: f64) -> f64 {
        self.height - self.padding - percent / 100.0 * (self.height - self.padding * 2.0)
    }

    fn project(&self, position: Position) -> Point {
        Point(self.x(position.evolution), self.y(position.visibility))
    }

    fn square(&self) -> f64 {
        self.radius * 1.6
    }

    fn radius(&self, node: &Node) -> f64 {
        if node.pipeline_parent {
            self.square() / 2.0_f64.sqrt()
        } else {
            self.radius
        }
    }
}

struct Theme<'a> {
    background: &'a str,
    axis: &'a str,
    axis_text: &'a str,
    grid: &'a str,
    component_fill: &'a str,
    component_stroke: &'a str,
    component_text: &'a str,
    link: &'a str,
    evolution: &'a str,
}

impl<'a> Theme<'a> {
    fn new(map: &'a Wardley) -> Self {
        let vars = map
            .config
            .raw
            .as_ref()
            .and_then(|v| v.get("themeVariables"));
        let scoped = vars.and_then(|v| v.get("wardley"));
        let global = |name, default| {
            vars.and_then(|v| v.get(name))
                .and_then(|v| v.as_str())
                .and_then(safe_css_value)
                .unwrap_or(default)
        };
        let color = |name, default| {
            scoped
                .and_then(|v| v.get(name))
                .and_then(|v| v.as_str())
                .and_then(safe_css_value)
                .unwrap_or(default)
        };
        let (background, line, text, grid, fill, evolution) =
            match map.config.theme.as_deref().unwrap_or("default") {
                "dark" => (
                    "#333",
                    "lightgrey",
                    "#e0dfdf",
                    "lightgrey",
                    "#1f2020",
                    "#ff6b6b",
                ),
                "base" => (
                    "#f4f4f4",
                    "#0b0b0b",
                    "#333",
                    "lightgrey",
                    "#f4f4f4",
                    "#dc3545",
                ),
                "forest" => (
                    "white",
                    "#000000",
                    "#321b67",
                    "lightgrey",
                    "white",
                    "#dc3545",
                ),
                "neutral" => (
                    "#ffffff",
                    "#666",
                    "#111111",
                    "hsl(0, 0%, 90%)",
                    "#ffffff",
                    "#dc3545",
                ),
                "neo" => (
                    "#ffffff",
                    "#000",
                    "#333",
                    "rgba(100, 100, 100, 0.2)",
                    "#fff",
                    "#dc3545",
                ),
                "redux" | "redux-color" => (
                    "#ffffff",
                    "#000",
                    "#28253D",
                    "rgba(100, 100, 100, 0.2)",
                    "#fff",
                    "#dc3545",
                ),
                "neo-dark" | "redux-dark" | "redux-dark-color" => (
                    "#333",
                    "#000",
                    "#e0dfdf",
                    "rgba(100, 100, 100, 0.2)",
                    "#fff",
                    "#dc3545",
                ),
                _ => (
                    "white",
                    "#333333",
                    "#131300",
                    "lightgrey",
                    "white",
                    "#dc3545",
                ),
            };
        Self {
            background: color("backgroundColor", global("background", background)),
            axis: color("axisColor", line),
            axis_text: color("axisTextColor", global("primaryTextColor", text)),
            grid: color("gridColor", grid),
            component_fill: color("componentFill", fill),
            component_stroke: color("componentStroke", line),
            component_text: color("componentLabelColor", global("primaryTextColor", text)),
            link: color("linkStroke", line),
            evolution: color("evolutionStroke", evolution),
        }
    }
}

#[derive(Clone, Copy)]
struct Point(f64, f64);

impl Point {
    fn offset(self, x: f64, y: f64) -> Self {
        Self(self.0 + x, self.1 + y)
    }

    fn midpoint(self, other: Self) -> Self {
        Self((self.0 + other.0) / 2.0, (self.1 + other.1) / 2.0)
    }

    fn xy(self) -> String {
        format!(r#"x="{}" y="{}""#, Decimal(self.0), Decimal(self.1))
    }
}

struct Scene<'a> {
    map: &'a Wardley,
    settings: Settings,
    theme: Theme<'a>,
    out: String,
    id: String,
    positions: Vec<Point>,
    by_id: HashMap<&'a str, usize>,
}

/// Renders a Mermaid Wardley map to SVG.
pub fn render(map: &Wardley, options: &RenderOptions) -> String {
    let settings = Settings::new(map);
    let theme = Theme::new(map);
    let mut scene = Scene {
        map,
        theme,
        positions: map
            .nodes
            .iter()
            .map(|node| settings.project(node.position))
            .collect(),
        by_id: map
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.id.as_str(), i))
            .collect(),
        out: String::new(),
        id: esc(&options.id_prefix).into_owned(),
        settings,
    };
    scene.root();
    scene.axes();
    scene.pipelines();
    scene.links();
    scene.trends();
    scene.nodes();
    scene.annotations();
    scene.notes_and_forces();
    scene.out.push_str("</g>");
    scene.markers();
    scene.out.push_str("</svg>");
    scene.out
}

impl Scene<'_> {
    fn root(&mut self) {
        let s = &self.settings;
        let id = &self.id;
        let w = Decimal(s.width);
        let h = Decimal(s.height);
        let out = &mut self.out;
        write!(out, r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" role="graphics-document document" aria-roledescription="wardley""#).unwrap();
        if s.max_width {
            write!(out, r#" width="100%" style="max-width: {w}px;""#).unwrap();
        } else {
            write!(out, r#" width="{w}" height="{h}""#).unwrap();
        }
        let title = self.map.acc_title.as_ref().filter(|v| !v.is_empty());
        let description = self.map.acc_descr.as_ref().filter(|v| !v.is_empty());
        if title.is_some() {
            write!(out, r#" aria-labelledby="chart-title-{id}""#).unwrap();
        }
        if description.is_some() {
            write!(out, r#" aria-describedby="chart-desc-{id}""#).unwrap();
        }
        out.push('>');
        if let Some(title) = title {
            write!(
                out,
                r#"<title id="chart-title-{id}">{}</title>"#,
                escaped(title)
            )
            .unwrap();
        }
        if let Some(description) = description {
            write!(
                out,
                r#"<desc id="chart-desc-{id}">{}</desc>"#,
                escaped(description)
            )
            .unwrap();
        }
        write!(out, r#"<g class="wardley-map"><rect class="wardley-background" width="{w}" height="{h}" fill="{}"/>"#, self.theme.background).unwrap();
        if let Some(title) = self.map.title.as_ref().filter(|v| !v.is_empty()) {
            let pos = Point(s.width / 2.0, s.padding / 2.0);
            write!(out, r#"<text class="wardley-title" {} fill="{}" font-size="{}" font-weight="bold" text-anchor="middle" dominant-baseline="middle">{}</text>"#,
                pos.xy(), self.theme.axis_text, Decimal(s.axis_font * 1.05), escaped(title)).unwrap();
        }
    }

    fn axes(&mut self) {
        let s = &self.settings;
        let style = &self.theme;
        let out = &mut self.out;
        let left = s.padding;
        let right = s.width - s.padding;
        let top = s.padding;
        let bottom = s.height - s.padding;
        out.push_str(r#"<g class="wardley-axes">"#);
        let axis_attrs = format!(r#"stroke="{}" stroke-width="1""#, style.axis);
        line(out, Point(left, bottom), Point(right, bottom), &axis_attrs);
        line(out, Point(left, top), Point(left, bottom), &axis_attrs);
        let (vx, vy) = (Decimal(s.padding / 3.0), Decimal(s.height / 2.0));
        write!(out, r#"<text class="wardley-axis-label wardley-axis-label-x" x="{}" y="{}" fill="{}" font-size="{}" font-weight="bold" text-anchor="middle">Evolution</text><text class="wardley-axis-label wardley-axis-label-y" x="{vx}" y="{vy}" fill="{}" font-size="{}" font-weight="bold" text-anchor="middle" transform="rotate(-90 {vx} {vy})">Visibility</text></g>"#,
            Decimal(s.width / 2.0), Decimal(s.height - s.padding / 4.0), style.axis_text, Decimal(s.axis_font), style.axis_text, Decimal(s.axis_font)).unwrap();

        out.push_str(r#"<g class="wardley-stages">"#);
        let stages = &self.map.stages;
        let labels: Vec<_> = if stages.is_empty() {
            DEFAULT_STAGES.to_vec()
        } else {
            stages.iter().map(|stage| stage.name.as_str()).collect()
        };
        let custom = !stages.is_empty() && stages.iter().all(|stage| stage.boundary.is_some());
        let mut start = 0.0;
        for (i, name) in labels.iter().enumerate() {
            let end = if custom {
                stages[i].boundary.unwrap_or_default()
            } else {
                (i + 1) as f64 / labels.len() as f64
            };
            let start_x = s.x(start * 100.0);
            let end_x = s.x(end * 100.0);
            if i > 0 {
                line(
                    out,
                    Point(start_x, top),
                    Point(start_x, bottom),
                    r##"stroke="#000" stroke-width="1" stroke-dasharray="5 5" opacity="0.8""##,
                );
            }
            write!(out, r#"<text class="wardley-stage-label" x="{}" y="{}" fill="{}" font-size="{}" text-anchor="middle">{}</text>"#,
                Decimal((start_x + end_x) / 2.0), Decimal(s.height - s.padding / 1.5), style.axis_text, Decimal(s.axis_font - 2.0), escaped(name)).unwrap();
            start = end;
        }
        out.push_str("</g>");
        if s.grid {
            out.push_str(r#"<g class="wardley-grid">"#);
            let attrs = format!(r#"stroke="{}" stroke-dasharray="2 6""#, style.grid);
            for i in 1..4 {
                let percent = f64::from(i) * 25.0;
                let x = s.x(percent);
                let y = s.y(percent);
                line(out, Point(x, top), Point(x, bottom), &attrs);
                line(out, Point(left, y), Point(right, y), &attrs);
            }
            out.push_str("</g>");
        }
    }

    fn pipelines(&mut self) {
        if self.map.pipelines.is_empty() {
            return;
        }
        let out = &mut self.out;
        let s = &self.settings;
        let mut links = String::from(r#"<g class="wardley-pipeline-links">"#);
        out.push_str(r#"<g class="wardley-pipelines">"#);
        let attrs = format!(
            r#"class="wardley-pipeline-evolution-link" stroke="{}" stroke-width="1" stroke-dasharray="4 4""#,
            self.theme.link
        );
        for pipeline in &self.map.pipelines {
            let mut children: Vec<_> = pipeline
                .components
                .iter()
                .filter_map(|id| self.by_id.get(id.as_str()).copied())
                .collect();
            children.sort_by(|&a, &b| {
                self.map.nodes[a]
                    .position
                    .evolution
                    .total_cmp(&self.map.nodes[b].position.evolution)
            });
            let Some(&first) = children.first() else {
                continue;
            };
            let (min_x, max_x) = children
                .iter()
                .map(|&i| self.positions[i].0)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), x| {
                    (min.min(x), max.max(x))
                });
            let base_y = pipeline
                .components
                .last()
                .and_then(|id| self.by_id.get(id.as_str()))
                .map_or(self.positions[first].1, |&i| self.positions[i].1);
            let height = s.radius * 4.0;
            let top = base_y - height / 2.0;
            // Links between pipeline children attach before the pipeline parent is repositioned.
            for pair in children.windows(2) {
                line(
                    &mut links,
                    self.positions[pair[0]],
                    self.positions[pair[1]],
                    &attrs,
                );
            }
            if let Some(&parent) = self.by_id.get(pipeline.parent.as_str()) {
                self.positions[parent] = Point((min_x + max_x) / 2.0, top - s.square() / 6.0);
            }
            write!(out, r#"<rect class="wardley-pipeline-box" {} width="{}" height="{}" fill="none" stroke="{}" stroke-width="1.5" rx="4" ry="4"/>"#,
                Point(min_x - 15.0, top).xy(), Decimal(max_x - min_x + 30.0), Decimal(height), self.theme.axis).unwrap();
        }
        out.push_str("</g>");
        out.push_str(&links);
        out.push_str("</g>");
    }

    fn links(&mut self) {
        let out = &mut self.out;
        let s = &self.settings;
        let id = &self.id;
        out.push_str(r#"<g class="wardley-links">"#);
        let mut filtered = HashSet::new();
        for pipe in &self.map.pipelines {
            for child in &pipe.components {
                filtered.insert((child.as_str(), pipe.parent.as_str()));
            }
        }
        let mut labels = String::new();
        for link in &self.map.links {
            let ids = (link.source.as_str(), link.target.as_str());
            let Some((&from, &to)) = self.by_id.get(ids.0).zip(self.by_id.get(ids.1)) else {
                continue;
            };
            if filtered.contains(&ids) {
                continue;
            }
            let a = self.positions[from];
            let b = self.positions[to];
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let distance = dx.hypot(dy);
            let (ux, uy) = if distance > 0.0 {
                (dx / distance, dy / distance)
            } else {
                (0.0, 0.0)
            };
            let ra = s.radius(&self.map.nodes[from]);
            let rb = s.radius(&self.map.nodes[to]);
            let dashed = if link.dashed {
                " wardley-link--dashed"
            } else {
                ""
            };
            let mut attrs = format!(
                r#"class="wardley-link{dashed}" stroke="{}" stroke-width="1""#,
                self.theme.link
            );
            if link.dashed {
                attrs.push_str(r#" stroke-dasharray="6 6""#);
            }
            if matches!(link.flow, Some(Flow::Forward | Flow::Bidirectional)) {
                write!(attrs, r#" marker-end="url(#link-arrow-end-{id})""#).unwrap();
            }
            if matches!(link.flow, Some(Flow::Backward | Flow::Bidirectional)) {
                write!(attrs, r#" marker-start="url(#link-arrow-start-{id})""#).unwrap();
            }
            line(
                out,
                a.offset(ux * ra, uy * ra),
                b.offset(-ux * rb, -uy * rb),
                &attrs,
            );
            if let Some(label) = link.label.as_ref().filter(|label| !label.is_empty()) {
                let pos = a.midpoint(b).offset(uy * 8.0, -ux * 8.0);
                let angle = dy.atan2(dx).to_degrees();
                let angle = if !(-90.0..=90.0).contains(&angle) {
                    angle + 180.0
                } else {
                    angle
                };
                write!(labels, r#"<text class="wardley-link-label" {} fill="{}" font-size="{}" text-anchor="middle" dominant-baseline="middle" transform="rotate({} {} {})">{}</text>"#,
                    pos.xy(), self.theme.axis_text, Decimal(s.label_font), Decimal(angle), Decimal(pos.0), Decimal(pos.1), escaped(label)).unwrap();
            }
        }
        out.push_str(&labels);
        out.push_str("</g>");
    }

    fn trends(&mut self) {
        let attrs = format!(
            r#"class="wardley-trend" stroke="{}" stroke-width="1" stroke-dasharray="4 4" marker-end="url(#arrow-{})""#,
            self.theme.evolution, self.id
        );
        self.out.push_str(r#"<g class="wardley-trends">"#);
        for trend in &self.map.trends {
            if let Some(&i) = self.by_id.get(trend.node.as_str()) {
                let a = self.positions[i];
                let mut b = self.settings.project(trend.target);
                let dx = b.0 - a.0;
                let dy = b.1 - a.1;
                let d = dx.hypot(dy);
                let shrink = self.settings.radius + 2.0;
                if d > shrink {
                    b = b.offset(-dx / d * shrink, -dy / d * shrink);
                }
                line(&mut self.out, a, b, &attrs);
            }
        }
        self.out.push_str("</g>");
    }

    fn nodes(&mut self) {
        self.out.push_str(r#"<g class="wardley-nodes">"#);
        for (node, &pos) in self.map.nodes.iter().zip(&self.positions) {
            draw_node(&mut self.out, &self.settings, &self.theme, node, pos);
        }
        self.out.push_str("</g>");
    }

    fn annotations(&mut self) {
        if self.map.annotations.is_empty() {
            return;
        }
        let s = &self.settings;
        let style = &self.theme;
        let out = &mut self.out;
        out.push_str(r#"<g class="wardley-annotations">"#);
        for annotation in &self.map.annotations {
            let point = s.project(annotation.position);
            out.push_str(r#"<g class="wardley-annotation">"#);
            circle(out, point, 10.0, "white", style.axis, 1.5, "");
            write!(out, r#"<text {} text-anchor="middle" dominant-baseline="central" font-size="10" fill="{}" font-weight="bold">{}</text></g>"#,
                point.xy(), style.axis_text, Decimal(annotation.number)).unwrap();
        }
        if let Some(box_position) = self.map.annotations_box {
            let mut annotations: Vec<_> = self
                .map
                .annotations
                .iter()
                .filter(|a| !a.text.is_empty())
                .collect();
            annotations.sort_by(|a, b| a.number.total_cmp(&b.number));
            let texts: Vec<_> = annotations
                .iter()
                .map(|a| format!("{}. {}", Decimal(a.number), a.text))
                .collect();
            out.push_str(r#"<g class="wardley-annotations-box">"#);
            if !texts.is_empty() {
                let width = 125.0
                    + texts
                        .iter()
                        .map(|t| annotation_width(t))
                        .fold(0.0, f64::max);
                let max_height = texts
                    .iter()
                    .map(|t| svg_text_height(t, 11.0, SvgFont::Times))
                    .fold(13.0, f64::max);
                let height = 20.0 + texts.len() as f64 * 16.0 + max_height / 2.0;
                let point = s.project(box_position);
                let x = point.0.min(s.width - s.padding - width).max(s.padding);
                let y = point.1.min(s.height - s.padding - height).max(s.padding);
                write!(out, r#"<rect {} width="{}" height="{}" fill="white" stroke="{}" stroke-width="1.5" rx="4" ry="4"/>"#,
                    Point(x, y).xy(), Decimal(width), Decimal(height), style.axis).unwrap();
                for (i, text) in texts.iter().enumerate() {
                    write!(out, r#"<text {} font-size="11" fill="{}" text-anchor="start" dominant-baseline="middle">{}</text>"#,
                        Point(x + 10.0, y + 10.0 + (i + 1) as f64 * 16.0).xy(), style.axis_text, escaped(text)).unwrap();
                }
            }
            out.push_str("</g>");
        }
        out.push_str("</g>");
    }

    fn notes_and_forces(&mut self) {
        let s = &self.settings;
        let style = &self.theme;
        let out = &mut self.out;
        if !self.map.notes.is_empty() {
            out.push_str(r#"<g class="wardley-notes">"#);
            for note in &self.map.notes {
                write!(out, r#"<text {} text-anchor="start" font-size="11" fill="{}" font-weight="bold">{}</text>"#,
                    s.project(note.position).xy(), style.axis_text, escaped(&note.text)).unwrap();
            }
            out.push_str("</g>");
        }
        for (kind, name) in [
            (ForceKind::Accelerator, "accelerators"),
            (ForceKind::Deaccelerator, "deaccelerators"),
        ] {
            let mut forces = self
                .map
                .forces
                .iter()
                .filter(|force| force.kind == kind)
                .peekable();
            if forces.peek().is_none() {
                continue;
            }
            write!(out, r#"<g class="wardley-{name}">"#).unwrap();
            for force in forces {
                let p = s.project(force.position);
                let arrow = [
                    (0.0, -15.0),
                    (40.0, -15.0),
                    (40.0, -23.0),
                    (60.0, 0.0),
                    (40.0, 23.0),
                    (40.0, 15.0),
                    (0.0, 15.0),
                ];
                out.push_str(r#"<path d=""#);
                for (i, (dx, dy)) in arrow.into_iter().enumerate() {
                    let dx = if kind == ForceKind::Accelerator {
                        dx
                    } else {
                        60.0 - dx
                    };
                    let command = if i == 0 { "M" } else { " L" };
                    write!(out, "{command} {} {}", Decimal(p.0 + dx), Decimal(p.1 + dy)).unwrap();
                }
                write!(out, r#" Z" fill="white" stroke="{}" stroke-width="1"/><text {} text-anchor="middle" font-size="10" fill="{}" font-weight="bold">{}</text>"#,
                    style.component_stroke, p.offset(30.0, 30.0).xy(), style.axis_text, escaped(&force.name)).unwrap();
            }
            out.push_str("</g>");
        }
    }

    fn markers(&mut self) {
        self.out.push_str("<defs>");
        let id = &self.id;
        for (name, ref_x, size, orient, d, fill) in [
            (
                "arrow",
                9,
                6,
                "auto-start-reverse",
                "M 0 0 L 10 5 L 0 10 z",
                self.theme.evolution,
            ),
            (
                "link-arrow-end",
                9,
                5,
                "auto",
                "M 0 0 L 10 5 L 0 10 z",
                self.theme.link,
            ),
            (
                "link-arrow-start",
                1,
                5,
                "auto",
                "M 10 0 L 0 5 L 10 10 z",
                self.theme.link,
            ),
        ] {
            write!(self.out, r#"<marker id="{name}-{id}" viewBox="0 0 10 10" refX="{ref_x}" refY="5" markerWidth="{size}" markerHeight="{size}" orient="{orient}"><path d="{d}" fill="{fill}" stroke="none"/></marker>"#).unwrap();
        }
        self.out.push_str("</defs>");
    }
}

fn draw_node(out: &mut String, s: &Settings, theme: &Theme<'_>, node: &Node, p: Point) {
    let kind = match node.kind {
        NodeKind::Anchor => "anchor",
        NodeKind::Component => "component",
        NodeKind::PipelineComponent => "pipeline-component",
    };
    write!(out, r#"<g class="wardley-node wardley-node--{kind}">"#).unwrap();
    if let Some(strategy) = node.strategy {
        let (class, fill, stroke) = match strategy {
            Strategy::Build => ("wardley-build-overlay", "#eee", "#000"),
            Strategy::Buy => ("wardley-buy-overlay", "#ccc", theme.component_stroke),
            Strategy::Outsource => ("wardley-outsource-overlay", "#666", theme.component_stroke),
            Strategy::Market => ("wardley-market-overlay", "white", theme.component_stroke),
        };
        circle(out, p, s.radius * 2.0, fill, stroke, 1.0, class);
    }
    if !node.pipeline_parent
        && node.kind != NodeKind::Anchor
        && node.strategy != Some(Strategy::Market)
    {
        circle(
            out,
            p,
            s.radius,
            theme.component_fill,
            theme.component_stroke,
            1.0,
            "",
        );
    }
    if node.strategy == Some(Strategy::Market) {
        let radius = s.radius * 1.2;
        let dx = radius * (std::f64::consts::PI / 6.0).cos();
        let dy = radius * (std::f64::consts::PI / 6.0).sin();
        let points = [p.offset(0.0, -radius), p.offset(-dx, dy), p.offset(dx, dy)];
        let attrs = format!(
            r#"class="wardley-market-line" stroke="{}" stroke-width="1""#,
            theme.component_stroke
        );
        for (i, &point) in points.iter().enumerate() {
            line(out, point, points[(i + 1) % points.len()], &attrs);
        }
        for point in points {
            circle(
                out,
                point,
                s.radius * 0.7,
                "white",
                theme.component_stroke,
                2.0,
                "wardley-market-dot",
            );
        }
    }
    if node.pipeline_parent {
        let size = s.square();
        write!(
            out,
            r#"<rect {} width="{}" height="{}" fill="{}" stroke="{}" stroke-width="1"/>"#,
            p.offset(-size / 2.0, -size / 2.0).xy(),
            Decimal(size),
            Decimal(size),
            theme.component_fill,
            theme.component_stroke
        )
        .unwrap();
    }
    if node.inertia {
        let half = if node.pipeline_parent {
            s.square() / 2.0
        } else {
            s.radius
        };
        let x = half + 15.0 + node.strategy.map_or(0.0, |_| s.radius + 10.0);
        let attrs = format!(
            r#"class="wardley-inertia" stroke="{}" stroke-width="6""#,
            theme.component_stroke
        );
        line(out, p.offset(x, -half), p.offset(x, half), &attrs);
    }
    let (default_offset, fill, weight, anchor, baseline) = if node.kind == NodeKind::Anchor {
        ((0.0, -3.0), "#000", "bold", "middle", "middle")
    } else {
        let offset = s.label_offset + node.strategy.map_or(0.0, |_| 10.0);
        (
            (offset, -offset),
            theme.component_text,
            "normal",
            "start",
            "auto",
        )
    };
    let (x, y) = node.label_offset.unwrap_or(default_offset);
    write!(out, r#"<text {} class="wardley-node-label" fill="{fill}" font-size="{}" font-weight="{weight}" text-anchor="{anchor}" dominant-baseline="{baseline}">{}</text></g>"#,
        p.offset(x, y).xy(), Decimal(s.label_font), escaped(&node.label)).unwrap();
}

fn line(out: &mut String, a: Point, b: Point, attrs: &str) {
    write!(
        out,
        r#"<line x1="{}" y1="{}" x2="{}" y2="{}" {attrs}/>"#,
        Decimal(a.0),
        Decimal(a.1),
        Decimal(b.0),
        Decimal(b.1)
    )
    .unwrap();
}

fn circle(
    out: &mut String,
    p: Point,
    radius: f64,
    fill: &str,
    stroke: &str,
    width: f64,
    class: &str,
) {
    out.push_str("<circle");
    if !class.is_empty() {
        write!(out, r#" class="{class}""#).unwrap();
    }
    write!(
        out,
        r#" cx="{}" cy="{}" r="{}" fill="{fill}" stroke="{stroke}" stroke-width="{}"/>"#,
        Decimal(p.0),
        Decimal(p.1),
        Decimal(radius),
        Decimal(width)
    )
    .unwrap();
}

fn annotation_width(text: &str) -> f64 {
    use crate::font_metrics_svg::{TIMES_ADVANCE, TIMES_EXTRA, TIMES_KERN};

    // SVG getComputedTextLength measures advances rather than ink bounds.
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

fn escaped(text: &str) -> String {
    esc(&decode_entity_markers(text)).into_owned()
}
