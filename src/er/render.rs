use std::collections::BTreeMap;
use std::fmt::Write;

use super::{Cardinality, Er, Relationship};
use crate::color;
use crate::config::Value;
use crate::doc;
use crate::dom::{escape_attr, escape_text, js_num, normalize_color, Dom};
use crate::elk::{self, base64, points_json, End, GCluster, GEdge, GNode, Graph, Rect, Spacing};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layout::Point;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::svg::safe_css_value;
use crate::text::{arial_bbox_width, arial_width, layout_units, FontStyle};
use crate::theme::{Theme as ThemeVars, V};
use crate::RenderOptions;

#[derive(Default)]
struct Label {
    html: String,
    width: f64,
    height: f64,
    /// Text runs of each line, for wrapping.
    runs: Vec<Vec<(String, FontStyle)>>,
    size: f64,
    /// Laid out in a fixed-width `display: table` box.
    wrapped: bool,
}

impl Label {
    fn new(raw: &str, size: f64) -> Self {
        let text = break_tags(raw);
        if text.trim().is_empty() {
            return Self::default();
        }
        let mut lines = vec![(String::new(), Vec::new())];
        for seg in parse_markdown(&text) {
            let line = lines.last_mut().expect("at least one line");
            match seg {
                Seg::Break => lines.push((String::new(), Vec::new())),
                Seg::Text(s, style) => {
                    escape_text(&s, &mut line.0);
                    line.1.push((s, style));
                }
                Seg::Tag(t) => line.0.push_str(&t),
            }
        }
        let width = lines
            .iter()
            .map(|l| {
                l.1.iter()
                    .map(|(t, st)| arial_width(t, size, *st))
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        let html: Vec<_> = lines.iter().map(|l| l.0.as_str()).collect();
        Self {
            html: format!("<p>{}</p>", html.join("<br>")),
            width: layout_units(width),
            height: lines.len() as f64 * size * 1.5,
            runs: lines.into_iter().map(|l| l.1).collect(),
            size,
            wrapped: false,
        }
    }

    /// Lays the label out in a `max-width` box: when it does not fit, the
    /// box gets that width and the text breaks after spaces and hyphens.
    fn fit(&mut self, max: f64) {
        if self.width <= max {
            return;
        }
        self.wrapped = true;
        let mut widest = max;
        let mut rows = 0;
        for line in &self.runs {
            // Unbreakable chunks: (width without trailing space, with it).
            let mut chunks: Vec<(f64, f64)> = Vec::new();
            let mut current = String::new();
            let mut style = FontStyle::Regular;
            let mut acc = 0.0;
            let flush = |current: &mut String,
                         acc: &mut f64,
                         style: FontStyle,
                         chunks: &mut Vec<(f64, f64)>,
                         end: bool| {
                let full = *acc + arial_width(current, self.size, style);
                let trimmed = *acc + arial_width(current.trim_end(), self.size, style);
                if end {
                    chunks.push((trimmed, full));
                    *acc = 0.0;
                } else {
                    *acc = full;
                }
                current.clear();
            };
            for (t, st) in line {
                if !current.is_empty() {
                    flush(&mut current, &mut acc, style, &mut chunks, false);
                }
                style = *st;
                let mut chars = t.chars().peekable();
                while let Some(c) = chars.next() {
                    current.push(c);
                    let next = chars.peek().copied();
                    let breaks = (c == ' ' && next != Some(' '))
                        || (c == '-' && next.is_some_and(char::is_alphanumeric));
                    if breaks {
                        flush(&mut current, &mut acc, style, &mut chunks, true);
                    }
                }
            }
            if !current.is_empty() || acc > 0.0 {
                flush(&mut current, &mut acc, style, &mut chunks, true);
            }
            let mut used = 0.0;
            let mut line_rows = 1;
            for (k, (trimmed, full)) in chunks.iter().enumerate() {
                widest = widest.max(layout_units(*trimmed));
                if k > 0 && used + trimmed > max + 1e-9 {
                    line_rows += 1;
                    used = 0.0;
                }
                used += full;
            }
            rows += line_rows;
        }
        self.width = widest;
        self.height = rows as f64 * self.size * 1.5;
    }

    fn html(&self) -> String {
        self.html.clone()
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

struct EntityBox {
    source_index: usize,
    name: Label,
    name_text: String,
    columns: [f64; 4],
    rows: Vec<([Label; 4], f64)>,
    raw_rows: Vec<[String; 4]>,
    header_height: f64,
    label_padding: f64,
    text_padding: f64,
    min_width_applied: bool,
    width: f64,
    height: f64,
}

impl EntityBox {
    fn new(
        chart: &Er,
        i: usize,
        font_size: f64,
        pad: f64,
        text_pad: f64,
        min_width: f64,
        min_height: f64,
    ) -> Self {
        let entity = &chart.entities[i];
        let styles = ordered_styles(&entity.classes, &entity.styles, &chart.class_defs);
        let size = styles
            .iter()
            .find(|(k, _)| k == "font-size")
            .and_then(|(_, s)| s.trim_end_matches("px").parse::<f64>().ok())
            .filter(|size| size.is_finite() && *size >= 0.0)
            .unwrap_or(font_size);
        let bold = styles
            .iter()
            .any(|(k, v)| k == "font-weight" && (v == "bold" || v == "700"));
        let name_text = entity
            .alias
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&entity.name)
            .to_string();
        let mut name = Label::new(&name_text, size);
        if bold {
            for run in name.runs.iter_mut().flatten() {
                run.1 = FontStyle::Bold;
            }
            name.width = name
                .runs
                .iter()
                .map(|l| layout_units(l.iter().map(|(t, st)| arial_width(t, size, *st)).sum()))
                .fold(0.0, f64::max);
        }
        let mut columns = [pad; 4];
        let mut have = [true, true, false, false];
        let mut rows = Vec::new();
        let mut raw_rows = Vec::new();
        for attr in &entity.attributes {
            have[2] |= !attr.keys.is_empty();
            have[3] |= attr.comment.as_ref().is_some_and(|s| !s.is_empty());
            let raw = [
                generic(&attr.data_type),
                generic(&attr.name),
                attr.keys.join(","),
                attr.comment.clone().unwrap_or_default(),
            ];
            // Mermaid's generic types (`type~T~`) lose their text on the
            // way through its `&lt;` workaround.
            let mut data_type = Label::new(&raw[0], size);
            if raw[0] != attr.data_type {
                data_type.html.clear();
            }
            let row = [
                data_type,
                Label::new(&raw[1], size),
                Label::new(&raw[2], size),
                Label::new(&raw[3], size),
            ];
            for (i, label) in row.iter().enumerate() {
                columns[i] = columns[i].max(label.width + pad);
            }
            let height = row.iter().map(|label| label.height).fold(0.0, f64::max) + text_pad;
            rows.push((row, height));
            raw_rows.push(raw);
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
        let min_width_applied = rows.is_empty() && name.width + 2.0 * pad < min_width;
        if rows.is_empty() {
            name.fit(if min_width_applied { min_width } else { 120.0 });
        }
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
            name_text,
            columns,
            rows,
            raw_rows,
            header_height,
            label_padding: pad,
            text_padding: text_pad,
            min_width_applied,
            width,
            height,
        }
    }
}

/// Renders an Entity Relationship diagram to SVG.
pub fn render(chart: &Er, options: &RenderOptions) -> String {
    let config = &chart.config;
    let vars = ThemeVars::resolve(config, "er");
    let font_size = parse_px(&vars.get("fontSize")).unwrap_or(16.0);
    let er = |key| config.lookup("er", key);
    let setting = |key, default| positive(er(key), default);
    let neo = config.look.as_deref().unwrap_or("neo") == "neo";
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
        .map(|g| Label::new(&g.title, font_size))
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
                font_size,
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
            Some((r, end(&r.from)?, end(&r.to)?, {
                let mut label = Label::new(&r.label, font_size);
                label.fit(200.0);
                label
            }))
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
    let graph = Graph {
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
    };
    let directions: Vec<_> = chart
        .subgraphs
        .iter()
        .map(|group| group.direction)
        .collect();
    let geometry = super::geometry::layout(&graph, &directions);

    let edge_labels: Vec<_> = edges
        .iter()
        .enumerate()
        .map(|(i, (edge, from, to, label))| {
            if edge.label.trim().is_empty() {
                return None;
            }
            // ELK lays the label out with its width rounded up, centered on
            // the edge; Mermaid then centers the real width on its left side.
            let laid_out = geometry
                .label_rects
                .get(i)
                .copied()
                .flatten()
                .map(|r| Rect {
                    x: r.x - (label.width.ceil() - label.width) / 2.0,
                    ..r
                });
            laid_out.or_else(|| {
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
                let center = if (first.y - last.y).abs() < 1e-6 {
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
    let title = chart.title.as_deref().filter(|s| !s.trim().is_empty());
    let title_x = (x0 + x1) / 2.0;
    let title_margin = setting("titleTopMargin", 25.0);
    if let Some(t) = title {
        let tw = arial_bbox_width(t, font_size);
        x0 = x0.min(title_x - tw / 2.0);
        x1 = x1.max(title_x + tw / 2.0);
        y0 = y0.min(-title_margin - 0.905 * font_size);
        y1 = y1.max(-title_margin + 0.212 * font_size);
    }
    let width = x1 - x0 + 16.0;
    let height = y1 - y0 + 16.0;

    let id = options.id_prefix.as_str();
    let look = config.look.as_deref().unwrap_or("neo");
    let svg_id = format!("#{id}");
    let style_options = StyleOptions {
        theme: &vars,
        look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &er_styles(&style_options),
        &user_styles(config),
    );
    let color_slots = color_slots(&vars);
    let stroke_width = vars.s("strokeWidth");

    let mut body = String::with_capacity(16 * 1024);
    write_markers(&mut body, id, neo, &stroke_width, &vars);

    body.push_str(r#"<g class="root"><g class="clusters">"#);
    for (i, group) in chart.subgraphs.iter().enumerate().rev() {
        let Some(rect) = geometry.cluster_rects[i] else {
            continue;
        };
        let styles = ordered_styles(&group.classes, &group.styles, &chart.class_defs);
        let (label_style, node_style) = split_styles(&styles);
        let title = &titles[i];
        let classes = group.classes.join(" ");
        let _ = write!(
            body,
            r#"<g class="{}" id="{}-{}" data-look="{look}"><rect style="{}" x="{}" y="{}" width="{}" height="{}"></rect><g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center;"><span class="nodeLabel""#,
            esc(&if classes.is_empty() {
                "cluster".to_string()
            } else {
                format!("cluster {classes}")
            }),
            esc(id),
            esc(&group.id),
            esc(&node_style),
            js_num(rect.x),
            js_num(rect.y),
            js_num(rect.w),
            js_num(rect.h),
            js_num(rect.x + (rect.w - title.width) / 2.0),
            js_num(rect.y),
            js_num(title.width),
            js_num(title.height),
            css_num(rect.w)
        );
        if !label_style.is_empty() {
            let _ = write!(body, r#" style="{}""#, esc(&label_style));
        }
        let _ = write!(
            body,
            ">{}</span></div></foreignObject></g></g>",
            title.html()
        );
    }

    body.push_str(r#"</g><g class="edges edgePaths">"#);
    for (i, (edge, _, _, _)) in edges.iter().enumerate() {
        let Some(points) = geometry.polylines[i].as_ref().filter(|p| p.len() >= 2) else {
            continue;
        };
        let edge_id = edge_id(chart, edge, i);
        let d = if config.layout.as_deref() == Some("dagre") {
            elk::basis_path(points)
        } else {
            elk::rounded_path(points)
        };
        let dashed = !edge.identifying;
        let _ = write!(
            body,
            r#"<path d="{d}" id="{}-{}" class="edge-thickness-normal edge-pattern-{} relationshipLine" style="stroke-dasharray: {}; stroke-dashoffset: 0;fill:none;;;fill:none" data-edge="true" data-et="edge" data-id="{}" data-points="{}" data-look="{look}""#,
            esc(id),
            esc(&edge_id),
            if dashed { "dashed" } else { "solid" },
            dash_array(path_length(&d), dashed),
            esc(&edge_id),
            base64(points_json(points).as_bytes())
        );
        for (kind, side, attr) in [
            (edge.from_cardinality, "Start", "start"),
            (edge.to_cardinality, "End", "end"),
        ] {
            if let Some(marker) = marker_name(kind) {
                let _ = write!(
                    body,
                    r#" marker-{attr}="url(#{}_er-{marker}{side})""#,
                    esc(id)
                );
            }
        }
        body.push_str("></path>");
    }

    body.push_str(r#"</g><g class="edgeLabels">"#);
    for (i, ((edge, _, _, label), rect)) in edges.iter().zip(&edge_labels).enumerate() {
        let Some(rect) = rect else {
            continue;
        };
        let edge_id = edge_id(chart, edge, i);
        let c = rect.center();
        let html = label.html();
        let _ = write!(
            body,
            r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="{}" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="{}"><span class="edgeLabel">{}</span></div></foreignObject></g></g>"#,
            js_num(c.x),
            js_num(c.y),
            esc(&edge_id),
            js_num(-label.width / 2.0),
            js_num(-label.height / 2.0),
            js_num(label.width),
            js_num(label.height),
            if label.wrapped {
                "display: table; white-space: break-spaces; line-height: 1.5; max-width: 200px; text-align: center; width: 200px;"
            } else {
                "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"
            },
            if edge.label.trim().is_empty() {
                String::new()
            } else {
                html
            }
        );
    }

    body.push_str(r#"</g><g class="nodes">"#);
    for (i, entity) in boxes.iter().enumerate() {
        let raw = &chart.entities[entity.source_index];
        let rect = Rect {
            w: entity.width,
            h: entity.height,
            ..geometry.node_rects[i]
        };
        let center = rect.center();
        let styles = ordered_styles(&raw.classes, &raw.styles, &chart.class_defs);
        let (label_style, node_style) = split_styles(&styles);
        let _ = write!(
            body,
            r#"<g class="node {}" id="{}-entity-{}-{}""#,
            esc(&raw.classes.join(" ")),
            esc(id),
            esc(&raw.name),
            entity.source_index
        );
        if color_slots > 0 {
            let _ = write!(body, r#" data-color-id="color-{}""#, i % color_slots);
        }
        let _ = write!(
            body,
            r#" data-look="{look}" transform="translate({}, {})">"#,
            js_num(center.x),
            js_num(center.y)
        );
        if entity.rows.is_empty() {
            let _ = write!(
                body,
                r#"<rect class="basic label-container" style="{}" x="{}" y="{}" width="{}" height="{}"></rect><g class="label" style="{}" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">"#,
                esc(&node_style),
                js_num(-rect.w / 2.0),
                js_num(-rect.h / 2.0),
                js_num(rect.w),
                js_num(rect.h),
                esc(&label_style),
                js_num(-entity.name.width / 2.0),
                js_num(-entity.name.height / 2.0),
                js_num(entity.name.width),
                js_num(entity.name.height)
            );
            let max_width = if entity.min_width_applied {
                entity.width
            } else {
                120.0
            };
            write_label_div(
                &mut body,
                &styles,
                &label_style,
                &format!(
                    "{} line-height: 1.5; max-width: {}px; text-align: center;",
                    if entity.name.wrapped {
                        "display: table; white-space: break-spaces;"
                    } else {
                        "display: table-cell; white-space: nowrap;"
                    },
                    js_num(max_width)
                ),
                if entity.name.wrapped {
                    format!(" width: {}px;", js_num(max_width))
                } else {
                    String::new()
                },
                "nodeLabel markdown-node-label",
                &entity.name.html(),
            );
            body.push_str("</foreignObject></g></g>");
            continue;
        }
        write_entity_box(&mut body, entity, &vars, &node_style, &label_style);
        body.push_str("</g>");
    }
    body.push_str("</g></g>");

    let mut dom = doc::root(id);
    dom.attr(Dom::ROOT, "class", "erDiagram");
    doc::configure_size(&mut dom, js_num(height), js_num(width), responsive);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(x0 - 8.0),
            js_num(y0 - 8.0),
            js_num(width),
            js_num(height)
        ),
    );
    dom.append_raw(1, body);
    let mut tail = look_defs(id, &vars);
    if let Some(t) = title {
        let _ = write!(
            tail,
            r#"<text text-anchor="middle" x="{}" y="{}" class="erDiagramTitleText">{}</text>"#,
            js_num(title_x),
            js_num(-title_margin),
            esc_text(t)
        );
    }
    dom.append_raw(Dom::ROOT, tail);
    doc::finish(
        dom,
        id,
        "er",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

/// `insertLookDefs`: the drop shadow filters, and the gradient of themes
/// that use one.
fn look_defs(id: &str, vars: &ThemeVars) -> String {
    let id = esc(id);
    let flood = if vars.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let mut out = String::new();
    for (suffix, size, offset) in [("", "130%", 4), ("-small", "150%", 2)] {
        let _ = write!(
            out,
            r#"<defs><filter id="{id}-drop-shadow{suffix}" height="{size}" width="{size}"><feDropShadow dx="{offset}" dy="{offset}" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"#
        );
    }
    if vars.get("useGradient").truthy() {
        let _ = write!(
            out,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}" stop-opacity="1"></stop><stop offset="100%" stop-color="{}" stop-opacity="1"></stop></linearGradient>"#,
            esc(&vars.s("gradientStart")),
            esc(&vars.s("gradientStop"))
        );
    }
    out
}

fn positive(value: Option<&Value>, default: f64) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .unwrap_or(default)
}

/// The leading number of a CSS length (`"14px"`).
fn parse_px(v: &V) -> Option<f64> {
    match v {
        V::Num(n) => Some(*n),
        V::Str(s) => s.trim().trim_end_matches("px").trim().parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite() && *n > 0.0)
}

/// `getEdgeId(entityA, entityB, { prefix: 'id', counter })`.
fn edge_id(chart: &Er, r: &Relationship, counter: usize) -> String {
    let node_id = |n: &str| {
        if chart.subgraphs.iter().any(|g| g.id == n) {
            return n.to_string();
        }
        match chart.entities.iter().position(|e| e.name == n) {
            Some(k) => format!("entity-{n}-{k}"),
            None => n.to_string(),
        }
    };
    format!("id_{}_{}_{counter}", node_id(&r.from), node_id(&r.to))
}

/// Escapes an attribute value the way `XMLSerializer` does.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_attr(s, &mut out);
    out
}

fn esc_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    escape_text(s, &mut out);
    out
}

/// A number as CSSOM serializes a length: at most six significant digits.
fn css_num(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return "0".into();
    }
    let digits = 6 - 1 - v.abs().log10().floor() as i32;
    let s = if digits > 0 {
        format!("{:.*}", digits as usize, v)
    } else {
        format!("{}", v.round())
    };
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// `getTotalLength()` of a path made of `M`, `L` and `Q` commands, as
/// Chromium measures it: in single precision, quadratics turned into
/// cubics, and cubics split in halves until their control polygon is as
/// long as their chord (Blink's `PathTraversalState`).
fn path_length(d: &str) -> f64 {
    type P = (f32, f32);
    fn dist(a: P, b: P) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        f64::from(dx).hypot(f64::from(dy)) as f32
    }
    fn mid(a: P, b: P) -> P {
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    }
    fn cubic(c: [P; 4]) -> f32 {
        let dot = |p: P| f64::from(p.0 * p.0 + p.1 * p.1);
        let scale = (dot(c[0]) + dot(c[1]) + dot(c[2]) + dot(c[3])) / 16.0;
        if scale < 1e-16 {
            return 0.0;
        }
        let mut stack = vec![(c, 0u16)];
        let mut total = 0f32;
        while let Some(&(cur, depth)) = stack.last() {
            let length = dist(cur[0], cur[1]) + dist(cur[1], cur[2]) + dist(cur[2], cur[3]);
            let gap = f64::from(length) - f64::from(dist(cur[0], cur[3]));
            stack.pop();
            if gap * gap / scale > 1e-16 && depth < 20 {
                let [s, c1, c2, e] = cur;
                let l1 = mid(s, c1);
                let r2 = mid(c2, e);
                let m = mid(c1, c2);
                let l2 = mid(l1, m);
                let r1 = mid(m, r2);
                let lm = mid(l2, r1);
                stack.push(([lm, r1, r2, e], depth + 1));
                stack.push(([s, l1, l2, lm], depth + 1));
            } else {
                total += length;
            }
        }
        total
    }
    let blend = |a: P, c: P| -> P {
        let k = 1.0f32 / 3.0;
        ((a.0 + 2.0 * c.0) * k, (a.1 + 2.0 * c.1) * k)
    };
    let mut nums = Vec::new();
    let mut cmds = Vec::new();
    let mut token = String::new();
    let flush = |token: &mut String, nums: &mut Vec<f32>| {
        if !token.is_empty() {
            nums.push(blink_number(token));
            token.clear();
        }
    };
    for c in d.chars() {
        match c {
            'M' | 'L' | 'Q' => {
                flush(&mut token, &mut nums);
                cmds.push((c, nums.len()));
            }
            ',' | ' ' => flush(&mut token, &mut nums),
            _ => token.push(c),
        }
    }
    flush(&mut token, &mut nums);
    let mut total = 0f32;
    let mut cur = (0f32, 0f32);
    for (c, at) in cmds {
        let pt = |k: usize| -> P {
            (
                nums.get(at + 2 * k).copied().unwrap_or(0.0),
                nums.get(at + 2 * k + 1).copied().unwrap_or(0.0),
            )
        };
        match c {
            'M' => cur = pt(0),
            'L' => {
                let next = pt(0);
                total += dist(cur, next);
                cur = next;
            }
            _ => {
                let (ctrl, next) = (pt(0), pt(1));
                total += cubic([cur, blend(cur, ctrl), blend(next, ctrl), next]);
                cur = next;
            }
        }
    }
    f64::from(total)
}

/// A path number as Blink's SVG parser reads it: digits accumulated in
/// single precision, the fraction with a running power of 0.1.
fn blink_number(token: &str) -> f32 {
    let (sign, rest) = match token.strip_prefix('-') {
        Some(r) => (-1.0f32, r),
        None => (1.0, token.strip_prefix('+').unwrap_or(token)),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(i) => (&rest[..i], rest[i + 1..].parse::<i32>().unwrap_or(0)),
        None => (rest, 0),
    };
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut integer = 0f32;
    let mut multiplier = 1f32;
    for b in int_part.bytes().rev() {
        integer += multiplier * f32::from(b - b'0');
        multiplier *= 10.0;
    }
    let mut decimal = 0f32;
    let mut frac = 1f32;
    for b in frac_part.bytes() {
        frac *= 0.1;
        decimal += f32::from(b - b'0') * frac;
    }
    let mut number = integer + decimal;
    if exponent != 0 {
        number *= 10f64.powi(exponent) as f32;
    }
    number * sign
}

fn dash_array(len: f64, dashed: bool) -> String {
    if dashed {
        let pairs = (len / 4.0).floor().max(0.0) as usize;
        format!("0 0 {} 0", vec!["2 2"; pairs].join(" "))
    } else {
        format!("0 0 {} 0", js_num(len))
    }
}

/// The node's `classDef` and `style` declarations, in Mermaid's
/// `compileStyles` order: a later value replaces an earlier one in place.
fn ordered_styles(
    classes: &[String],
    own: &[String],
    defs: &BTreeMap<String, Vec<String>>,
) -> Vec<(String, String)> {
    let mut compiled: Vec<String> = Vec::new();
    for class in classes {
        if let Some(styles) = defs.get(class) {
            let text: Vec<_> = styles.iter().filter(|s| s.contains("color")).collect();
            compiled.extend(styles.iter().map(|s| s.trim().to_string()));
            compiled.extend(
                text.iter()
                    .map(|s| s.replacen("fill", "bgFill", 1).trim().to_string()),
            );
        }
    }
    compiled.extend(own.iter().cloned());
    let mut out: Vec<(String, String)> = Vec::new();
    for s in compiled {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or_default().trim().to_string();
        let value = parts.next().unwrap_or_default().trim().to_string();
        if safe_css_value(&value).is_none() {
            continue;
        }
        match out.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => out.push((key, value)),
        }
    }
    out
}

fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// `styles2String`: (label styles, node styles).
fn split_styles(styles: &[(String, String)]) -> (String, String) {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for (k, v) in styles {
        let item = format!("{k}:{v} !important");
        if is_label_style(k) {
            label.push(item);
        } else {
            node.push(item);
        }
    }
    (label.join(";"), node.join(";"))
}

/// The label's `<div>`: with label styles, they come first, as the browser
/// serializes them, and the span repeats them.
fn write_label_div(
    out: &mut String,
    styles: &[(String, String)],
    label_style: &str,
    layout: &str,
    extra: String,
    span_class: &str,
    html: &str,
) {
    if label_style.is_empty() {
        let _ = write!(
            out,
            r#"<div xmlns="http://www.w3.org/1999/xhtml" style="{layout}{extra}"><span class="{span_class}">{html}</span></div>"#
        );
        return;
    }
    let mut css = String::new();
    for (k, v) in styles.iter().filter(|(k, _)| is_label_style(k)) {
        let v = if v.starts_with('#') {
            normalize_color(v).unwrap_or_else(|| v.clone())
        } else {
            v.clone()
        };
        let _ = write!(css, "{k}: {v} !important; ");
    }
    let _ = write!(
        out,
        r#"<div style="{}{layout}{extra}" xmlns="http://www.w3.org/1999/xhtml"><span style="{}" class="{span_class}">{html}</span></div>"#,
        esc(&css),
        esc(label_style)
    );
}

/// An entity with attributes: Mermaid's `erBox`, its outlines drawn the way
/// rough.js draws them with no roughness (the control points, random in
/// Mermaid, are fixed here).
fn write_entity_box(
    out: &mut String,
    entity: &EntityBox,
    vars: &ThemeVars,
    node_style: &str,
    label_style: &str,
) {
    let (w, h) = (entity.width, entity.height);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let main_bkg = vars.s("mainBkg");
    let border = vars.s("nodeBorder");
    let path_style = |out: &mut String| {
        if !node_style.is_empty() {
            let _ = write!(out, r#" style="{}""#, esc(node_style));
        }
    };
    let rect = |out: &mut String, x: f64, y: f64, w: f64, h: f64, fill: Option<String>| {
        if let Some(fill) = fill {
            let _ = write!(
                out,
                r#"<path d="M{} {} L{} {} L{} {} L{} {}" stroke="none" stroke-width="0" fill="{}""#,
                js_num(x),
                js_num(y),
                js_num(x + w),
                js_num(y),
                js_num(x + w),
                js_num(y + h),
                js_num(x),
                js_num(y + h),
                esc(&fill)
            );
            path_style(out);
            out.push_str("></path>");
        }
        out.push_str(r#"<path d=""#);
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        for k in 0..4 {
            if k > 0 {
                out.push(' ');
            }
            rough_line(out, corners[k], corners[(k + 1) % 4]);
        }
        let _ = write!(
            out,
            r#"" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0""#,
            esc(&border)
        );
        path_style(out);
        out.push_str("></path>");
    };
    let _ = write!(out, r#"<g class="outer-path" style="{}">"#, esc(node_style));
    rect(out, x, y, w, h, Some(main_bkg.clone()));
    out.push_str("</g>");
    let row_fill = |name: &str| {
        let v = vars.get(name);
        (!v.is_nullish()).then(|| v.to_js_string())
    };
    let mut offset = 0.0;
    for (j, (_, row_h)) in entity.rows.iter().enumerate() {
        let even = (j + 1) % 2 == 0 && offset != 0.0;
        let _ = write!(
            out,
            r#"<g style="{}" class="row-rect-{}">"#,
            esc(node_style),
            if even { "even" } else { "odd" }
        );
        rect(
            out,
            x,
            entity.header_height + y + offset,
            w,
            *row_h,
            row_fill(if even { "rowEven" } else { "rowOdd" }),
        );
        out.push_str("</g>");
        offset += row_h;
    }
    let text = |out: &mut String, class: &str, tx: f64, ty: f64, label: &Label, raw: &str| {
        let _ = write!(
            out,
            r#"<g class="label {class}" transform="translate({}, {})" style="{}"><foreignObject width="{}" height="{}">"#,
            js_num(tx),
            js_num(ty),
            esc(label_style),
            js_num(label.width),
            js_num(label.height)
        );
        let max = (arial_width(raw, 16.0, FontStyle::Regular)).round() + 100.0;
        let _ = write!(
            out,
            r#"<div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: start;"><span class="nodeLabel">{}</span></div></foreignObject></g>"#,
            js_num(max),
            label.html()
        );
    };
    text(
        out,
        "name",
        -entity.name.width / 2.0,
        y + entity.text_padding / 2.0,
        &entity.name,
        &entity.name_text,
    );
    let [tw, nw, kw, _] = entity.columns;
    let mut offset = 0.0;
    for (j, (row, row_h)) in entity.rows.iter().enumerate() {
        let ty = offset + y + entity.header_height + entity.text_padding / 2.0;
        let shifts = [0.0, tw, tw + nw, tw + nw + kw];
        for (k, class) in [
            "attribute-type",
            "attribute-name",
            "attribute-keys",
            "attribute-comment",
        ]
        .iter()
        .enumerate()
        {
            text(
                out,
                class,
                x + entity.label_padding / 2.0 + shifts[k],
                ty,
                &row[k],
                &entity.raw_rows[j][k],
            );
        }
        offset += row_h;
    }
    let divider = |out: &mut String, x1: f64, y1: f64, x2: f64, y2: f64| {
        const T: f64 = 0.0001;
        let pts = if x1 == x2 {
            [
                (x1 - T / 2.0, y1),
                (x1 + T / 2.0, y1),
                (x2 + T / 2.0, y2),
                (x2 - T / 2.0, y2),
            ]
        } else {
            [
                (x1, y1 - T / 2.0),
                (x1, y1 + T / 2.0),
                (x2, y2 + T / 2.0),
                (x2, y2 - T / 2.0),
            ]
        };
        let _ = write!(
            out,
            r#"<g class="divider"><path d="M{} {} L{} {} L{} {} L{} {}" stroke="none" stroke-width="0" fill="{}" fill-rule="evenodd""#,
            js_num(pts[0].0),
            js_num(pts[0].1),
            js_num(pts[1].0),
            js_num(pts[1].1),
            js_num(pts[2].0),
            js_num(pts[2].1),
            js_num(pts[3].0),
            js_num(pts[3].1),
            esc(&main_bkg)
        );
        path_style(out);
        out.push_str(r#"></path><path d=""#);
        for k in 0..4 {
            if k > 0 {
                out.push(' ');
            }
            rough_line(out, pts[k], pts[(k + 1) % 4]);
        }
        let _ = write!(
            out,
            r#"" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0""#,
            esc(&border)
        );
        path_style(out);
        out.push_str("></path></g>");
    };
    let top = entity.header_height + y;
    divider(out, x, top, w + x, top);
    divider(out, tw + x, top, tw + x, h + y);
    if kw > 0.0 {
        divider(out, tw + nw + x, top, tw + nw + x, h + y);
    }
    if entity.columns[3] > 0.0 {
        divider(out, tw + nw + kw + x, top, tw + nw + kw + x, h + y);
    }
    divider(out, x, top, w + x, top);
}

/// A straight line as rough.js draws it with no roughness: two cubic
/// strokes with control points along the line.
fn rough_line(out: &mut String, a: (f64, f64), b: (f64, f64)) {
    for (k, t) in [0.25, 0.32].into_iter().enumerate() {
        if k > 0 {
            out.push(' ');
        }
        let _ = write!(
            out,
            "M{} {} C{} {}, {} {}, {} {}",
            js_num(a.0),
            js_num(a.1),
            js_num(a.0 + (b.0 - a.0) * t),
            js_num(a.1 + (b.1 - a.1) * t),
            js_num(a.0 + (b.0 - a.0) * 2.0 * t),
            js_num(a.1 + (b.1 - a.1) * 2.0 * t),
            js_num(b.0),
            js_num(b.1)
        );
    }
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

/// Number of `data-color-id` slots: the length of `borderColorArray` in the
/// color themes, else none.
fn color_slots(vars: &ThemeVars) -> usize {
    if !matches!(vars.name.as_str(), "redux-color" | "redux-dark-color") {
        return 0;
    }
    match vars.get("borderColorArray") {
        V::Arr(a) => a.len(),
        _ => 0,
    }
}

/// Mermaid's ER `getStyles`.
const STYLES: &str = r#"
    ${genColor(options)}
  .entityBox {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
  }

  .relationshipLabelBox {
    fill: ${options.tertiaryColor};
    opacity: 0.7;
    background-color: ${options.tertiaryColor};
      rect {
        opacity: 0.5;
      }
  }

  .labelBkg {
    background-color: ${COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : fade(options.tertiaryColor, 0.5)};
  }

  .edgeLabel {
    background-color: ${COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : options.edgeLabelBackground};
  }
  .edgeLabel .label rect {
    fill: ${COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : options.edgeLabelBackground};
  }
  .edgeLabel .label text {
    fill: ${options.textColor};
  }

  .edgeLabel .label {
    fill: ${options.nodeBorder};
    font-size: 14px;
  }

  .label {
    font-family: ${options.fontFamily};
    color: ${options.nodeTextColor || options.textColor};
  }

  .edge-pattern-dashed {
    stroke-dasharray: 8,8;
  }

  .node rect,
  .node circle,
  .node ellipse,
  .node polygon
  {
    fill: ${options.mainBkg};
    stroke: ${options.nodeBorder};
    stroke-width: ${look === 'neo' ? strokeWidth : '1px'};
  }

  .relationshipLine {
    stroke: ${options.lineColor};
    stroke-width: ${look === 'neo' ? strokeWidth : '1px'};
    fill: none;
  }

  .marker {
    fill: none !important;
    stroke: ${options.lineColor} !important;
    stroke-width: 1;
  }
  [data-look=neo].labelBkg {
    background-color: ${fade(options.tertiaryColor, 0.5)};
  }

  .cluster rect {
    fill: ${options.clusterBkg ?? options.mainBkg};
    stroke: ${options.clusterBorder ?? options.nodeBorder};
    stroke-width: 1px;
  }

  .cluster text {
    fill: ${options.titleColor ?? options.textColor};
  }

  .cluster-label text {
    fill: ${options.titleColor ?? options.textColor};
  }
"#;

fn er_styles(o: &StyleOptions) -> String {
    let t = o.theme;
    let fade = |name: &str| {
        let c = t.s(name);
        color::rgba(
            color::channel(&c, 'r'),
            color::channel(&c, 'g'),
            color::channel(&c, 'b'),
            0.5,
        )
    };
    let or = |a: &str, b: &str, nullish: bool| {
        let v = t.get(a);
        if (nullish && !v.is_nullish()) || (!nullish && v.truthy()) {
            v.to_js_string()
        } else {
            t.s(b)
        }
    };
    let color_theme = matches!(t.name.as_str(), "redux-color" | "redux-dark-color");
    let label_bg = t.get("erEdgeLabelBackground");
    let er_bg = color_theme && label_bg.truthy();
    fill(STYLES, o, &mut |expr| {
        match expr {
        "genColor(options)" => gen_color(o),
        "COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : fade(options.tertiaryColor, 0.5)" => {
            if er_bg {
                label_bg.to_js_string()
            } else {
                fade("tertiaryColor")
            }
        }
        "COLOR_THEMES.has(theme) && erEdgeLabelBackground ? erEdgeLabelBackground : options.edgeLabelBackground" => {
            if er_bg {
                label_bg.to_js_string()
            } else {
                t.s("edgeLabelBackground")
            }
        }
        "options.nodeTextColor || options.textColor" => or("nodeTextColor", "textColor", false),
        "look === 'neo' ? strokeWidth : '1px'" => {
            if o.look == "neo" {
                t.s("strokeWidth")
            } else {
                "1px".into()
            }
        }
        "fade(options.tertiaryColor, 0.5)" => fade("tertiaryColor"),
        "options.clusterBkg ?? options.mainBkg" => or("clusterBkg", "mainBkg", true),
        "options.clusterBorder ?? options.nodeBorder" => or("clusterBorder", "nodeBorder", true),
        "options.titleColor ?? options.textColor" => or("titleColor", "textColor", true),
        e => panic!("unhandled er style expression {e}"),
    }
    })
}

/// `genColor`: one rule pair per palette slot in the color themes.
fn gen_color(o: &StyleOptions) -> String {
    let t = o.theme;
    let slots = color_slots(t);
    let look = if !o.look.is_empty()
        && o.look
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        o.look
    } else {
        "classic"
    };
    let bkg = match t.get("bkgColorArray") {
        V::Arr(a) => a.to_vec(),
        _ => Vec::new(),
    };
    let border = t.get("borderColorArray");
    let mut out = String::new();
    for i in 0..slots {
        let fill = if bkg.is_empty() {
            String::new()
        } else {
            format!("fill: {};", bkg[i % bkg.len()].to_js_string())
        };
        let b = border.get(&i.to_string()).to_js_string();
        let _ = write!(
            out,
            "\n\n    [data-look=\"{look}\"][data-color-id=\"color-{i}\"].node path {{\n    stroke: {b};\n    {fill}\n    }}\n\n    [data-look=\"{look}\"][data-color-id=\"color-{i}\"].node  rect {{\n    stroke: {b};\n    {fill}\n     }}\n    "
        );
    }
    out
}

/// The ER markers, in `insertMarkers` order: neo ones with the theme's
/// stroke width and `mainBkg` circles, classic ones without.
fn write_markers(out: &mut String, id: &str, neo: bool, stroke: &str, vars: &ThemeVars) {
    let id = esc(id);
    let bkg = vars.get("mainBkg");
    let bkg = if bkg.is_nullish() {
        "white".to_string()
    } else {
        esc(&bkg.to_js_string())
    };
    let sw = esc(stroke);
    let m = |out: &mut String,
             kind: &str,
             side: &str,
             x: u32,
             y: u32,
             w: u32,
             h: u32,
             units_first: bool| {
        let _ = write!(
            out,
            r#"<defs><marker id="{id}_er-{kind}{side}" class="marker {kind} er" refX="{x}" refY="{y}" markerWidth="{w}" markerHeight="{h}""#
        );
        if neo {
            if units_first {
                out.push_str(r#" markerUnits="userSpaceOnUse" orient="auto">"#);
            } else {
                out.push_str(r#" orient="auto" markerUnits="userSpaceOnUse">"#);
            }
        } else {
            out.push_str(r#" orient="auto">"#);
        }
    };
    let path = |out: &mut String, d: &str| {
        if neo {
            let _ = write!(out, r#"<path d="{d}" stroke-width="{sw}"></path>"#);
        } else {
            let _ = write!(out, r#"<path d="{d}"></path>"#);
        }
    };
    let close = "</marker></defs>";
    // onlyOne
    m(out, "onlyOne", "Start", 0, 9, 18, 18, false);
    path(out, "M9,0 L9,18 M15,0 L15,18");
    out.push_str(close);
    m(out, "onlyOne", "End", 18, 9, 18, 18, false);
    path(out, "M3,0 L3,18 M9,0 L9,18");
    out.push_str(close);
    // zeroOrOne
    for (side, x, cx, d, units_first) in [
        ("Start", 0, 21, "M9,0 L9,18", false),
        ("End", 30, 9, "M21,0 L21,18", true),
    ] {
        m(out, "zeroOrOne", side, x, 9, 30, 18, units_first);
        if neo {
            let _ = write!(
                out,
                r#"<circle fill="{bkg}" cx="{cx}" cy="9" stroke-width="{sw}" r="6"></circle>"#
            );
        } else {
            let _ = write!(
                out,
                r#"<circle fill="white" cx="{cx}" cy="9" r="6"></circle>"#
            );
        }
        path(out, d);
        out.push_str(close);
    }
    // oneOrMore
    m(out, "oneOrMore", "Start", 18, 18, 45, 36, false);
    path(out, "M0,18 Q 18,0 36,18 Q 18,36 0,18 M42,9 L42,27");
    out.push_str(close);
    m(out, "oneOrMore", "End", 27, 18, 45, 36, true);
    path(out, "M3,9 L3,27 M9,18 Q27,0 45,18 Q27,36 9,18");
    out.push_str(close);
    // zeroOrMore
    for (side, x, cx, ncx, d, units_first) in [
        (
            "Start",
            18,
            "45.5",
            "48",
            "M0,18 Q18,0 36,18 Q18,36 0,18",
            true,
        ),
        (
            "End",
            39,
            "11",
            "9",
            "M21,18 Q39,0 57,18 Q39,36 21,18",
            false,
        ),
    ] {
        m(out, "zeroOrMore", side, x, 18, 57, 36, units_first);
        if neo {
            let _ = write!(
                out,
                r#"<circle fill="{bkg}" cx="{cx}" cy="18" r="6" stroke-width="{sw}"></circle>"#
            );
        } else {
            let _ = write!(
                out,
                r#"<circle fill="white" cx="{ncx}" cy="18" r="6"></circle>"#
            );
        }
        path(out, d);
        out.push_str(close);
    }
}
