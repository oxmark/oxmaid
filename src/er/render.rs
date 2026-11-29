use std::collections::BTreeMap;
use std::fmt::Write;

use super::style::{declarations, positive, Theme};
use super::{Cardinality, Er};
use crate::config::Value;
use crate::elk::{self, End, GCluster, GEdge, GNode, Graph, Rect, Spacing};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layout::Point;
use crate::svg::{esc, num, Decimal};
use crate::text::{arial_width, layout_units, FontStyle};
use crate::RenderOptions;

#[derive(Default)]
struct Label {
    lines: Vec<Vec<(String, FontStyle)>>,
    width: f64,
    height: f64,
    size: f64,
    line_height: f64,
}

impl Label {
    fn new(raw: &str, size: f64) -> Self {
        let mut lines = vec![Vec::new()];
        let text = break_tags(raw);
        for seg in parse_markdown(&text) {
            match seg {
                Seg::Break => lines.push(Vec::new()),
                Seg::Text(s, style) => lines
                    .last_mut()
                    .expect("at least one line")
                    .push((s, style)),
                Seg::Tag(_) => {}
            }
        }
        let width = lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|(s, style)| arial_width(s, size, *style))
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let line_height = size * 1.5;
        let height = lines.len() as f64 * line_height;
        Self {
            lines,
            width: layout_units(width),
            height,
            size,
            line_height,
        }
    }

    fn draw(
        &self,
        out: &mut String,
        start: (f64, f64),
        anchor: &str,
        class: &str,
        color: &str,
        weight: &str,
    ) {
        let (x, top) = start;
        for (i, line) in self.lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let y = top + self.line_height * (i as f64 + 0.5);
            let _ = write!(
                out,
                r#"<text class="{class}" x="{}" y="{}" text-anchor="{anchor}" dominant-baseline="central" font-size="{}" fill="{color}" font-weight="{weight}">"#,
                Decimal(x),
                Decimal(y),
                num(self.size)
            );
            for (text, style) in line {
                match style {
                    FontStyle::Regular => {
                        let _ = write!(out, "{}", esc(text));
                    }
                    FontStyle::Bold => {
                        let _ = write!(out, r#"<tspan font-weight="bold">{}</tspan>"#, esc(text));
                    }
                    FontStyle::Italic => {
                        let _ = write!(out, r#"<tspan font-style="italic">{}</tspan>"#, esc(text));
                    }
                }
            }
            out.push_str("</text>");
        }
    }
}

fn break_tags(text: &str) -> String {
    let mut out = String::new();
    let mut tail = text;
    while let Some((before, after)) = tail.split_once('<') {
        out.push_str(before);
        let br = after.find('>').filter(|&end| {
            after[..end]
                .trim()
                .trim_matches('/')
                .trim()
                .eq_ignore_ascii_case("br")
        });
        if let Some(index) = br {
            out.push('\n');
            tail = &after[index + 1..];
        } else {
            out.push('<');
            tail = after;
        }
    }
    out.push_str(tail);
    out
}

fn generic(text: &str) -> String {
    if text.matches('~').count() < 2 {
        return text.to_owned();
    }
    let mut open = false;
    text.chars()
        .map(|ch| {
            if ch == '~' {
                open = !open;
                if open {
                    '<'
                } else {
                    '>'
                }
            } else {
                ch
            }
        })
        .collect()
}

struct EntityBox<'a> {
    source_index: usize,
    name: Label,
    columns: [f64; 4],
    rows: Vec<([Label; 4], f64)>,
    header_height: f64,
    label_padding: f64,
    width: f64,
    height: f64,
    styles: BTreeMap<&'a str, &'a str>,
}

