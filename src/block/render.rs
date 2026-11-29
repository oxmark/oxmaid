use super::{Block, Direction, Edge, Node, Shape};
use crate::config::Value;
use crate::svg::{esc, num, safe_css_value};
use crate::text::{split_breaks, trebuchet_width};
use crate::RenderOptions;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Copy, Default)]
struct Size {
    w: f64,
    h: f64,
}
#[derive(Clone, Copy, Default)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Rect {
    fn cx(self) -> f64 {
        self.x + self.w / 2.0
    }
    fn cy(self) -> f64 {
        self.y + self.h / 2.0
    }
    fn clip(self, other: Self) -> (f64, f64) {
        let dx = other.cx() - self.cx();
        let dy = other.cy() - self.cy();
        let scale = (2.0 * dx.abs() / self.w.max(1.0))
            .max(2.0 * dy.abs() / self.h.max(1.0))
            .max(1e-8);
        (self.cx() + dx / scale, self.cy() + dy / scale)
    }
}

#[derive(Default)]
struct Grid {
    placements: Vec<(usize, Rect)>,
    size: Size,
}

/// Renders block cells, nested grids and their edges.
pub fn render(diagram: &Block, options: &RenderOptions) -> String {
    let option = |key| diagram.config.lookup("block", key);
    let padding = option("padding")
        .and_then(Value::as_f64)
        .filter(|v| (0.0..=1000.0).contains(v))
        .unwrap_or(8.0);
    let font_size = option("fontSize")
        .and_then(Value::as_f64)
        .filter(|v| (1.0..=1000.0).contains(v))
        .unwrap_or(16.0);
    let responsive = option("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let vars = diagram
        .config
        .raw
        .as_ref()
        .and_then(|raw| raw.get("themeVariables"));
    let color = |key, default| {
        vars.and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .and_then(safe_css_value)
            .unwrap_or(default)
    };
    let dark = matches!(
        diagram.config.theme.as_deref(),
        Some("dark" | "neo-dark" | "redux-dark" | "redux-dark-color")
    );
    let fill = color("mainBkg", if dark { "#1f2020" } else { "#ececff" });
    let border = color("nodeBorder", if dark { "#ccc" } else { "#9370db" });
    let line = color("lineColor", if dark { "#ccc" } else { "#333" });
    let ink = color("textColor", if dark { "#eee" } else { "#333" });
    let cluster = color("clusterBkg", if dark { "#2a2a2a" } else { "#ffffde" });
    let font = vars
        .and_then(|v| v.get("fontFamily"))
        .and_then(Value::as_str)
        .unwrap_or("\"trebuchet ms\",verdana,arial,sans-serif");
    let mut children = vec![Vec::<usize>::new(); diagram.nodes.len() + 1];
    for (index, node) in diagram.nodes.iter().enumerate() {
        let parent = node
            .parent
            .filter(|&node| node < index)
            .map_or(0, |node| node + 1);
        children[parent].push(index);
    }
    let mut sizes: Vec<Size> = diagram
        .nodes
        .iter()
        .map(|node| natural_size(node, font_size, padding))
        .collect();
    let mut grids: Vec<Grid> = (0..children.len()).map(|_| Grid::default()).collect();
    for index in (0..children.len()).rev() {
        let columns = if index == 0 {
            diagram.columns
        } else {
            diagram.nodes[index - 1].columns
        };
        let grid = layout(&children[index], columns, padding, &diagram.nodes, &sizes);
        if index > 0 && diagram.nodes[index - 1].shape == Shape::Composite {
            let size = &mut sizes[index - 1];
            size.w = size.w.max(grid.size.w + padding * 2.0);
            size.h = size.h.max(grid.size.h + padding * 2.0);
        }
        grids[index] = grid;
    }
    let width = grids[0].size.w + 10.0;
    let height = grids[0].size.h + 10.0;
    let mut rects = vec![Rect::default(); diagram.nodes.len()];
    for (index, grid) in grids.iter().enumerate() {
        let (x, y) = if index == 0 {
            (0.0, 0.0)
        } else {
            (rects[index - 1].x + padding, rects[index - 1].y + padding)
        };
        for &(child, mut rect) in &grid.placements {
            rect.x += x;
            rect.y += y;
            rects[child] = rect;
        }
    }
    let safe_id: String = options
        .id_prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{}" viewBox="-5 -5 {} {}" role="graphics-document document" aria-roledescription="block" font-family="{}" font-size="{}""#,
        esc(&options.id_prefix),
        num(width),
        num(height),
        esc(font),
        num(font_size)
    );
    if responsive {
        let _ = write!(svg, r#" width="100%" style="max-width: {}px;""#, num(width));
    } else {
        let _ = write!(
            svg,
            r#" width="{}" height="{}""#,
            num(width),
            num(height + 1.0)
        );
    }
    svg.push('>');
    if let Some(title) = &diagram.config.title {
        let _ = write!(svg, "<title>{}</title>", esc(title));
    }
    svg.push_str("<defs>");
    for (name, path) in [
        ("point", "M0 0 L10 5 L0 10 Z"),
        ("circle", "M5 1 A4 4 0 1 1 4.99 1 Z"),
        ("cross", "M1 1 L9 9 M9 1 L1 9"),
    ] {
        let fill = if name == "cross" { "none" } else { line };
        let _ = write!(
            svg,
            r#"<marker id="block-{safe_id}-{name}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="{path}" fill="{}" stroke="{}"/></marker>"#,
            esc(fill),
            esc(line)
        );
    }
    svg.push_str(r#"</defs><g class="block">"#);
    let mut ids = BTreeMap::new();
    for (index, node) in diagram.nodes.iter().enumerate() {
        if node.shape == Shape::Space {
            continue;
        }
        ids.entry(node.id.as_str()).or_insert(index);
        let prop = |key: &str| {
            node.style
                .get(key)
                .or_else(|| {
                    node.classes.iter().rev().find_map(|class| {
                        diagram
                            .classes
                            .get(class)
                            .and_then(|values| values.get(key))
                    })
                })
                .or_else(|| {
                    diagram
                        .classes
                        .get("default")
                        .and_then(|values| values.get(key))
                })
                .and_then(|value| safe_css_value(value))
        };
        let fill = prop("fill").unwrap_or(if node.shape == Shape::Composite {
            cluster
        } else {
            fill
        });
        let stroke = prop("stroke").unwrap_or(border);
        let thickness = prop("stroke-width").unwrap_or("1");
        let label_ink = prop("color").unwrap_or(ink);
        let classes = node.classes.join(" ");
        let rect = rects[index];
        let _ = write!(
            svg,
            r#"<g class="node {}" id="{}-block-{index}" data-id="{}" fill="{}" stroke="{}" stroke-width="{}">"#,
            esc(&classes),
            esc(&options.id_prefix),
            esc(&node.id),
            esc(fill),
            esc(stroke),
            esc(thickness)
        );
        draw_shape(&mut svg, node, rect);
        if !node.label.is_empty() {
            let font = prop("font-size")
                .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok())
                .filter(|v| (1.0..=1000.0).contains(v))
                .unwrap_or(font_size);
            let y = if node.shape == Shape::Composite {
                rect.y + font / 2.0 + padding / 2.0
            } else {
                rect.cy()
            };
            label(
                &mut svg,
                "label",
                &node.label,
                rect.cx(),
                y,
                font,
                label_ink,
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str(r#"<g class="edges">"#);
    for (index, edge) in diagram.edges.iter().enumerate() {
        let Some((&from, &to)) = ids.get(edge.from.as_str()).zip(ids.get(edge.to.as_str())) else {
            continue;
        };
        draw_edge(
            &mut svg,
            edge,
            index,
            rects[from],
            rects[to],
            line,
            &safe_id,
        );
    }
    svg.push_str("</g></g></svg>");
    svg
}

fn natural_size(node: &Node, font: f64, padding: f64) -> Size {
    if node.shape == Shape::Space {
        return Size::default();
    }
    let lines = label_lines(&node.label);
    let w = lines
        .iter()
        .map(|line| trebuchet_width(line, font))
        .fold(0.0, f64::max)
        + padding * 2.0;
    let h = font * 1.5 * lines.len().max(1) as f64 + 2.0 * padding;
    match node.shape {
        Shape::Circle | Shape::DoubleCircle => {
            let d = w.hypot(h);
            Size { w: d, h: d }
        }
        Shape::Diamond => {
            let d = w + h;
            Size { w: d, h: d }
        }
        Shape::Hexagon
        | Shape::Flag
        | Shape::LeanLeft
        | Shape::LeanRight
        | Shape::Trapezoid
        | Shape::InvertedTrapezoid
        | Shape::Arrow => Size { w: w + font, h },
        Shape::Cylinder => Size {
            w: w + font * 0.5,
            h: h + font * 0.5,
        },
        _ => Size {
            w: w.max(font * 2.0),
            h,
        },
    }
}

fn layout(
    children: &[usize],
    columns: Option<usize>,
    pad: f64,
    nodes: &[Node],
    sizes: &[Size],
) -> Grid {
    let columns = columns.unwrap_or(usize::MAX).max(1);
    let mut rows = vec![0.0_f64];
    let mut placements = Vec::new();
    let mut col = 0usize;
    let mut row = 0usize;
    let mut unit = 24.0_f64;
    for &i in children {
        let wanted = nodes[i].span.clamp(1, 10_000);
        let consumed = wanted.min(columns - col);
        if nodes[i].shape != Shape::Space {
            let needed = (sizes[i].w - (wanted - 1) as f64 * pad) / wanted as f64;
            unit = unit.max(needed);
        }
        rows[row] = rows[row].max(sizes[i].h);
        placements.push((i, row, col, wanted));
        col += consumed;
        if col == columns {
            col = 0;
            row += 1;
            rows.push(0.0);
        }
    }
    let mut row_y = Vec::with_capacity(rows.len());
    let mut offset = 0.0;
    for &height in &rows {
        row_y.push(offset);
        offset += height + pad;
    }
    let mut result = Grid::default();
    for (i, row, col, span) in placements {
        let w = span as f64 * (unit + pad) - pad;
        let h = sizes[i].h;
        let x = col as f64 * (unit + pad);
        let y = row_y[row] + (rows[row] - h) / 2.0;
        result.placements.push((i, Rect { x, y, w, h }));
        result.size.w = result.size.w.max(x + w);
        result.size.h = result.size.h.max(y + h);
    }
    result
}

fn label_lines(text: &str) -> Vec<&str> {
    split_breaks(text)
        .into_iter()
        .flat_map(|line| line.split('\n'))
        .collect()
}

fn label(svg: &mut String, class: &str, text: &str, x: f64, y: f64, font: f64, ink: &str) {
    let lines = label_lines(text);
    let first = y - (lines.len().saturating_sub(1) as f64) * font * 0.6;
    let _ = write!(
        svg,
        r#"<text class="{class}" text-anchor="middle" dominant-baseline="middle" font-size="{}" fill="{}" stroke="none">"#,
        num(font),
        esc(ink)
    );
    for (i, line) in lines.iter().enumerate() {
        let _ = write!(
            svg,
            r#"<tspan x="{}" y="{}">{}</tspan>"#,
            num(x),
            num(first + font * 1.2 * i as f64),
            esc(line)
        );
    }
    svg.push_str("</text>");
}

fn draw_shape(svg: &mut String, node: &Node, r: Rect) {
    let x = r.x;
    let y = r.y;
    let w = r.w;
    let h = r.h;
    let x1 = x + w;
    let y1 = y + h;
    let cx = r.cx();
    let cy = r.cy();
    let s = (w / 5.0).min(h / 4.0);
    let polygon = |svg: &mut String, points: &[(f64, f64)]| {
        svg.push_str(r#"<polygon class="label-container" points=""#);
        for (i, (x, y)) in points.iter().enumerate() {
            if i > 0 {
                svg.push(' ');
            }
            let _ = write!(svg, "{},{}", num(*x), num(*y));
        }
        svg.push_str("\"/>");
    };
    match node.shape {
        Shape::Circle | Shape::DoubleCircle => {
            let radius = w.min(h) / 2.0;
            let _ = write!(
                svg,
                r#"<circle class="label-container" cx="{}" cy="{}" r="{}"/>"#,
                num(cx),
                num(cy),
                num(radius)
            );
            if node.shape == Shape::DoubleCircle {
                let _ = write!(
                    svg,
                    r#"<circle cx="{}" cy="{}" r="{}" fill="none"/>"#,
                    num(cx),
                    num(cy),
                    num((radius - 4.0).max(0.0))
                );
            }
        }
        Shape::Diamond => polygon(svg, &[(cx, y), (x1, cy), (cx, y1), (x, cy)]),
        Shape::Hexagon => polygon(
            svg,
            &[
                (x + s, y),
                (x1 - s, y),
                (x1, cy),
                (x1 - s, y1),
                (x + s, y1),
                (x, cy),
            ],
        ),
        Shape::Flag => polygon(svg, &[(x + s, y), (x1, y), (x1, y1), (x + s, y1), (x, cy)]),
        Shape::LeanRight => polygon(svg, &[(x + s, y), (x1, y), (x1 - s, y1), (x, y1)]),
        Shape::LeanLeft => polygon(svg, &[(x, y), (x1 - s, y), (x1, y1), (x + s, y1)]),
        Shape::Trapezoid => polygon(svg, &[(x + s, y), (x1 - s, y), (x1, y1), (x, y1)]),
        Shape::InvertedTrapezoid => polygon(svg, &[(x, y), (x1, y), (x1 - s, y1), (x + s, y1)]),
        Shape::Arrow => {
            let mut p = Vec::new();
            let up = node.directions.contains(&Direction::Up);
            let right = node.directions.contains(&Direction::Right);
            let down = node.directions.contains(&Direction::Down);
            let left = node.directions.contains(&Direction::Left);
            let xd = if right { s } else { 0.0 };
            let xl = if left { s } else { 0.0 };
            let yd = if down { s } else { 0.0 };
            let yu = if up { s } else { 0.0 };
            p.push((x + xl, y + yu));
            if up {
                p.extend([(cx - 2.0 * s, y + yu), (cx, y), (cx + 2.0 * s, y + yu)]);
            }
            p.push((x1 - xd, y + yu));
            if right {
                p.push((x1, cy));
            }
            p.push((x1 - xd, y1 - yd));
            if down {
                p.extend([(cx + 2.0 * s, y1 - yd), (cx, y1), (cx - 2.0 * s, y1 - yd)]);
            }
            p.push((x + xl, y1 - yd));
            if left {
                p.push((x, cy));
            }
            polygon(svg, &p);
        }
        Shape::Cylinder => {
            let _ = write!(
                svg,
                r#"<path class="label-container" d="M {} {} a {} {} 0 0 1 {} 0 v {} a {} {} 0 0 1 {} 0 Z"/><ellipse cx="{}" cy="{}" rx="{}" ry="{}" fill="none"/>"#,
                num(x),
                num(y + s),
                num(w / 2.0),
                num(s),
                num(w),
                num((h - 2.0 * s).max(0.0)),
                num(w / 2.0),
                num(s),
                num(-w),
                num(cx),
                num(y + s),
                num(w / 2.0),
                num(s)
            );
        }
        _ => {
            let rounding = match node.shape {
                Shape::Round => 5.0,
                Shape::Stadium => h / 2.0,
                _ => 0.0,
            };
            let _ = write!(
                svg,
                r#"<rect class="label-container" x="{}" y="{}" width="{}" height="{}" rx="{}"/>"#,
                num(x),
                num(y),
                num(w),
                num(h),
                num(rounding)
            );
            if node.shape == Shape::Subroutine {
                let _ = write!(
                    svg,
                    r#"<path d="M {} {} V {} M {} {} V {}" fill="none"/>"#,
                    num(x + 7.0),
                    num(y),
                    num(y1),
                    num(x1 - 7.0),
                    num(y),
                    num(y1)
                );
            }
        }
    }
}

fn draw_edge(
    svg: &mut String,
    edge: &Edge,
    index: usize,
    from: Rect,
    to: Rect,
    color: &str,
    prefix: &str,
) {
    if edge.operator.contains('~') {
        return;
    }
    let (x, y) = from.clip(to);
    let (x1, y1) = to.clip(from);
    let label_x = (x + x1) / 2.0;
    let label_y = (y + y1) / 2.0;
    let d = if edge.from == edge.to {
        let start = from.x + from.w;
        format!(
            "M {} {} C {} {} {} {} {} {}",
            num(start),
            num(y - 5.0),
            num(start + 30.0),
            num(y - 30.0),
            num(start + 30.0),
            num(y + 30.0),
            num(start),
            num(y + 5.0)
        )
    } else {
        format!("M {} {} L {} {}", num(x), num(y), num(x1), num(y1))
    };
    let dashed = if edge.operator.contains('.') {
        r#" stroke-dasharray="3 3""#
    } else {
        ""
    };
    let bold = if edge.operator.contains('=') { 3 } else { 1 };
    let _ = write!(
        svg,
        r#"<path class="edgePath" id="block-{prefix}-edge-{index}" d="{d}" stroke="{}" stroke-width="{bold}" fill="none"{dashed}"#,
        esc(color)
    );
    for (side, tail) in [
        ("start", edge.operator.chars().next()),
        ("end", edge.operator.chars().next_back()),
    ] {
        let marker = match tail {
            Some('<' | '>') => "point",
            Some('x') => "cross",
            Some('o') => "circle",
            _ => continue,
        };
        let _ = write!(svg, r#" marker-{side}="url(#block-{prefix}-{marker})""#);
    }
    svg.push_str("/>");
    if let Some(text) = &edge.label {
        label(svg, "edgeLabel", text, label_x, label_y, 14.0, color);
    }
}
