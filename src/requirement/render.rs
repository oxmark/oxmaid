use std::collections::BTreeMap;
use std::fmt::Write;

use crate::config::Value;
use crate::elk::{self, End, GEdge, GNode, Geometry, Graph, Rect, Spacing};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::flowchart::Direction;
use crate::layout::{self, LayoutConfig, LayoutEdge, LayoutNode, Point};
use crate::purify;
use crate::source::{decode_entity_markers, named_entity};
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, layout_units, split_breaks, trebuchet_width, FontStyle};
use crate::RenderOptions;

use super::style::{number, Theme};
use super::{NodeStyle, RelationshipType, Requirement};

const NODE_PADDING: f64 = 20.0;
const HEADING_GAP: f64 = 20.0;
const VIEW_PADDING: f64 = 8.0;

struct Label {
    lines: Vec<Vec<(String, FontStyle)>>,
    size: f64,
    line_height: f64,
    width: f64,
    height: f64,
}

impl Label {
    fn new(raw: &str, size: f64, font: &str, bold: bool, markup: bool) -> Self {
        let mut lines = vec![Vec::new()];
        let text = if markup {
            plain_label(raw)
        } else {
            raw.to_owned()
        };
        for seg in parse_markdown(&text) {
            match seg {
                Seg::Break => lines.push(Vec::new()),
                Seg::Text(text, style) => lines.last_mut().expect("at least one line").push((
                    text,
                    if bold && style == FontStyle::Regular {
                        FontStyle::Bold
                    } else {
                        style
                    },
                )),
                Seg::Tag(_) => {}
            }
        }
        let trebuchet = font.to_ascii_lowercase().contains("trebuchet ms");
        let width = lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|(text, font_style)| {
                        if trebuchet && *font_style == FontStyle::Regular {
                            trebuchet_width(text, size)
                        } else {
                            arial_width(text, size, *font_style)
                        }
                    })
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let line_height = size * 1.5;
        let height = lines.len() as f64 * line_height;
        Self {
            lines,
            size,
            line_height,
            width: layout_units(width),
            height,
        }
    }

    fn draw(&self, svg: &mut String, x: f64, y: f64, center: bool, color: &str, html: bool) {
        if html {
            let alignment = if center { "center" } else { "left" };
            let _ = write!(
                svg,
                r#"<foreignObject x="{}" y="{}" width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="line-height:1.5;text-align:{alignment};white-space:nowrap;color:{color};font-size:{}px"><span class="nodeLabel markdown-node-label">"#,
                num(x),
                num(y),
                num(self.width.max(1.0)),
                num(self.height),
                num(self.size)
            );
            for (i, line) in self.lines.iter().enumerate() {
                if i != 0 {
                    svg.push_str("<br/>");
                }
                for (text, style) in line {
                    match style {
                        FontStyle::Regular => {
                            let _ = write!(svg, "{}", esc(text));
                        }
                        FontStyle::Bold => {
                            let _ = write!(svg, "<strong>{}</strong>", esc(text));
                        }
                        FontStyle::Italic => {
                            let _ = write!(svg, "<em>{}</em>", esc(text));
                        }
                    }
                }
            }
            svg.push_str("</span></div></foreignObject>");
            return;
        }
        let (x, anchor) = if center {
            (x + self.width / 2.0, "middle")
        } else {
            (x, "start")
        };
        for (i, line) in self.lines.iter().enumerate() {
            let _ = write!(
                svg,
                r#"<text x="{}" y="{}" fill="{color}" text-anchor="{anchor}" dominant-baseline="central" font-size="{}">"#,
                num(x),
                num(y + self.line_height * (i as f64 + 0.5)),
                num(self.size)
            );
            for (text, style) in line {
                let extra = match style {
                    FontStyle::Regular => "",
                    FontStyle::Bold => r#" font-weight="bold""#,
                    FontStyle::Italic => r#" font-style="italic""#,
                };
                let _ = write!(svg, "<tspan{extra}>{}</tspan>", esc(text));
            }
            svg.push_str("</text>");
        }
    }
}

