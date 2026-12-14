//! Flowchart to SVG.

use std::fmt::Write;

use super::{Arrow, Direction, EdgeEnd, Flowchart, LabelType, Node, NodeShape, Stroke, StyleProp};
use crate::elk::{self, End, GCluster, GEdge, GNode, Graph, Spacing};
use crate::layout::{self, LayoutCluster, LayoutConfig, LayoutEdge, LayoutNode, Point};
use crate::svg::{esc, num, safe_css_value};
use crate::text::{self, FontStyle, TextBox};
use crate::RenderOptions;

/// Padding between a label and its shape (Mermaid's flowchart `padding`).
const NODE_PADDING: f64 = 15.0;
const EDGE_LABEL_PADDING: f64 = 4.0;
const CLUSTER_PADDING: f64 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn around(c: Point, w: f64, h: f64) -> Self {
        Self {
            x0: c.x - w / 2.0,
            y0: c.y - h / 2.0,
            x1: c.x + w / 2.0,
            y1: c.y + h / 2.0,
        }
    }

    fn union(self, o: Rect) -> Rect {
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    fn contains(&self, p: Point) -> bool {
        p.x > self.x0 && p.x < self.x1 && p.y > self.y0 && p.y < self.y1
    }
}

/// Cuts the start of a route at the border of `r`: drops the points inside
/// it and ends the route where it leaves the box.
fn trim_start(pts: &mut Vec<Point>, r: &Rect) {
    let Some(k) = pts.iter().position(|p| !r.contains(*p)) else {
        return;
    };
    if k == 0 {
        return;
    }
    let (mut a, mut b) = (pts[k - 1], pts[k]);
    for _ in 0..40 {
        let m = Point {
            x: (a.x + b.x) / 2.0,
            y: (a.y + b.y) / 2.0,
        };
        if r.contains(m) {
            a = m;
        } else {
            b = m;
        }
    }
    pts.splice(0..k, [b]);
}

type MarkdownLine = Vec<(String, FontStyle)>;

enum LabelLines {
    Plain(Vec<String>),
    Markdown(Vec<MarkdownLine>),
}

struct Label {
    width: f64,
    height: f64,
    lines: LabelLines,
}

impl Label {
    fn new(label: &str, ty: LabelType, fs: f64, lh: f64, swimlane: bool) -> Self {
        if !swimlane || ty != LabelType::Markdown || label.is_empty() {
            let TextBox {
                width,
                height,
                lines,
            } = text::measure(label, fs, lh);
            return Self {
                width,
                height,
                lines: LabelLines::Plain(lines),
            };
        }

        let mut lines = vec![Vec::new()];
        for segment in super::neo::parse_markdown(label) {
            match segment {
                super::neo::Seg::Text(text, style) => {
                    lines.last_mut().expect("line exists").push((text, style));
                }
                super::neo::Seg::Break => lines.push(Vec::new()),
                super::neo::Seg::Tag(_) => {}
            }
        }
        let width = lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|(run, style)| text::arial_width(run, fs, *style))
                    .sum::<f64>()
            })
            .fold(0.0, f64::max);
        Self {
            width,
            height: lines.len() as f64 * lh,
            lines: LabelLines::Markdown(lines),
        }
    }

    fn write(&self, out: &mut String, c: Point, lh: f64, color: &str) {
        let lines = match &self.lines {
            LabelLines::Plain(lines) => return text_block(out, c, lines, lh, color),
            LabelLines::Markdown(lines) => lines,
        };
        let y0 = c.y - (lines.len() - 1) as f64 * lh / 2.0;
        let _ = write!(
            out,
            r#"<text text-anchor="middle" dominant-baseline="central" xml:space="preserve" fill="{}">"#,
            esc(color)
        );
        for (i, line) in lines.iter().enumerate() {
            let _ = write!(
                out,
                r#"<tspan x="{}" y="{}">"#,
                num(c.x),
                num(y0 + i as f64 * lh)
            );
            for (run, style) in line {
                let attrs = match style {
                    FontStyle::Regular => "",
                    FontStyle::Bold | FontStyle::BoldItalic => r#" font-weight="bold""#,
                    FontStyle::Italic => r#" font-style="italic""#,
                };
                if attrs.is_empty() {
                    out.push_str(&esc(run));
                } else {
                    let _ = write!(out, "<tspan{attrs}>{}</tspan>", esc(run));
                }
            }
            out.push_str("</tspan>");
        }
        out.push_str("</text>");
    }
}

struct NodeBox {
    w: f64,
    h: f64,
    text: Label,
    shape: NodeShape,
}

