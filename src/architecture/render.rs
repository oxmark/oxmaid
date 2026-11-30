use std::collections::HashMap;
use std::fmt::Write;

use super::{icons, layout, Architecture, Direction, Icon, Port};
use crate::config::Value;
use crate::dom::escape_text;
use crate::elk::Rect;
use crate::layout::Point;
use crate::source::decode_entity_markers;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{arial_width, split_breaks, trebuchet_width, FontStyle};
use crate::RenderOptions;

/// Renders an Architecture diagram using deterministic native layout.
pub fn render(chart: &Architecture, options: &RenderOptions) -> String {
    let settings = |key| chart.config.lookup("architecture", key);
    let number = |key, fallback, min| {
        settings(key)
            .and_then(Value::as_f64)
            .filter(|n| (min..=10_000.0).contains(n))
            .unwrap_or(fallback)
    };
    let icon = number("iconSize", 80.0, 1.0);
    let padding = number("padding", 40.0, 0.0);
    let font = number("fontSize", 16.0, 1.0);
    let max_width = settings("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let theme = Theme::new(chart);
    let measure = |line: &str| {
        if theme.font.starts_with("\"trebuchet ms\"") {
            trebuchet_width(line, font)
        } else {
            arial_width(line, font, FontStyle::Regular)
        }
    };
    let group_index: HashMap<_, _> = chart
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let find_parent = |name: Option<&str>| name.and_then(|name| group_index.get(name).copied());
    let parents: Vec<_> = chart
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| find_parent(g.parent.as_deref()).filter(|&p| p < i))
        .collect();

    let service_titles: Vec<_> = chart
        .services
        .iter()
        .map(|s| Text::new(s.title.as_deref(), icon * 1.5, font, measure))
        .collect();
    let nodes: Vec<_> = chart
        .services
        .iter()
        .zip(&service_titles)
        .map(|(s, title)| layout::Node {
            id: &s.id,
            parent: find_parent(s.parent.as_deref()),
            title_size: (title.width, title.lines.len() as f64 * font * 1.0625),
        })
        .chain(chart.junctions.iter().map(|j| layout::Node {
            id: &j.id,
            parent: find_parent(j.parent.as_deref()),
            title_size: (0.0, 0.0),
        }))
        .collect();
    let group_icon_size = padding * 0.75;
    let group_titles: Vec<_> = chart
        .groups
        .iter()
        .map(|g| Text::new(g.title.as_deref(), 400.0, font, measure))
        .collect();
    let headers: Vec<_> = chart
        .groups
        .iter()
        .zip(&group_titles)
        .map(|(g, label)| {
            let icon = if g.icon.is_some() {
                group_icon_size
            } else {
                0.0
            };
            (icon + label.width, icon.max(label.height))
        })
        .collect();
    let drawing = layout::place(
        chart,
        &nodes,
        &parents,
        &headers,
        &layout::Spacing {
            icon,
            padding,
            separation: number("nodeSeparation", 75.0, 0.0),
            ideal: number("idealEdgeLengthMultiplier", 1.5, 0.0) * icon,
        },
    );
    let id = esc(&options.id_prefix);
    let mut bounds = None;
    let mut body = String::new();
    let node_index: HashMap<_, _> = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let mut edges = HashMap::new();
    body.push_str(r#"<g class="architecture-edges">"#);
    for edge in &chart.edges {
        let (Some(&from), Some(&to)) = (
            node_index.get(edge.from.node.as_str()),
            node_index.get(edge.to.node.as_str()),
        ) else {
            continue;
        };
        let ends = Ends {
            nodes: &nodes,
            drawing: &drawing,
            services: chart.services.len(),
            icon,
            padding,
        };
        let start = ends.position(from, &edge.from);
        let end = ends.position(to, &edge.to);
        let bent = edge.from.direction.horizontal() != edge.to.direction.horizontal();
        let middle = if bent {
            if edge.from.direction.horizontal() {
                Point {
                    x: end.x,
                    y: start.y,
                }
            } else {
                Point {
                    x: start.x,
                    y: end.y,
                }
            }
        } else {
            Point {
                x: (start.x + end.x) / 2.0,
                y: (start.y + end.y) / 2.0,
            }
        };
        let n = edges.entry((from, to)).or_insert(0usize);
        let a = esc(nodes[from].id);
        let b = esc(nodes[to].id);
        let d = format!(
            "M {},{} L {},{} L{},{}",
            num(start.x),
            num(start.y),
            num(middle.x),
            num(middle.y),
            num(end.x),
            num(end.y)
        );
        let _ = write!(
            body,
            r#"<g><path d="{d}" id="{id}-L_{a}_{b}_{n}" class="edge" fill="none" stroke="{}" stroke-width="{}"></path>"#,
            theme.edge, theme.edge_width
        );
        *n += 1;
        for point in [start, middle, end] {
            bounds = layout::merge(bounds, Rect::around(point, 0.0, 0.0));
        }
        let arrow_size = icon / 6.0;
        for (port, endpoint) in [(&edge.from, start), (&edge.to, end)] {
            if port.arrow {
                let painted = arrow(&mut body, endpoint, port.direction, arrow_size, theme.arrow);
                bounds = layout::merge(bounds, painted);
            }
        }
        let is_horizontal = edge.from.direction.horizontal();
        let rotation: f64 = if bent {
            if (start.x - end.x) * (start.y - end.y) < 0.0 {
                -45.0
            } else {
                45.0
            }
        } else if is_horizontal {
            0.0
        } else {
            -90.0
        };
        let available = if bent {
            (start.x - end.x).abs() / 2.0
        } else if is_horizontal {
            (start.x - end.x).abs()
        } else {
            (start.y - end.y).abs() / 1.5
        };
        let label = Text::new(
            edge.title.as_deref(),
            available.max(font * 2.0),
            font,
            measure,
        );
        if !label.lines.is_empty() {
            let y = middle.y - 4.0;
            let _ = write!(
                body,
                r#"<g transform="translate({}, {}) rotate({rotation})">"#,
                num(middle.x),
                num(y)
            );
            label.write(&mut body, 0.0, 0.0, "middle", theme.text);
            body.push_str("</g>");
            let angle = rotation.to_radians();
            let (sin, cos) = angle.sin_cos();
            bounds = layout::merge(
                bounds,
                Rect::around(
                    Point { x: middle.x, y },
                    label.width * cos.abs() + label.height * sin.abs(),
                    label.width * sin.abs() + label.height * cos.abs(),
                ),
            );
        }
        body.push_str("</g>");
    }
    body.push_str(r#"</g><g class="architecture-services">"#);
    for (i, (service, title)) in chart.services.iter().zip(&service_titles).enumerate() {
        let point = drawing.nodes[i];
        let x = point.x - icon / 2.0;
        let y = point.y - icon / 2.0;
        let name = esc(&service.id);
        let _ = write!(
            body,
            r#"<g id="{id}-service-{name}" class="architecture-service" transform="translate({}, {})">"#,
            num(x),
            num(y)
        );
        title.write(
            &mut body,
            icon / 2.0,
            icon + font * 0.9,
            "middle",
            theme.text,
        );
        match &service.icon {
            Some(Icon::Named(name)) => icon_svg(&mut body, name, icon),
            Some(Icon::Text(text)) if !text.is_empty() => {
                icon_svg(&mut body, "blank", icon);
                let mut text = Text::new(Some(text), icon - 2.0, font, measure);
                text.lines
                    .truncate((icon / text.line_height).max(1.0) as usize);
                let y = icon / 2.0
                    - (text.lines.len().saturating_sub(1) as f64 * text.line_height) / 2.0;
                let _ = write!(
                    body,
                    r#"<svg class="node-icon-text" width="{icon}" height="{icon}" overflow="hidden" dominant-baseline="middle">"#
                );
                text.write(&mut body, icon / 2.0, y, "middle", "white");
                body.push_str("</svg>");
            }
            _ => {
                let radius = 5.0_f64.min(icon / 2.0);
                let far = icon - radius;
                let _ = write!(
                    body,
                    r#"<path id="{id}-node-{name}" class="node-bkg" d="M0,{icon} V{radius} Q0,0 {radius},0 H{far} Q{icon},0 {icon},{radius} V{icon} Z" fill="none" stroke="{}" stroke-width="{}" stroke-dasharray="8"></path>"#,
                    theme.border, theme.border_width
                );
            }
        }
        body.push_str("</g>");
        let w = icon.max(title.width);
        bounds = layout::merge(
            bounds,
            Rect {
                x: point.x - w / 2.0,
                y,
                w,
                h: icon + title.height,
            },
        );
    }
    for (i, junction) in chart.junctions.iter().enumerate() {
        let point = drawing.nodes[chart.services.len() + i];
        let rect = Rect::around(point, icon, icon);
        let name = esc(&junction.id);
        let _ = write!(
            body,
            r#"<g class="architecture-junction" transform="translate({}, {})"><rect id="{id}-node-{name}" width="{icon}" height="{icon}" fill-opacity="0"></rect></g>"#,
            num(rect.x),
            num(rect.y)
        );
        bounds = layout::merge(bounds, rect);
    }
    body.push_str(r#"</g><g class="architecture-groups">"#);
    for (i, (group, title)) in chart.groups.iter().zip(&group_titles).enumerate() {
        let rect = drawing.groups[i];
        let name = esc(&group.id);
        let _ = write!(
            body,
            r#"<rect id="{id}-group-{name}" x="{}" y="{}" width="{}" height="{}" class="node-bkg" fill="none" stroke="{}" stroke-width="{}" stroke-dasharray="8"></rect>"#,
            num(rect.x),
            num(rect.y),
            num(rect.w),
            num(rect.h),
            theme.border,
            theme.border_width
        );
        if let Some(icon) = &group.icon {
            let _ = write!(
                body,
                r#"<g transform="translate({}, {})">"#,
                num(rect.x + 1.0),
                num(rect.y + 1.0)
            );
            icon_svg(&mut body, icon, group_icon_size);
            body.push_str("</g>");
        }
        let tx = rect.x
            + if group.icon.is_some() {
                group_icon_size
            } else {
                0.0
            }
            + 4.0;
        let ty = rect.y + font * if group.icon.is_some() { 1.35 } else { 1.0 };
        title.write(&mut body, tx, ty, "start", theme.text);
        bounds = layout::merge(bounds, rect);
    }
    body.push_str("</g>");
    let region = bounds.unwrap_or(Rect::around(Point::default(), 1.0, 1.0));
    let (x, y, w, h) = (
        num(region.x - padding),
        num(region.y - padding),
        num(region.w + 2.0 * padding),
        num(region.h + 2.0 * padding),
    );
    let mut out = format!(
        r#"<svg id="{id}" xmlns="http://www.w3.org/2000/svg" viewBox="{x} {y} {w} {h}" role="graphics-document document" aria-roledescription="architecture" font-family="{}""#,
        esc(theme.font)
    );
    if max_width {
        let _ = write!(out, r#" width="100%" style="max-width: {w}px;""#);
    } else {
        let _ = write!(out, r#" width="{w}" height="{h}""#);
    }
    let title = chart.acc_title.as_deref().filter(|s| !s.is_empty());
    let descr = chart.acc_descr.as_deref().filter(|s| !s.is_empty());
    if descr.is_some() {
        let _ = write!(out, r#" aria-describedby="chart-desc-{id}""#);
    }
    if title.is_some() {
        let _ = write!(out, r#" aria-labelledby="chart-title-{id}""#);
    }
    out.push('>');
    if let Some(title) = title {
        let _ = write!(out, r#"<title id="chart-title-{id}">"#);
        svg_text(&mut out, title);
        out.push_str("</title>");
    }
    if let Some(descr) = descr {
        let _ = write!(out, r#"<desc id="chart-desc-{id}">"#);
        svg_text(&mut out, descr);
        out.push_str("</desc>");
    }
    out.push_str(&body);
    out.push_str("</svg>");
    out
}

struct Ends<'a, 'b> {
    nodes: &'a [layout::Node<'b>],
    drawing: &'a layout::Layout,
    services: usize,
    icon: f64,
    padding: f64,
}

impl Ends<'_, '_> {
    fn position(&self, node: usize, port: &Port) -> Point {
        let center = self.drawing.nodes[node];
        let offset = if node < self.services || port.group {
            self.icon / 2.0
        } else {
            0.0
        };
        let bounds = if port.group {
            self.nodes[node]
                .parent
                .map(|p| self.drawing.groups[p])
                .unwrap_or_else(|| {
                    Rect::around(
                        center,
                        2.0 * (offset + self.padding + 4.0),
                        2.0 * (offset + self.padding + 4.0),
                    )
                })
        } else {
            Rect::around(center, 2.0 * offset, 2.0 * offset)
        };
        match port.direction {
            Direction::Left => Point {
                x: bounds.x,
                y: center.y,
            },
            Direction::Right => Point {
                x: bounds.x + bounds.w,
                y: center.y,
            },
            Direction::Top => Point {
                x: center.x,
                y: bounds.y,
            },
            Direction::Bottom => Point {
                x: center.x,
                y: bounds.y + bounds.h,
            },
        }
    }
}

fn arrow(out: &mut String, endpoint: Point, direction: Direction, size: f64, color: &str) -> Rect {
    let h = size / 2.0;
    let (x, y, points) = match direction {
        Direction::Left => (
            endpoint.x - size + 2.0,
            endpoint.y - h,
            [(size, h), (0.0, size), (0.0, 0.0)],
        ),
        Direction::Right => (
            endpoint.x - 2.0,
            endpoint.y - h,
            [(0.0, h), (size, 0.0), (size, size)],
        ),
        Direction::Top => (
            endpoint.x - h,
            endpoint.y - size + 2.0,
            [(0.0, 0.0), (size, 0.0), (h, size)],
        ),
        Direction::Bottom => (
            endpoint.x - h,
            endpoint.y - 2.0,
            [(h, 0.0), (size, size), (0.0, size)],
        ),
    };
    out.push_str("<polygon points=\"");
    for (i, (x, y)) in points.into_iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{},{}", num(x), num(y));
    }
    let (x, y) = (num(x), num(y));
    let _ = write!(
        out,
        r#"" transform="translate({x},{y})" class="arrow" fill="{color}"></polygon>"#
    );
    let size = num(size).0;
    Rect {
        x: x.0,
        y: y.0,
        w: size,
        h: size,
    }
}

fn icon_svg(out: &mut String, name: &str, size: f64) {
    let _ = write!(
        out,
        r#"<svg width="{size}" height="{size}" viewBox="0 0 80 80" aria-hidden="true"><g>"#
    );
    out.push_str(icons::BACKGROUND);
    out.push_str(icons::body(name));
    out.push_str("</g></svg>");
}

fn svg_text(out: &mut String, text: &str) {
    escape_text(&decode_entity_markers(text), out);
}

struct Text {
    lines: Vec<String>,
    width: f64,
    height: f64,
    line_height: f64,
    font: f64,
}
impl Text {
    fn new(text: Option<&str>, width: f64, font: f64, measure: impl Fn(&str) -> f64) -> Self {
        let text = text
            .filter(|s| !s.is_empty())
            .map(decode_entity_markers)
            .unwrap_or_default();
        let mut lines = Vec::new();
        if !text.is_empty() {
            for paragraph in split_breaks(&text).into_iter().flat_map(|p| p.split('\n')) {
                let mut line = String::new();
                for word in paragraph.split_whitespace() {
                    let space = if line.is_empty() { 0.0 } else { measure(" ") };
                    if !line.is_empty() && measure(&line) + space + measure(word) > width {
                        lines.push(std::mem::take(&mut line));
                    }
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(word);
                }
                lines.push(line);
            }
        }
        let full_width = lines.iter().map(|x| measure(x)).fold(0.0, f64::max);
        let line_height = font * 1.512;
        let height = line_height * lines.len() as f64;
        Self {
            lines,
            width: full_width,
            height,
            line_height,
            font,
        }
    }
    fn write(&self, out: &mut String, x: f64, y: f64, anchor: &str, color: &str) {
        if self.lines.is_empty() {
            return;
        }
        let x = num(x);
        let _ = write!(
            out,
            r#"<text class="architecture-service-label" x="{x}" y="{}" text-anchor="{anchor}" font-size="{}" fill="{color}">"#,
            num(y),
            num(self.font)
        );
        for (i, line) in self.lines.iter().enumerate() {
            let _ = write!(
                out,
                r#"<tspan x="{x}" y="{}">"#,
                num(y + i as f64 * self.line_height)
            );
            escape_text(line, out);
            out.push_str("</tspan>");
        }
        out.push_str("</text>");
    }
}

struct Theme<'a> {
    edge: &'a str,
    arrow: &'a str,
    border: &'a str,
    text: &'a str,
    font: &'a str,
    edge_width: f64,
    border_width: f64,
}
impl<'a> Theme<'a> {
    fn new(chart: &'a Architecture) -> Self {
        const TREB: &str = "\"trebuchet ms\", verdana, arial, sans-serif";
        const ARIAL: &str = "arial, sans-serif";
        const RECURSIVE: &str = "\"Recursive Variable\", arial, sans-serif";
        let (edge, border, text, font) = match chart.config.theme.as_deref() {
            Some("dark") => ("lightgrey", "#cccccc", "#ccc", TREB),
            Some("base") => ("#777", "#000", "#333", TREB),
            Some("forest") => (
                "#000000",
                "hsl(78.1578947368, 18.4615384615%, 64.5098039216%)",
                "#000000",
                TREB,
            ),
            Some("neutral") => ("#666", "hsl(0, 0%, 83.3333333333%)", "#000000", TREB),
            Some("neo") => ("#000000", "hsl(0, 0%, 70%)", "#333", ARIAL),
            Some("neo-dark") => ("#cccccc", "#cccccc", "#ccc", ARIAL),
            Some("redux" | "redux-color") => (
                "#000000",
                "hsl(247.5, 0%, 9.2156862745%)",
                "#28253D",
                RECURSIVE,
            ),
            Some("redux-dark" | "redux-dark-color") => ("#cccccc", "#cccccc", "#ccc", RECURSIVE),
            _ => ("#333333", "hsl(240, 60%, 86.2745098039%)", "#333", TREB),
        };
        let variables = chart.config.lookup("architecture", "themeVariables");
        let get = |key| variables.and_then(|v| v.get(key));
        let color = |key, fallback| {
            get(key)
                .and_then(Value::as_str)
                .and_then(safe_css_value)
                .unwrap_or(fallback)
        };
        let width = |key, fallback| {
            get(key)
                .and_then(Value::as_f64)
                .filter(|n| (0.0..=100.0).contains(n))
                .unwrap_or(fallback)
        };
        Self {
            edge: color("archEdgeColor", edge),
            arrow: color("archEdgeArrowColor", edge),
            border: color("archGroupBorderColor", border),
            text: color("textColor", text),
            font: get("fontFamily").and_then(Value::as_str).unwrap_or(font),
            edge_width: width("archEdgeWidth", 3.0),
            border_width: width("archGroupBorderWidth", 2.0),
        }
    }
}