fn plain_label(raw: &str) -> String {
    let decoded = decode_entity_markers(raw);
    let split = split_breaks(&decoded).join("\n");
    let cleaned = purify::sanitize(&split);
    let mut text = String::new();
    let mut rest = cleaned.as_str();
    while !rest.is_empty() {
        if let Some(tag) = rest.strip_prefix('<') {
            if let Some((name, tail)) = tag.split_once('>') {
                let name = name.trim();
                if name
                    .trim_start_matches('/')
                    .starts_with(|c: char| c.is_ascii_alphabetic())
                {
                    // Keep formatting as structured SVG/HTML markup, never user-supplied attributes.
                    match name {
                        "i" | "/i" | "em" | "/em" => text.push('*'),
                        "b" | "/b" | "strong" | "/strong" => text.push_str("**"),
                        _ => {}
                    }
                    rest = tail;
                    continue;
                }
            }
        }
        if let Some(ent) = rest.strip_prefix('&') {
            let len = ent
                .bytes()
                .take(16)
                .take_while(u8::is_ascii_alphanumeric)
                .count();
            if ent.as_bytes().get(len) == Some(&b';') {
                if let Some(c) = named_entity(&ent[..len]) {
                    text.push(c);
                    rest = &ent[len + 1..];
                    continue;
                }
            }
        }
        let c = rest.chars().next().expect("nonempty label");
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    text
}

struct Node<'a> {
    name: &'a str,
    style: &'a NodeStyle,
    labels: Vec<Label>,
    color: &'a str,
    fill: Option<&'a str>,
    stroke: Option<&'a str>,
    stroke_width: Option<&'a str>,
    dash: Option<&'a str>,
    dimensions: GNode,
}

impl<'a> Node<'a> {
    fn new(
        name: &'a str,
        kind: &str,
        body: Vec<String>,
        style: &'a NodeStyle,
        theme: &Theme<'a>,
    ) -> Self {
        let declarations: BTreeMap<_, _> = style
            .declarations
            .iter()
            .filter_map(|raw| {
                let (key, val) = raw.split_once(':')?;
                Some((key.trim(), safe_css_value(val)?))
            })
            .collect();
        let pick = |key| declarations.get(key).copied();
        let bold = pick("font-weight").is_some_and(|weight| {
            weight == "bold" || weight.parse::<u16>().is_ok_and(|value| value >= 600)
        });
        let size = pick("font-size")
            .and_then(|size| size.trim_end_matches("px").parse::<f64>().ok())
            .filter(|size| (1.0..=1000.0).contains(size))
            .unwrap_or(theme.size);
        let mut labels = Vec::with_capacity(body.len() + 2);
        labels.push(Label::new(
            &format!("<<{kind}>>"),
            size,
            theme.font,
            bold,
            false,
        ));
        labels.push(Label::new(name, size, theme.font, true, true));
        labels.extend(
            body.iter()
                .map(|text| Label::new(text, size, theme.font, bold, true)),
        );
        let w = labels.iter().map(|label| label.width).fold(0.0, f64::max) + NODE_PADDING;
        let h = labels.iter().map(|label| label.height).sum::<f64>()
            + NODE_PADDING
            + if labels.len() > 2 { HEADING_GAP } else { 0.0 };
        Self {
            name,
            style,
            labels,
            color: pick("color").unwrap_or(theme.text),
            fill: pick("fill"),
            stroke: pick("stroke"),
            stroke_width: pick("stroke-width"),
            dash: pick("stroke-dasharray"),
            dimensions: GNode {
                w,
                h,
                cluster: None,
            },
        }
    }

