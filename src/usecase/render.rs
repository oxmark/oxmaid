use std::collections::BTreeMap;
use std::fmt::Write;

use crate::elk::{self, End, GCluster, GEdge, GNode, Graph, Rect, Spacing};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layout::Point;
use crate::svg::{esc, num, resource_id};
use crate::text::{arial_width, layout_units, split_breaks, trebuchet_width, FontStyle};
use crate::RenderOptions;

use super::style::{declarations, Config};
use super::{ActorKind, Animation, Label, Marker, Node, NodeKind, RelationshipKind, UseCase};

type Paint<'a> = BTreeMap<&'a str, &'a str>;

#[derive(Clone, Copy)]
struct Typography<'a> {
    font: &'a str,
    size: f64,
    weight: &'a str,
    color: &'a str,
}

impl<'a> Typography<'a> {
    fn custom(self, paint: &Paint<'a>) -> Self {
        let size = paint
            .get("font-size")
            .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
            .filter(|s| (1.0..=1_000.0).contains(s))
            .unwrap_or(self.size);
        Self {
            size,
            font: paint.get("font-family").copied().unwrap_or(self.font),
            weight: paint.get("font-weight").copied().unwrap_or(self.weight),
            color: paint.get("color").copied().unwrap_or(self.color),
        }
    }
}

struct TextBlock<'a> {
    lines: Vec<Vec<(String, FontStyle)>>,
    font: Typography<'a>,
    width: f64,
    height: f64,
}

impl<'a> TextBlock<'a> {
    fn new(label: &Label, font: Typography<'a>, limit: f64) -> Self {
        let mut lines = vec![Vec::new()];
        let content = if label.markdown {
            split_breaks(&label.text).join("\n")
        } else {
            label.text.clone()
        };
        let bold = matches!(font.weight, "bold" | "bolder")
            || font.weight.parse::<u16>().is_ok_and(|weight| weight >= 600);
        let trebuchet = font.font.to_ascii_lowercase().contains("trebuchet ms");
        let measure = |word: &str, style| {
            if trebuchet && style == FontStyle::Regular && !bold {
                return trebuchet_width(word, font.size);
            }
            arial_width(
                word,
                font.size,
                if style == FontStyle::Regular && bold {
                    FontStyle::Bold
                } else {
                    style
                },
            )
        };
        let parts = if label.markdown {
            parse_markdown(&content)
        } else {
            content
                .split('\n')
                .enumerate()
                .flat_map(|(i, s)| {
                    [
                        if i == 0 { None } else { Some(Seg::Break) },
                        Some(Seg::Text(s.to_owned(), FontStyle::Regular)),
                    ]
                    .into_iter()
                    .flatten()
                })
                .collect()
        };
        let mut width = 0.0_f64;
        let mut line_width = 0.0;
        for part in parts {
            match part {
                Seg::Break => {
                    width = width.max(line_width);
                    line_width = 0.0;
                    lines.push(Vec::new());
                }
                Seg::Text(text, style) => {
                    for piece in text.split_inclusive(char::is_whitespace) {
                        let measured = measure(piece, style);
                        if line_width > 0.0 && line_width + measure(piece.trim_end(), style) > limit
                        {
                            width = width.max(line_width);
                            line_width = 0.0;
                            lines.push(Vec::new());
                        }
                        line_width += measured;
                        lines
                            .last_mut()
                            .expect("a line was added")
                            .push((piece.to_owned(), style));
                    }
                }
                Seg::Tag(_) => {}
            }
        }
        let height = lines.len() as f64 * font.size * 1.5;
        Self {
            lines,
            font,
            width: layout_units(width.max(line_width)),
            height,
        }
    }

