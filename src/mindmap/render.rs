use std::fmt::Write;

use super::layout::{self, Layout, Size};
use super::theme::{Paint, Theme};
use super::{Mindmap, Node, Shape};
use crate::config::Value;
use crate::elk::basis_path;
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layout::Point;
use crate::svg::{esc, num};
use crate::text::{arial_width, layout_units, trebuchet_width, FontStyle};
use crate::RenderOptions;

struct Style<'a> {
    theme: Theme<'a>,
    padding: f64,
    wrap: f64,
    shaped_wrap: f64,
    html: bool,
}

struct Label {
    lines: Vec<Vec<(String, FontStyle)>>,
    width: f64,
    height: f64,
    line_height: f64,
}

struct NodeBox {
    shape: Shape,
    size: Size,
    body: Size,
    label: Label,
}

impl NodeBox {
    fn new(node: &Node, style: &Style<'_>) -> Self {
        let shape = if node.shape == Shape::Default && style.theme.redux {
            Shape::Rounded
        } else {
            node.shape
        };
        let wrap = if matches!(shape, Shape::Square | Shape::Rounded | Shape::Hexagon) {
            style.shaped_wrap
        } else {
            style.wrap
        };
        let label = Label::new(&node.label, style, wrap);
        let (w, h) = (label.width, label.height);
        let p = style.padding;
        let neo = style.theme.neo;
        let body = match shape {
            Shape::Default => Size {
                width: w + 4.0 * p,
                height: h + p,
            },
            Shape::Square if neo => Size {
                width: w + 32.0,
                height: h + 24.0,
            },
            Shape::Square => Size {
                width: w + 40.0,
                height: h + 20.0,
            },
            Shape::Rounded => Size {
                width: w + 30.0,
                height: h + 30.0,
            },
            Shape::Circle => {
                let width = w.hypot(h) + 2.0 * if neo { 16.0 } else { p };
                Size {
                    width,
                    height: width,
                }
            }
            Shape::Cloud => Size {
                width: w + p,
                height: h + p,
            },
            Shape::Bang => Size {
                width: w + (5.0 * p).max(20.0),
                height: h + (4.0 * p).max(20.0),
            },
            Shape::Hexagon => {
                let height = h + if neo { 70.0 } else { 2.0 * p };
                let width = w + 2.0 * chamfer(height, neo) + if neo { 32.0 } else { 2.0 * p };
                Size { width, height }
            }
        };
        let size = match shape {
            Shape::Cloud => Size {
                width: body.width * 1.35,
                height: body.height + body.width * 0.57,
            },
            Shape::Bang => Size {
                width: body.width * 1.25,
                height: body.height * 1.2,
            },
            _ => body,
        };
        Self {
            shape,
            size,
            body,
            label,
        }
    }
}

fn chamfer(height: f64, neo: bool) -> f64 {
    height / if neo { 3.5 } else { 4.0 }
}

impl Label {
    fn new(value: &str, style: &Style<'_>, wrap: f64) -> Self {
        let value = [
            "<br>",
            "<br/>",
            "<br />",
            "&lt;br/>",
            "&lt;br&gt;",
            "&lt;br/&gt;",
        ]
        .into_iter()
        .fold(value.to_string(), |value, tag| value.replace(tag, "\n"));
        let segments = if value.starts_with('`') && value.ends_with('`') {
            vec![Seg::Text(value, FontStyle::Regular)]
        } else {
            parse_markdown(&value)
        };
        let mut lines = vec![Vec::new()];
        let mut width = 0.0_f64;
        let mut line_width = 0.0;
        let size = style.theme.font_size;
        let mut pending_space = false;
        let measure = |text: &str, weight| {
            let width = if weight == FontStyle::Regular
                && style.theme.font.to_ascii_lowercase().contains("trebuchet")
            {
                trebuchet_width(text, size)
            } else {
                arial_width(text, size, weight)
            };
            layout_units(width)
        };
        for segment in segments {
            match segment {
                Seg::Text(text, weight) => {
                    for word in text.split_inclusive(char::is_whitespace) {
                        let text = word.trim_end();
                        if !text.is_empty() {
                            let mut display = if pending_space && line_width > 0.0 {
                                format!(" {text}")
                            } else {
                                text.to_owned()
                            };
                            let mut add = measure(&display, weight);
                            if line_width > 0.0 && line_width + add > wrap && pending_space {
                                lines.push(Vec::new());
                                width = width.max(line_width);
                                line_width = 0.0;
                                display = text.to_owned();
                                add = measure(&display, weight);
                            }
                            line_width += add;
                            lines.last_mut().unwrap().push((display, weight));
                        }
                        pending_space = word.ends_with(char::is_whitespace);
                    }
                }
                Seg::Break => {
                    width = width.max(line_width);
                    line_width = 0.0;
                    pending_space = false;
                    lines.push(Vec::new());
                }
                Seg::Tag(_) => {}
            }
        }
        width = width.max(line_width);
        if lines.len() > 1 {
            width = width.max(wrap);
        }
        let line_height = size * 1.5;
        let height = lines.len() as f64 * line_height;
        Self {
            lines,
            width,
            height,
            line_height,
        }
    }