fn node_box(node: &Node, font_size: f64, line_height: f64, swimlane: bool) -> NodeBox {
    let text = Label::new(
        &node.label,
        node.label_type,
        font_size,
        line_height,
        swimlane,
    );
    let tw = text.width.max(font_size * 0.5);
    let th = text.height.max(line_height);
    let (w, h) = (tw + 2.0 * NODE_PADDING, th + 2.0 * NODE_PADDING);
    let shape = if swimlane {
        match node.shape {
            NodeShape::LinedCylinder | NodeShape::DataStore => NodeShape::Cylinder,
            NodeShape::SmallCircle | NodeShape::FilledCircle | NodeShape::FramedCircle => {
                NodeShape::Circle
            }
            shape => shape,
        }
    } else {
        node.shape
    };
    let (w, h) = match shape {
        NodeShape::Rect | NodeShape::Rounded => (w, h),
        NodeShape::Stadium => (w + h / 2.0, h),
        NodeShape::Subroutine => (w + 16.0, h),
        NodeShape::Cylinder => (w, h + cylinder_ry(w)),
        NodeShape::Circle => {
            let d = w.max(h);
            (d, d)
        }
        NodeShape::DoubleCircle => {
            let d = w.max(h) + 10.0;
            (d, d)
        }
        NodeShape::Diamond => {
            let s = w + h;
            (s, s)
        }
        NodeShape::Hexagon => (w + h / 2.0, h),
        NodeShape::Odd => (w + h / 4.0, h),
        NodeShape::LeanRight
        | NodeShape::LeanLeft
        | NodeShape::TrapezoidBottom
        | NodeShape::TrapezoidTop => (w + h / 3.0, h),
        _ => (w, h),
    };
    NodeBox { w, h, text, shape }
}

fn cylinder_ry(w: f64) -> f64 {
    (w / 2.0) / (2.5 + w / 50.0)
}

/// Point where the segment from the node center towards `toward` leaves the shape.
fn clip(shape: NodeShape, c: Point, w: f64, h: f64, toward: Point) -> Point {
    let (dx, dy) = (toward.x - c.x, toward.y - c.y);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let t = match shape {
        NodeShape::Circle | NodeShape::DoubleCircle => (w / 2.0) / dx.hypot(dy),
        NodeShape::Diamond => 1.0 / (dx.abs() / (w / 2.0) + dy.abs() / (h / 2.0)),
        _ => {
            let tx = if dx != 0.0 {
                (w / 2.0) / dx.abs()
            } else {
                f64::INFINITY
            };
            let ty = if dy != 0.0 {
                (h / 2.0) / dy.abs()
            } else {
                f64::INFINITY
            };
            tx.min(ty)
        }
    };
    let t = t.min(1.0);
    Point {
        x: c.x + dx * t,
        y: c.y + dy * t,
    }
}

fn linear_path(pts: &[Point]) -> String {
    let mut path = String::new();
    for (i, p) in pts.iter().enumerate() {
        let command = if i == 0 { "M" } else { "L" };
        let _ = write!(path, "{command}{},{}", num(p.x), num(p.y));
    }
    path
}

/// SVG path through `pts` with d3's `curveBasis` (Mermaid's default curve).
fn basis_path(pts: &[Point]) -> String {
    if pts.len() < 3 {
        return linear_path(pts);
    }
    let mut d = String::new();
    let bezier = |d: &mut String, p0: Point, p1: Point, p: Point| {
        let _ = write!(
            d,
            "C{},{},{},{},{},{}",
            num((2.0 * p0.x + p1.x) / 3.0),
            num((2.0 * p0.y + p1.y) / 3.0),
            num((p0.x + 2.0 * p1.x) / 3.0),
            num((p0.y + 2.0 * p1.y) / 3.0),
            num((p0.x + 4.0 * p1.x + p.x) / 6.0),
            num((p0.y + 4.0 * p1.y + p.y) / 6.0)
        );
    };
    let _ = write!(d, "M{},{}", num(pts[0].x), num(pts[0].y));
    let (p0, p1) = (pts[0], pts[1]);
    let _ = write!(
        d,
        "L{},{}",
        num((5.0 * p0.x + p1.x) / 6.0),
        num((5.0 * p0.y + p1.y) / 6.0)
    );
    for i in 2..pts.len() {
        bezier(&mut d, pts[i - 2], pts[i - 1], pts[i]);
    }
    let (a, b) = (pts[pts.len() - 2], pts[pts.len() - 1]);
    bezier(&mut d, a, b, b);
    let _ = write!(d, "L{},{}", num(b.x), num(b.y));
    d
}

struct Paint {
    fill: String,
    stroke: String,
    stroke_width: String,
    dash: Option<String>,
    color: String,
}

fn node_paint(fc: &Flowchart, node: &Node, o: &RenderOptions) -> Paint {
    paint(
        fc,
        &node.classes,
        &node.styles,
        &o.theme.node_fill,
        &o.theme.node_stroke,
        &o.theme.text,
    )
}

fn paint(
    fc: &Flowchart,
    classes: &[String],
    styles: &[StyleProp],
    fill: &str,
    stroke: &str,
    color: &str,
) -> Paint {
    let mut p = Paint {
        fill: fill.into(),
        stroke: stroke.into(),
        stroke_width: "1".into(),
        dash: None,
        color: color.into(),
    };
    let class_styles = std::iter::once("default")
        .chain(classes.iter().map(String::as_str))
        .filter_map(|name| fc.class_defs.iter().find(|c| c.name == name))
        .flat_map(|c| c.styles.iter());
    for (k, v) in class_styles.chain(styles) {
        let Some(v) = safe_css_value(v) else { continue };
        match k.as_str() {
            "fill" => p.fill = v.into(),
            "stroke" => p.stroke = v.into(),
            "stroke-width" => p.stroke_width = v.into(),
            "stroke-dasharray" => p.dash = Some(v.into()),
            "color" => p.color = v.into(),
            _ => {}
        }
    }
    p
}

