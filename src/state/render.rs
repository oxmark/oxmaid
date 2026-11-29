use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use super::geometry::{self, LayoutSettings, NodeText, Text};
use super::{theme, Node, NoteSide, State, StateKind};
use crate::config::Value;
use crate::dom::escape_text;

use crate::elk::{self, Rect};
use crate::flowchart::format_url;
use crate::layout::Point;
use crate::source::decode_entity_markers;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, split_breaks, trebuchet_width, FontStyle};
use crate::RenderOptions;

const FONT_SIZE: f64 = 14.0;
const LINE_HEIGHT: f64 = 21.0;

/// Renders a native state diagram as a standalone SVG.
pub fn render(chart: &State, options: &RenderOptions) -> String {
    let get = |key| chart.config.lookup("state", key);
    let number = |key, default| {
        get(key)
            .and_then(Value::as_f64)
            .filter(|n| (0.0..=10_000.0).contains(n))
            .unwrap_or(default)
    };
    let look = match chart.config.look.as_deref() {
        Some("classic") => "classic",
        _ => "neo",
    };
    let theme = Theme::new(chart);
    let wrapping_width = number("wrappingWidth", 120.0).max(1.0);
    let min_width = number("minNodeWidth", 120.0);
    let pad = number("padding", 8.0);
    let padding = pad.max(1.0);
    let text_width = |line: &str| match theme.font.starts_with("\"trebuchet ms\"") {
        true => trebuchet_width(line, FONT_SIZE),
        false => arial_width(line, FONT_SIZE, FontStyle::Regular),
    };
    let text: Vec<_> = chart
        .nodes
        .iter()
        .map(|node| NodeText {
            title: text_box(
                node.label(),
                if node.descriptions.len() > 1 || node.kind == StateKind::Composite {
                    400.0
                } else {
                    wrapping_width
                },
                text_width,
            ),
            description: text_box(
                &node.descriptions.get(1..).unwrap_or_default().join("\n"),
                400.0,
                text_width,
            ),
            notes: node
                .notes
                .iter()
                .map(|n| text_box(&n.text, 140.0, text_width))
                .collect(),
        })
        .collect();
    let labels: Vec<_> = chart
        .transitions
        .iter()
        .map(|t| text_box(&t.label, 200.0, text_width))
        .collect();
    let drawing = geometry::draw(
        chart,
        &text,
        &labels,
        LayoutSettings {
            node_spacing: number("nodeSpacing", 50.0),
            rank_spacing: number("rankSpacing", if look == "neo" { 40.0 } else { 50.0 }),
            note_gap: number("noteMargin", 10.0) + 64.0,
            note_width: wrapping_width,
            padding,
            min_width,
        },
    );
    let title = chart.title.as_deref().filter(|s| !s.is_empty());
    let title_margin = title.map_or(0.0, |_| number("titleTopMargin", 25.0) + 16.0);
    let title_width = title.map_or(0.0, |s| text_width(s) * 18.0 / FONT_SIZE);
    let width = (drawing.width + 16.0).max(title_width + 16.0);
    let height = drawing.height + title_margin + 16.0;
    let viewport = if get("useMaxWidth").and_then(Value::as_bool) == Some(false) {
        format!(r#"width="{}" height="{}""#, num(width), num(height))
    } else {
        format!(r#"width="100%" style="max-width: {}px;""#, num(width))
    };
    let id = esc(&options.id_prefix);
    let marker = format!("{id}_stateDiagram-barbEnd");
    let acc_title = chart.acc_title.as_deref().filter(|s| !s.is_empty());
    let acc_descr = chart.acc_descr.as_deref().filter(|s| !s.is_empty());
    let mut out = format!(
        r#"<svg id="{id}" {viewport} xmlns="http://www.w3.org/2000/svg" class="statediagram" viewBox="0 0 {} {}" role="graphics-document document" aria-roledescription="stateDiagram" font-family="{}""#,
        num(width),
        num(height),
        esc(theme.font)
    );
    if acc_descr.is_some() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    if acc_title.is_some() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    out.push('>');
    if let Some(title) = acc_title {
        let _ = write!(out, r#"<title id="chart-title-{id}">"#);
        svg_text(&mut out, title);
        out.push_str("</title>");
    }
    if let Some(descr) = acc_descr {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">"#);
        svg_text(&mut out, descr);
        out.push_str("</desc>");
    }
    let line = theme.get("transitionColor");
    let _ = write!(
        out,
        r#"<defs><marker id="{marker}" refX="19" refY="7" markerWidth="20" markerHeight="14" markerUnits="userSpaceOnUse" orient="auto"><path fill="{line}" d="M 19,7 L11,14 L13,7 L11,0 Z"></path></marker></defs>"#
    );
    if let Some(title) = title {
        let _ = write!(
            out,
            r#"<text class="statediagramTitleText" x="{}" y="{}" font-size="18" text-anchor="middle" fill="{}">"#,
            num(width / 2.0),
            num(title_margin - 16.0),
            theme.get("textColor")
        );
        svg_text(&mut out, title);
        out.push_str("</text>");
    }
    let _ = write!(
        out,
        r#"<g class="root" transform="translate({}, {})"><g class="clusters">"#,
        num((width - drawing.width) / 2.0),
        num(title_margin + 8.0)
    );
    let class_defs: HashMap<_, _> = chart
        .class_defs
        .iter()
        .map(|c| (c.name.as_str(), c.styles.as_slice()))
        .collect();
    let styles: Vec<_> = chart
        .nodes
        .iter()
        .map(|n| Styles::new(n, &class_defs))
        .collect();
    let mut slots = vec![None; chart.nodes.len()];
    let mut next = 0;
    // Nodes are in preorder except when a composite is first used in a transition.
    // Visit parents before children even if the public state model was edited.
    let order = paint_order(chart);
    for &idx in &order {
        let node = &chart.nodes[idx];
        if !matches!(node.kind, StateKind::Composite | StateKind::Concurrent) {
            continue;
        }
        let Some(rect) = drawing.nodes[idx].body else {
            continue;
        };
        let style = &styles[idx];
        let inherited = node.parent.filter(|&i| i < chart.nodes.len());
        let slot = if node.kind == StateKind::Concurrent && inherited.is_some() {
            inherited.and_then(|i| slots[i])
        } else {
            let slot = next;
            next += 1;
            (!style.user_styled).then_some(slot)
        };
        slots[idx] = slot;
        let alternate = scope_depth(chart, idx) % 2 == 1;
        let alt_class = if alternate {
            " statediagram-cluster-alt"
        } else {
            ""
        };
        let shape_class = format!("statediagram-state statediagram-cluster{alt_class}");
        open_group(&mut out, &id, node, idx, &shape_class, look, None);
        let palette = slot
            .filter(|_| !style.user_styled)
            .and_then(|s| theme.slot(s));
        if let Some((index, _, _)) = palette {
            let _ = write!(out, r#" data-color-id="color-{index}""#);
        }
        let _ = write!(out, r#" data-id="{}">"#, esc(&node.id));
        let border = palette.map_or_else(|| theme.get("stateBorder"), |(_, border, _)| border);
        if node.kind == StateKind::Concurrent {
            let fill = palette
                .and_then(|(_, _, fill)| fill)
                .unwrap_or_else(|| theme.get("altBackground"));
            rect_svg(&mut out, rect, "divider", 0.0, fill, border, style);
        } else {
            let fill = palette
                .and_then(|(_, _, fill)| fill)
                .unwrap_or_else(|| theme.get("compositeTitleBackground"));
            let title_box = &text[idx].title;
            let title_height = title_box.height + 6.0;
            rect_svg(
                &mut out,
                rect,
                "outer",
                if look == "neo" { 12.0 } else { 5.0 },
                fill,
                border,
                style,
            );
            let body = Rect {
                x: rect.x,
                y: rect.y + title_height,
                w: rect.w,
                h: (rect.h - title_height - 4.0).max(0.0),
            };
            let body_bg = if alternate {
                "altBackground"
            } else {
                "compositeBackground"
            };
            rect_svg(
                &mut out,
                body,
                "inner",
                0.0,
                theme.get(body_bg),
                border,
                &Styles::default(),
            );
            out.push_str(r#"<g class="cluster-label">"#);
            draw_text(
                &mut out,
                title_box,
                Point {
                    x: rect.center().x,
                    y: rect.y + title_height / 2.0,
                },
                theme.get("stateLabelColor"),
                style,
            );
            out.push_str("</g>");
        }
        out.push_str("</g>");
    }
    out.push_str(r#"</g><g class="edges edgePaths">"#);
    for (i, points) in drawing.lines.iter().enumerate() {
        let Some(points) = points else {
            continue;
        };
        let mut points = points.clone();
        let last = points.len().saturating_sub(1);
        if last > 0 {
            points[last] = elk::pull(points[last], points[last - 1], 4.0);
        }
        let line_path = elk::rounded_path(&points);
        let _ = write!(
            out,
            r#"<path d="{line_path}" id="{id}-edge{i}" class="edge-thickness-normal edge-pattern-solid transition" data-edge="true" data-id="edge{i}" data-look="{look}" stroke="{line}" stroke-width="1.5" fill="none" marker-end="url(#{marker})"></path>"#
        );
    }
    for (i, node) in chart.nodes.iter().enumerate() {
        let placement = &drawing.nodes[i];
        let Some(body) = placement.body else {
            continue;
        };
        for (j, (note, rect)) in node.notes.iter().zip(&placement.notes).enumerate() {
            let y = body.center().y;
            let (x1, x2) = if note.side == NoteSide::Left {
                (rect.x + rect.w, body.x)
            } else {
                (body.x + body.w, rect.x)
            };
            let _ = write!(
                out,
                r#"<path id="{id}-note-edge-{i}-{j}" d="M{},{}L{},{}" class="edge-pattern-dashed transition note-edge" stroke="{line}" stroke-dasharray="5" fill="none"></path>"#,
                num(x1),
                num(y),
                num(x2),
                num(y)
            );
        }
    }
    out.push_str(r#"</g><g class="edgeLabels">"#);
    for (i, label) in labels.iter().enumerate() {
        let Some(rect) = drawing.labels[i] else {
            continue;
        };
        let _ = write!(out, r#"<g class="edgeLabel" data-id="edge{i}">"#);
        rect_svg(
            &mut out,
            rect,
            "labelBkg",
            0.0,
            theme.get("edgeLabelBackground"),
            "none",
            &Styles::default(),
        );
        draw_text(
            &mut out,
            label,
            rect.center(),
            theme.get("transitionLabelColor"),
            &Styles::default(),
        );
        out.push_str("</g>");
    }
    out.push_str(r#"</g><g class="nodes">"#);
    for (idx, node) in chart.nodes.iter().enumerate() {
        let placement = &drawing.nodes[idx];
        let Some(rect) = placement.body else {
            continue;
        };
        if !matches!(node.kind, StateKind::Composite | StateKind::Concurrent) {
            let link = node.link.as_deref().and_then(format_url);
            if let Some(url) = &link {
                let _ = write!(
                    out,
                    r#"<a href="{}" target="_blank" rel="noopener noreferrer">"#,
                    esc(url)
                );
            }
            let style = &styles[idx];
            let text = &text[idx];
            open_group(
                &mut out,
                &id,
                node,
                idx,
                "node statediagram-state",
                look,
                Some(rect.center()),
            );
            out.push('>');
            if let Some(tooltip) = &node.tooltip {
                out.push_str("<title>");
                svg_text(&mut out, tooltip);
                out.push_str("</title>");
            }
            let local = Rect::around(Point::default(), rect.w, rect.h);
            let fill = theme.get("stateBkg");
            let stroke = theme.get("stateBorder");
            match node.kind {
                StateKind::Start | StateKind::End => {
                    let is_start = node.kind == StateKind::Start;
                    let fill = theme.get("specialStateColor");
                    let class = if is_start { "state-start" } else { "state-end" };
                    let _ = write!(
                        out,
                        r#"<circle class="{class}" r="7" fill="{}" stroke="{fill}""#,
                        if is_start {
                            fill
                        } else {
                            theme.get("compositeBackground")
                        }
                    );
                    style.geometry(&mut out);
                    out.push_str("></circle>");
                    if !is_start {
                        let _ = write!(
                            out,
                            r#"<circle class="end-state-inner" r="4" fill="{stroke}"></circle>"#
                        );
                    }
                }
                StateKind::Fork | StateKind::Join => {
                    let color = theme.get("specialStateColor");
                    let class = if node.kind == StateKind::Fork {
                        "fork-join fork"
                    } else {
                        "fork-join join"
                    };
                    let radius = if placement.direction.is_horizontal() {
                        1.0
                    } else {
                        0.0
                    };
                    rect_svg(&mut out, local, class, radius, color, color, style);
                }
                StateKind::Choice => {
                    let _ = write!(
                        out,
                        r#"<polygon class="choice" points="0,-14 14,0 0,14 -14,0" fill="{}" stroke="{stroke}""#,
                        theme.get("mainBkg")
                    );
                    style.geometry(&mut out);
                    out.push_str("></polygon>");
                }
                _ if !text.description.lines.is_empty() => {
                    rect_svg(
                        &mut out,
                        local,
                        "outer title-state",
                        5.0,
                        fill,
                        stroke,
                        style,
                    );
                    let y = local.y + text.title.height + 4.0;
                    let _ = write!(
                        out,
                        r#"<line class="divider" x1="{}" x2="{}" y1="{}" y2="{}" stroke="{stroke}"></line>"#,
                        num(local.x),
                        num(-local.x),
                        num(y),
                        num(y)
                    );
                    let title = Point {
                        x: 0.0,
                        y: local.y + text.title.height / 2.0 + 2.0,
                    };
                    let description = Point {
                        x: 0.0,
                        y: y + 5.0 + text.description.height / 2.0,
                    };
                    draw_text(
                        &mut out,
                        &text.title,
                        title,
                        theme.get("stateLabelColor"),
                        style,
                    );
                    draw_text(
                        &mut out,
                        &text.description,
                        description,
                        theme.get("stateLabelColor"),
                        style,
                    );
                }
                _ => {
                    rect_svg(
                        &mut out,
                        local,
                        "basic label-container",
                        if look == "neo" { 12.0 } else { 5.0 },
                        fill,
                        stroke,
                        style,
                    );
                    draw_text(
                        &mut out,
                        &text.title,
                        Point::default(),
                        theme.get("stateLabelColor"),
                        style,
                    );
                }
            }
            out.push_str("</g>");
            if link.is_some() {
                out.push_str("</a>");
            }
        }
        for (j, (rect, label)) in placement.notes.iter().zip(&text[idx].notes).enumerate() {
            let _ = write!(
                out,
                r#"<g class="node statediagram-note" id="{id}-state-{}----note-{j}" data-look="{look}">"#,
                esc(&node.id)
            );
            rect_svg(
                &mut out,
                *rect,
                "basic label-container",
                0.0,
                theme.get("noteBkgColor"),
                theme.get("noteBorderColor"),
                &Styles::default(),
            );
            draw_text(
                &mut out,
                label,
                rect.center(),
                theme.get("noteTextColor"),
                &Styles::default(),
            );
            out.push_str("</g>");
        }
    }
    out.push_str("</g></g></svg>");
    out
}

fn svg_text(out: &mut String, text: &str) {
    escape_text(&decode_entity_markers(text), out);
}

fn text_box(text: &str, wrap: f64, measure: impl Fn(&str) -> f64) -> Text {
    let mut lines: Vec<String> = Vec::new();
    if !text.is_empty() {
        let clean = literal_markup(text);
        let decoded = decode_entity_markers(&clean);
        for paragraph in split_breaks(&decoded)
            .into_iter()
            .flat_map(|p| p.split('\n'))
        {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && measure(&candidate) > wrap {
                    lines.push(std::mem::take(&mut line));
                    line.push_str(word);
                } else {
                    line = candidate;
                }
            }
            lines.push(line);
        }
    }
    let width = lines.iter().map(|line| measure(line)).fold(0.0, f64::max);
    Text {
        width,
        height: lines.len() as f64 * LINE_HEIGHT,
        lines,
    }
}

fn literal_markup(text: &str) -> String {
    let mut rest = text;
    let mut out = String::with_capacity(text.len());
    while let Some((before, token)) = rest.split_once('<') {
        out.push_str(before);
        if let Some((tag, after)) = token.split_once('>') {
            let name = tag
                .split_ascii_whitespace()
                .next()
                .unwrap_or_default()
                .trim_matches('/');
            if name.eq_ignore_ascii_case("br") {
                out.push('\n');
                rest = after;
                continue;
            }
            if [
                "b", "strong", "i", "em", "code", "span", "p", "div", "del", "s",
            ]
            .iter()
            .any(|named| name.eq_ignore_ascii_case(named))
            {
                rest = after;
                continue;
            }
        }
        out.push('<');
        rest = token;
    }
    out.push_str(rest);
    out
}

fn draw_text(out: &mut String, text: &Text, point: Point, fill: &str, style: &Styles<'_>) {
    if text.lines.is_empty() {
        return;
    }
    let x = num(point.x);
    let _ = write!(
        out,
        r#"<text class="nodeLabel" x="{x}" y="{}" font-size="{FONT_SIZE}" dominant-baseline="middle" text-anchor="middle" fill="{fill}""#,
        num(point.y)
    );
    style.text(out);
    out.push('>');
    let start = point.y - (text.lines.len() - 1) as f64 * LINE_HEIGHT / 2.0;
    for (i, line) in text.lines.iter().enumerate() {
        let _ = write!(
            out,
            r#"<tspan x="{x}" y="{}">"#,
            num(start + i as f64 * LINE_HEIGHT)
        );
        escape_text(line, out);
        out.push_str("</tspan>");
    }
    out.push_str("</text>");
}

fn open_group(
    out: &mut String,
    id: &str,
    node: &Node,
    i: usize,
    class: &str,
    look: &str,
    at: Option<Point>,
) {
    let _ = write!(
        out,
        r#"<g id="{id}-state-{}-{i}" class="{class}"#,
        esc(&node.id)
    );
    for class in &node.classes {
        let _ = write!(out, " {}", esc(class));
    }
    let _ = write!(out, r#"" data-look="{look}""#);
    if let Some(at) = at {
        let _ = write!(
            out,
            r#" transform="translate({}, {})""#,
            num(at.x),
            num(at.y)
        );
    }
}

fn rect_svg(
    out: &mut String,
    rect: Rect,
    class: &str,
    r: f64,
    fill: &str,
    stroke: &str,
    style: &Styles<'_>,
) {
    let attributes = if class == "divider" {
        " stroke-dasharray=\"10,10\""
    } else {
        ""
    };
    let _ = write!(
        out,
        r#"<rect class="{class}" x="{}" y="{}" width="{}" height="{}" rx="{r}" ry="{r}" fill="{fill}" stroke="{stroke}"{attributes}"#,
        num(rect.x),
        num(rect.y),
        num(rect.w),
        num(rect.h)
    );
    style.geometry(out);
    out.push_str("></rect>");
}

fn scope_depth(chart: &State, index: usize) -> usize {
    let mut depth = 0;
    let mut at = chart.nodes[index].parent;
    while let Some(i) = at.filter(|&p| p < chart.nodes.len() && depth < 128) {
        depth += 1;
        at = chart.nodes[i].parent;
    }
    depth
}

fn paint_order(chart: &State) -> Vec<usize> {
    let mut emitted = vec![false; chart.nodes.len()];
    let mut order = Vec::with_capacity(emitted.len());
    for start in 0..chart.nodes.len() {
        if emitted[start] {
            continue;
        }
        let mut chain = vec![start];
        let mut parent = chart.nodes[start].parent;
        while let Some(i) =
            parent.filter(|&p| p < chart.nodes.len() && !emitted[p] && chain.len() <= 128)
        {
            if chain.contains(&i) {
                break;
            }
            chain.push(i);
            parent = chart.nodes[i].parent;
        }
        for i in chain.into_iter().rev() {
            emitted[i] = true;
            order.push(i);
        }
    }
    order
}

#[derive(Default)]
struct Styles<'a> {
    geometry: BTreeMap<&'a str, &'a str>,
    text: BTreeMap<&'a str, &'a str>,
    user_styled: bool,
}

impl<'a> Styles<'a> {
    fn new(node: &'a Node, classes: &HashMap<&'a str, &'a [(String, String)]>) -> Self {
        let definitions = std::iter::once("default")
            .chain(node.classes.iter().map(String::as_str))
            .filter_map(|class| classes.get(class).copied());
        let mut output = Self::default();
        for (key, value) in definitions.flatten().chain(&node.styles) {
            let Some(value) = safe_css_value(value) else {
                continue;
            };
            match key.as_str() {
                "color" => {
                    output.text.insert("fill", value);
                }
                "font-size" | "font-family" | "font-weight" | "font-style" | "text-decoration" => {
                    output.text.insert(key, value);
                }
                "fill" | "fill-opacity" | "stroke" | "stroke-width" | "stroke-opacity"
                | "stroke-dasharray" | "opacity" => {
                    output.geometry.insert(key, value);
                }
                _ => continue,
            }
            output.user_styled = true;
        }
        output
    }

    fn geometry(&self, out: &mut String) {
        Self::write(&self.geometry, out);
    }
    fn text(&self, out: &mut String) {
        Self::write(&self.text, out);
    }
    fn write(styles: &BTreeMap<&str, &str>, out: &mut String) {
        if styles.is_empty() {
            return;
        }
        out.push_str(" style=\"");
        for (key, value) in styles {
            let _ = write!(out, "{key}:{value};");
        }
        out.push('"');
    }
}

struct Theme<'a> {
    name: &'a str,
    font: &'a str,
    defaults: HashMap<&'static str, &'static str>,
    variables: Option<&'a Value>,
}

impl<'a> Theme<'a> {
    fn new(state: &'a State) -> Self {
        let name = state.config.theme.as_deref().unwrap_or("redux-color");
        let defaults: HashMap<_, _> = theme::defaults(name).collect();
        let variables = state.config.lookup("state", "themeVariables");
        let font = variables
            .and_then(|v| v.get("fontFamily"))
            .and_then(Value::as_str)
            .unwrap_or(defaults["fontFamily"]);
        Self {
            name,
            font,
            defaults,
            variables,
        }
    }

    fn get(&self, key: &str) -> &'a str {
        self.variables
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or_else(|| {
                self.defaults
                    .get(key)
                    .copied()
                    .unwrap_or(self.defaults["transitionColor"])
            })
    }

    fn slot(&self, index: usize) -> Option<(usize, &str, Option<&str>)> {
        let (borders, backgrounds) = match self.name {
            "redux-color" => (&theme::COLOR_BORDER, Some(&theme::COLOR_FILL)),
            "redux-dark-color" => (&theme::DARK_BORDER, None),
            _ => return None,
        };
        let idx = index % borders.len();
        Some((idx, borders[idx], backgrounds.map(|b| b[idx])))
    }
}
