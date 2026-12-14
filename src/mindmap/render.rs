//! Mindmap rendering, after Mermaid 12.3's `mindmapRenderer.ts` and the
//! unified renderer it hands the diagram to (`rendering-util/render.ts`
//! with the `cose-bilkent` layout): the node shapes of `rendering-elements`,
//! the cytoscape edge end points and d3's basis curves, with the bounding
//! boxes Chromium computes in single precision.

use std::fmt::Write;

use super::{cose, style, Mindmap, Shape};
use crate::config::Value;
use crate::doc;
use crate::dom::{Dom, NodeId};
use crate::elk::mermaid::line_hops::apply_elk_line_jumps;
use crate::elk::mermaid::line_jump::{rewrite_dasharray_style, RenderedEdgePath};
use crate::elk::mermaid::{Edge as ElkEdge, LayoutData, Node as ElkNode, Outline, P};
use crate::flowchart::neo::{parse_markdown, Seg};
use crate::layered::mermaid as layered_mermaid;
use crate::layered::route_path::RoutedEdge;
use crate::styles::{stylesheet, user_styles, StyleOptions};
use crate::text::{arial_width, layout_units, svg_text_height, FontStyle, SvgFont};
use crate::theme::Theme;
use crate::RenderOptions;

/// `String(v)`: `crate::dom::js_num`, except that when the shortest spelling
/// lies exactly halfway between two spellings of the same length, V8 keeps
/// the one ending in an even digit where Rust rounds the half up.
fn js_num(v: f64) -> String {
    let s = crate::dom::js_num(v);
    let Some(dot) = s.find('.') else { return s };
    let last = s.as_bytes()[s.len() - 1];
    if s.contains('e') || last % 2 == 0 {
        return s;
    }
    let decimals = s.len() - dot - 1;
    let exact = format!("{:.1$}", v.abs(), decimals + 60);
    let Some(edot) = exact.find('.') else {
        return s;
    };
    let tail = &exact[edot + 1 + decimals..];
    if !tail.starts_with('5') || tail[1..].bytes().any(|b| b != b'0') {
        return s;
    }
    let mut lower = s.clone();
    lower.pop();
    lower.push(char::from(last - 1));
    if lower.parse::<f64>() == Ok(v) {
        lower
    } else {
        s
    }
}

/// Mermaid's `MAX_SECTIONS`.
const MAX_SECTIONS: usize = 12;

/// A bounding box in Chromium's single precision (`gfx::RectF`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct BBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BBox {
    fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        BBox {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        }
    }

    fn from_points(pts: &[(f32, f32)]) -> Self {
        let (mut x0, mut y0, mut x1, mut y1) = (pts[0].0, pts[0].1, pts[0].0, pts[0].1);
        for &(x, y) in pts {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        BBox {
            x: x0,
            y: y0,
            w: super::arcs::span(x0, x1),
            h: super::arcs::span(y0, y1),
        }
    }

    fn right(&self) -> f32 {
        self.x + self.w
    }

    fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// `RectF::Offset`, as a translation maps a box.
    fn offset(self, dx: f64, dy: f64) -> Self {
        BBox {
            x: self.x + dx as f32,
            y: self.y + dy as f32,
            ..self
        }
    }

    /// A node group's translation mapping its box: each corner moved in
    /// single precision, then `gfx::BoundingRect` of the corners.
    fn map_translate(self, dx: f64, dy: f64) -> Self {
        let (dx, dy) = (dx as f32, dy as f32);
        let (left, top) = (self.x + dx, self.y + dy);
        let (right, bottom) = ((self.x + self.w) + dx, (self.y + self.h) + dy);
        BBox {
            x: left,
            y: top,
            w: super::arcs::span(left, right),
            h: super::arcs::span(top, bottom),
        }
    }

    /// `RectF::UnionEvenIfEmpty`, through `SetByBounds`.
    fn union(self, o: BBox) -> Self {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        BBox {
            x,
            y,
            w: super::arcs::span(x, r),
            h: super::arcs::span(y, b),
        }
    }
}

/// Lines of styled runs or words.
type Lines = Vec<Vec<(String, FontStyle)>>;

/// A node label: the HTML of its `<span>` and the size Chromium gives it.
struct Label {
    html: String,
    width: f64,
    height: f64,
    wrapped: bool,
    /// The wrapping width (`max-width`).
    max: f64,
    /// With `htmlLabels: false`, the SVG `<text>` lines of words, and the
    /// top of the text's box below the label's origin.
    svg: Option<(Lines, f64)>,
}

/// `marked` and Mermaid's `markdownToHTML`, for the constructs labels use.
fn markdown_html(text: &str) -> (String, Vec<Vec<(String, FontStyle)>>) {
    // A label that starts on a new line with an indented line is an
    // indented code block, which Mermaid copies raw.
    let body = text.trim_start_matches([' ', '\t']);
    if let Some(rest) = body.strip_prefix('\n') {
        let first = rest.split('\n').next().unwrap_or("");
        let indent = first.chars().take_while(|&c| c == ' ').count();
        if indent >= 4 && !first.trim().is_empty() {
            let runs = vec![vec![(rest.to_string(), FontStyle::Regular)]];
            let mut html = String::new();
            crate::dom::escape_text(rest, &mut html);
            return (html, runs);
        }
    }
    // Character references stay text: `&lt;br/>` shows `<br/>`.
    let trimmed = text
        .trim()
        .replace("<br>", "\n")
        .replace("&lt;", "\u{e000}")
        .replace("&gt;", "\u{e001}")
        .replace("&amp;", "\u{e002}");
    let trimmed = trimmed.as_str();
    let mut html = String::from("<p>");
    let mut lines: Vec<Vec<(String, FontStyle)>> = vec![Vec::new()];
    let mut open: Vec<&str> = Vec::new();
    for seg in parse_markdown(trimmed) {
        match seg {
            Seg::Text(t, s) => {
                let t = t
                    .replace('\u{e000}', "<")
                    .replace('\u{e001}', ">")
                    .replace('\u{e002}', "&");
                let want: &[&str] = match s {
                    FontStyle::Bold | FontStyle::BoldItalic => &["strong"],
                    FontStyle::Italic => &["em"],
                    FontStyle::Regular => &[],
                };
                if open.as_slice() != want {
                    for t in open.drain(..).rev() {
                        let _ = write!(html, "</{t}>");
                    }
                    for t in want {
                        let _ = write!(html, "<{t}>");
                        open.push(t);
                    }
                }
                crate::dom::escape_text(&t, &mut html);
                lines.last_mut().unwrap().push((t, s));
            }
            Seg::Tag(t) => {
                if t.starts_with("<br") {
                    html.push_str("<br>");
                    lines.push(Vec::new());
                } else {
                    html.push_str(&t);
                }
            }
            Seg::Break => {
                html.push_str("<br>");
                lines.push(Vec::new());
            }
        }
    }
    for t in open.drain(..).rev() {
        let _ = write!(html, "</{t}>");
    }
    html.push_str("</p>");
    let raw = text.trim();
    if raw.len() > 1
        && raw.starts_with('`')
        && raw.ends_with('`')
        && !raw[1..raw.len() - 1].contains('`')
    {
        // A code span: Mermaid writes its source as is.
        html = String::from("<p>");
        crate::dom::escape_text(raw, &mut html);
        html.push_str("</p>");
    }
    (html, lines)
}

fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut ws = false;
    for c in s.chars() {
        if c.is_whitespace() {
            ws = true;
        } else {
            if ws && !out.is_empty() {
                out.push(' ');
            }
            ws = false;
            out.push(c);
        }
    }
    if ws && !out.is_empty() {
        out.push(' ');
    }
    out
}

fn run_width(text: &str, style: FontStyle, font_size: f64) -> f64 {
    arial_width(text, font_size, style)
}