fn text_block(out: &mut String, c: Point, lines: &[String], line_height: f64, color: &str) {
    if lines.is_empty() {
        return;
    }
    let y0 = c.y - (lines.len() - 1) as f64 * line_height / 2.0;
    let _ = write!(
        out,
        r#"<text text-anchor="middle" dominant-baseline="central" fill="{}">"#,
        esc(color)
    );
    for (i, line) in lines.iter().enumerate() {
        let _ = write!(
            out,
            r#"<tspan x="{}" y="{}">{}</tspan>"#,
            num(c.x),
            num(y0 + i as f64 * line_height),
            esc(line)
        );
    }
    out.push_str("</text>");
}

fn polygon(points: &[(f64, f64)]) -> String {
    let pts: Vec<String> = points
        .iter()
        .map(|(x, y)| format!("{},{}", num(*x), num(*y)))
        .collect();
    format!(r#"<polygon points="{}""#, pts.join(" "))
}

fn slanted_outline(shape: NodeShape, x: f64, y: f64, w: f64, h: f64) -> [(f64, f64); 4] {
    let k = h / 3.0;
    let (top_left, top_right, bottom_left, bottom_right) = match shape {
        NodeShape::LeanRight => (k, 0.0, 0.0, k),
        NodeShape::LeanLeft => (0.0, k, k, 0.0),
        NodeShape::TrapezoidBottom => (k, k, 0.0, 0.0),
        NodeShape::TrapezoidTop => (0.0, 0.0, k, k),
        _ => unreachable!("expected a parallelogram or trapezoid"),
    };
    [
        (x + top_left, y),
        (x + w - top_right, y),
        (x + w - bottom_right, y + h),
        (x + bottom_left, y + h),
    ]
}

fn slanted_extent(shape: NodeShape, w: f64, h: f64, vertical: bool, d: f64, forward: bool) -> f64 {
    let points = slanted_outline(shape, -w / 2.0, -h / 2.0, w, h);
    let axes = |(x, y)| if vertical { (y, x) } else { (x, y) };
    let sign = if forward { 1.0 } else { -1.0 };
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
        .filter_map(|(p, q)| {
            let ((a, b), (c, e)) = (axes(p), axes(q));
            if d < b.min(e) || d > b.max(e) {
                return None;
            }
            Some(if b == e {
                (sign * a).max(sign * c)
            } else {
                sign * (a + (c - a) * (d - b) / (e - b))
            })
        })
        .fold(0.0, f64::max)
}

fn shape_svg(
    shape: NodeShape,
    c: Point,
    w: f64,
    h: f64,
    paint_attrs: &str,
    swimlane: bool,
) -> String {
    let (x, y) = (c.x - w / 2.0, c.y - h / 2.0);
    let rect = |rx: f64| {
        format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}"{paint_attrs}/>"#,
            num(x),
            num(y),
            num(w),
            num(h),
            num(rx)
        )
    };
    match shape {
        NodeShape::Rect => rect(0.0),
        NodeShape::Rounded => rect(5.0),
        NodeShape::Stadium => rect(h / 2.0),
        NodeShape::Subroutine => format!(
            r#"{}<path d="M{},{}V{}M{},{}V{}" {}{paint_attrs}/>"#,
            rect(0.0),
            num(x + 8.0),
            num(y),
            num(y + h),
            num(x + w - 8.0),
            num(y),
            num(y + h),
            if swimlane {
                r#"style="fill:none""#
            } else {
                r#"fill="none""#
            }
        ),
        NodeShape::Cylinder => {
            let rx = w / 2.0;
            let ry = cylinder_ry(w);
            let body = h - 2.0 * ry;
            format!(
                r#"<path d="M{x0},{y0}a{rx},{ry} 0 0 0 {w},0a{rx},{ry} 0 0 0 -{w},0l0,{body}a{rx},{ry} 0 0 0 {w},0l0,-{body}"{paint_attrs}/>"#,
                x0 = num(x),
                y0 = num(y + ry),
                rx = num(rx),
                ry = num(ry),
                w = num(w),
                body = num(body)
            )
        }
        NodeShape::Circle => {
            format!(
                r#"<circle cx="{}" cy="{}" r="{}"{paint_attrs}/>"#,
                num(c.x),
                num(c.y),
                num(w / 2.0)
            )
        }
        NodeShape::DoubleCircle => format!(
            r#"<circle cx="{cx}" cy="{cy}" r="{}"{paint_attrs}/><circle cx="{cx}" cy="{cy}" r="{}"{paint_attrs}/>"#,
            num(w / 2.0),
            num(w / 2.0 - 5.0),
            cx = num(c.x),
            cy = num(c.y)
        ),
        NodeShape::Ellipse if swimlane => format!(
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}"{paint_attrs}/>"#,
            num(c.x),
            num(c.y),
            num(w / 2.0),
            num(h / 2.0)
        ),
        NodeShape::Text if swimlane => String::new(),
        NodeShape::Diamond => {
            polygon(&[(c.x, y), (x + w, c.y), (c.x, y + h), (x, c.y)]) + paint_attrs + "/>"
        }
        NodeShape::Hexagon => {
            let m = h / 4.0;
            polygon(&[
                (x + m, y),
                (x + w - m, y),
                (x + w, c.y),
                (x + w - m, y + h),
                (x + m, y + h),
                (x, c.y),
            ]) + paint_attrs
                + "/>"
        }
        NodeShape::Odd => {
            polygon(&[
                (x, y),
                (x + w, y),
                (x + w, y + h),
                (x, y + h),
                (x + h / 4.0, c.y),
            ]) + paint_attrs
                + "/>"
        }
        NodeShape::LeanRight
        | NodeShape::LeanLeft
        | NodeShape::TrapezoidBottom
        | NodeShape::TrapezoidTop => {
            polygon(&slanted_outline(shape, x, y, w, h)) + paint_attrs + "/>"
        }
        _ => rect(0.0),
    }
}