impl<'a> EntityBox<'a> {
    fn new(
        chart: &'a Er,
        i: usize,
        font_size: f64,
        pad: f64,
        text_pad: f64,
        min_width: f64,
        min_height: f64,
    ) -> Self {
        let entity = &chart.entities[i];
        let styles = declarations(&entity.classes, &entity.styles, &chart.class_defs);
        let size = styles
            .get("font-size")
            .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
            .filter(|size| size.is_finite() && *size >= 0.0)
            .unwrap_or(font_size);
        let name = Label::new(
            entity
                .alias
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&entity.name),
            size,
        );
        let mut columns = [pad; 4];
        let mut have = [true, true, false, false];
        let mut rows = Vec::new();
        for attr in &entity.attributes {
            have[2] |= !attr.keys.is_empty();
            have[3] |= attr.comment.as_ref().is_some_and(|s| !s.is_empty());
            let row = [
                Label::new(&generic(&attr.data_type), size),
                Label::new(&generic(&attr.name), size),
                Label::new(&attr.keys.join(","), size),
                Label::new(attr.comment.as_deref().unwrap_or_default(), size),
            ];
            for (i, label) in row.iter().enumerate() {
                columns[i] = columns[i].max(label.width + pad);
            }
            let height = row.iter().map(|label| label.height).fold(0.0, f64::max) + text_pad;
            rows.push((row, height));
        }
        for (col, is_used) in columns.iter_mut().zip(have) {
            if !is_used {
                *col = 0.0;
            }
        }
        let total_columns: f64 = columns.iter().sum();
        let extra = (name.width + 2.0 * pad - total_columns).max(0.0)
            / have.iter().filter(|&&is_used| is_used).count() as f64;
        for (col, is_used) in columns.iter_mut().zip(have) {
            if is_used {
                *col += extra;
            }
        }
        let header_height = name.height + text_pad;
        let (width, height) = if rows.is_empty() {
            (
                (name.width + 2.0 * pad).max(min_width),
                (name.height + 3.0 * pad).max(min_height),
            )
        } else {
            (
                columns.iter().sum(),
                header_height + rows.iter().map(|(_, h)| h).sum::<f64>(),
            )
        };
        Self {
            source_index: i,
            name,
            columns,
            rows,
            header_height,
            label_padding: pad,
            width,
            height,
            styles,
        }
    }
}