impl Label {
    /// `createText` with an HTML label of wrapping width `max`, measured
    /// with `getBoundingClientRect`.
    fn html(text: &str, max: f64, font_size: f64) -> Label {
        let line_height = font_size * 1.5;
        let text = text.replace("<br/>", "<br>").replace("<br />", "<br>");
        let (html, lines) = markdown_html(&text);
        // One line per `<br>`, white space collapsed as `nowrap` does.
        let mut widths = Vec::new();
        for line in &lines {
            let mut w = 0.0;
            let mut joined = String::new();
            for (t, _) in line {
                joined.push_str(t);
            }
            let collapsed = collapse(&joined);
            let full = collapsed.trim();
            // Measure run by run on the collapsed text.
            let mut pos = 0usize;
            for (t, s) in line {
                let c = collapse(t);
                let c = if pos == 0 {
                    c.trim_start().to_string()
                } else {
                    c
                };
                pos += c.len();
                w += run_width(&c, *s, font_size);
            }
            if full.len() < pos {
                // Trailing white space does not take room.
                w -= run_width(" ", FontStyle::Regular, font_size);
            }
            widths.push(layout_units(w));
        }
        let natural = widths.iter().copied().fold(0.0, f64::max);
        let count = lines.len().max(1);
        if natural < max {
            return Label {
                html,
                width: natural,
                height: line_height * count as f64,
                wrapped: false,
                max,
                svg: None,
            };
        }
        // `display: table; white-space: break-spaces; width: max`: spaces
        // are kept, so a word takes room with the space after it.
        let tokens: Vec<Vec<f64>> = lines
            .iter()
            .map(|line| {
                let mut out = Vec::new();
                for (t, s) in line {
                    let mut rest = t.as_str();
                    while !rest.is_empty() {
                        let word_end = rest.find(' ').unwrap_or(rest.len());
                        let end =
                            word_end + rest[word_end..].chars().take_while(|&c| c == ' ').count();
                        out.push(run_width(&rest[..end], *s, font_size));
                        rest = &rest[end..];
                    }
                }
                out
            })
            .collect();
        let longest = tokens
            .iter()
            .flatten()
            .map(|&w| layout_units(w))
            .fold(0.0, f64::max);
        let width = max.max(longest);
        let mut rows = 0;
        for line in &tokens {
            let mut cur = 0.0;
            let mut any = false;
            rows += 1;
            for &ww in line {
                if any && cur + ww > width + 1e-9 {
                    rows += 1;
                    cur = ww;
                } else {
                    cur += ww;
                }
                any = true;
            }
        }
        Label {
            html,
            width,
            height: line_height * rows as f64,
            wrapped: true,
            max,
            svg: None,
        }
    }

    /// `createText` with `htmlLabels: false`: a `<text>` of `<tspan>` lines,
    /// wrapped at `max`, measured with `getBBox`.
    fn svg(text: &str, max: f64, font_size: f64) -> Label {
        let text = text.replace("<br/>", "<br>").replace("<br />", "<br>");
        let (_, lines) = markdown_html(&text);
        let advance = |words: &[(String, FontStyle)]| {
            words
                .iter()
                .enumerate()
                .map(|(i, (w, s))| {
                    let t = if i == 0 { w.clone() } else { format!(" {w}") };
                    arial_width(&t, font_size, *s)
                })
                .sum::<f64>()
        };
        let mut rows: Vec<Vec<(String, FontStyle)>> = Vec::new();
        for line in &lines {
            let mut words: Vec<(String, FontStyle)> = Vec::new();
            for (t, s) in line {
                words.extend(t.split_whitespace().map(|w| (w.to_string(), *s)));
            }
            // `splitLineToFitWidth`, word by word.
            let mut row: Vec<(String, FontStyle)> = Vec::new();
            for w in words {
                row.push(w);
                if row.len() > 1 && advance(&row) > max {
                    let w = row.pop().expect("the row has two words");
                    rows.push(std::mem::take(&mut row));
                    row.push(w);
                }
            }
            rows.push(row);
        }
        let joined = |r: &[(String, FontStyle)]| {
            r.iter()
                .map(|(w, _)| w.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let width = rows
            .iter()
            .map(|r| {
                if r.iter().all(|(_, s)| matches!(s, FontStyle::Regular)) {
                    crate::text::arial_bbox_width(&joined(r), font_size)
                } else {
                    layout_units(advance(r))
                }
            })
            .fold(0.0, f64::max);
        // The first baseline sits at `-0.1em + 1.1em`, the next ones 1.1em
        // apart; the box spans the font's rounded ascent and descent.
        let ascent = (1854.0 * font_size / 2048.0).round();
        let top = font_size - ascent;
        let line_height = 1.1 * font_size;
        let last = rows.len().saturating_sub(1) as f64;
        let height = if rows.iter().all(|r| r.is_empty()) {
            0.0
        } else {
            let h =
                |r: &[(String, FontStyle)]| svg_text_height(&joined(r), font_size, SvgFont::Arial);
            (last * line_height + h(&rows[rows.len() - 1])).max(h(&rows[0]))
        };
        Label {
            html: String::new(),
            width: f64::from(width as f32),
            height,
            wrapped: false,
            max,
            svg: Some((rows, top)),
        }
    }

    fn div_style(&self) -> String {
        if self.wrapped {
            format!(
                "display: table; white-space: break-spaces; line-height: 1.5; max-width: {}px; text-align: center; width: {}px;",
                js_num(self.max),
                js_num(self.max)
            )
        } else {
            format!(
                "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center;",
                js_num(self.max)
            )
        }
    }
}

/// The shape Mermaid draws a node with.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Default,
    Rect,
    Rounded,
    Circle,
    Cloud,
    Bang,
    Hexagon,
}

struct Ctx<'a> {
    look: &'a str,
    padding: f64,
    max_width: f64,
    wrapping_width: f64,
    radius: f64,
    /// The theme's `fontSize`, which labels inherit.
    font_size: f64,
    /// `handDrawnSeed`, `mainBkg` and `nodeBorder`, for the hand-drawn look.
    seed: i32,
    main_bkg: String,
    node_border: String,
}