fn marker_ref(prefix: &str, arrow: Arrow) -> Option<String> {
    let name = match arrow {
        Arrow::None => return None,
        Arrow::Point => "point",
        Arrow::Circle => "circle",
        Arrow::Cross => "cross",
    };
    Some(format!("url(#{}-{name})", esc(prefix)))
}

type Route = Option<(Vec<Point>, Option<Point>)>;

struct Drawing {
    centers: Vec<Point>,
    cluster_rects: Vec<Option<Rect>>,
    routes: Vec<Route>,
    bounds: Rect,
}

fn label_size(t: &TextBox) -> (f64, f64) {
    (
        t.width + 2.0 * EDGE_LABEL_PADDING,
        t.height + EDGE_LABEL_PADDING,
    )
}

fn classic_geometry(
    fc: &Flowchart,
    o: &RenderOptions,
    boxes: &[NodeBox],
    label_boxes: &[Option<TextBox>],
    titles: &[Label],
    cluster_order: &[usize],
    children: &[Vec<usize>],
) -> Drawing {
    let dir = fc.direction;
    let horizontal = dir.is_horizontal();
    let swap = |w: f64, h: f64| if horizontal { (h, w) } else { (w, h) };
    let lnodes: Vec<LayoutNode> = boxes
        .iter()
        .zip(&fc.nodes)
        .map(|(b, n)| {
            let (width, height) = swap(b.w, b.h);
            LayoutNode {
                width,
                height,
                cluster: n.subgraph,
            }
        })
        .collect();
    let lclusters: Vec<LayoutCluster> = (0..fc.subgraphs.len())
        .map(|s| LayoutCluster {
            parent: fc.subgraphs[s].parent,
            padding: CLUSTER_PADDING + titles[s].height,
            extra_top: 0.0,
            extra_bottom: 0.0,
            extra_left: 0.0,
        })
        .collect();
    // A link to a subgraph is laid out as a link to one of its nodes (the
    // last one for a source, the first one for a target), then cut at the
    // subgraph border once the boxes are known.
    let sg_members = fc.subgraph_members();
    let layout_end = |end: EdgeEnd, source: bool| match end {
        EdgeEnd::Node(i) => Some(i),
        EdgeEnd::Subgraph(s) => {
            if source {
                sg_members[s].last().copied()
            } else {
                sg_members[s].first().copied()
            }
        }
    };
    let ends: Vec<Option<(usize, usize)>> = fc
        .edges
        .iter()
        .map(|e| Some((layout_end(e.from, true)?, layout_end(e.to, false)?)))
        .collect();
    let ledges: Vec<LayoutEdge> = fc
        .edges
        .iter()
        .zip(label_boxes)
        .zip(&ends)
        .map(|((e, lb), ends)| {
            // Unresolvable ends (empty subgraph) become ignored self loops.
            let (from, to) = ends.unwrap_or((0, 0));
            LayoutEdge {
                from,
                to,
                min_len: e.length,
                label: lb.as_ref().map(|t| {
                    let (w, h) = label_size(t);
                    swap(w, h)
                }),
                rank_only: false,
                from_any: Vec::new(),
                to_any: Vec::new(),
            }
        })
        .collect();
    let cfg = LayoutConfig {
        node_sep: o.node_spacing,
        rank_sep: o.rank_spacing,
        edge_sep: 10.0,
        elk_ranks: false,
    };
    let lay = layout::layout(&lnodes, &ledges, &lclusters, &cfg);
    let (lw, lhgt) = (lay.width, lay.height);
    let tf = |p: Point| match dir {
        Direction::TopBottom => p,
        Direction::BottomTop => Point {
            x: p.x,
            y: lhgt - p.y,
        },
        Direction::LeftRight => Point { x: p.y, y: p.x },
        Direction::RightLeft => Point {
            x: lhgt - p.y,
            y: p.x,
        },
    };
    let centers: Vec<Point> = lay.nodes.iter().map(|&p| tf(p)).collect();
    let (width, height) = if horizontal { (lhgt, lw) } else { (lw, lhgt) };
    let mut bounds = Rect {
        x0: 0.0,
        y0: 0.0,
        x1: width,
        y1: height,
    };

    let mut cluster_rects: Vec<Option<Rect>> = vec![None; fc.subgraphs.len()];
    for (i, n) in fc.nodes.iter().enumerate() {
        if let Some(s) = n.subgraph.filter(|&s| s < cluster_rects.len()) {
            let r = Rect::around(centers[i], boxes[i].w, boxes[i].h);
            cluster_rects[s] = Some(cluster_rects[s].map_or(r, |b| b.union(r)));
        }
    }
    for &s in cluster_order.iter().rev() {
        let r = children[s]
            .iter()
            .filter_map(|&c| cluster_rects[c])
            .fold(cluster_rects[s], |outer, child| {
                Some(outer.map_or(child, |b| b.union(child)))
            });
        cluster_rects[s] = r.map(|r| Rect {
            x0: r.x0 - CLUSTER_PADDING,
            y0: r.y0 - CLUSTER_PADDING - titles[s].height,
            x1: r.x1 + CLUSTER_PADDING,
            y1: r.y1 + CLUSTER_PADDING,
        });
    }
    for r in cluster_rects.iter().flatten() {
        bounds = bounds.union(*r);
    }

    let routes = fc
        .edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (from, to) = ends[i]?;
            let route = &lay.edges[i];
            let mut pts: Vec<Point> = route.points.iter().map(|&p| tf(p)).collect();
            if let EdgeEnd::Subgraph(s) = e.from {
                if let Some(r) = cluster_rects[s] {
                    trim_start(&mut pts, &r);
                }
            }
            if let EdgeEnd::Subgraph(s) = e.to {
                if let Some(r) = cluster_rects[s] {
                    pts.reverse();
                    trim_start(&mut pts, &r);
                    pts.reverse();
                }
            }
            if pts.len() >= 2 {
                let n = pts.len();
                if let EdgeEnd::Node(_) = e.from {
                    pts[0] = clip(
                        fc.nodes[from].shape,
                        pts[0],
                        boxes[from].w,
                        boxes[from].h,
                        pts[1],
                    );
                }
                if let EdgeEnd::Node(_) = e.to {
                    pts[n - 1] = clip(
                        fc.nodes[to].shape,
                        pts[n - 1],
                        boxes[to].w,
                        boxes[to].h,
                        pts[n - 2],
                    );
                }
            }
            Some((pts, route.label.map(tf)))
        })
        .collect();
    Drawing {
        centers,
        cluster_rects,
        routes,
        bounds,
    }
}