    fn draw(&self, svg: &mut String, rect: Rect, index: usize, context: &Context<'_>) {
        let id = context.id;
        let theme = context.theme;
        let (base_fill, base_stroke, slot) = theme.colors(index);
        let fill = self.fill.unwrap_or(base_fill);
        let gradient = format!("url(#{id}-gradient)");
        let stroke = if theme.gradient.is_some() && slot.is_none() {
            &gradient
        } else {
            self.stroke.unwrap_or(base_stroke)
        };
        let base_width = if theme.look == "neo" {
            theme.line_width
        } else {
            1.3
        };
        let formatted_width = num(base_width).to_string();
        let stroke_width = self.stroke_width.unwrap_or(&formatted_width);
        let classes = self.style.classes.join(" ");
        let center = rect.center();
        let group_class = if theme.look == "handDrawn" {
            "rough-node"
        } else {
            "node"
        };
        let dom_name = esc(self.name);
        let suffix = if context.names.get(self.name).copied() == Some(index) {
            String::new()
        } else {
            format!("-{index}")
        };
        let _ = write!(
            svg,
            r#"<g class="{group_class} {}" id="{id}-{dom_name}{suffix}" data-look="{}" transform="translate({}, {})""#,
            esc(&classes),
            theme.look,
            num(center.x),
            num(center.y)
        );
        if let Some(slot) = slot {
            let _ = write!(svg, r#" data-color-id="color-{slot}""#);
        }
        svg.push('>');
        let x = -rect.w / 2.0;
        let y = -rect.h / 2.0;
        let dash = self.dash.unwrap_or("none");
        let filter = if theme.look == "neo" && theme.redux {
            format!(r#" filter="url(#{id}-drop-shadow)""#)
        } else {
            String::new()
        };
        svg.push_str(r#"<g class="basic label-container outer-path">"#);
        if theme.look == "handDrawn" {
            let hatch = format!("{id}-hatch-{index}");
            let _ = write!(
                svg,
                r#"<defs><pattern id="{hatch}" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(-41)"><path d="M0,0L6,0.4" fill="none" stroke="{fill}" stroke-width="1.5"/></pattern></defs>"#
            );
            let _ = write!(
                svg,
                r#"<path d="M{},{} Q0,{} {},{} Q{},0 {},{} Q0,{} {},{} Q{},0 {},{}Z" fill="url(#{hatch})" stroke="{stroke}" stroke-width="{stroke_width}" stroke-dasharray="{dash}"/>"#,
                num(x),
                num(y),
                num(y - 1.0),
                num(-x),
                num(y),
                num(-x + 1.0),
                num(-x),
                num(-y),
                num(-y + 0.7),
                num(x),
                num(-y),
                num(x - 1.1),
                num(x),
                num(y)
            );
        } else {
            let _ = write!(
                svg,
                r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{fill}" stroke="{stroke}" stroke-width="{stroke_width}" stroke-dasharray="{dash}"{filter}/>"#,
                num(x),
                num(y),
                num(rect.w),
                num(rect.h)
            );
        }
        svg.push_str("</g>");
        let mut text_y = y + NODE_PADDING / 2.0;
        for (i, label) in self.labels.iter().enumerate() {
            if i == 2 {
                let line_y = text_y + HEADING_GAP / 2.0;
                let _ = write!(
                    svg,
                    r#"<path class="divider" d="M{},{}H{}" stroke="{}" stroke-width="{stroke_width}" fill="none"/>"#,
                    num(x),
                    num(line_y),
                    num(-x),
                    theme.border
                );
                text_y += HEADING_GAP;
            }
            let align_center = i < 2 || !context.elk;
            let label_x = if align_center {
                -label.width / 2.0
            } else {
                x + NODE_PADDING / 2.0
            };
            svg.push_str(r#"<g class="label">"#);
            label.draw(svg, label_x, text_y, align_center, self.color, context.html);
            svg.push_str("</g>");
            text_y += label.height;
        }
        svg.push_str("</g>");
    }
}

struct Context<'a> {
    id: &'a str,
    theme: &'a Theme<'a>,
    html: bool,
    elk: bool,
    names: BTreeMap<&'a str, usize>,
}

/// Renders the requirement diagram to SVG.
pub fn render(diagram: &Requirement, options: &RenderOptions) -> String {
    let config = &diagram.config;
    let theme = Theme::new(config);
    let id = esc(&options.id_prefix);
    let global = |key| config.raw.as_ref()?.get(key);
    let state = |key: &str| config.lookup("state", key);
    let html = global("htmlLabels")
        .and_then(Value::as_bool)
        .or_else(|| {
            config
                .lookup("flowchart", "htmlLabels")
                .and_then(Value::as_bool)
        })
        .unwrap_or(true);
    let elk = !matches!(
        config.layout.as_deref(),
        Some("dagre" | "dagre-wrapper" | "dagre-d3")
    );
    let mut nodes = Vec::new();
    for node in &diagram.requirements {
        let mut body = Vec::with_capacity(4);
        if let Some(value) = node.id.as_deref().filter(|v| !v.is_empty()) {
            body.push(format!("ID: {value}"));
        }
        if let Some(value) = node.text.as_deref().filter(|v| !v.is_empty()) {
            body.push(format!("Text: {value}"));
        }
        if let Some(risk) = node.risk {
            body.push(format!("Risk: {}", risk.label()));
        }
        if let Some(method) = node.verification {
            body.push(format!("Verification: {}", method.label()));
        }
        nodes.push(Node::new(
            &node.name,
            node.kind.label(),
            body,
            &node.style,
            &theme,
        ));
    }
    for node in &diagram.elements {
        let mut body = Vec::with_capacity(2);
        if let Some(value) = node.kind.as_deref().filter(|v| !v.is_empty()) {
            body.push(format!("Type: {value}"));
        }
        if let Some(value) = node.doc_ref.as_deref().filter(|v| !v.is_empty()) {
            body.push(format!("Doc Ref: {value}"));
        }
        nodes.push(Node::new(&node.name, "Element", body, &node.style, &theme));
    }
    let mut names: BTreeMap<_, _> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        names.entry(node.name).or_insert(i);
    }
    let context = Context {
        id: &id,
        theme: &theme,
        html,
        elk,
        names,
    };
    let labels: Vec<Label> = diagram
        .relationships
        .iter()
        .map(|edge| {
            Label::new(
                &format!("<<{}>>", edge.kind.label()),
                theme.size,
                theme.font,
                false,
                false,
            )
        })
        .collect();
    let dimensions: Vec<GNode> = nodes.iter().map(|node| node.dimensions).collect();
    let edges: Vec<_> = diagram
        .relationships
        .iter()
        .enumerate()
        .filter_map(|(i, edge)| {
            Some((
                i,
                GEdge {
                    from: End::Node(*context.names.get(edge.source.as_str())?),
                    to: End::Node(*context.names.get(edge.target.as_str())?),
                    min_len: 1,
                    label: Some((
                        labels[i].width,
                        if html {
                            labels[i].height
                        } else {
                            (labels[i].height - 4.0).max(1.0)
                        },
                    )),
                },
            ))
        })
        .collect();
    let layout_edges: Vec<GEdge> = edges.iter().map(|&(_, edge)| edge).collect();
    let direction = diagram.direction;
    let mut geometry = if elk {
        elk::geometry(&Graph {
            dir: direction,
            nodes: &dimensions,
            edges: &layout_edges,
            clusters: &[],
            spacing: Spacing {
                node: 40.0,
                rank: 40.0,
                edge: 20.0,
                cluster_padding: 0.0,
                title_gap: 0.0,
                margin: 12.0,
            },
            extent: &|_, w, h, vertical, _, _| if vertical { h / 2.0 } else { w / 2.0 },
        })
    } else {
        dagre_geometry(
            direction,
            &dimensions,
            &layout_edges,
            number(state("nodeSpacing"), 50.0, 0.0),
            number(state("rankSpacing"), 50.0, 0.0),
        )
    };
    for (j, &(_, edge)) in edges.iter().enumerate() {
        if geometry.label_rects[j].is_none() {
            if let (Some((w, h)), Some(points)) = (edge.label, geometry.polylines[j].as_ref()) {
                if let Some(&center) = points.get(points.len() / 2) {
                    let rect = Rect::around(center, w, h);
                    geometry.label_rects[j] = Some(rect);
                    let (x0, y0, x1, y1) = geometry.bounds;
                    geometry.bounds = (
                        x0.min(rect.x),
                        y0.min(rect.y),
                        x1.max(rect.x + rect.w),
                        y1.max(rect.y + rect.h),
                    );
                }
            }
        }
    }
    let (mut x0, mut y0, mut x1, y1) = geometry.bounds;
    let title = diagram.title.as_deref().filter(|s| !s.is_empty());
    let title_center = (x0 + x1) / 2.0;
    let title_y = -number(state("titleTopMargin"), 25.0, 0.0);
    if let Some(title) = title {
        let title_label = Label::new(title, theme.size, theme.font, false, false);
        x0 = x0.min(title_center - title_label.width / 2.0);
        x1 = x1.max(title_center + title_label.width / 2.0);
        y0 = y0.min(title_y - (theme.size * 0.92).round());
    }
    let width = num(x1 - x0 + 2.0 * VIEW_PADDING);
    let height = num(y1 - y0 + 2.0 * VIEW_PADDING);
    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" class="requirementDiagram" viewBox="{} {} {width} {height}" role="graphics-document document" aria-roledescription="requirement" font-family="{}" font-size="{}""#,
        num(x0 - VIEW_PADDING),
        num(y0 - VIEW_PADDING),
        esc(theme.font),
        num(theme.size)
    );
    let use_max_width = state("useMaxWidth")
        .or_else(|| config.lookup("requirement", "useMaxWidth"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if use_max_width {
        let _ = write!(svg, r#" width="100%" style="max-width: {width}px;""#);
    } else {
        let _ = write!(svg, r#" width="{width}" height="{height}""#);
    }
    let acc_title = diagram.acc_title.as_deref().filter(|s| !s.is_empty());
    let acc_descr = diagram.acc_descr.as_deref().filter(|s| !s.is_empty());
    if acc_title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    if acc_descr.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    svg.push('>');
    if let Some(title) = acc_title {
        let _ = write!(
            svg,
            r#"<title id="chart-title-{id}">{}</title>"#,
            esc(&decode_entity_markers(title))
        );
    }
    if let Some(description) = acc_descr {
        let _ = write!(
            svg,
            r#"<desc id="chart-desc-{id}">{}</desc>"#,
            esc(&decode_entity_markers(description))
        );
    }
    let relation_width = if theme.look == "neo" {
        theme.line_width
    } else {
        1.0
    };
    markers(&mut svg, &id, &theme, relation_width);
    svg.push_str(r#"<g class="root"><g class="clusters"></g><g class="edges edgePaths">"#);
    for (j, &(i, _)) in edges.iter().enumerate() {
        let Some(points) = geometry.polylines[j].as_deref() else {
            continue;
        };
        let edge = &diagram.relationships[i];
        let contains = edge.kind == RelationshipType::Contains;
        let dash = if contains {
            ""
        } else {
            r#" stroke-dasharray="10,7""#
        };
        let pattern = if contains { "solid" } else { "dashed" };
        let marker = if contains { "start" } else { "end" };
        let symbol = if contains {
            "containsStart"
        } else {
            "arrowEnd"
        };
        let _ = write!(
            svg,
            r#"<path d="{}" id="{id}-{}-{}-{i}" class="edge-thickness-normal edge-pattern-{pattern} relationshipLine" fill="none" stroke="{}" stroke-width="{}" data-edge="true" data-look="{}" marker-{marker}="url(#{id}_requirement-requirement_{symbol})"{dash}/>"#,
            elk::rounded_path(points),
            esc(&edge.source),
            esc(&edge.target),
            theme.relation,
            num(relation_width),
            theme.look
        );
    }
    svg.push_str(r#"</g><g class="edgeLabels">"#);
    for (j, &(i, _)) in edges.iter().enumerate() {
        if let Some(rect) = geometry.label_rects[j] {
            let center = rect.center();
            let label = &labels[i];
            let _ = write!(
                svg,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label"><rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
                num(center.x),
                num(center.y),
                num(-label.width / 2.0),
                num(-label.height / 2.0),
                num(label.width),
                num(label.height),
                theme.edge_background
            );
            label.draw(
                &mut svg,
                -label.width / 2.0,
                -label.height / 2.0,
                true,
                theme.text,
                html,
            );
            svg.push_str("</g></g>");
        }
    }
    svg.push_str(r#"</g><g class="nodes">"#);
    for (i, (node, rect)) in nodes.iter().zip(geometry.node_rects).enumerate() {
        node.draw(&mut svg, rect, i, &context);
    }
    svg.push_str("</g></g>");
    if let Some(title) = title {
        let _ = write!(
            svg,
            r#"<text class="requirementDiagramTitleText" text-anchor="middle" x="{}" y="{}" fill="{}">{}</text>"#,
            num(title_center),
            num(title_y),
            theme.text,
            esc(&decode_entity_markers(title))
        );
    }
    svg.push_str("</svg>");
    svg
}

fn markers(svg: &mut String, id: &str, theme: &Theme<'_>, stroke_width: f64) {
    let relation = theme.relation;
    let units = if theme.look == "neo" {
        r#" markerUnits="userSpaceOnUse""#
    } else {
        ""
    };
    let width = num(stroke_width);
    let _ = write!(
        svg,
        r#"<defs><marker id="{id}_requirement-requirement_containsStart" refX="0" refY="10" markerWidth="20" markerHeight="20" orient="auto"{units}><g stroke="{relation}" stroke-width="{width}" fill="none"><circle cx="10" cy="10" r="9"/><path d="M1,10H19M10,1V19"/></g></marker><marker id="{id}_requirement-requirement_arrowEnd" refX="20" refY="10" markerWidth="20" markerHeight="20" orient="auto"{units}><path d="M0,0L20,10L0,20" stroke="{relation}" stroke-width="{width}" fill="none"/></marker>"#
    );
    if let Some([start, stop]) = theme.gradient {
        let _ = write!(
            svg,
            r#"<linearGradient id="{id}-gradient"><stop offset="0%" stop-color="{start}"/><stop offset="100%" stop-color="{stop}"/></linearGradient>"#
        );
    }
    if theme.look == "neo" && theme.redux {
        let (color, opacity) = if theme.dark {
            ("#fff", "0.2")
        } else {
            ("#000", "0.06")
        };
        let _ = write!(
            svg,
            r#"<filter id="{id}-drop-shadow" height="130%" width="130%"><feDropShadow dx="4" dy="4" stdDeviation="0" flood-color="{color}" flood-opacity="{opacity}"/></filter>"#
        );
    }
    svg.push_str("</defs>");
}

fn dagre_geometry(
    direction: Direction,
    nodes: &[GNode],
    edges: &[GEdge],
    node_sep: f64,
    rank_sep: f64,
) -> Geometry {
    let horizontal = direction.is_horizontal();
    let size = |w, h| if horizontal { (h, w) } else { (w, h) };
    let nodes_in_layout: Vec<_> = nodes
        .iter()
        .map(|node| {
            let (width, height) = size(node.w, node.h);
            LayoutNode {
                width,
                height,
                cluster: None,
            }
        })
        .collect();
    let edges_in_layout: Vec<_> = edges
        .iter()
        .filter_map(|edge| {
            let (End::Node(from), End::Node(to)) = (edge.from, edge.to) else {
                return None;
            };
            Some(LayoutEdge {
                from,
                to,
                label: edge.label.map(|(w, h)| size(w, h)),
                min_len: 1,
                rank_only: false,
                from_any: Vec::new(),
                to_any: Vec::new(),
            })
        })
        .collect();
    let layout = layout::layout(
        &nodes_in_layout,
        &edges_in_layout,
        &[],
        &LayoutConfig {
            node_sep,
            rank_sep,
            ..LayoutConfig::default()
        },
    );
    let orient = |p: Point| match direction {
        Direction::TopBottom => p,
        Direction::BottomTop => Point {
            x: p.x,
            y: layout.height - p.y,
        },
        Direction::LeftRight => Point { x: p.y, y: p.x },
        Direction::RightLeft => Point {
            x: layout.height - p.y,
            y: p.x,
        },
    };
    let node_rects: Vec<_> = layout
        .nodes
        .iter()
        .zip(nodes)
        .map(|(point, node)| Rect::around(orient(*point), node.w, node.h))
        .collect();
    let mut label_rects = Vec::with_capacity(edges.len());
    let mut polylines = Vec::with_capacity(edges.len());
    for (edge, route) in edges_in_layout.iter().zip(layout.edges) {
        let from = node_rects[edge.from];
        let to = node_rects[edge.to];
        let mut points: Vec<_> = route.points.into_iter().map(orient).collect();
        if points.len() < 2 {
            let right = from.x + from.w;
            let middle = from.center().y;
            points = vec![
                Point {
                    x: right,
                    y: middle - 8.0,
                },
                Point {
                    x: right + 35.0,
                    y: middle - 8.0,
                },
                Point {
                    x: right + 35.0,
                    y: middle + 8.0,
                },
                Point {
                    x: right,
                    y: middle + 8.0,
                },
            ];
        } else {
            let last = points.len() - 1;
            points[0] = intersect(from, points[1]);
            points[last] = intersect(to, points[last - 1]);
        }
        label_rects.push(edge.label.map(|(w, h)| {
            let (w, h) = size(w, h);
            let center = route.label.map(orient).unwrap_or(points[points.len() / 2]);
            Rect::around(center, w, h)
        }));
        polylines.push(Some(points));
    }
    let (width, height) = if horizontal {
        (layout.height, layout.width)
    } else {
        (layout.width, layout.height)
    };
    let mut bounds = (0.0_f64, 0.0_f64, width, height);
    for rect in label_rects.iter().flatten().chain(&node_rects) {
        bounds = (
            bounds.0.min(rect.x),
            bounds.1.min(rect.y),
            bounds.2.max(rect.x + rect.w),
            bounds.3.max(rect.y + rect.h),
        );
    }
    for point in polylines.iter().flatten().flatten() {
        bounds = (
            bounds.0.min(point.x),
            bounds.1.min(point.y),
            bounds.2.max(point.x),
            bounds.3.max(point.y),
        );
    }
    Geometry {
        node_rects,
        cluster_rects: Vec::new(),
        label_rects,
        polylines,
        bounds,
    }
}

fn intersect(rect: Rect, toward: Point) -> Point {
    let center = rect.center();
    let dx = toward.x - center.x;
    let dy = toward.y - center.y;
    let scale = ((dx.abs() / (rect.w / 2.0)).max(dy.abs() / (rect.h / 2.0))).max(1.0);
    Point {
        x: center.x + dx / scale,
        y: center.y + dy / scale,
    }
}