/// A hand-drawn outline (`userNodeOverrides(node, {})`) as the node's first
/// child: its `<g>` and box.
fn hd_outline(dom: &mut Dom, g: NodeId, d: &crate::rough::Drawable, cx: &Ctx) -> BBox {
    let p = crate::flowchart::hand_drawn::Paint {
        fill: cx.main_bkg.clone(),
        stroke: cx.node_border.clone(),
        stroke_width: "1.3".into(),
        dash: "0 0".into(),
    };
    let mut out = String::from(r#"<g class="basic label-container" style="">"#);
    crate::flowchart::hand_drawn::write_sets(&mut out, d, &p);
    out.push_str("</g>");
    dom.append_raw(g, out);
    let (x, y, w, h) = d.bbox().unwrap_or_default();
    BBox {
        x: x as f32,
        y: y as f32,
        w: w as f32,
        h: h as f32,
    }
}

/// Draws the label group of a node, `labelHelper`'s part.
fn draw_label(dom: &mut Dom, g: NodeId, label: &Label, background: bool) -> NodeId {
    let lg = dom.append(g, "g");
    dom.attr(lg, "class", "label").attr(lg, "style", "");
    dom.attr(
        lg,
        "transform",
        format!(
            "translate({}, {})",
            js_num(-label.width / 2.0),
            js_num(-label.height / 2.0)
        ),
    );
    dom.append(lg, "rect");
    if let Some((rows, _)) = &label.svg {
        let bg = dom.append(lg, "g");
        let rect = dom.append(bg, "rect");
        dom.attr(rect, "class", "background")
            .attr(rect, "style", "stroke: none");
        let text = dom.append(bg, "text");
        dom.attr(text, "y", "-10.1").attr(text, "style", "");
        svg_rows(dom, text, rows, false);
        return lg;
    }
    let fo = dom.append(lg, "foreignObject");
    dom.num(fo, "width", label.width)
        .num(fo, "height", label.height);
    let div = dom.append(fo, "div");
    dom.attr(div, "xmlns", "http://www.w3.org/1999/xhtml");
    if background {
        dom.attr(div, "class", "labelBkg");
    }
    dom.attr(div, "style", label.div_style());
    let span = dom.append(div, "span");
    dom.attr(span, "class", "nodeLabel markdown-node-label");
    dom.append_raw(span, label.html.clone());
    lg
}

fn label_box(label: &Label) -> BBox {
    let top = label.svg.as_ref().map_or(0.0, |(_, top)| *top);
    BBox::new(0.0, top, label.width, label.height).offset(-label.width / 2.0, -label.height / 2.0)
}

/// `createFormattedText`'s lines: one `<tspan>` per line, one per word.
fn svg_rows(dom: &mut Dom, text: NodeId, rows: &[Vec<(String, FontStyle)>], center: bool) {
    for (i, row) in rows.iter().enumerate() {
        let tspan = dom.append(text, "tspan");
        dom.attr(tspan, "class", "text-outer-tspan row")
            .attr(tspan, "x", "0")
            .attr(tspan, "y", format!("{}em", js_num(i as f64 * 1.1 - 0.1)))
            .attr(tspan, "dy", "1.1em");
        if center {
            dom.attr(tspan, "text-anchor", "middle");
        }
        for (j, (word, style)) in row.iter().enumerate() {
            let inner = dom.append(tspan, "tspan");
            let italic = matches!(style, FontStyle::Italic);
            let bold = matches!(style, FontStyle::Bold);
            dom.attr(
                inner,
                "font-style",
                if italic { "italic" } else { "normal" },
            )
            .attr(inner, "class", "text-inner-tspan")
            .attr(inner, "font-weight", if bold { "bold" } else { "normal" });
            let t = if j == 0 {
                word.clone()
            } else {
                format!(" {word}")
            };
            dom.text(inner, t);
        }
    }
}

/// Accumulates SVG path coordinates as Skia parses them, in single
/// precision.
fn f(v: f64) -> f32 {
    v as f32
}

/// The radius of a circle node.
fn circle_radius(label: &Label, neo: bool) -> f64 {
    let label_radius = (label.width.powi(2) + label.height.powi(2)).sqrt() / 2.0;
    label_radius + if neo { 16.0 } else { 10.0 }
}

/// What `updateNodeBounds` measures of a drawn node's shape (its size, as
/// `getBBox` or the shape reports it) and how the shape meets edges.
struct Measured {
    w: f64,
    h: f64,
    outline: Outline,
}

impl Measured {
    fn of_box(b: BBox, outline: Outline) -> Measured {
        Measured {
            w: f64::from(b.w),
            h: f64::from(b.h),
            outline,
        }
    }
}

/// Draws one node into `g` and returns its bounding box (`getBBox`) and its
/// measured shape.
#[allow(clippy::too_many_arguments)]
fn draw_node(
    dom: &mut Dom,
    g: NodeId,
    kind: Kind,
    label: &Label,
    node_type: u8,
    dom_id: &str,
    cx: &Ctx,
    background: bool,
) -> (BBox, Measured) {
    let neo = cx.look == "neo";
    match kind {
        Kind::Default => {
            let half = cx.padding / 2.0;
            let w = label.width + 8.0 * half;
            let h = label.height + 2.0 * half;
            let rd = 5.0;
            let d = if neo {
                format!(
                    "M{} {}\n    v{}\n    q0,-{rd} {rd},-{rd}\n    h{}\n    q{rd},0 {rd},{rd}\n    v{}\n    H{}\n    Z",
                    js_num(-w / 2.0),
                    js_num(h / 2.0 - rd),
                    js_num(-h + 2.0 * rd),
                    js_num(w - 2.0 * rd),
                    js_num(h - rd),
                    js_num(-w / 2.0)
                )
            } else {
                format!(
                    "M{} {}\n    v{}\n    q0,-{rd} {rd},-{rd}\n    h{}\n    q{rd},0 {rd},{rd}\n    v{}\n    q0,{rd} -{rd},{rd}\n    h{}\n    q-{rd},0 -{rd},-{rd}\n    Z",
                    js_num(-w / 2.0),
                    js_num(h / 2.0 - rd),
                    js_num(-h + 2.0 * rd),
                    js_num(w - 2.0 * rd),
                    js_num(h - 2.0 * rd),
                    js_num(-(w - 2.0 * rd))
                )
            };
            let p = dom.append(g, "path");
            dom.attr(p, "id", dom_id.to_string())
                .attr(p, "class", format!("node-bkg node-{node_type}"))
                .attr(p, "style", "")
                .attr(p, "d", d);
            let l = dom.append(g, "line");
            dom.attr(l, "class", "node-line-")
                .num(l, "x1", -w / 2.0)
                .num(l, "y1", h / 2.0)
                .num(l, "x2", w / 2.0)
                .num(l, "y2", h / 2.0);
            draw_label(dom, g, label, background);
            // The path, walked in single precision.
            let x0 = f(-w / 2.0);
            let y0 = f(h / 2.0 - rd);
            let top = y0 + f(-h + 2.0 * rd) - 5.0;
            let right = x0 + 5.0 + f(w - 2.0 * rd) + 5.0;
            let bottom = if neo {
                top + 5.0 + f(h - rd)
            } else {
                top + 5.0 + f(h - 2.0 * rd) + 5.0
            };
            let path = BBox::from_points(&[(x0, top), (right, bottom)]);
            let line = BBox::from_points(&[(f(-w / 2.0), f(h / 2.0)), (f(w / 2.0), f(h / 2.0))]);
            (
                path.union(line).union(label_box(label)),
                Measured::of_box(path, Outline::Rect),
            )
        }
        Kind::Rect | Kind::Rounded => {
            let (px, py, r) = if kind == Kind::Rect {
                if neo {
                    (16.0, 12.0, None)
                } else {
                    (cx.padding * 2.0, cx.padding, None)
                }
            } else {
                (15.0, 15.0, Some(cx.radius))
            };
            let w = label.width + px * 2.0;
            let h = label.height + py * 2.0;
            if cx.look == "handDrawn" {
                let o = crate::rough::Options::mermaid_node(1.3, cx.seed);
                let d = match r {
                    Some(r) => crate::rough::path(
                        &crate::flowchart::hand_drawn::rounded_rect_path(
                            -w / 2.0,
                            -h / 2.0,
                            w,
                            h,
                            r,
                        ),
                        &o,
                    ),
                    None => crate::rough::rectangle(-w / 2.0, -h / 2.0, w, h, &o),
                };
                let shape = hd_outline(dom, g, &d, cx);
                draw_label(dom, g, label, background);
                return (
                    shape.union(label_box(label)),
                    Measured::of_box(shape, Outline::Rect),
                );
            }
            let rect = dom.append(g, "rect");
            dom.attr(rect, "class", "basic label-container")
                .attr(rect, "style", "");
            if let Some(r) = r {
                dom.num(rect, "rx", r).num(rect, "ry", r);
            }
            dom.num(rect, "x", -w / 2.0)
                .num(rect, "y", -h / 2.0)
                .num(rect, "width", w)
                .num(rect, "height", h);
            draw_label(dom, g, label, background);
            (
                BBox::new(-w / 2.0, -h / 2.0, w, h).union(label_box(label)),
                // `drawRect` hands over the size it drew.
                Measured {
                    w,
                    h,
                    outline: Outline::Rect,
                },
            )
        }
        Kind::Circle => {
            let r = circle_radius(label, neo);
            if cx.look == "handDrawn" {
                let o = crate::rough::Options::mermaid_node(1.3, cx.seed);
                let d = crate::rough::circle(0.0, 0.0, r * 2.0, &o);
                let shape = hd_outline(dom, g, &d, cx);
                draw_label(dom, g, label, background);
                return (
                    shape.union(label_box(label)),
                    Measured::of_box(shape, Outline::Ellipse { rx: r, ry: r }),
                );
            }
            let c = dom.append(g, "circle");
            dom.attr(c, "class", "basic label-container")
                .attr(c, "style", "")
                .num(c, "r", r)
                .attr(c, "cx", "0")
                .attr(c, "cy", "0");
            draw_label(dom, g, label, background);
            let r32 = f(r);
            let circle = BBox {
                x: -r32,
                y: -r32,
                w: r32 * 2.0,
                h: r32 * 2.0,
            };
            (
                circle.union(label_box(label)),
                Measured::of_box(circle, Outline::Ellipse { rx: r, ry: r }),
            )
        }
        Kind::Hexagon => {
            let fct = if neo { 3.5 } else { 4.0 };
            let (lx, ly) = if neo {
                (70.0, 32.0)
            } else {
                (cx.padding * 2.0, cx.padding * 2.0)
            };
            let h = label.height + lx;
            let m = h / fct;
            let w = label.width + 2.0 * m + ly;
            let pts = [
                (m, 0.0),
                (w - m, 0.0),
                (w, -h / 2.0),
                (w - m, -h),
                (m, -h),
                (0.0, -h / 2.0),
            ];
            let poly = dom.append(g, "polygon");
            let points: Vec<String> = pts
                .iter()
                .map(|(x, y)| format!("{},{}", js_num(*x), js_num(*y)))
                .collect();
            dom.attr(poly, "points", points.join(" "))
                .attr(poly, "class", "label-container")
                .attr(
                    poly,
                    "transform",
                    format!("translate({},{})", js_num(-w / 2.0), js_num(h / 2.0)),
                );
            draw_label(dom, g, label, background);
            let p32: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (f(x), f(y))).collect();
            let shape = BBox::from_points(&p32).offset(-w / 2.0, h / 2.0);
            (
                shape.union(label_box(label)),
                Measured::of_box(
                    shape,
                    Outline::Polygon(pts.iter().map(|&(x, y)| P::new(x, y)).collect()),
                ),
            )
        }
        Kind::Bang => {
            let half = cx.padding / 2.0;
            let w = label.width + 10.0 * half;
            let h = label.height + 8.0 * half;
            let r = 0.15 * w;
            let ew = w.max(label.width + 20.0);
            let eh = h.max(label.height + 20.0);
            let n = js_num;
            let d = format!(
                "M0 0 \n    a{r},{r} 1 0,0 {},{}\n    a{r},{r} 1 0,0 {},{}\n    a{r},{r} 1 0,0 {},{}\n    a{r},{r} 1 0,0 {},{}\n\n    a{r},{r} 1 0,0 {},{}\n    a{r8},{r8} 1 0,0 0,{}\n    a{r},{r} 1 0,0 {},{}\n\n    a{r},{r} 1 0,0 {},{}\n    a{r},{r} 1 0,0 {},0\n    a{r},{r} 1 0,0 {},0\n    a{r},{r} 1 0,0 {},{}\n\n    a{r},{r} 1 0,0 {},{}\n    a{r8},{r8} 1 0,0 0,{}\n    a{r},{r} 1 0,0 {},{}\n  H0 V0 Z",
                n(ew * 0.25),
                n(-eh * 0.1),
                n(ew * 0.25),
                n(0.0),
                n(ew * 0.25),
                n(0.0),
                n(ew * 0.25),
                n(eh * 0.1),
                n(ew * 0.15),
                n(eh * 0.33),
                n(eh * 0.34),
                n(-ew * 0.15),
                n(eh * 0.33),
                n(-ew * 0.25),
                n(eh * 0.15),
                n(-ew * 0.25),
                n(-ew * 0.25),
                n(-ew * 0.25),
                n(-eh * 0.15),
                n(-ew * 0.1),
                n(-eh * 0.33),
                n(-eh * 0.34),
                n(ew * 0.1),
                n(-eh * 0.33),
                r = n(r),
                r8 = n(r * 0.8),
            );
            let p = dom.append(g, "path");
            dom.attr(p, "class", "basic label-container")
                .attr(p, "style", "")
                .attr(p, "d", d.clone())
                .attr(
                    p,
                    "transform",
                    format!("translate({}, {})", n(-ew / 2.0), n(-eh / 2.0)),
                );
            draw_label(dom, g, label, background);
            let shape = super::arcs::path_bbox(&d).offset(-ew / 2.0, -eh / 2.0);
            (
                shape.union(label_box(label)),
                Measured::of_box(shape, Outline::Rect),
            )
        }
        Kind::Cloud => {
            let half = cx.padding / 2.0;
            let w = label.width + 2.0 * half;
            let h = label.height + 2.0 * half;
            let (r1, r2, r3, r4) = (0.15 * w, 0.25 * w, 0.35 * w, 0.2 * w);
            let n = js_num;
            let d = format!(
                "M0 0 \n    a{r1},{r1} 0 0,1 {},{}\n    a{r3},{r3} 1 0,1 {},{}\n    a{r2},{r2} 1 0,1 {},{}\n\n    a{r1},{r1} 1 0,1 {},{}\n    a{r4},{r4} 1 0,1 {},{}\n\n    a{r2},{r1} 1 0,1 {},{}\n    a{r3},{r3} 1 0,1 {},0\n    a{r1},{r1} 1 0,1 {},{}\n\n    a{r1},{r1} 1 0,1 {},{}\n    a{r4},{r4} 1 0,1 {},{}\n  H0 V0 Z",
                n(w * 0.25),
                n(-w * 0.1),
                n(w * 0.4),
                n(-w * 0.1),
                n(w * 0.35),
                n(w * 0.2),
                n(w * 0.15),
                n(h * 0.35),
                n(-w * 0.15),
                n(h * 0.65),
                n(-w * 0.25),
                n(w * 0.15),
                n(-w * 0.5),
                n(-w * 0.25),
                n(-w * 0.15),
                n(-w * 0.1),
                n(-h * 0.35),
                n(w * 0.1),
                n(-h * 0.65),
                r1 = n(r1),
                r2 = n(r2),
                r3 = n(r3),
                r4 = n(r4),
            );
            let p = dom.append(g, "path");
            dom.attr(p, "class", "basic label-container")
                .attr(p, "style", "")
                .attr(p, "d", d.clone());
            draw_label(dom, g, label, background);
            dom.attr(
                p,
                "transform",
                format!("translate({}, {})", n(-w / 2.0), n(-h / 2.0)),
            );
            let shape = super::arcs::path_bbox(&d).offset(-w / 2.0, -h / 2.0);
            (
                shape.union(label_box(label)),
                Measured::of_box(shape, Outline::Rect),
            )
        }
    }
}