    fn draw(&self, svg: &mut String, color: &str, style: &Style<'_>) {
        let _ = write!(
            svg,
            r#"<g class="label" transform="translate({},{})">"#,
            num(-self.width / 2.0),
            num(-self.height / 2.0)
        );
        if style.html {
            let _ = write!(
                svg,
                r#"<foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="line-height:1.5;white-space:pre;text-align:center;color:{}"><span class="nodeLabel markdown-node-label">"#,
                num(self.width.max(1.0)),
                num(self.height),
                esc(color)
            );
            for (line_no, line) in self.lines.iter().enumerate() {
                if line_no > 0 {
                    svg.push_str("<br/>");
                }
                for (run, weight) in line {
                    let tag = match weight {
                        FontStyle::Regular => "span",
                        FontStyle::Bold => "strong",
                        FontStyle::Italic => "em",
                    };
                    let _ = write!(svg, "<{tag}>{}</{tag}>", esc(run));
                }
            }
            svg.push_str("</span></div></foreignObject>");
        } else {
            let x = num(self.width / 2.0);
            let _ = write!(
                svg,
                r#"<text class="nodeLabel markdown-node-label" text-anchor="middle" fill="{}" xml:space="preserve">"#,
                esc(color)
            );
            for (line_no, line) in self.lines.iter().enumerate() {
                let baseline = num((line_no as f64 + 0.78) * self.line_height);
                let _ = write!(
                    svg,
                    r#"<tspan class="text-outer-tspan" x="{x}" y="{baseline}">"#
                );
                for (run, weight) in line {
                    let emphasis = match weight {
                        FontStyle::Regular => "",
                        FontStyle::Bold => r#" font-weight="bold""#,
                        FontStyle::Italic => r#" font-style="italic""#,
                    };
                    let _ = write!(
                        svg,
                        r#"<tspan class="text-inner-tspan"{emphasis}>{}</tspan>"#,
                        esc(run)
                    );
                }
                svg.push_str("</tspan>");
            }
            svg.push_str("</text>");
        }
        svg.push_str("</g>");
    }
}