    fn draw(&self, out: &mut String, origin: Point, class: &str, center: bool) {
        let Typography {
            font,
            size,
            weight,
            color,
        } = self.font;
        let anchor = if center { "middle" } else { "start" };
        let half = self.height / 2.0;
        let line = size * 1.5;
        let _ = write!(out, r#"<g class="label {class}">"#);
        for (i, content) in self.lines.iter().enumerate() {
            let y = origin.y - half + (i as f64 + 0.5) * line;
            let _ = write!(
                out,
                r#"<text x="{}" y="{}" text-anchor="{anchor}" dominant-baseline="central" font-family="{}" font-size="{}" font-weight="{weight}" fill="{color}" xml:space="preserve">"#,
                num(origin.x),
                num(y),
                esc(font),
                num(size)
            );
            for (text, style) in content {
                let attrs = match style {
                    FontStyle::Regular => "",
                    FontStyle::Italic => r#" font-style="italic""#,
                    FontStyle::Bold => r#" font-weight="bold""#,
                };
                let _ = write!(out, "<tspan{attrs}>{}</tspan>", esc(text));
            }
            out.push_str("</text>");
        }
        out.push_str("</g>");
    }
}

fn plain_text(text: impl Into<String>) -> Label {
    Label {
        text: text.into(),
        markdown: false,
    }
}

fn accessible(label: &Label) -> String {
    if !label.markdown {
        return label.text.clone();
    }
    parse_markdown(&split_breaks(&label.text).join("\n"))
        .into_iter()
        .filter_map(|segment| match segment {
            Seg::Text(text, _) => Some(text),
            Seg::Break => Some("\n".to_owned()),
            Seg::Tag(_) => None,
        })
        .collect()
}

fn safe_id(id: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in id.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
            if dash && !out.is_empty() {
                out.push('_');
            }
            out.push(c);
            dash = false;
        } else {
            dash = true;
        }
    }
    let out = out.trim_matches('_');
    if out.is_empty() {
        "element".into()
    } else {
        out.into()
    }
}

struct Table<'a> {
    fields: Vec<(TextBlock<'a>, TextBlock<'a>)>,
    key_width: f64,
    height: f64,
    width: f64,
}

struct Visual<'a> {
    node: &'a Node,
    style: Paint<'a>,
    label: TextBlock<'a>,
    stereotype: Option<TextBlock<'a>>,
    table: Option<Table<'a>>,
    w: f64,
    h: f64,
}

impl<'a> Visual<'a> {
    fn new(node: &'a Node, diagram: &'a UseCase, config: &Config<'a>) -> Self {
        let style = declarations(&node.style, &diagram.class_defs);
        let mut font = if matches!(node.kind, NodeKind::Actor(_)) {
            Typography {
                font: config.actor_font,
                size: config.actor_size,
                weight: config.actor_weight,
                color: config.text,
            }
        } else {
            Typography {
                font: config.usecase_font,
                size: config.usecase_size,
                weight: config.usecase_weight,
                color: config.text,
            }
        };
        font = font.custom(&style);
        if matches!(node.kind, NodeKind::Json { .. }) {
            font.size = 14.0;
        }
        let label = TextBlock::new(&node.label, font, config.wrap);
        let stereotype = node
            .stereotype
            .as_ref()
            .map(|text| TextBlock::new(&plain_text(format!("«{text}»")), font, config.wrap));
        let stereo_width = stereotype.as_ref().map_or(0.0, |t| t.width);
        let stereo_height = stereotype.as_ref().map_or(0.0, |t| t.height);
        let block_width = label.width.max(stereo_width);
        let block_height = label.height + stereo_height;
        let (w, h, table) = match &node.kind {
            NodeKind::Actor(_) => (
                block_width.max(56.0) + 20.0,
                block_height + 100.0 + if stereotype.is_some() { 2.0 } else { 0.0 },
                None,
            ),
            NodeKind::Ellipse => (
                (block_width + 40.0).max(config.min_node_width + 40.0),
                block_height + 40.0,
                None,
            ),
            NodeKind::Rectangle => (
                (block_width + 32.0).max(config.min_node_width + 32.0),
                block_height + 24.0,
                None,
            ),
            NodeKind::Note { .. } => (
                (block_width + 24.0).max(config.min_node_width + 20.0),
                block_height + 24.0,
                None,
            ),
            NodeKind::Json { rows } => {
                let fields: Vec<_> = rows
                    .iter()
                    .map(|r| {
                        (
                            TextBlock::new(&plain_text(&r.key), font, config.wrap),
                            TextBlock::new(&plain_text(&r.value), font, config.wrap),
                        )
                    })
                    .collect();
                let cell = |key: bool| {
                    fields
                        .iter()
                        .map(|(a, b)| if key { a.width } else { b.width })
                        .fold(0.0, f64::max)
                        + 16.0
                };
                let key_width = cell(true);
                let width = (key_width + cell(false)).max(label.width + 16.0) + 4.0;
                let height = label.height
                    + 12.0
                    + fields
                        .iter()
                        .map(|(a, b)| a.height.max(b.height) + 8.0)
                        .sum::<f64>();
                (
                    width,
                    height,
                    Some(Table {
                        fields,
                        key_width,
                        height,
                        width,
                    }),
                )
            }
        };
        Self {
            node,
            style,
            label,
            stereotype,
            table,
            w,
            h,
        }
    }