/// `Math.round`: halves go up, also below zero.
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// A coordinate as d3's path with `digits(3)` writes it.
fn d3(v: f64) -> String {
    js_num(js_round(v * 1000.0) / 1000.0)
}

/// d3's `line().curve(curveBasis)` through three or more points.
fn basis(p: &[(f64, f64)]) -> String {
    let mut d = String::new();
    let _ = write!(d, "M{},{}", d3(p[0].0), d3(p[0].1));
    if p.len() == 2 {
        let _ = write!(d, "L{},{}", d3(p[1].0), d3(p[1].1));
        return d;
    }
    let curve = |d: &mut String, a: (f64, f64), b: (f64, f64), x: (f64, f64)| {
        let _ = write!(
            d,
            "C{},{},{},{},{},{}",
            d3((2.0 * a.0 + b.0) / 3.0),
            d3((2.0 * a.1 + b.1) / 3.0),
            d3((a.0 + 2.0 * b.0) / 3.0),
            d3((a.1 + 2.0 * b.1) / 3.0),
            d3((a.0 + 4.0 * b.0 + x.0) / 6.0),
            d3((a.1 + 4.0 * b.1 + x.1) / 6.0)
        );
    };
    let _ = write!(
        d,
        "L{},{}",
        d3((5.0 * p[0].0 + p[1].0) / 6.0),
        d3((5.0 * p[0].1 + p[1].1) / 6.0)
    );
    for i in 2..p.len() {
        curve(&mut d, p[i - 2], p[i - 1], p[i]);
    }
    let n = p.len();
    curve(&mut d, p[n - 2], p[n - 1], p[n - 1]);
    let _ = write!(d, "L{},{}", d3(p[n - 1].0), d3(p[n - 1].1));
    d
}