/// Renders an Entity Relationship diagram to SVG.
pub fn render(chart: &Er, options: &RenderOptions) -> String {
    let config = &chart.config;
    let theme = Theme::new(config);
    let er = |key| config.lookup("er", key);
    let setting = |key, default| positive(er(key), default);
    let neo = config.look.as_deref().unwrap_or("neo") == "neo";
    let stroke_width = if neo { theme.line_width } else { 1.0 };
    let padding = setting("diagramPadding", 20.0);
    let cell_padding = setting("entityPadding", 15.0)
        * if er("htmlLabels").and_then(Value::as_bool) == Some(true) {
            1.0
        } else {
            1.25
        };
    let responsive = er("useMaxWidth").and_then(Value::as_bool).unwrap_or(true);

    let group_ids: BTreeMap<_, _> = chart
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let owners: BTreeMap<_, _> = chart
        .subgraphs
        .iter()
        .enumerate()
        .flat_map(|(i, g)| g.members.iter().map(move |name| (name.as_str(), i)))
        .collect();
    let titles: Vec<_> = chart
        .subgraphs
        .iter()
        .map(|g| Label::new(&g.title, theme.size))
        .collect();
    let clusters: Vec<_> = chart
        .subgraphs
        .iter()
        .enumerate()
        .map(|(i, g)| GCluster {
            parent: owners
                .get(g.id.as_str())
                .copied()
                .filter(|&parent| parent != i),
            title: (titles[i].width, titles[i].height),
        })
        .collect();
    let boxes: Vec<_> = chart
        .entities
        .iter()
        .enumerate()
        .filter(|(_, e)| !group_ids.contains_key(e.name.as_str()))
        .map(|(i, e)| {
            EntityBox::new(
                chart,
                i,
                theme.size,
                padding
                    * if e.attributes.is_empty()
                        || er("htmlLabels").and_then(Value::as_bool) == Some(true)
                    {
                        1.0
                    } else {
                        1.25
                    },
                cell_padding,
                setting("minEntityWidth", 100.0),
                setting("minEntityHeight", 75.0),
            )
        })
        .collect();
    let entity_ids: BTreeMap<_, _> = boxes
        .iter()
        .enumerate()
        .map(|(i, e)| (chart.entities[e.source_index].name.as_str(), i))
        .collect();
    let mut nodes: Vec<_> = boxes
        .iter()
        .map(|b| GNode {
            w: b.width,
            h: b.height,
            cluster: owners
                .get(chart.entities[b.source_index].name.as_str())
                .copied(),
        })
        .collect();
    for (i, group) in chart.subgraphs.iter().enumerate() {
        if !group
            .members
            .iter()
            .any(|id| entity_ids.contains_key(id.as_str()) || group_ids.contains_key(id.as_str()))
        {
            nodes.push(GNode {
                w: 0.0,
                h: 0.0,
                cluster: Some(i),
            });
        }
    }

    let end = |name: &str| {
        group_ids
            .get(name)
            .map(|&s| End::Cluster(s))
            .or_else(|| entity_ids.get(name).map(|&i| End::Node(i)))
    };
    let edges: Vec<_> = chart
        .relationships
        .iter()
        .filter_map(|r| {
            Some((
                r,
                end(&r.from)?,
                end(&r.to)?,
                Label::new(&r.label, theme.size),
            ))
        })
        .collect();
    let g_edges: Vec<_> = edges
        .iter()
        .map(|(edge, from, to, label)| GEdge {
            from: *from,
            to: *to,
            min_len: 1,
            label: (!edge.label.trim().is_empty()).then_some((label.width, label.height)),
        })
        .collect();
    let geometry = elk::geometry(&Graph {
        dir: chart.direction,
        nodes: &nodes,
        edges: &g_edges,
        clusters: &clusters,
        spacing: Spacing {
            node: setting("nodeSpacing", if clusters.is_empty() { 40.0 } else { 50.0 }),
            rank: setting("rankSpacing", 80.0) / 2.0,
            edge: 20.0,
            cluster_padding: 24.0,
            title_gap: 3.0,
            margin: 12.0,
        },
        extent: &|_, w, h, vertical, _, _| if vertical { h / 2.0 } else { w / 2.0 },
    });

    let edge_labels: Vec<_> = edges
        .iter()
        .enumerate()
        .map(|(i, (edge, from, to, label))| {
            if edge.label.trim().is_empty() {
                return None;
            }
            geometry.label_rects.get(i).copied().flatten().or_else(|| {
                let points = geometry.polylines[i].as_deref()?;
                let first = points.first()?;
                let last = points.last()?;
                if from != to {
                    return None;
                }
                let mid = Point {
                    x: (first.x + last.x) / 2.0,
                    y: (first.y + last.y) / 2.0,
                };
                let center = if chart.direction.is_horizontal() {
                    let top = points.iter().map(|p| p.y).fold(mid.y, f64::min);
                    Point {
                        y: top - label.height / 2.0 - 4.0,
                        ..mid
                    }
                } else {
                    let left = points.iter().map(|p| p.x).fold(mid.x, f64::min);
                    Point {
                        x: left - label.width / 2.0 - 4.0,
                        ..mid
                    }
                };
                Some(Rect::around(center, label.width, label.height))
            })
        })
        .collect();
    let (mut x0, mut y0, mut x1, mut y1) = geometry.bounds;
    for label in edge_labels.iter().flatten() {
        x0 = x0.min(label.x);
        y0 = y0.min(label.y);
        x1 = x1.max(label.x + label.w);
        y1 = y1.max(label.y + label.h);
    }
    let title = chart
        .title
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| Label::new(s, theme.size + 4.0));
    let title_center = (x0 + x1) / 2.0;
    if let Some(title) = &title {
        x0 = x0.min(title_center - title.width / 2.0);
        x1 = x1.max(title_center + title.width / 2.0);
        y0 -= setting("titleTopMargin", 25.0) + title.height;
    }
    let width = x1 - x0 + 16.0;
    let height = y1 - y0 + 16.0;
    let id = esc(&options.id_prefix);
    let marker_prefix: String = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "_-.:".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();

    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" class="erDiagram" viewBox="{} {} {} {}" role="graphics-document document" aria-roledescription="er" font-family="{}""#,
        Decimal(x0 - 8.0),
        Decimal(y0 - 8.0),
        Decimal(width),
        Decimal(height),
        esc(theme.font)
    );
    if responsive {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width: {}px;""#,
            Decimal(width)
        );
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            Decimal(width),
            Decimal(height)
        );
    }
    let acc_title = chart.acc_title.as_deref().filter(|s| !s.is_empty());
    let acc_descr = chart.acc_descr.as_deref().filter(|s| !s.is_empty());
    if acc_title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="chart-title-{id}""#);
    }
    if acc_descr.is_some() {
        let _ = write!(svg, r#" aria-describedby="chart-desc-{id}""#);
    }
    svg.push('>');
    if let Some(t) = acc_title {
        let _ = write!(svg, r#"<title id="chart-title-{id}">{}</title>"#, esc(t));
    }
    if let Some(d) = acc_descr {
        let _ = write!(svg, r#"<desc id="chart-desc-{id}">{}</desc>"#, esc(d));
    }
    if let Some(t) = title {
        t.draw(
            &mut svg,
            (title_center, y0),
            "middle",
            "erDiagramTitleText",
            theme.text,
            "normal",
        );
    }
    write_markers(&mut svg, &marker_prefix, neo, theme.line, stroke_width);

    svg.push_str(r#"<g class="root"><g class="clusters">"#);
    for (i, group) in chart.subgraphs.iter().enumerate().rev() {
        let Some(rect) = geometry.cluster_rects[i] else {
            continue;
        };
        let style = declarations(&group.classes, &group.styles, &chart.class_defs);
        let fill = style.get("fill").copied().unwrap_or(theme.cluster[0]);
        let stroke = style.get("stroke").copied().unwrap_or(theme.cluster[1]);
        let color = style.get("color").copied().unwrap_or(theme.text);
        let _ = write!(
            svg,
            r#"<g id="{id}-{}" class="cluster {}">"#,
            esc(&group.id),
            esc(&group.classes.join(" "))
        );
        draw_rect(&mut svg, rect, "cluster-background", fill, stroke, "1");
        titles[i].draw(
            &mut svg,
            (rect.center().x, rect.y + 8.0),
            "middle",
            "cluster-label",
            color,
            "normal",
        );
        svg.push_str("</g>");
    }

    svg.push_str(r#"</g><g class="edgePaths">"#);
    for (i, (edge, _, _, _)) in edges.iter().enumerate() {
        let Some(points) = &geometry.polylines[i] else {
            continue;
        };
        let d = if config.layout.as_deref() == Some("dagre") {
            elk::basis_path(points)
        } else {
            elk::rounded_path(points)
        };
        let pattern = if edge.identifying { "solid" } else { "dashed" };
        let _ = write!(
            svg,
            r#"<path id="{id}-relation-{i}" d="{d}" class="edge-thickness-normal edge-pattern-{pattern} relationshipLine" stroke="{}" stroke-width="{}" fill="none""#,
            theme.line,
            num(stroke_width)
        );
        if !edge.identifying {
            svg.push_str(r#" stroke-dasharray="8 8""#);
        }
        for (kind, side, attr) in [
            (edge.from_cardinality, "Start", "start"),
            (edge.to_cardinality, "End", "end"),
        ] {
            if let Some(marker) = marker_name(kind) {
                let _ = write!(
                    svg,
                    r#" marker-{attr}="url(#{marker_prefix}_er-{marker}{side})""#
                );
            }
        }
        svg.push_str("/>");
    }

    svg.push_str(r#"</g><g class="edgeLabels">"#);
    for ((_, _, _, label), rect) in edges.iter().zip(edge_labels) {
        let Some(rect) = rect else {
            continue;
        };
        svg.push_str(r#"<g class="edgeLabel">"#);
        draw_rect(&mut svg, rect, "labelBkg", theme.label, "none", "0");
        label.draw(
            &mut svg,
            (rect.center().x, rect.y),
            "middle",
            "edge-label",
            theme.text,
            "normal",
        );
        svg.push_str("</g>");
    }

    svg.push_str(r#"</g><g class="nodes">"#);
    for (i, entity) in boxes.iter().enumerate() {
        let raw = &chart.entities[entity.source_index];
        let rect = geometry.node_rects[i];
        let (base_fill, base_border, palette_slot) = theme.entity_colors(i);
        let color = entity.styles.get("color").copied().unwrap_or(theme.text);
        let fill = entity.styles.get("fill").copied().unwrap_or(base_fill);
        let border = entity.styles.get("stroke").copied().unwrap_or(base_border);
        let stroke = num(stroke_width).to_string();
        let stroke = entity
            .styles
            .get("stroke-width")
            .copied()
            .unwrap_or(&stroke);
        let weight = entity
            .styles
            .get("font-weight")
            .copied()
            .unwrap_or("normal");
        let _ = write!(
            svg,
            r#"<g id="{id}-entity-{}-{}" class="node {}" data-look="{}""#,
            esc(&raw.name),
            entity.source_index,
            esc(&raw.classes.join(" ")),
            if neo { "neo" } else { "classic" }
        );
        if let Some(slot) = palette_slot {
            let _ = write!(svg, r#" data-color-id="color-{slot}""#);
        }
        svg.push('>');
        draw_rect(
            &mut svg,
            rect,
            if entity.rows.is_empty() {
                "basic label-container"
            } else {
                "outer-path"
            },
            fill,
            border,
            stroke,
        );
        entity.name.draw(
            &mut svg,
            (
                rect.center().x,
                rect.y
                    + if entity.rows.is_empty() {
                        (rect.h - entity.name.height) / 2.0
                    } else {
                        cell_padding / 2.0
                    },
            ),
            "middle",
            "label name",
            color,
            weight,
        );
        let mut y = rect.y + entity.header_height;
        for (j, (row, height)) in entity.rows.iter().enumerate() {
            let row_class = if j % 2 == 0 {
                "row-rect-odd"
            } else {
                "row-rect-even"
            };
            let row_fill = if palette_slot.is_some() || entity.styles.contains_key("fill") {
                fill
            } else {
                theme.rows[j % 2]
            };
            draw_rect(
                &mut svg,
                Rect {
                    x: rect.x,
                    y,
                    w: rect.w,
                    h: *height,
                },
                row_class,
                row_fill,
                border,
                stroke,
            );
            let mut x = rect.x;
            for (k, label) in row.iter().enumerate() {
                if entity.columns[k] == 0.0 {
                    continue;
                }
                let class = [
                    "label attribute-type",
                    "label attribute-name",
                    "label attribute-keys",
                    "label attribute-comment",
                ][k];
                label.draw(
                    &mut svg,
                    (x + entity.label_padding / 2.0, y + cell_padding / 2.0),
                    "start",
                    class,
                    color,
                    weight,
                );
                x += entity.columns[k];
            }
            y += height;
        }
        if !entity.rows.is_empty() {
            let mut x = rect.x;
            for (k, w) in entity.columns.iter().enumerate() {
                x += w;
                if *w > 0.0 && entity.columns[k + 1..].iter().any(|&w| w > 0.0) {
                    let _ = write!(
                        svg,
                        r#"<path class="divider" d="M{},{}V{}" stroke="{border}" stroke-width="{stroke}"/>"#,
                        Decimal(x),
                        Decimal(rect.y + entity.header_height),
                        Decimal(rect.y + rect.h)
                    );
                }
            }
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g></g></svg>");
    svg
}

fn draw_rect(out: &mut String, rect: Rect, class: &str, fill: &str, border: &str, stroke: &str) {
    let _ = write!(
        out,
        r#"<rect class="{class}" x="{}" y="{}" width="{}" height="{}" fill="{fill}" stroke="{border}" stroke-width="{stroke}"/>"#,
        Decimal(rect.x),
        Decimal(rect.y),
        Decimal(rect.w),
        Decimal(rect.h)
    );
}

fn marker_name(c: Cardinality) -> Option<&'static str> {
    Some(match c {
        Cardinality::ExactlyOne => "onlyOne",
        Cardinality::ZeroOrOne => "zeroOrOne",
        Cardinality::OneOrMore => "oneOrMore",
        Cardinality::ZeroOrMore => "zeroOrMore",
        Cardinality::Parent => return None,
    })
}

fn write_markers(out: &mut String, id: &str, neo: bool, color: &str, width: f64) {
    let units = if neo { "userSpaceOnUse" } else { "strokeWidth" };
    out.push_str("<defs>");
    for (kind, side, w, h, x, y, path, circle) in [
        (
            "onlyOne",
            "Start",
            18,
            18,
            0,
            9,
            "M9,0 L9,18 M15,0 L15,18",
            None,
        ),
        (
            "onlyOne",
            "End",
            18,
            18,
            18,
            9,
            "M3,0 L3,18 M9,0 L9,18",
            None,
        ),
        ("zeroOrOne", "Start", 30, 18, 0, 9, "M9,0 L9,18", Some(21)),
        ("zeroOrOne", "End", 30, 18, 30, 9, "M21,0 L21,18", Some(9)),
        (
            "oneOrMore",
            "Start",
            45,
            36,
            18,
            18,
            "M0,18 Q18,0 36,18 Q18,36 0,18 M42,9 L42,27",
            None,
        ),
        (
            "oneOrMore",
            "End",
            45,
            36,
            27,
            18,
            "M3,9 L3,27 M9,18 Q27,0 45,18 Q27,36 9,18",
            None,
        ),
        (
            "zeroOrMore",
            "Start",
            57,
            36,
            18,
            18,
            "M0,18 Q18,0 36,18 Q18,36 0,18",
            Some(48),
        ),
        (
            "zeroOrMore",
            "End",
            57,
            36,
            39,
            18,
            "M21,18 Q39,0 57,18 Q39,36 21,18",
            Some(9),
        ),
    ] {
        let _ = write!(
            out,
            r#"<marker id="{id}_er-{kind}{side}" class="marker {kind} er" refX="{x}" refY="{y}" markerWidth="{w}" markerHeight="{h}" orient="auto" markerUnits="{units}" fill="none" stroke="{color}" stroke-width="{}">"#,
            num(width)
        );
        if let Some(cx) = circle {
            let _ = write!(out, r#"<circle cx="{cx}" cy="{y}" r="6" fill="white"/>"#);
        }
        let _ = write!(out, r#"<path d="{path}"/></marker>"#);
    }
    out.push_str("</defs>");
}