/// Render a parsed Mindmap to editable SVG.
pub fn render(map: &Mindmap, options: &RenderOptions) -> String {
    let setting = |key| map.config.lookup("mindmap", key);
    let bounded = |key, fallback, min, max| {
        setting(key)
            .and_then(Value::as_f64)
            .filter(|n| n >= &min && n <= &max)
            .unwrap_or(fallback)
    };
    let style = Style {
        theme: Theme::new(map, options),
        padding: bounded("padding", 10.0, 0.0, 1000.0),
        wrap: bounded("maxNodeWidth", 200.0, 1.0, 10000.0),
        shaped_wrap: map
            .config
            .lookup("flowchart", "wrappingWidth")
            .and_then(Value::as_f64)
            .filter(|&n| (1.0..=10000.0).contains(&n))
            .unwrap_or(120.0),
        html: map
            .config
            .lookup("mindmap", "htmlLabels")
            .or_else(|| map.config.lookup("flowchart", "htmlLabels"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
    };
    let boxes: Vec<_> = map
        .nodes
        .iter()
        .map(|node| NodeBox::new(node, &style))
        .collect();
    let sizes: Vec<_> = boxes.iter().map(|node| node.size).collect();
    let algorithm = Layout::from_map(map);
    let mut centers = layout::position(map, &sizes, algorithm);
    let bounds = bounds(&mut centers, &sizes, style.padding, algorithm);
    let sections = sections(
        map,
        setting("colorBy").and_then(Value::as_str) == Some("depth"),
    );
    let prefix = &options.id_prefix;
    let gradient_id: String = prefix
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    let gradient_id = format!("{gradient_id}-mindmap-gradient");
    let id = esc(prefix);
    let title_id = format!("{id}-title");
    let title = map.config.title.as_deref();
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{id}" class="mindmapDiagram" role="graphics-document document" aria-roledescription="mindmap" viewBox="{} {} {} {}" font-family="{}" font-size="{}""#,
        num(bounds[0]),
        num(bounds[1]),
        num(bounds[2]),
        num(bounds[3]),
        esc(&style.theme.font),
        num(style.theme.font_size)
    );
    if setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        let _ = write!(
            svg,
            r#" width="100%" style="max-width:{}px""#,
            num(bounds[2])
        );
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            num(bounds[2]),
            num(bounds[3])
        );
    }
    if title.is_some() {
        let _ = write!(svg, r#" aria-labelledby="{title_id}""#);
    }
    svg.push('>');
    if let Some(title) = title {
        let _ = write!(svg, r#"<title id="{title_id}">{}</title>"#, esc(title));
    }
    if let Some((start, stop)) = &style.theme.gradient {
        let _ = write!(
            svg,
            r#"<defs><linearGradient id="{gradient_id}" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}"/><stop offset="100%" stop-color="{}"/></linearGradient></defs>"#,
            esc(start),
            esc(stop)
        );
    }
    svg.push_str(r#"<g class="edgePaths">"#);
    for (i, node) in map.nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            let paint = style.theme.paint(sections[i], &gradient_id);
            let depth = map.nodes[parent].level + 1;
            let section = sections[i].unwrap_or(0);
            let width = if style.theme.neo {
                (10.0 - 2.0 * depth as f64).max(2.0)
            } else {
                let weight = 14.0 - 3.0 * depth as f64;
                if weight >= 0.0 {
                    weight
                } else {
                    3.0
                }
            };
            let path = edge_path(
                centers[parent],
                centers[i],
                &boxes[parent],
                &boxes[i],
                algorithm,
            );
            let _ = write!(
                svg,
                r#"<path id="{id}-edge_{parent}_{i}" class="edge section-edge-{section} edge-depth-{depth}" data-from="{parent}" data-to="{i}" data-look="{}" d="{path}" fill="none" stroke="{}" stroke-width="{}" stroke-linecap="round"/>"#,
                style.theme.look,
                esc(&paint.edge),
                num(width)
            );
        }
    }
    svg.push_str(r#"</g><g class="nodes">"#);
    for (i, (node, node_box)) in map.nodes.iter().zip(&boxes).enumerate() {
        let section = sections[i].map_or_else(
            || "section-root section--1".to_owned(),
            |s| format!("section-{s}"),
        );
        let class = node.class.as_deref().unwrap_or("");
        let at = centers[i];
        let _ = write!(
            svg,
            r#"<g id="{id}-node_{i}" class="node mindmap-node {section}{}{}" data-node-id="{}" data-look="{}" transform="translate({},{})""#,
            if class.is_empty() { "" } else { " " },
            esc(class),
            esc(&node.id),
            style.theme.look,
            num(at.x),
            num(at.y)
        );
        if let Some(icon) = &node.icon {
            let _ = write!(svg, r#" data-icon="{}""#, esc(icon).replace('\n', "&#10;"));
        }
        svg.push('>');
        let paint = style.theme.paint(sections[i], &gradient_id);
        draw_shape(&mut svg, node_box, &paint, &style.theme);
        node_box.label.draw(&mut svg, &paint.label, &style);
        if let Some(icon) = &node.icon {
            draw_icon(&mut svg, icon, node_box, &paint.label);
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g></svg>");
    svg
}

fn bounds(centers: &mut [Point], sizes: &[Size], pad: f64, layout: Layout) -> [f64; 4] {
    if centers.is_empty() {
        return [0.0, 0.0, 2.0 * pad.max(1.0), 2.0 * pad.max(1.0)];
    }
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (p, size) in centers.iter().zip(sizes) {
        bounds[0] = bounds[0].min(p.x - size.width / 2.0);
        bounds[1] = bounds[1].min(p.y - size.height / 2.0);
        bounds[2] = bounds[2].max(p.x + size.width / 2.0);
        bounds[3] = bounds[3].max(p.y + size.height / 2.0);
    }
    let origin = if layout == Layout::Radial {
        for p in centers {
            p.x += 1.5 * pad - bounds[0];
            p.y += 1.5 * pad - bounds[1];
        }
        [pad / 2.0, pad / 2.0]
    } else {
        [bounds[0] - pad, bounds[1] - pad]
    };
    [
        origin[0],
        origin[1],
        (bounds[2] - bounds[0] + 2.0 * pad).max(1.0),
        (bounds[3] - bounds[1] + 2.0 * pad).max(1.0),
    ]
}

fn sections(map: &Mindmap, by_depth: bool) -> Vec<Option<usize>> {
    let mut sections = vec![None; map.nodes.len()];
    if let Some(root) = map.nodes.first() {
        for (i, &child) in root.children.iter().enumerate() {
            sections[child] = Some(i % 11);
        }
    }
    for (i, node) in map.nodes.iter().enumerate().skip(1) {
        if by_depth {
            sections[i] = Some((node.depth - 1) % 11);
        } else if sections[i].is_none() {
            sections[i] = node.parent.and_then(|parent| sections[parent]);
        }
    }
    sections
}

fn edge_path(a: Point, b: Point, parent: &NodeBox, child: &NodeBox, layout: Layout) -> String {
    match layout {
        Layout::Radial => {
            let start = intersection(a, b, parent);
            let end = intersection(b, a, child);
            basis_path(&[start, end])
        }
        Layout::Tidy | Layout::Layered => {
            let horizontal = layout == Layout::Tidy;
            let (p, q) = if horizontal {
                let center = (a.x + b.x) / 2.0;
                (Point { x: center, y: a.y }, Point { x: center, y: b.y })
            } else {
                let center = (a.y + b.y) / 2.0;
                (Point { x: a.x, y: center }, Point { x: b.x, y: center })
            };
            basis_path(&[intersection(a, p, parent), p, q, intersection(b, q, child)])
        }
    }
}

fn intersection(at: Point, to: Point, node: &NodeBox) -> Point {
    let (dx, dy) = (to.x - at.x, to.y - at.y);
    let (rx, ry) = (node.body.width / 2.0, node.body.height / 2.0);
    let scale = if dx == 0.0 && dy == 0.0 {
        0.0
    } else if node.shape == Shape::Circle {
        rx / dx.hypot(dy)
    } else {
        (rx / dx.abs()).min(ry / dy.abs())
    };
    Point {
        x: at.x + dx * scale,
        y: at.y + dy * scale,
    }
}

fn draw_shape(svg: &mut String, node: &NodeBox, paint: &Paint, theme: &Theme<'_>) {
    let w = node.body.width;
    let h = node.body.height;
    let x = num(-w / 2.0);
    let y = num(-h / 2.0);
    let paint_attrs = format!(
        r#"fill="{}" stroke="{}" stroke-width="{}""#,
        esc(&paint.fill),
        esc(&paint.stroke),
        num(theme.stroke_width())
    );
    match node.shape {
        Shape::Square | Shape::Rounded => {
            let radius = match node.shape {
                Shape::Rounded if theme.redux => 12.0,
                Shape::Rounded if theme.neo => 3.0,
                Shape::Rounded => 5.0,
                _ => 0.0,
            };
            let _ = write!(
                svg,
                r#"<rect class="basic label-container" x="{x}" y="{y}" width="{}" height="{}" rx="{radius}" {paint_attrs}/>"#,
                num(w),
                num(h)
            );
        }
        Shape::Circle => {
            let _ = write!(
                svg,
                r#"<circle class="basic label-container" cx="0" cy="0" r="{}" {paint_attrs}/>"#,
                num(w / 2.0)
            );
        }
        Shape::Hexagon => {
            let cut = num(w / 2.0 - chamfer(h, theme.neo));
            let _ = write!(
                svg,
                r#"<polygon class="label-container" points="-{cut},{y} {cut},{y} {},0 {cut},{} -{cut},{} {x},0" {paint_attrs}/>"#,
                num(w / 2.0),
                num(h / 2.0),
                num(h / 2.0)
            );
        }
        Shape::Default => {
            let bottom = num(h / 2.0);
            let right = num(w / 2.0);
            let radius = 5.0_f64.min(w / 2.0).min(h / 2.0);
            let bx = num(w / 2.0 - radius);
            let ax = num(-w / 2.0 + radius);
            let side_top = num(-h / 2.0 + radius);
            let bottom_path = if theme.neo {
                format!("V{bottom}H{x}Z")
            } else {
                let side_bottom = num(h / 2.0 - radius);
                format!("V{side_bottom}Q{right},{bottom} {bx},{bottom}H{ax}Q{x},{bottom} {x},{side_bottom}Z")
            };
            let _ = write!(
                svg,
                r#"<path class="node-bkg node-0" d="M{x},{side_top}Q{x},{y} {ax},{y}H{bx}Q{right},{y} {right},{side_top}{bottom_path}" {paint_attrs}/><line class="node-line-" x1="{x}" x2="{right}" y1="{bottom}" y2="{bottom}" stroke="{}" stroke-width="{}"/>"#,
                esc(&paint.accent),
                if theme.gradient.is_some() { 0 } else { 3 }
            );
        }
        Shape::Cloud | Shape::Bang => {
            let path = wave_path(node.shape, w, h);
            let _ = write!(
                svg,
                r#"<path class="basic label-container" d="{path}" transform="translate({x},{y})" {paint_attrs}/>"#
            );
        }
    }
}

fn wave_path(shape: Shape, w: f64, h: f64) -> String {
    let mut path = String::from("M0 0");
    let mut arc = |rw: f64, rh: f64, dx: f64, dy: f64| {
        let sweep = usize::from(shape == Shape::Cloud);
        let _ = write!(
            path,
            "a{},{} 0 0,{sweep} {},{}",
            num(rw * w),
            num(rh * w),
            num(dx),
            num(dy)
        );
    };
    if shape == Shape::Cloud {
        for (rw, rh, dx, dy) in [
            (0.15, 0.15, 0.25, -0.10 * w),
            (0.35, 0.35, 0.40, -0.10 * w),
            (0.25, 0.25, 0.35, 0.20 * w),
            (0.15, 0.15, 0.15, 0.35 * h),
            (0.20, 0.20, -0.15, 0.65 * h),
            (0.25, 0.15, -0.25, 0.15 * w),
            (0.35, 0.35, -0.50, 0.0),
            (0.15, 0.15, -0.25, -0.15 * w),
            (0.15, 0.15, -0.10, -0.35 * h),
            (0.20, 0.20, 0.10, -0.65 * h),
        ] {
            arc(rw, rh, dx * w, dy);
        }
    } else {
        for (r, dx, dy) in [
            (0.15, 0.25, -0.10),
            (0.15, 0.25, 0.0),
            (0.15, 0.25, 0.0),
            (0.15, 0.25, 0.10),
            (0.15, 0.15, 0.33),
            (0.12, 0.0, 0.34),
            (0.15, -0.15, 0.33),
            (0.15, -0.25, 0.15),
            (0.15, -0.25, 0.0),
            (0.15, -0.25, 0.0),
            (0.15, -0.25, -0.15),
            (0.15, -0.10, -0.33),
            (0.12, 0.0, -0.34),
            (0.15, 0.10, -0.33),
        ] {
            arc(r, r, dx * w, dy * h);
        }
    }
    path.push('Z');
    path
}

fn draw_icon(svg: &mut String, icon: &str, node: &NodeBox, color: &str) {
    let class = icon
        .strip_prefix("mdi:")
        .map_or_else(|| icon.to_owned(), |name| format!("mdi mdi-{name}"));
    let _ = write!(
        svg,
        r#"<foreignObject class="mindmap-icon" x="{}" y="{}" width="24" height="24"><div xmlns="http://www.w3.org/1999/xhtml" class="icon-container" style="color:{}"><i class="{}"></i></div></foreignObject>"#,
        num(-node.body.width / 2.0 + 2.0),
        num(-node.body.height / 2.0),
        esc(color),
        esc(&class)
    );
}