/// The end points cytoscape computes for a straight edge between two
/// default nodes (30px circles): `intersectLineEllipse` then
/// `shortenIntersection` by nothing.
fn edge_points(src: (f64, f64), tgt: (f64, f64)) -> [(f64, f64); 3] {
    let ellipse = |x: f64, y: f64, cx: f64, cy: f64| -> (f64, f64) {
        let (mut dx, mut dy) = (cx - x, cy - y);
        dx /= 15.0;
        dy /= 15.0;
        let len = (dx * dx + dy * dy).sqrt();
        let nl = len - 1.0;
        if nl < 0.0 {
            return (f64::NAN, f64::NAN);
        }
        let p = nl / len;
        ((cx - x) * p + x, (cy - y) * p + y)
    };
    let shorten = |i: (f64, f64), o: (f64, f64)| -> (f64, f64) {
        let d = (i.0 - o.0, i.1 - o.1);
        let len = (d.0 * d.0 + d.1 * d.1).sqrt();
        let mut r = (len - 0.0) / len;
        if r < 0.0 {
            r = 0.00001;
        }
        (o.0 + r * d.0, o.1 + r * d.1)
    };
    let end = shorten(ellipse(src.0, src.1, tgt.0, tgt.1), src);
    let start = shorten(ellipse(tgt.0, tgt.1, src.0, src.1), tgt);
    let mid = (
        (start.0 + end.0 + start.0 + end.0) / 4.0,
        (start.1 + end.1 + start.1 + end.1) / 4.0,
    );
    [start, mid, end]
}

/// `getTotalLength` of an edge path: Skia's contour length, in single
/// precision, of the path as Chromium parses it.
fn path_length(d: &str) -> f32 {
    // Blink's `SVGPathQuery::GetTotalLength`: lines by their length, cubics
    // split in halves until their control polygon is as long as their chord.
    type P = (f32, f32);
    fn dist(a: P, b: P) -> f32 {
        // glibc 2.39's `hypotf`, which Chromium calls: the sum of squares
        // and its root in double precision, rounded once to single.
        let (dx, dy) = (f64::from(b.0 - a.0), f64::from(b.1 - a.1));
        (dx * dx + dy * dy).sqrt() as f32
    }
    fn mid(a: P, b: P) -> P {
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    }
    fn dot(p: P) -> f64 {
        f64::from(p.0) * f64::from(p.0) + f64::from(p.1) * f64::from(p.1)
    }
    fn cubic(c: [P; 4]) -> f32 {
        let scale = (dot(c[0]) + dot(c[1]) + dot(c[2]) + dot(c[3])) / 16.0;
        if scale < 1e-16 {
            return 0.0;
        }
        let mut stack = vec![(c, 0u16)];
        let mut curve = (c, 0u16);
        let mut total = 0.0f32;
        loop {
            let (p, depth) = curve;
            let length = dist(p[0], p[1]) + dist(p[1], p[2]) + dist(p[2], p[3]);
            let discrepancy = f64::from(length - dist(p[0], p[3]));
            if discrepancy * discrepancy / scale > 1e-16 && depth < 20 {
                let m = mid(p[1], p[2]);
                let l1 = mid(p[0], p[1]);
                let l2 = mid(l1, m);
                let r2 = mid(p[2], p[3]);
                let r1 = mid(r2, m);
                let e = mid(l2, r1);
                curve = ([p[0], l1, l2, e], depth + 1);
                stack.push(([e, r1, r2, p[3]], depth + 1));
            } else {
                total += length;
                curve = stack.pop().expect("the stack holds the first curve");
            }
            if stack.is_empty() {
                break;
            }
        }
        total
    }
    let mut total = 0.0f32;
    let mut cur = (0.0f32, 0.0f32);
    let mut i = 0;
    let b = d.as_bytes();
    while i < b.len() {
        let c = b[i] as char;
        if !c.is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let end = b[i + 1..]
            .iter()
            .position(u8::is_ascii_alphabetic)
            .map_or(b.len(), |p| i + 1 + p);
        let n: Vec<f32> = d[i + 1..end]
            .split([',', ' '])
            .filter(|t| !t.is_empty())
            .map(super::arcs::parse_number)
            .collect();
        match c {
            'M' if n.len() >= 2 => cur = (n[0], n[1]),
            'L' if n.len() >= 2 => {
                total += dist(cur, (n[0], n[1]));
                cur = (n[0], n[1]);
            }
            'C' if n.len() >= 6 => {
                let end = (n[4], n[5]);
                total += cubic([cur, (n[0], n[1]), (n[2], n[3]), end]);
                cur = end;
            }
            _ => {}
        }
        i = end;
    }
    total
}

fn edge_bbox(pts: &[(f64, f64); 3]) -> BBox {
    let p: Vec<(f32, f32)> = [pts[0], pts[2]]
        .iter()
        .map(|&(x, y)| {
            (
                f(js_round(x * 1000.0) / 1000.0),
                f(js_round(y * 1000.0) / 1000.0),
            )
        })
        .collect();
    BBox::from_points(&p)
}

/// Lays the mindmap out with Mermaid's grid layout (`layout: grid`): the
/// `LayoutData` of `getData`, nodes by tree id and placed by authored id.
/// Returns the laid out data and each edge as `insertEdge` draws it.
fn grid_layout(
    map: &Mindmap,
    raw: Option<&Value>,
    sizes: &[(f64, f64)],
    radii: &[Option<f64>],
    edges: &[(usize, usize)],
) -> Option<(
    crate::elk::mermaid::LayoutData,
    Vec<Option<crate::grid::GridEdgePaint>>,
)> {
    use crate::elk::mermaid::{Edge, LayoutData, Node, Outline};
    let mut data = LayoutData {
        direction: Some("TB".into()),
        algorithm: Some("grid".into()),
        grid: raw.and_then(|r| r.get("grid")).cloned(),
        ..LayoutData::default()
    };
    for (i, (node, &(w, h))) in map.nodes.iter().zip(sizes).enumerate() {
        data.nodes.push(Node {
            id: i.to_string(),
            placement_id: Some(node.id.clone()),
            shape: Some(
                match node.shape {
                    Shape::Circle => "mindmapCircle",
                    Shape::Square => "rect",
                    Shape::Rounded => "rounded",
                    Shape::Cloud => "cloud",
                    Shape::Bang => "bang",
                    Shape::Hexagon => "hexagon",
                    Shape::Default => "defaultMindmapNode",
                }
                .into(),
            ),
            outline: match radii[i] {
                Some(r) => Outline::Ellipse { rx: r, ry: r },
                None => Outline::Rect,
            },
            width: Some(w),
            height: Some(h),
            ..Node::default()
        });
    }
    for &(p, c) in edges {
        data.edges.push(Edge {
            id: format!("edge_{p}_{c}"),
            start: Some(p.to_string()),
            end: Some(c.to_string()),
            curve: Some("basis".into()),
            ..Edge::default()
        });
    }
    let painted = crate::grid::lay_out(&mut data, |_| None).ok()?;
    Some((data, painted))
}