fn lane_geometry(
    fc: &Flowchart,
    o: &RenderOptions,
    boxes: &[NodeBox],
    label_boxes: &[Option<TextBox>],
    titles: &[Label],
) -> elk::Geometry {
    let nodes: Vec<_> = boxes
        .iter()
        .zip(&fc.nodes)
        .map(|(node, data)| GNode {
            w: node.w,
            h: node.h,
            cluster: data.subgraph,
        })
        .collect();
    let end = |e: EdgeEnd| match e {
        EdgeEnd::Node(i) => End::Node(i),
        EdgeEnd::Subgraph(i) => End::Cluster(i),
    };
    let edges: Vec<_> = fc
        .edges
        .iter()
        .zip(label_boxes)
        .map(|(edge, label)| GEdge {
            from: end(edge.from),
            to: end(edge.to),
            min_len: edge.length,
            label: label.as_ref().map(label_size),
        })
        .collect();
    let clusters: Vec<_> = fc
        .subgraphs
        .iter()
        .zip(titles)
        .map(|(cluster, title)| GCluster {
            parent: cluster.parent,
            title: (title.width, title.height),
        })
        .collect();
    let extent = |i: usize, w: f64, h: f64, vertical: bool, offset: f64, forward: bool| {
        let half = if vertical { h / 2.0 } else { w / 2.0 };
        let cross = if vertical { w / 2.0 } else { h / 2.0 };
        match boxes[i].shape {
            NodeShape::Circle | NodeShape::DoubleCircle => {
                (half * half - offset * offset).max(0.0).sqrt()
            }
            NodeShape::Ellipse => half * (1.0 - (offset / cross).powi(2)).max(0.0).sqrt(),
            NodeShape::Diamond => half * (1.0 - (offset / cross).abs()).max(0.0),
            shape @ (NodeShape::LeanRight
            | NodeShape::LeanLeft
            | NodeShape::TrapezoidBottom
            | NodeShape::TrapezoidTop) => slanted_extent(shape, w, h, vertical, offset, forward),
            NodeShape::Hexagon => {
                let inset = h / 4.0;
                if vertical {
                    half * ((cross - offset.abs()) / inset).clamp(0.0, 1.0)
                } else {
                    (half - inset * offset.abs() / cross).max(0.0)
                }
            }
            NodeShape::Stadium => {
                let radius = h / 2.0;
                let flat = w / 2.0 - radius;
                if vertical {
                    (radius * radius - (offset.abs() - flat).max(0.0).powi(2))
                        .max(0.0)
                        .sqrt()
                } else {
                    flat + (radius * radius - offset * offset).max(0.0).sqrt()
                }
            }
            NodeShape::Odd if !vertical && !forward => {
                half - h / 4.0 * (1.0 - offset.abs() / cross).max(0.0)
            }
            NodeShape::Cylinder if vertical => {
                let radius = cylinder_ry(w);
                half - radius + radius * (1.0 - (offset / cross).powi(2)).max(0.0).sqrt()
            }
            _ => half,
        }
    };
    super::swimlane_legacy::geometry(
        &Graph {
            dir: fc.direction,
            nodes: &nodes,
            edges: &edges,
            clusters: &clusters,
            spacing: Spacing {
                node: o.node_spacing,
                rank: o.rank_spacing,
                edge: 10.0,
                cluster_padding: CLUSTER_PADDING,
                title_gap: 4.0,
                margin: 0.0,
            },
            extent: &extent,
        },
        &fc.config,
    )
}