    fn draw(
        &self,
        out: &mut String,
        rect: Rect,
        ids: &Ids,
        config: &Config<'_>,
        index: usize,
        labels: &BTreeMap<&str, String>,
    ) {
        let node = self.node;
        let point = rect.center();
        let ([fill, stroke], slot) = config.node(&node.kind, index);
        let fill = self.style.get("fill").copied().unwrap_or(fill);
        let stroke = self.style.get("stroke").copied().unwrap_or(stroke);
        let width = self
            .style
            .get("stroke-width")
            .map(|s| (*s).to_owned())
            .unwrap_or_else(|| num(config.line_width).to_string());
        let user_classes = esc(&node.style.classes.join(" ")).into_owned();
        let rough = if config.look == "handDrawn" {
            "rough-node"
        } else {
            "node"
        };
        let actor = match &node.kind {
            NodeKind::Actor(kind) => Some(actor_name(kind)),
            _ => None,
        };
        let (kind, role_class, mut name) = match &node.kind {
            NodeKind::Actor(_) => {
                let style = actor.expect("actor kind");
                let variant = if style == "normal" { "" } else { style };
                let name = [
                    if node.business { "business" } else { "" },
                    variant,
                    "actor",
                ]
                .into_iter()
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
                (
                    "actor",
                    format!("usecase-actor usecase-actor-{style} usecase-actor-variant"),
                    format!("{name} {}", accessible(&node.label)),
                )
            }
            NodeKind::Ellipse | NodeKind::Rectangle => {
                let visual = match node.kind {
                    NodeKind::Rectangle => "rect",
                    _ if node.business => "business",
                    _ => "ellipse",
                };
                let name = format!(
                    "{}use case {}",
                    if node.business { "business " } else { "" },
                    accessible(&node.label)
                );
                ("usecase", format!("usecase-element usecase-{visual}"), name)
            }
            NodeKind::Note { target } => (
                "note",
                "usecase-note".into(),
                format!(
                    "Note for {}: {}",
                    labels.get(target.as_str()).unwrap_or(target),
                    accessible(&node.label)
                ),
            ),
            NodeKind::Json { rows } => {
                let body = rows
                    .iter()
                    .map(|r| format!("{}: {}", r.accessible_key, r.value))
                    .collect::<Vec<_>>()
                    .join("; ");
                (
                    "json",
                    "usecase-json-table".into(),
                    if body.is_empty() {
                        node.id.clone()
                    } else {
                        format!("{}: {body}", node.id)
                    },
                )
            }
        };
        if let Some(stereotype) = &node.stereotype {
            let _ = write!(name, ", stereotype {stereotype}");
        }
        let business = if node.business {
            " usecase-business"
        } else {
            ""
        };
        let id = ids.dom(&node.id, "node");
        let _ = write!(
            out,
            r#"<g class="{rough} default {role_class}{business} {user_classes}" id="{id}" data-usecase-id="{}" data-usecase-kind="{kind}" role="img" aria-label="{}" data-look="{}" transform="translate({}, {})""#,
            esc(&node.id),
            esc(name.trim()),
            config.look,
            num(point.x),
            num(point.y)
        );
        if let Some(slot) = slot {
            let _ = write!(out, r#" data-color-id="color-{slot}""#);
        }
        out.push('>');
        let x = -self.w / 2.0;
        let y = -self.h / 2.0;
        let dash = self
            .style
            .get("stroke-dasharray")
            .copied()
            .unwrap_or("none");
        if let Some(actor) = actor {
            let _ = write!(
                out,
                r#"<rect class="usecase-actor-outline" x="{}" y="{}" width="{}" height="{}" opacity="0" aria-hidden="true"/>"#,
                num(x),
                num(y),
                num(self.w),
                num(self.h)
            );
            actor_glyph(
                out,
                actor,
                (y + 46.0, fill, stroke, &width),
                node.business,
                config.look == "handDrawn",
            );
            let mut label_top = y + 90.0;
            if let Some(stereotype) = &self.stereotype {
                stereotype.draw(
                    out,
                    Point {
                        x: 0.0,
                        y: label_top + stereotype.height / 2.0,
                    },
                    "usecase-stereotype",
                    true,
                );
                label_top += stereotype.height + 2.0;
            }
            self.label.draw(
                out,
                Point {
                    x: 0.0,
                    y: label_top + self.label.height / 2.0,
                },
                "actor-label usecase-actor-label",
                true,
            );
        } else if let Some(table) = &self.table {
            table.draw(out, &self.label, fill, stroke, &width);
        } else {
            if node.kind == NodeKind::Ellipse {
                let _ = write!(
                    out,
                    r#"<ellipse class="basic label-container" rx="{}" ry="{}" cx="0" cy="0" fill="{fill}" stroke="{stroke}" stroke-width="{width}" stroke-dasharray="{dash}"/>"#,
                    num(-x),
                    num(-y)
                );
                if node.business {
                    let _ = write!(
                        out,
                        r#"<path class="usecase-business-marker" d="M{},{}l10,12" fill="none" stroke="{stroke}" stroke-width="{width}"/>"#,
                        num(self.w * 0.33),
                        num(self.h * 0.31)
                    );
                }
            } else {
                let _ = write!(
                    out,
                    r#"<rect class="basic label-container" x="{}" y="{}" width="{}" height="{}" rx="{}" fill="{fill}" stroke="{stroke}" stroke-width="{width}" stroke-dasharray="{dash}"/>"#,
                    num(x),
                    num(y),
                    num(self.w),
                    num(self.h),
                    if config.look == "neo" { 4 } else { 0 }
                );
            }
            if let Some(stereotype) = &self.stereotype {
                stereotype.draw(
                    out,
                    Point {
                        x: 0.0,
                        y: -self.label.height / 2.0,
                    },
                    "usecase-stereotype",
                    true,
                );
            }
            self.label.draw(
                out,
                Point {
                    x: 0.0,
                    y: self.stereotype.as_ref().map_or(0.0, |s| s.height / 2.0),
                },
                "nodeLabel",
                true,
            );
        }
        out.push_str("</g>");
    }
}

impl Table<'_> {
    fn draw(&self, out: &mut String, title: &TextBlock<'_>, fill: &str, stroke: &str, width: &str) {
        let x = -self.width / 2.0;
        let y = -self.height / 2.0;
        let _ = write!(
            out,
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{fill}" stroke="{stroke}" stroke-width="{width}"/>"#,
            num(x),
            num(y),
            num(self.width),
            num(self.height)
        );
        title.draw(
            out,
            Point {
                x: 0.0,
                y: y + (title.height + 8.0) / 2.0,
            },
            "usecase-json-title",
            true,
        );
        let mut row_y = y + title.height + 8.0;
        let divider = x + self.key_width;
        let _ = write!(
            out,
            r#"<path d="M{},{}V{}" fill="none" stroke="{stroke}" stroke-width="{width}"/>"#,
            num(divider),
            num(row_y),
            num(-y)
        );
        for (key, value) in &self.fields {
            let height = key.height.max(value.height) + 8.0;
            let _ = write!(
                out,
                r#"<path d="M{},{}H{}" stroke="{stroke}" stroke-width="{width}" fill="none"/>"#,
                num(x),
                num(row_y),
                num(-x)
            );
            let center = row_y + height / 2.0;
            key.draw(
                out,
                Point {
                    x: x + 8.0,
                    y: center,
                },
                "usecase-json-key",
                false,
            );
            value.draw(
                out,
                Point {
                    x: divider + 8.0,
                    y: center,
                },
                "usecase-json-value",
                false,
            );
            row_y += height;
        }
    }
}