/// The classes of the edge from node `p` to its child `c`.
fn edge_classes(section: &[Option<usize>], map: &Mindmap, p: usize, c: usize) -> String {
    let mut classes = String::from("edge-thickness-normal edge-pattern-solid edge");
    if let Some(s) = section[c] {
        let _ = write!(classes, " section-edge-{s}");
    }
    let _ = write!(classes, " edge-depth-{}", map.nodes[p].level + 1);
    classes
}

/// `layout: layered`: the measured nodes and the tree's edges laid out by
/// the layered glue, with the routed edges; `None` where it fails (and
/// Mermaid falls back to dagre).
fn layered_layout(
    measured: Vec<(&'static str, Measured)>,
    edges: &[(usize, usize)],
    raw: Option<&Value>,
) -> Option<(LayoutData, Vec<Option<RoutedEdge>>)> {
    let mut data = LayoutData {
        nodes: measured
            .into_iter()
            .enumerate()
            .map(|(i, (shape, m))| ElkNode {
                id: i.to_string(),
                shape: Some(shape.to_string()),
                width: Some(m.w),
                height: Some(m.h),
                outline: m.outline,
                ..ElkNode::default()
            })
            .collect(),
        edges: edges
            .iter()
            .map(|&(p, c)| ElkEdge {
                id: format!("edge_{p}_{c}"),
                start: Some(p.to_string()),
                end: Some(c.to_string()),
                curve: Some("basis".into()),
                ..ElkEdge::default()
            })
            .collect(),
        // `getData`.
        direction: Some("TB".into()),
        ..LayoutData::default()
    };
    // `getData` sets `nodeSpacing` and `rankSpacing` to 50.
    let settings = layered_mermaid::Settings::from_config(raw, Some(50.0), Some(50.0));
    let routes = layered_mermaid::run(&mut data, &settings).ok()?;
    data.elk = Some(layered_mermaid::line_hops_config(raw));
    let routed = layered_mermaid::routed_edges(&data, routes);
    Some((data, routed))
}

/// Renders a mindmap as Mermaid 12.3 does.
pub fn render(map: &Mindmap, options: &RenderOptions) -> String {
    let config = &map.config;
    let raw = config.raw.as_ref();
    let theme = Theme::resolve(config, "mindmap");
    let look = config.look.clone().unwrap_or_else(|| "classic".to_string());
    let id = options.id_prefix.as_str();
    let svg_id = crate::css::id_selector(id);
    let style_options = StyleOptions {
        theme: &theme,
        look: &look,
        svg_id: &svg_id,
    };
    let css = stylesheet(
        &style_options,
        &style::diagram_styles(&style_options),
        &user_styles(config),
    );
    let setting = |key: &str| raw.and_then(|r| r.path(&format!("mindmap.{key}")));
    let padding = setting("padding").and_then(Value::as_f64).unwrap_or(10.0);
    let use_max_width = setting("useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let cx = Ctx {
        look: &look,
        padding,
        max_width: setting("maxNodeWidth")
            .and_then(Value::as_f64)
            .unwrap_or(200.0),
        wrapping_width: raw
            .and_then(|r| r.path("flowchart.wrappingWidth"))
            .and_then(Value::as_f64)
            .unwrap_or(120.0),
        radius: {
            let r = theme.get("radius");
            if r.is_nullish() {
                5.0
            } else {
                r.to_num()
            }
        },
        font_size: {
            // `parseFloat` of the theme's `fontSize`.
            let v = theme.get("fontSize").to_js_string();
            let v = v.trim();
            let end = v
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(v.len());
            v[..end].parse().unwrap_or(16.0)
        },
        seed: config.hand_drawn_seed(),
        main_bkg: theme.s("mainBkg"),
        node_border: theme.s("nodeBorder"),
    };
    let html_labels = raw
        .and_then(|r| r.path("htmlLabels"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let by_depth = setting("colorBy").and_then(Value::as_str) == Some("depth");
    let redux = theme.name.contains("redux");

    let mut dom = doc::root(id);
    let top = 1; // the `<g>` doc::root appended
    if !map.nodes.is_empty() {
        // Sections.
        let n = map.nodes.len();
        let mut section: Vec<Option<usize>> = vec![None; n];
        let mut stack = vec![(0usize, None::<usize>, 0usize)];
        while let Some((i, sec, depth)) = stack.pop() {
            if map.nodes[i].level == 0 && i == 0 {
                section[i] = None;
            } else {
                section[i] = if by_depth {
                    Some((depth - 1) % (MAX_SECTIONS - 1))
                } else {
                    sec
                };
            }
            for (k, &c) in map.nodes[i].children.iter().enumerate().rev() {
                let child_sec = if i == 0 {
                    Some(k % (MAX_SECTIONS - 1))
                } else {
                    sec
                };
                stack.push((c, child_sec, depth + 1));
            }
        }

        // Markers and the layer groups.
        for (name, view, ref_x, ref_y, mw, mh, body) in [
            (
                "pointEnd",
                "0 0 10 10",
                "5",
                "5",
                "8",
                "8",
                r#"<path d="M 0 0 L 10 5 L 0 10 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"></path>"#,
            ),
            (
                "pointStart",
                "0 0 10 10",
                "4.5",
                "5",
                "8",
                "8",
                r#"<path d="M 0 5 L 10 10 L 10 0 z" class="arrowMarkerPath" style="stroke-width: 1; stroke-dasharray: 1, 0;"></path>"#,
            ),
            (
                "pointEnd-margin",
                "0 0 11.5 14",
                "11.5",
                "7",
                "10.5",
                "14",
                r#"<path d="M 0 0 L 11.5 7 L 0 14 z" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"></path>"#,
            ),
            (
                "pointStart-margin",
                "0 0 11.5 14",
                "1",
                "7",
                "11.5",
                "14",
                r#"<polygon points="0,7 11.5,14 11.5,0" class="arrowMarkerPath" style="stroke-width: 0; stroke-dasharray: 1, 0;"></polygon>"#,
            ),
        ] {
            let m = dom.append(top, "marker");
            dom.attr(m, "id", format!("{id}_mindmap-{name}"))
                .attr(m, "class", "marker mindmap")
                .attr(m, "viewBox", view)
                .attr(m, "refX", ref_x)
                .attr(m, "refY", ref_y)
                .attr(m, "markerUnits", "userSpaceOnUse")
                .attr(m, "markerWidth", mw)
                .attr(m, "markerHeight", mh)
                .attr(m, "orient", "auto");
            dom.append_raw(m, body.to_string());
        }
        // grid and `layout: layered` draw through the common layout
        // renderer, whose groups are named differently.
        let grid = config.layout.as_deref() == Some("grid");
        let hand_drawn = look == "handDrawn";
        let layered = config.layout.as_deref() == Some("layered");
        let (parent, clusters, edge_class) = if layered || grid {
            let root = dom.append(top, "g");
            dom.attr(root, "class", "root");
            (root, "clusters", "edges edgePaths")
        } else {
            (top, "subgraphs", "edgePaths")
        };
        let subgraphs = dom.append(parent, "g");
        dom.attr(subgraphs, "class", clusters);
        let edge_paths = dom.append(parent, "g");
        dom.attr(edge_paths, "class", edge_class);
        let edge_labels = dom.append(parent, "g");
        dom.attr(edge_labels, "class", "edgeLabels");
        let nodes_g = dom.append(parent, "g");
        dom.attr(nodes_g, "class", "nodes");

        // Nodes.
        let mut groups = Vec::with_capacity(n);
        let mut boxes = Vec::with_capacity(n);
        // grid: the circles' radii, which their outlines take.
        let mut radii = Vec::with_capacity(n);
        let mut measured = Vec::with_capacity(if layered { n } else { 0 });
        for (i, node) in map.nodes.iter().enumerate() {
            let kind = match node.shape {
                Shape::Circle => Kind::Circle,
                Shape::Square => Kind::Rect,
                Shape::Rounded => Kind::Rounded,
                Shape::Cloud => Kind::Cloud,
                Shape::Bang => Kind::Bang,
                Shape::Hexagon => Kind::Hexagon,
                Shape::Default if redux => Kind::Rounded,
                Shape::Default => Kind::Default,
            };
            let node_type: u8 = match node.shape {
                Shape::Default => 0,
                Shape::Rounded => 1,
                Shape::Square => 2,
                Shape::Circle => 3,
                Shape::Cloud => 4,
                Shape::Bang => 5,
                Shape::Hexagon => 6,
            };
            // `node.width`: the wrapping width of the label.
            let wrap = match kind {
                Kind::Rect | Kind::Rounded | Kind::Hexagon => cx.wrapping_width,
                _ => cx.max_width,
            };
            let label = if html_labels {
                Label::html(&node.label, wrap, cx.font_size)
            } else {
                Label::svg(&node.label, wrap, cx.font_size)
            };
            let mut classes = String::from(if look == "handDrawn" {
                "rough-node mindmap-node"
            } else {
                "node mindmap-node"
            });
            if i == 0 {
                classes.push_str(" section-root section--1");
            } else if let Some(s) = section[i] {
                let _ = write!(classes, " section-{s}");
            }
            if let Some(c) = &node.class {
                classes.push(' ');
                classes.push_str(c);
            }
            let g = dom.append(nodes_g, "g");
            let dom_id = format!("{id}-node_{i}");
            dom.attr(g, "class", classes)
                .attr(g, "id", dom_id.clone())
                .attr(g, "data-look", look.clone());
            let (bbox, shape) = draw_node(
                &mut dom,
                g,
                kind,
                &label,
                node_type,
                &dom_id,
                &cx,
                node.icon.is_some(),
            );
            groups.push(g);
            boxes.push(bbox);
            radii.push((kind == Kind::Circle).then(|| circle_radius(&label, look == "neo")));
            if layered {
                // `getShapeFromType`.
                let name = match kind {
                    Kind::Circle => "mindmapCircle",
                    Kind::Rect => "rect",
                    Kind::Rounded => "rounded",
                    Kind::Cloud => "cloud",
                    Kind::Bang => "bang",
                    Kind::Hexagon => "hexagon",
                    Kind::Default => "defaultMindmapNode",
                };
                measured.push((name, shape));
            }
        }

        // Layout.
        let sizes: Vec<(f64, f64)> = boxes
            .iter()
            .map(|b| (f64::from(b.w), f64::from(b.h)))
            .collect();
        let mut edges = Vec::new();
        for (i, node) in map.nodes.iter().enumerate() {
            if let Some(p) = node.parent {
                edges.push((p, i));
            }
        }
        // `generateEdges` walks the tree depth first: by child index.
        let grid_laid = if grid {
            grid_layout(map, raw, &sizes, &radii, &edges)
        } else {
            None
        };
        let laid = if layered {
            layered_layout(measured, &edges, raw)
        } else {
            None
        };
        let centers = match (&grid_laid, &laid) {
            (Some((data, _)), _) => data.nodes[..n]
                .iter()
                .map(|nd| (nd.x.unwrap_or(0.0), nd.y.unwrap_or(0.0)))
                .collect(),
            (None, Some((data, _))) => data
                .nodes
                .iter()
                .map(|n| (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0)))
                .collect(),
            (None, None) => cose::layout(&sizes, &edges),
        };
        // `getBBox` unites each group's children, then the groups: the
        // edge paths, then the nodes (the empty edge labels add nothing).
        let mut nodes_box = None::<BBox>;
        for (i, &g) in groups.iter().enumerate() {
            let (x, y) = centers[i];
            dom.attr(
                g,
                "transform",
                format!("translate({}, {})", js_num(x), js_num(y)),
            );
            let b = boxes[i].map_translate(x, y);
            nodes_box = Some(nodes_box.map_or(b, |t| t.union(b)));
        }

        let mut edges_box = None::<BBox>;
        if let Some((data, painted)) = &grid_laid {
            let _ = edge_labels;
            let mut paths = Vec::with_capacity(edges.len());
            let mut rendered = Vec::with_capacity(edges.len());
            for (k, &(p, c)) in edges.iter().enumerate() {
                let Some(paint) = painted.get(k).and_then(Option::as_ref) else {
                    continue;
                };
                let eid = format!("edge_{p}_{c}");
                let mut classes = edge_classes(&section, map, p, c);
                let mut style = String::new();
                if look == "neo" {
                    let len = crate::flowchart::path_length::chromium_length(&paint.d);
                    let _ = write!(
                        style,
                        "stroke-dasharray: 0 0 {} 0; stroke-dashoffset: 0;",
                        js_num(f64::from(len))
                    );
                }
                if hand_drawn {
                    classes = classes.replacen(
                        " edge-pattern-solid",
                        " edge-pattern-solid transition",
                        1,
                    );
                    style.push_str(";undefined");
                } else {
                    style.push_str("undefined;;;undefined");
                }
                let path = dom.append(edge_paths, "path");
                dom.attr(path, "d", paint.d.clone());
                if hand_drawn {
                    dom.attr(path, "stroke", "#000")
                        .attr(path, "stroke-width", "1")
                        .attr(path, "fill", "none");
                }
                dom.attr(path, "id", format!("{id}-{eid}"))
                    .attr(path, "class", classes)
                    .attr(path, "style", style.clone())
                    .attr(path, "data-edge", "true")
                    .attr(path, "data-et", "edge")
                    .attr(path, "data-id", eid.clone())
                    .attr(
                        path,
                        "data-points",
                        crate::elk::base64(
                            crate::elk::points_json(
                                &paint
                                    .points
                                    .iter()
                                    .map(|q| crate::layout::Point { x: q.x, y: q.y })
                                    .collect::<Vec<_>>(),
                            )
                            .as_bytes(),
                        ),
                    )
                    .attr(path, "data-look", look.clone());
                paths.push((path, paint.d.clone()));
                rendered.push(crate::elk::mermaid::line_jump::RenderedEdgePath {
                    id: eid,
                    data_points: Some(paint.points.clone()),
                    d: paint.d.clone(),
                    style,
                });
            }
            for hop in crate::elk::mermaid::line_hops::apply_grid_line_jumps(data, &rendered) {
                let (path, d) = &mut paths[hop.path];
                if let Some((s, e)) = hop.dasharray {
                    let len = crate::flowchart::path_length::chromium_length(&hop.d);
                    let style = crate::elk::mermaid::line_jump::rewrite_dasharray_style(
                        &rendered[hop.path].style,
                        f64::from(len),
                        s,
                        e,
                    );
                    dom.attr(*path, "style", style);
                }
                dom.attr(*path, "d", hop.d.clone());
                *d = hop.d;
            }
            if hand_drawn {
                // `rc.path(linePath, { roughness: 0.3, seed })`.
                let mut o = crate::rough::Options::default();
                o.roughness = 0.3;
                o.seed = cx.seed;
                for (path, d) in &paths {
                    let shape = crate::rough::path(d, &o);
                    if let Some((x, y, w, h)) = shape.bbox() {
                        let b = BBox::new(x, y, w, h);
                        edges_box = Some(edges_box.map_or(b, |t| t.union(b)));
                    }
                    let rough_d = shape.sets.first().map(|s| s.to_path()).unwrap_or_default();
                    dom.attr(*path, "d", rough_d);
                }
                paths.clear();
            }
            for (_, d) in &paths {
                if let Some((x0, y0, x1, y1)) = crate::grid::paint::path_bounds(d) {
                    let b = BBox::from_points(&[(x0 as f32, y0 as f32), (x1 as f32, y1 as f32)]);
                    edges_box = Some(edges_box.map_or(b, |t| t.union(b)));
                }
            }
        }
        if let Some((data, routed)) = &laid {
            // `insertEdge` along the routes, then the line hops.
            let mut paths: Vec<(String, String)> = Vec::with_capacity(edges.len());
            for r in routed {
                let Some(r) = r.as_ref() else {
                    paths.push((String::new(), String::new()));
                    continue;
                };
                let d = r.path.d.clone();
                let mut style = String::new();
                if look == "neo" {
                    let len = crate::flowchart::path_length::total_length(&d);
                    let _ = write!(
                        style,
                        "stroke-dasharray: 0 0 {} 0; stroke-dashoffset: 0;",
                        js_num(f64::from(len))
                    );
                }
                style.push_str("undefined;;;undefined");
                for q in r.drawn_points() {
                    let b = BBox::from_points(&[(f(q.x), f(q.y))]);
                    edges_box = Some(edges_box.map_or(b, |t| t.union(b)));
                }
                paths.push((d, style));
            }
            let rendered: Vec<RenderedEdgePath> = data
                .edges
                .iter()
                .zip(&paths)
                .filter(|(_, (d, _))| !d.is_empty())
                .map(|(e, (d, style))| RenderedEdgePath {
                    id: e.id.clone(),
                    data_points: e.points.clone(),
                    d: d.clone(),
                    style: style.clone(),
                })
                .collect();
            let index: Vec<usize> = (0..paths.len())
                .filter(|&k| !paths[k].0.is_empty())
                .collect();
            for hop in apply_elk_line_jumps(data, &rendered) {
                let (d, style) = &mut paths[index[hop.path]];
                if let Some((s, e)) = hop.dasharray {
                    let len = f64::from(crate::flowchart::path_length::total_length(&hop.d));
                    *style = rewrite_dasharray_style(style, len, s, e);
                }
                *d = hop.d;
            }
            for (k, ((p, c), (d, style))) in edges.iter().zip(paths).enumerate() {
                let Some(r) = routed[k].as_ref() else {
                    continue;
                };
                let path = dom.append(edge_paths, "path");
                dom.attr(path, "d", d)
                    .attr(path, "id", format!("{id}-edge_{p}_{c}"))
                    .attr(path, "class", edge_classes(&section, map, *p, *c))
                    .attr(path, "style", style)
                    .attr(path, "data-edge", "true")
                    .attr(path, "data-et", "edge")
                    .attr(path, "data-id", format!("edge_{p}_{c}"))
                    .attr(
                        path,
                        "data-points",
                        crate::elk::base64(
                            crate::layered::route_path::points_json(&r.route).as_bytes(),
                        ),
                    )
                    .attr(path, "data-look", look.clone());
            }
        }
        for &(p, c) in edges
            .iter()
            .filter(|_| grid_laid.is_none() && laid.is_none())
        {
            let eid = format!("edge_{p}_{c}");
            let el = dom.append(edge_labels, "g");
            dom.attr(el, "class", "edgeLabel");
            let lg = dom.append(el, "g");
            dom.attr(lg, "class", "label")
                .attr(lg, "data-id", eid.clone())
                .attr(lg, "transform", "translate(0, 0)");
            if html_labels {
                dom.append_raw(
                    lg,
                    r#"<foreignObject width="0" height="0"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"><span class="edgeLabel"></span></div></foreignObject>"#.to_string(),
                );
            } else {
                let text = dom.append(lg, "text");
                dom.attr(text, "y", "-10.1")
                    .attr(text, "text-anchor", "middle");
                svg_rows(&mut dom, text, &[Vec::new()], true);
                // The label's `<g>` and background stay where `createText`
                // made them.
                let bg = dom.append(edge_labels, "g");
                let rect = dom.append(bg, "rect");
                dom.attr(rect, "class", "background")
                    .attr(rect, "style", "stroke: none");
            }

            let pts = edge_points(centers[p], centers[c]);
            let d = basis(&pts);
            let classes = edge_classes(&section, map, p, c);
            let mut style = String::new();
            if look == "neo" {
                let len = path_length(&d);
                let _ = write!(
                    style,
                    "stroke-dasharray: 0 0 {} 0; stroke-dashoffset: 0;",
                    js_num(f64::from(len))
                );
            }
            style.push_str("undefined;;;undefined");
            let json: Vec<String> = pts
                .iter()
                .map(|(x, y)| format!(r#"{{"x":{},"y":{}}}"#, js_num(*x), js_num(*y)))
                .collect();
            let json = format!("[{}]", json.join(","));
            let path = dom.append(edge_paths, "path");
            dom.attr(path, "d", d)
                .attr(path, "id", format!("{id}-{eid}"))
                .attr(path, "class", classes)
                .attr(path, "style", style)
                .attr(path, "data-edge", "true")
                .attr(path, "data-et", "edge")
                .attr(path, "data-id", eid)
                .attr(path, "data-points", crate::elk::base64(json.as_bytes()))
                .attr(path, "data-look", look.clone());
            let b = edge_bbox(&pts);
            edges_box = Some(edges_box.map_or(b, |t| t.union(b)));
        }
        let total = match (edges_box, nodes_box) {
            (Some(e), Some(n)) => Some(e.union(n)),
            (e, n) => e.or(n),
        };

        if let Some(b) = total {
            let width = f64::from(b.w) + padding * 2.0;
            let height = f64::from(b.h) + padding * 2.0;
            dom.attr(Dom::ROOT, "class", "mindmapDiagram");
            doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);
            dom.attr(
                Dom::ROOT,
                "viewBox",
                format!(
                    "{} {} {} {}",
                    js_num(f64::from(b.x) - padding),
                    js_num(f64::from(b.y) - padding),
                    js_num(width),
                    js_num(height)
                ),
            );
        }
    }

    // `insertLookDefs`.
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    for (suffix, size, offset) in [
        ("drop-shadow", "130%", "4"),
        ("drop-shadow-small", "150%", "2"),
    ] {
        let defs = dom.append(Dom::ROOT, "defs");
        let filter = dom.append(defs, "filter");
        dom.attr(filter, "id", format!("{id}-{suffix}"))
            .attr(filter, "height", size)
            .attr(filter, "width", size);
        let shadow = dom.append(filter, "feDropShadow");
        dom.attr(shadow, "dx", offset)
            .attr(shadow, "dy", offset)
            .attr(shadow, "stdDeviation", "0")
            .attr(shadow, "flood-opacity", "0.06")
            .attr(shadow, "flood-color", flood);
    }
    let gradient = |dom: &mut Dom, parent: NodeId| {
        let g = dom.append(parent, "linearGradient");
        dom.attr(g, "id", format!("{id}-gradient"))
            .attr(g, "gradientUnits", "objectBoundingBox")
            .attr(g, "x1", "0%")
            .attr(g, "y1", "0%")
            .attr(g, "x2", "100%")
            .attr(g, "y2", "0%");
        for (offset, color) in [("0%", "gradientStart"), ("100%", "gradientStop")] {
            let s = dom.append(g, "stop");
            dom.attr(s, "offset", offset)
                .attr(s, "stop-color", theme.s(color))
                .attr(s, "stop-opacity", "1");
        }
    };
    if theme.get("useGradient").truthy() {
        gradient(&mut dom, Dom::ROOT);
        if !map.nodes.is_empty()
            && theme.get("gradientStart").truthy()
            && theme.get("gradientStop").truthy()
        {
            let defs = dom.append(Dom::ROOT, "defs");
            gradient(&mut dom, defs);
        }
    }

    doc::finish(
        dom,
        id,
        "mindmap",
        raw.and_then(|r| r.get("accTitle")).and_then(Value::as_str),
        raw.and_then(|r| r.get("accDescr")).and_then(Value::as_str),
        css,
    )
}