fn cluster_rect(
    out: &mut String,
    class: &str,
    rect: Rect,
    o: &RenderOptions,
    paint: Option<&Paint>,
) {
    let (fill, stroke) = paint.map_or(
        (
            o.theme.cluster_fill.as_str(),
            o.theme.cluster_stroke.as_str(),
        ),
        |p| (p.fill.as_str(), p.stroke.as_str()),
    );
    let _ = write!(
        out,
        r#"<rect{class} x="{}" y="{}" width="{}" height="{}" fill="{}" stroke="{}""#,
        num(rect.x0),
        num(rect.y0),
        num(rect.x1 - rect.x0),
        num(rect.y1 - rect.y0),
        esc(fill),
        esc(stroke)
    );
    if let Some(paint) = paint {
        let _ = write!(out, r#" stroke-width="{}""#, esc(&paint.stroke_width));
        if let Some(dash) = &paint.dash {
            let _ = write!(out, r#" stroke-dasharray="{}""#, esc(dash));
        }
    }
    out.push_str("/>");
}

pub(crate) fn render(fc: &Flowchart, o: &RenderOptions) -> String {
    let fs = o.font_size;
    let lh = fs * 1.5;
    let horizontal = fc.direction.is_horizontal();
    let swimlane = fc.config.layout.as_deref() == Some("swimlane");
    let boxes: Vec<NodeBox> = fc
        .nodes
        .iter()
        .map(|n| node_box(n, fs, lh, swimlane))
        .collect();
    let label_boxes: Vec<Option<TextBox>> = fc
        .edges
        .iter()
        .map(|e| e.label.as_ref().map(|l| text::measure(l, fs, lh)))
        .collect();
    let titles: Vec<Label> = fc
        .subgraphs
        .iter()
        .map(|sg| Label::new(&sg.title, sg.label_type, fs, lh, swimlane))
        .collect();
    // Subgraph indices are assigned when a subgraph closes. Follow parent
    // links so a reopened subgraph also gets the right geometry and paint order.
    let nclusters = fc.subgraphs.len();
    let mut children = vec![Vec::new(); nclusters + 1];
    for (s, sg) in fc.subgraphs.iter().enumerate() {
        let parent = sg.parent.filter(|&p| p < nclusters).unwrap_or(nclusters);
        children[parent].push(s);
    }
    let mut cluster_order = Vec::with_capacity(nclusters);
    let mut pending: Vec<usize> = children[nclusters].iter().rev().copied().collect();
    while let Some(s) = pending.pop() {
        cluster_order.push(s);
        pending.extend(children[s].iter().rev().copied());
    }

    let lane_layout = swimlane.then(|| lane_geometry(fc, o, &boxes, &label_boxes, &titles));
    let Drawing {
        centers,
        cluster_rects,
        routes,
        mut bounds,
    } = if let Some(geo) = &lane_layout {
        let (x0, y0, x1, y1) = geo.bounds;
        Drawing {
            centers: geo.node_rects.iter().map(elk::Rect::center).collect(),
            cluster_rects: geo
                .cluster_rects
                .iter()
                .map(|rect| {
                    rect.map(|r| Rect {
                        x0: r.x,
                        y0: r.y,
                        x1: r.x + r.w,
                        y1: r.y + r.h,
                    })
                })
                .collect(),
            routes: Vec::new(),
            bounds: Rect { x0, y0, x1, y1 },
        }
    } else {
        classic_geometry(
            fc,
            o,
            &boxes,
            &label_boxes,
            &titles,
            &cluster_order,
            &children,
        )
    };

    let prefix = &o.id_prefix;
    let line = esc(&o.theme.line);
    let mut clusters = String::new();
    for &s in &cluster_order {
        let Some(r) = cluster_rects[s] else { continue };
        let sg = &fc.subgraphs[s];
        let lane = swimlane && sg.parent.is_none();
        let paint = swimlane.then(|| {
            paint(
                fc,
                &sg.classes,
                &sg.styles,
                &o.theme.cluster_fill,
                &o.theme.cluster_stroke,
                &o.theme.text,
            )
        });
        let color = paint
            .as_ref()
            .map_or(o.theme.text.as_str(), |p| p.color.as_str());
        let classes: String = if swimlane {
            sg.classes.iter().map(|c| format!(" {}", esc(c))).collect()
        } else {
            String::new()
        };
        let (lane_class, look) = if lane {
            (" swimlane", r#" data-look="classic""#)
        } else {
            ("", "")
        };
        let _ = write!(
            clusters,
            r#"<g class="cluster{lane_class}{classes}" id="{}"{look}>"#,
            esc(&format!("{prefix}-{}", sg.id))
        );
        let title = &titles[s];
        if lane {
            let band = super::swimlane_legacy::band(horizontal, title.height);
            let (header, body) = if horizontal {
                let split = (r.x0 + band).min(r.x1);
                (Rect { x1: split, ..r }, Rect { x0: split, ..r })
            } else {
                let split = (r.y0 + band).min(r.y1);
                (Rect { y1: split, ..r }, Rect { y0: split, ..r })
            };
            cluster_rect(
                &mut clusters,
                r#" class="swimlane-body""#,
                body,
                o,
                paint.as_ref(),
            );
            cluster_rect(
                &mut clusters,
                r#" class="swimlane-title""#,
                header,
                o,
                paint.as_ref(),
            );
            let x = (header.x0 + header.x1) / 2.0;
            let y = (header.y0 + header.y1) / 2.0;
            let rotation = if horizontal { " rotate(-90)" } else { "" };
            let _ = write!(
                clusters,
                r#"<g class="swimlane-label" transform="translate({}, {}){rotation}">"#,
                num(x),
                num(y)
            );
            title.write(&mut clusters, Point::default(), lh, color);
            clusters.push_str("</g>");
        } else {
            cluster_rect(&mut clusters, "", r, o, paint.as_ref());
            let top = Point {
                x: (r.x0 + r.x1) / 2.0,
                y: r.y0 + 4.0 + title.height / 2.0,
            };
            title.write(&mut clusters, top, lh, color);
        }
        clusters.push_str("</g>");
    }

    let mut edges = String::new();
    let mut labels = String::new();
    let mut loops_per_node = vec![0usize; fc.nodes.len()];
    let hops = fc.config.lookup("swimlane", "lineHops");
    let draw_hops = hops.and_then(|v| v.as_bool()) != Some(false);
    let hop_gap = hops.and_then(|v| v.as_str()) == Some("gap");
    let default_curve = fc.default_curve.as_deref().or_else(|| {
        fc.config
            .lookup("flowchart", "curve")
            .and_then(|v| v.as_str())
    });
    for (i, e) in fc.edges.iter().enumerate() {
        let (path, label_pos) = if let Some(geo) = &lane_layout {
            let Some(pts) = geo.polylines[i].as_deref().filter(|pts| pts.len() >= 2) else {
                continue;
            };
            let curve = e.curve.as_deref().or(default_curve);
            let path = if curve == Some("basis") {
                basis_path(pts)
            } else if let Some(path) = draw_hops
                .then(|| super::swimlane_legacy::hopped_path(pts, &geo.polylines[..i], hop_gap))
                .flatten()
            {
                path
            } else if curve == Some("linear") {
                linear_path(pts)
            } else {
                elk::rounded_path(pts)
            };
            (path, geo.label_rects[i].as_ref().map(elk::Rect::center))
        } else if e.from == e.to {
            let EdgeEnd::Node(from) = e.from else {
                continue;
            };
            let c = centers[from];
            let b = &boxes[from];
            let k = loops_per_node[from] as f64;
            loops_per_node[from] += 1;
            let ext = 30.0 + 20.0 * k;
            let shape = fc.nodes[from].shape;
            let p0 = clip(
                shape,
                c,
                b.w,
                b.h,
                Point {
                    x: c.x + b.w,
                    y: c.y - b.h / 2.0,
                },
            );
            let p1 = clip(
                shape,
                c,
                b.w,
                b.h,
                Point {
                    x: c.x + b.w,
                    y: c.y + b.h / 2.0,
                },
            );
            let d = format!(
                "M{},{}C{},{},{},{},{},{}",
                num(p0.x),
                num(p0.y),
                num(p0.x + ext),
                num(p0.y - ext * 0.6),
                num(p1.x + ext),
                num(p1.y + ext * 0.6),
                num(p1.x),
                num(p1.y)
            );
            let right = p0.x.max(p1.x) + ext * 0.75;
            bounds = bounds.union(Rect {
                x0: c.x,
                y0: p0.y - ext * 0.5,
                x1: right,
                y1: p1.y + ext * 0.5,
            });
            let lp = label_boxes[i].as_ref().map(|t| Point {
                x: right + label_size(t).0 / 2.0 + 4.0,
                y: c.y,
            });
            (d, lp)
        } else {
            let Some((pts, label)) = &routes[i] else {
                continue;
            };
            (basis_path(pts), *label)
        };
        if e.stroke != Stroke::Invisible {
            let (sw, dash) = match e.stroke {
                Stroke::Thick => ("3.5", ""),
                Stroke::Dotted => ("2", r#" stroke-dasharray="3""#),
                _ => ("2", ""),
            };
            let class = if swimlane {
                r#" class="flowchart-link" data-look="classic""#
            } else {
                ""
            };
            let _ = write!(
                edges,
                r#"<path{class} d="{path}" fill="none" stroke="{line}" stroke-width="{sw}"{dash}"#
            );
            if swimlane {
                let mut style = String::new();
                super::write_link_styles(&mut style, fc, e);
                if !style.is_empty() {
                    let _ = write!(edges, r#" style="{}""#, esc(&style));
                }
            }
            if let Some(m) = marker_ref(prefix, e.start) {
                let _ = write!(edges, r#" marker-start="{m}""#);
            }
            if let Some(m) = marker_ref(prefix, e.end) {
                let _ = write!(edges, r#" marker-end="{m}""#);
            }
            edges.push_str("/>");
        }
        if let (Some(t), Some(p)) = (&label_boxes[i], label_pos) {
            let (w, h) = label_size(t);
            let r = Rect::around(p, w, h);
            bounds = bounds.union(r);
            let _ = write!(
                labels,
                r#"<g class="edge-label"><rect x="{}" y="{}" width="{}" height="{}" fill="{}" opacity="0.9"/>"#,
                num(r.x0),
                num(r.y0),
                num(w),
                num(h),
                esc(&o.theme.edge_label_background)
            );
            text_block(&mut labels, p, &t.lines, lh, &o.theme.text);
            labels.push_str("</g>");
        }
    }

    let mut nodes = String::new();
    for (i, n) in fc.nodes.iter().enumerate() {
        let p = node_paint(fc, n, o);
        let mut attrs = format!(
            r#" fill="{}" stroke="{}" stroke-width="{}""#,
            esc(&p.fill),
            esc(&p.stroke),
            esc(&p.stroke_width)
        );
        if let Some(d) = &p.dash {
            let _ = write!(attrs, r#" stroke-dasharray="{}""#, esc(d));
        }
        let linked = super::write_link_open(&mut nodes, n);
        let (classes, look) = if swimlane {
            (
                n.classes
                    .iter()
                    .map(|class| format!(" {}", esc(class)))
                    .collect::<String>(),
                r#" data-look="classic""#,
            )
        } else {
            (String::new(), "")
        };
        let _ = write!(
            nodes,
            r#"<g class="node{classes}"{look} id="{}">"#,
            esc(&format!("{prefix}-node-{}", n.id))
        );
        if let Some(tooltip) = &n.tooltip {
            let _ = write!(nodes, "<title>{}</title>", esc(tooltip));
        }
        nodes.push_str(&shape_svg(
            boxes[i].shape,
            centers[i],
            boxes[i].w,
            boxes[i].h,
            &attrs,
            swimlane,
        ));
        boxes[i].text.write(&mut nodes, centers[i], lh, &p.color);
        nodes.push_str("</g>");
        if linked {
            nodes.push_str("</a>");
        }
    }

    let title = fc
        .title
        .as_deref()
        .filter(|t| swimlane && !t.trim().is_empty());
    let mut heading = String::new();
    if let Some(title) = title {
        let text = text::measure(title, fs, lh);
        let center = Point {
            x: (bounds.x0 + bounds.x1) / 2.0,
            y: bounds.y0 - text.height / 2.0 - lh / 2.0,
        };
        bounds = bounds.union(Rect::around(center, text.width, text.height));
        heading.push_str(r#"<g class="flowchartTitleText">"#);
        text_block(&mut heading, center, &text.lines, lh, &o.theme.text);
        heading.push_str("</g>");
    }

    let pad = o.padding;
    let (vx, vy) = (bounds.x0 - pad, bounds.y0 - pad);
    let (vw, vh) = (
        bounds.x1 - bounds.x0 + 2.0 * pad,
        bounds.y1 - bounds.y0 + 2.0 * pad,
    );
    let role = if swimlane { "swimlane" } else { "flowchart" };
    let mut svg = String::new();
    let id = esc(prefix);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" id="{id}" class="oxmaid flowchart" width="100%" viewBox="{} {} {} {}" style="max-width: {}px;" role="graphics-document document" aria-roledescription="{role}""#,
        num(vx),
        num(vy),
        num(vw),
        num(vh),
        num(vw),
    );
    super::finish_svg_header(&mut svg, fc, &id);
    let marker = |name: &str, body: &str| {
        format!(
            r#"<marker id="{}-{name}" viewBox="0 0 10 10" refX="9" refY="5" markerUnits="userSpaceOnUse" markerWidth="10" markerHeight="10" orient="auto-start-reverse">{body}</marker>"#,
            esc(prefix)
        )
    };
    svg.push_str("<defs>");
    svg.push_str(&marker(
        "point",
        &format!(r#"<path d="M0,0L10,5L0,10z" fill="{line}"/>"#),
    ));
    svg.push_str(&marker(
        "circle",
        &format!(r#"<circle cx="5" cy="5" r="4" fill="{line}"/>"#),
    ));
    svg.push_str(&marker(
        "cross",
        &format!(r#"<path d="M1,1L9,9M1,9L9,1" stroke="{line}" stroke-width="2"/>"#),
    ));
    svg.push_str("</defs>");
    let _ = write!(
        svg,
        r#"<g font-family="{}" font-size="{}">"#,
        esc(&o.font_family),
        num(fs)
    );
    for (class, body) in [
        ("clusters", clusters),
        ("edges", edges),
        ("edge-labels", labels),
        ("nodes", nodes),
    ] {
        let _ = write!(svg, r#"<g class="{class}">{body}</g>"#);
    }
    svg.push_str(&heading);
    svg.push_str("</g></svg>");
    svg
}