fn actor_name(kind: &ActorKind) -> &'static str {
    match kind {
        ActorKind::Normal => "normal",
        ActorKind::Hollow => "hollow",
        ActorKind::Awesome => "awesome",
        ActorKind::Icon(_) => "icon",
    }
}

fn actor_glyph(
    out: &mut String,
    actor: &str,
    (y, fill, stroke, width): (f64, &str, &str, &str),
    business: bool,
    sketch: bool,
) {
    let _ = write!(
        out,
        r#"<g class="usecase-actor-glyph usecase-actor-{actor}" transform="translate(0,{})" stroke="{stroke}" stroke-width="{width}" fill="{fill}" stroke-linecap="round" stroke-linejoin="round">"#,
        num(y)
    );
    match actor {
        "awesome" => out.push_str(r#"<path class="usecase-actor-awesome-silhouette" d="M0 -34a13 13 0 1 0 0 26a13 13 0 1 0 0 -26M-25 25V14Q-25 -4 0 -4Q25 -4 25 14V25Z"/>"#),
        "icon" => out.push_str(r#"<rect class="usecase-actor-icon-frame" x="-25" y="-30" width="50" height="52" rx="6"/><path class="usecase-actor-icon-symbol usecase-actor-icon-fallback" d="M0 -22a8 8 0 1 0 0 16a8 8 0 1 0 0 -16M-15 14V8Q-15 -2 0 -2Q15 -2 15 8V14Z"/>"#),
        "hollow" => out.push_str(r#"<circle class="usecase-actor-hollow-head" cx="0" cy="-23" r="9" fill="none"/><path class="usecase-actor-hollow-body" d="M-5 -10H5L20 0L17 5L6 1V11L16 29L10 32L0 16L-10 32L-16 29L-6 11V1L-17 5L-20 0Z" fill="none"/>"#),
        _ => out.push_str(r#"<circle class="usecase-actor-stick" cx="0" cy="-24" r="12"/><path class="usecase-actor-stick" d="M0 -12V8M-17 -5H17M0 8L-15 28M0 8L15 28" fill="none"/>"#),
    }
    if sketch && actor == "normal" {
        out.push_str(
            r#"<path d="M1 -11Q-1 -1 0 8M-16 -6Q-5 -5 17 -4" fill="none" opacity="0.4"/>"#,
        );
    }
    if business {
        out.push_str(r#"<path class="usecase-business-marker usecase-actor-business-marker" d="M2 -13L12 -30" fill="none"/>"#);
    }
    out.push_str("</g>");
}

struct Ids {
    root: String,
    sanitized: String,
}

impl Ids {
    fn dom(&self, model: &str, kind: &str) -> String {
        format!("usecase-{}-{kind}-{}", self.sanitized, safe_id(model))
    }
    fn marker(&self, marker: Marker, start: bool) -> String {
        let name = match marker {
            Marker::Point => "point",
            Marker::Circle => "circle",
            Marker::Cross => "cross",
            Marker::Extension => "extension",
        };
        format!(
            "{}_usecase-{name}{}",
            self.sanitized,
            if start { "Start" } else { "End" }
        )
    }
    fn animation(&self) -> String {
        format!("usecase-dash-{}", self.sanitized)
    }
}

struct Link<'a> {
    id: String,
    from: usize,
    to: usize,
    kind: &'static str,
    start: Option<Marker>,
    end: Option<Marker>,
    min_len: usize,
    animation: Option<Animation>,
    label: Option<TextBlock<'a>>,
    label_text: Option<String>,
    style: Paint<'a>,
}

/// Renders the diagram to standalone SVG.
pub fn render(model: &UseCase, options: &RenderOptions) -> String {
    let config = Config::new(&model.config);
    let uses_dagre = matches!(
        model.config.layout.as_deref(),
        Some("dagre" | "dagre-wrapper" | "dagre-d3")
    );
    let ids = Ids {
        root: esc(&options.id_prefix).into_owned(),
        sanitized: resource_id(&options.id_prefix).into_owned(),
    };
    let nodes: Vec<_> = model
        .nodes
        .iter()
        .map(|item| Visual::new(item, model, &config))
        .collect();
    let name_index: BTreeMap<_, _> = nodes
        .iter()
        .enumerate()
        .map(|(i, node)| (node.node.id.as_str(), i))
        .collect();
    let labels: BTreeMap<_, _> = nodes
        .iter()
        .map(|n| (n.node.id.as_str(), accessible(&n.node.label)))
        .collect();
    let boundary_index: BTreeMap<_, _> = model
        .boundaries
        .iter()
        .enumerate()
        .map(|(i, item)| (item.id.as_str(), i))
        .collect();
    let font = Typography {
        font: config.usecase_font,
        size: 14.0,
        weight: "normal",
        color: config.text,
    };
    let boundary_titles: Vec<_> = model
        .boundaries
        .iter()
        .map(|boundary| {
            TextBlock::new(
                &boundary.label,
                font.custom(&declarations(&boundary.style, &model.class_defs)),
                config.wrap * 2.0,
            )
        })
        .collect();
    let clusters: Vec<_> = boundary_titles
        .iter()
        .map(|title| GCluster {
            parent: None,
            title: (title.width + 16.0, title.height),
        })
        .collect();
    let graph_nodes: Vec<_> = nodes
        .iter()
        .map(|node| GNode {
            w: node.w,
            h: node.h,
            cluster: node
                .node
                .boundary
                .as_deref()
                .and_then(|p| boundary_index.get(p).copied()),
        })
        .collect();
    let mut edges: Vec<Link<'_>> = model
        .relationships
        .iter()
        .filter_map(|edge| {
            let kind = match edge.kind {
                RelationshipKind::Association => "association",
                RelationshipKind::Include => "include",
                RelationshipKind::Extend => "extend",
                RelationshipKind::Generalization => "generalization",
            };
            let style = declarations(&edge.style, &model.class_defs);
            let semantic = matches!(
                edge.kind,
                RelationshipKind::Include | RelationshipKind::Extend
            );
            let label = if semantic {
                Some(plain_text(format!("«{kind}»")))
            } else {
                edge.label.clone()
            };
            Some(Link {
                id: edge.id.clone(),
                from: *name_index.get(edge.source.as_str())?,
                to: *name_index.get(edge.target.as_str())?,
                kind,
                start: edge.start_marker,
                end: edge.end_marker,
                min_len: edge.min_len,
                animation: edge.animation,
                label: label
                    .as_ref()
                    .map(|value| TextBlock::new(value, font.custom(&style), config.wrap)),
                label_text: if semantic {
                    None
                } else {
                    label.as_ref().map(accessible)
                },
                style,
            })
        })
        .collect();
    for (i, node) in nodes.iter().enumerate() {
        if let NodeKind::Note { target } = &node.node.kind {
            if let Some(&to) = name_index.get(target.as_str()) {
                edges.push(Link {
                    id: format!("{}-edge", node.node.id),
                    from: i,
                    to,
                    kind: "note",
                    start: None,
                    end: None,
                    min_len: 1,
                    animation: None,
                    label: None,
                    label_text: None,
                    style: Paint::new(),
                });
            }
        }
    }
    let graph_edges: Vec<_> = edges
        .iter()
        .map(|edge| GEdge {
            from: End::Node(edge.from),
            to: End::Node(edge.to),
            min_len: if uses_dagre {
                edge.min_len.clamp(1, 128)
            } else {
                1
            },
            label: edge.label.as_ref().map(|label| (label.width, label.height)),
        })
        .collect();
    let extent = |i: usize, w: f64, h: f64, vertical: bool, offset: f64, _: bool| {
        let (with, across) = if vertical {
            (h / 2.0, w / 2.0)
        } else {
            (w / 2.0, h / 2.0)
        };
        if nodes[i].node.kind == NodeKind::Ellipse {
            with * (1.0 - (offset / across).powi(2)).max(0.0).sqrt()
        } else {
            with
        }
    };
    let geometry = elk::geometry(&Graph {
        dir: model.direction,
        nodes: &graph_nodes,
        edges: &graph_edges,
        clusters: &clusters,
        spacing: Spacing {
            node: if uses_dagre { config.node_gap } else { 40.0 },
            rank: if uses_dagre {
                config.rank_gap / 2.0
            } else {
                40.0
            },
            edge: 20.0,
            cluster_padding: 24.0,
            title_gap: 5.0,
            margin: 12.0,
        },
        extent: &extent,
    });
    let mut cluster_rects = geometry.cluster_rects;
    let (mut x0, mut y0, mut x1, mut y1) = geometry.bounds;
    for (i, rect) in cluster_rects.iter_mut().enumerate() {
        if rect.is_none() {
            let w = boundary_titles[i].width.max(80.0) + 30.0;
            let h = boundary_titles[i].height + 50.0;
            *rect = Some(Rect {
                x: x1 + 24.0,
                y: y0,
                w,
                h,
            });
            x1 += w + 24.0;
            y1 = y1.max(y0 + h);
        }
    }
    let title = model
        .title
        .as_ref()
        .filter(|title| !title.trim().is_empty());
    let center = (x0 + x1) / 2.0;
    if let Some(title) = title {
        let w = arial_width(title, 14.0, FontStyle::Regular);
        x0 = x0.min(center - w / 2.0);
        x1 = x1.max(center + w / 2.0);
        y0 = y0.min(-13.0);
        y1 = y1.max(4.0);
    }
    let w = num((x1 - x0 + 2.0 * config.padding).max(1.0));
    let h = num((y1 - y0 + 2.0 * config.padding).max(1.0));
    let id = &ids.root;
    let mut out = String::new();
    let _ = write!(
        out,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" class="usecaseDiagram" viewBox="{} {} {w} {h}" role="graphics-document document" aria-roledescription="usecase""#,
        num(x0 - config.padding),
        num(y0 - config.padding)
    );
    if config.responsive {
        let _ = write!(out, r#" width="100%" style="max-width: {w}px;""#);
    } else {
        let _ = write!(out, r#" width="{w}" height="{h}""#);
    }
    let accs = [
        ("title", "labelled", model.acc_title.as_deref()),
        ("desc", "described", model.acc_descr.as_deref()),
    ];
    for (element, aria, value) in accs {
        if value.is_some_and(|text| !text.is_empty()) {
            let _ = write!(out, r#" aria-{aria}by="chart-{element}-{id}""#);
        }
    }
    out.push('>');
    for (element, _, value) in accs {
        if let Some(text) = value.filter(|text| !text.is_empty()) {
            let _ = write!(
                out,
                r#"<{element} id="chart-{element}-{id}">{}</{element}>"#,
                esc(text)
            );
        }
    }
    markers(&mut out, &ids, config.line);
    if edges.iter().any(|edge| edge.animation.is_some()) {
        let name = ids.animation();
        let _ = write!(
            out,
            "<style>@keyframes {name}{{to{{stroke-dashoffset:-36}}}}</style>"
        );
    }
    out.push_str(r#"<g class="root"><g class="clusters">"#);
    for (i, (boundary, rect)) in model.boundaries.iter().zip(cluster_rects).enumerate() {
        let Some(rect) = rect else {
            continue;
        };
        let style = declarations(&boundary.style, &model.class_defs);
        let ([fill, stroke], slot) = config.boundary(i);
        let fill = style.get("fill").copied().unwrap_or(fill);
        let stroke = style.get("stroke").copied().unwrap_or(stroke);
        let line_width = style.get("stroke-width").copied().unwrap_or("1");
        let kind = if boundary.package { "package" } else { "rect" };
        let id = ids.dom(&boundary.id, "boundary");
        let _ = write!(
            out,
            r#"<g id="{id}" class="cluster usecase-system-boundary usecase-system-boundary-{kind} default system-boundary system-boundary-{kind} {}" data-usecase-id="{}" data-usecase-kind="boundary" data-boundary-type="{kind}" data-look="{}" role="img" aria-label="{kind} system boundary {}""#,
            esc(&boundary.style.classes.join(" ")),
            esc(&boundary.id),
            config.look,
            esc(&accessible(&boundary.label))
        );
        if let Some(slot) = slot {
            let _ = write!(out, r#" data-color-id="color-{slot}""#);
        }
        out.push('>');
        let title = &boundary_titles[i];
        let center = rect.center();
        let tab_w = (title.width + 28.0).min(rect.w);
        let tab_h = title.height + 8.0;
        if boundary.package {
            let _ = write!(
                out,
                r#"<rect class="boundary-tab system-boundary-package-tab" x="{}" y="{}" width="{}" height="{}" fill="{fill}" stroke="{stroke}" stroke-width="{line_width}"/>"#,
                num(rect.x),
                num(rect.y),
                num(tab_w),
                num(tab_h)
            );
        }
        let top = if boundary.package {
            rect.y + tab_h
        } else {
            rect.y
        };
        let _ = write!(
            out,
            r#"<rect class="boundary-body" x="{}" y="{}" width="{}" height="{}" fill="{fill}" stroke="{stroke}" stroke-width="{line_width}"/>"#,
            num(rect.x),
            num(top),
            num(rect.w),
            num((rect.y + rect.h - top).max(0.0))
        );
        title.draw(
            &mut out,
            Point {
                x: if boundary.package {
                    rect.x + tab_w / 2.0
                } else {
                    center.x
                },
                y: rect.y + tab_h / 2.0,
            },
            "system-boundary-title",
            true,
        );
        out.push_str("</g>");
    }
    out.push_str(r#"</g><g class="edgePaths">"#);
    for (i, edge) in edges.iter().enumerate() {
        let Some(points) = geometry.polylines[i].as_ref() else {
            continue;
        };
        let from = nodes[edge.from].node;
        let to = nodes[edge.to].node;
        let base_ink = match edge.kind {
            "include" => config.include,
            "extend" => config.extend,
            _ => config.line,
        };
        let mut name = edge.kind.to_owned();
        if let Some(value) = &edge.label_text {
            let _ = write!(name, " {value}");
        }
        let id = ids.dom(&edge.id, "edge");
        let pattern = if matches!(edge.kind, "include" | "extend" | "note") {
            "dotted"
        } else {
            "solid"
        };
        let dash = if pattern == "dotted" {
            "3"
        } else if edge.animation.is_some() {
            "9,5"
        } else {
            "none"
        };
        let dash = edge.style.get("stroke-dasharray").copied().unwrap_or(dash);
        let width = num(config.line_width).to_string();
        let width = edge.style.get("stroke-width").copied().unwrap_or(&width);
        let stroke = edge.style.get("stroke").copied().unwrap_or(base_ink);
        let (anim_class, duration) = match edge.animation {
            Some(Animation::Fast) => (" edge-animation-fast", "2s"),
            Some(Animation::Slow) => (" edge-animation-slow", "6s"),
            None => ("", ""),
        };
        let classes = model
            .relationships
            .get(i)
            .map_or(String::new(), |r| r.style.classes.join(" "));
        let _ = write!(
            out,
            r#"<path id="{id}" d="{}" class="edge-pattern-{pattern} default relationship relationship-{}{anim_class} {}" data-usecase-id="{}" data-usecase-kind="{}" data-et="edge" data-id="{}" data-look="{}" stroke="{stroke}" stroke-width="{width}" stroke-dasharray="{dash}" fill="none""#,
            elk::rounded_path(points),
            edge.kind,
            esc(&classes),
            esc(&edge.id),
            if edge.kind == "note" {
                "note-connector"
            } else {
                "relationship"
            },
            esc(&edge.id),
            config.look
        );
        if edge.kind == "note" {
            out.push_str(r#" aria-hidden="true""#);
        } else {
            let from = labels
                .get(from.id.as_str())
                .map_or(from.id.as_str(), String::as_str);
            let to = labels
                .get(to.id.as_str())
                .map_or(to.id.as_str(), String::as_str);
            let _ = write!(
                out,
                r#" role="img" aria-label="{}""#,
                esc(&format!("{name} from {from} to {to}"))
            );
        }
        if let Some(marker) = edge.start {
            let _ = write!(out, r#" marker-start="url(#{})""#, ids.marker(marker, true));
        }
        if let Some(marker) = edge.end {
            let _ = write!(out, r#" marker-end="url(#{})""#, ids.marker(marker, false));
        }
        if edge.animation.is_some() {
            let _ = write!(
                out,
                r#" style="animation:{} {duration} linear infinite""#,
                ids.animation()
            );
        }
        out.push_str("/>");
    }
    out.push_str(r#"</g><g class="edgeLabels">"#);
    for (i, edge) in edges.iter().enumerate() {
        if let Some(label) = &edge.label {
            let point = geometry.label_rects[i]
                .map(|bounds| bounds.center())
                .or_else(|| {
                    geometry.polylines[i]
                        .as_ref()
                        .and_then(|path| path.get(path.len() / 2))
                        .copied()
                });
            if let Some(point) = point {
                let _ = write!(
                    out,
                    r#"<g class="edgeLabel"><rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
                    num(point.x - label.width / 2.0),
                    num(point.y - label.height / 2.0),
                    num(label.width),
                    num(label.height),
                    config.edge_background
                );
                label.draw(&mut out, point, "relationship-label", true);
                out.push_str("</g>");
            }
        }
    }
    out.push_str(r#"</g><g class="nodes">"#);
    for (i, (node, rect)) in nodes.iter().zip(geometry.node_rects).enumerate() {
        node.draw(&mut out, rect, &ids, &config, i, &labels);
    }
    out.push_str("</g></g>");
    if let Some(title) = title {
        let _ = write!(
            out,
            r#"<text class="usecaseDiagramTitleText" x="{}" y="0" text-anchor="middle" font-family="{}" font-size="14" fill="{}">{}</text>"#,
            num(center),
            esc(config.usecase_font),
            config.text,
            esc(title)
        );
    }
    out.push_str("</svg>");
    out
}

fn markers(out: &mut String, ids: &Ids, ink: &str) {
    out.push_str("<defs>");
    for marker in [
        Marker::Point,
        Marker::Circle,
        Marker::Cross,
        Marker::Extension,
    ] {
        for start in [false, true] {
            let id = ids.marker(marker, start);
            let shape = match marker {
                Marker::Point => format!(r#"<path d="M0 0L10 5L0 10Z" fill="{ink}"/>"#),
                Marker::Circle => {
                    format!(r#"<circle cx="5" cy="5" r="4" fill="white" stroke="{ink}"/>"#)
                }
                Marker::Cross => {
                    format!(r#"<path d="M1 1L9 9M1 9L9 1" stroke="{ink}" fill="none"/>"#)
                }
                Marker::Extension => {
                    format!(r#"<path d="M0 0L10 5L0 10Z" fill="white" stroke="{ink}"/>"#)
                }
            };
            let ref_x = if marker == Marker::Cross || marker == Marker::Circle {
                5
            } else {
                10
            };
            let _ = write!(
                out,
                r#"<marker id="{id}" viewBox="-1 -1 12 12" refX="{ref_x}" refY="5" markerWidth="12" markerHeight="12" markerUnits="userSpaceOnUse" orient="auto-start-reverse">{shape}</marker>"#
            );
        }
    }
    out.push_str("</defs>");
}
