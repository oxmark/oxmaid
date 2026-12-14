//! The `handDrawn` look of state diagrams: Mermaid's state shapes and
//! composite frames drawn by rough.js with `handDrawnSeed`. A leaf's layout
//! size is the `getBBox` of its drawing (`insertMeasuredNode`).

use std::fmt::Write;

use super::emit::{attr, Ctx};
use super::{Node, StateKind};
use crate::flowchart::hand_drawn::rounded_rect_path;
use crate::rough::{self, Drawable, FillStyle, Options, RectF, SetKind};
use crate::svg::esc;

/// How rough.js' `svg.draw` paints a drawing's sets.
pub(super) struct Pen<'a> {
    pub fill: &'a str,
    pub stroke: &'a str,
    pub stroke_width: f64,
    /// `fillWeight`, when the options set one (`strokeWidth / 2` otherwise).
    pub fill_weight: Option<f64>,
    /// `strokeLineDash`, joined.
    pub stroke_dash: Option<&'a str>,
    /// `fillLineDash`, joined.
    pub fill_dash: Option<&'a str>,
    /// A `style` the shape gives each path afterwards.
    pub style: Option<&'a str>,
}

impl<'a> Pen<'a> {
    /// `userNodeOverrides(node, {})` with the given colors.
    fn node(fill: &'a str, stroke: &'a str, stroke_width: f64) -> Self {
        Pen {
            fill,
            stroke,
            stroke_width,
            fill_weight: Some(1.5),
            stroke_dash: Some("0 0"),
            fill_dash: Some("0 0"),
            style: None,
        }
    }

    /// Plain rough.js options with the given colors.
    fn plain(fill: &'a str, stroke: &'a str) -> Self {
        Pen {
            fill,
            stroke,
            stroke_width: 1.0,
            fill_weight: None,
            stroke_dash: None,
            fill_dash: None,
            style: None,
        }
    }
}

fn num(v: f64) -> String {
    crate::dom::js_num(v).to_string()
}

/// The `<path>`s rough.js' `svg.draw` writes for a drawing.
pub(super) fn write_sets(out: &mut String, d: &Drawable, pen: &Pen) {
    let style = pen
        .style
        .map(|s| format!(r#" style="{}""#, esc(s)))
        .unwrap_or_default();
    for set in &d.sets {
        let path = set.d();
        out.reserve(path.len() + 120);
        match set.kind {
            SetKind::Path => {
                let _ = write!(
                    out,
                    r#"<path d="{path}" stroke="{}" stroke-width="{}" fill="none""#,
                    esc(pen.stroke),
                    num(pen.stroke_width)
                );
                if let Some(dash) = pen.stroke_dash {
                    let _ = write!(out, r#" stroke-dasharray="{dash}""#);
                }
            }
            SetKind::FillPath => {
                let _ = write!(
                    out,
                    r#"<path d="{path}" stroke="none" stroke-width="0" fill="{}""#,
                    esc(pen.fill)
                );
            }
            SetKind::FillSketch => {
                let weight = pen.fill_weight.unwrap_or(pen.stroke_width / 2.0);
                let _ = write!(
                    out,
                    r#"<path d="{path}" stroke="{}" stroke-width="{}" fill="none""#,
                    esc(pen.fill),
                    num(weight)
                );
                if let Some(dash) = pen.fill_dash {
                    let _ = write!(out, r#" stroke-dasharray="{dash}""#);
                }
            }
        }
        out.push_str(&style);
        out.push_str("></path>");
    }
}

/// The drawing's `getBBox`.
pub(super) fn bbox(d: &Drawable) -> Option<RectF> {
    d.bbox().map(RectF::from_f64)
}

fn unite(a: Option<RectF>, b: Option<RectF>) -> Option<RectF> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, b) => a.or(b),
    }
}

/// A `<foreignObject>` of the given size inside a group translated by
/// `(tx, ty)`: its box in the parent's coordinates.
pub(super) fn label_box(tx: f64, ty: f64, w: f64, h: f64) -> RectF {
    RectF::from_f64((0.0, 0.0, w, h)).translate(tx as f32, ty as f32)
}

/// `compileStyles` of a state: its classes' styles, then its own; the last
/// value of a key wins.
fn style_of<'a>(ctx: &'a Ctx, node: &'a Node, key: &str) -> Option<&'a str> {
    let classes = node
        .classes
        .iter()
        .filter_map(|c| ctx.class_defs.iter().find(|d| &d.name == c))
        .flat_map(|d| d.styles.iter());
    classes
        .chain(node.styles.iter())
        .filter(|(k, _)| k.trim() == key)
        .last()
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

/// A leaf state's shape in the hand-drawn look: the children of its node
/// group up to the label (exclusive) and the shapes' box. `None` for the
/// shapes drawn as in the other looks.
pub(super) fn leaf_shape(
    ctx: &Ctx,
    node: &Node,
    w: f64,
    h: f64,
    has_description: bool,
) -> Option<(String, Option<RectF>)> {
    let seed = ctx.seed;
    let theme = ctx.theme;
    let mut out = String::new();
    let b = match node.kind {
        StateKind::Start => {
            // `solidStateFill(lineColor)`.
            let line = theme.s("lineColor");
            let mut o = Options::default();
            o.roughness = 0.7;
            o.fill = true;
            o.hachure_angle = 120.0;
            o.hachure_gap = 1.5;
            o.fill_weight = 1.5;
            o.seed = seed;
            let d = rough::circle(0.0, 0.0, w, &o);
            let mut pen = Pen::plain(&line, &line);
            pen.fill_weight = Some(1.5);
            out.push_str(r#"<g class="state-start" r="7" width="14" height="14">"#);
            write_sets(&mut out, &d, &pen);
            out.push_str("</g>");
            bbox(&d)
        }
        StateKind::End => {
            let main = style_of(ctx, node, "fill")
                .map(str::to_string)
                .unwrap_or_else(|| theme.s("mainBkg"));
            let line = theme.s("lineColor");
            let inner = {
                let v = theme.get("stateBorder");
                if v.is_nullish() {
                    theme.s("nodeBorder")
                } else {
                    v.to_js_string()
                }
            };
            // The shape's own default size: the layout gives it none.
            let w = 14.0;
            let mut o = Options::mermaid_node(2.0, seed);
            let outer = rough::circle(0.0, 0.0, w, &o);
            o.fill_style = FillStyle::Solid;
            let core = rough::circle(0.0, 0.0, w * 5.0 / 14.0, &o);
            let mut pen = Pen::node(&main, &line, 2.0);
            pen.style = Some("");
            out.push_str("<g>");
            write_sets(&mut out, &outer, &pen);
            let mut pen = Pen::node(&inner, &inner, 2.0);
            pen.style = Some("");
            out.push_str("<g>");
            write_sets(&mut out, &core, &pen);
            out.push_str("</g></g>");
            unite(bbox(&outer), bbox(&core))
        }
        StateKind::Fork | StateKind::Join => {
            let line = theme.s("lineColor");
            let sw = stroke_width(ctx, node);
            let o = Options::mermaid_node(sw, seed);
            let d = rough::rectangle(-w / 2.0, -h / 2.0, w, h, &o);
            out.push_str("<g>");
            write_sets(&mut out, &d, &Pen::node(&line, &line, sw));
            out.push_str("</g>");
            bbox(&d)
        }
        StateKind::Choice => {
            let s = w.max(28.0);
            let pts = [
                (0.0, s / 2.0),
                (s / 2.0, 0.0),
                (0.0, -s / 2.0),
                (-s / 2.0, 0.0),
            ];
            let path = crate::flowchart::hand_drawn::neo_points_path(&pts);
            let (fill, stroke) = colors(ctx, node);
            let sw = stroke_width(ctx, node);
            let o = Options::mermaid_node(sw, seed);
            let d = rough::path(&path, &o);
            out.push_str("<g>");
            write_sets(&mut out, &d, &Pen::node(&fill, &stroke, sw));
            out.push_str("</g>");
            bbox(&d)
        }
        StateKind::Normal if !has_description => {
            // `roundedRect` (`drawRect`): `rc.path` of the rounded box.
            let radius = theme.get("radius");
            let r = if radius.is_nullish() {
                5.0
            } else {
                radius.to_num()
            };
            let (fill, stroke) = colors(ctx, node);
            let sw = stroke_width(ctx, node);
            let mut o = Options::mermaid_node(sw, seed);
            if fill == "none" || fill == "transparent" {
                o.fill = false;
            }
            let path = if r != 0.0 {
                rounded_rect_path(-w / 2.0, -h / 2.0, w, h, r)
            } else {
                String::new()
            };
            let d = if r != 0.0 {
                rough::path(&path, &o)
            } else {
                rough::rectangle(-w / 2.0, -h / 2.0, w, h, &o)
            };
            let css: Vec<String> = node
                .styles
                .iter()
                .map(|(k, v)| format!("{k}:{v}"))
                .collect();
            let _ = write!(
                out,
                r#"<g class="basic label-container" style="{}">"#,
                attr(&css.join(","))
            );
            write_sets(&mut out, &d, &Pen::node(&fill, &stroke, sw));
            out.push_str("</g>");
            bbox(&d)
        }
        _ => return None,
    };
    Some((out, b))
}

fn colors(ctx: &Ctx, node: &Node) -> (String, String) {
    (
        style_of(ctx, node, "fill")
            .map(str::to_string)
            .unwrap_or_else(|| ctx.theme.s("mainBkg")),
        style_of(ctx, node, "stroke")
            .map(str::to_string)
            .unwrap_or_else(|| ctx.theme.s("nodeBorder")),
    )
}

fn stroke_width(ctx: &Ctx, node: &Node) -> f64 {
    style_of(ctx, node, "stroke-width")
        .and_then(|w| w.replacen("px", "", 1).trim().parse().ok())
        .unwrap_or(1.3)
}

/// The `note` shape in the hand-drawn look: its rough `<g>` and box.
pub(super) fn note_shape(ctx: &Ctx, w: f64, h: f64) -> (String, Option<RectF>) {
    let fill = ctx.theme.s("noteBkgColor");
    let stroke = ctx.theme.s("noteBorderColor");
    let o = Options::mermaid_node(1.3, ctx.seed);
    let d = rough::rectangle(-w / 2.0, -h / 2.0, w, h, &o);
    let mut out = String::from(r#"<g class="basic label-container outer-path">"#);
    write_sets(&mut out, &d, &Pen::node(&fill, &stroke, 1.3));
    out.push_str("</g>");
    (out, bbox(&d))
}

/// `roundedWithTitle` in the hand-drawn look: the outer `<g>` and the inner
/// one, with their boxes.
pub(super) fn composite_frames(
    ctx: &Ctx,
    (x, y, w, h): (f64, f64, f64, f64),
    (inner_y, inner_h): (f64, f64),
    alt: bool,
) -> (String, String, Option<RectF>, Option<RectF>) {
    let theme = ctx.theme;
    let title_bkg = theme.s("compositeTitleBackground");
    let border = theme.s("nodeBorder");
    let inner_fill = theme.s(if alt {
        "altBackground"
    } else {
        "compositeBackground"
    });
    let mut o = Options::default();
    o.roughness = 0.7;
    o.fill = true;
    o.fill_style = FillStyle::Solid;
    o.seed = ctx.seed;
    let outer = rough::path(&rounded_rect_path(x, y, w, h, 10.0), &o);
    let mut o = Options::default();
    o.fill = true;
    o.fill_style = if alt {
        FillStyle::Hachure
    } else {
        FillStyle::Solid
    };
    o.seed = ctx.seed;
    let inner = rough::rectangle(x, inner_y, w, inner_h, &o);
    let mut a = String::from(r#"<g class="outer">"#);
    write_sets(&mut a, &outer, &Pen::plain(&title_bkg, &border));
    a.push_str("</g>");
    let mut b = String::from(r#"<g class="inner">"#);
    write_sets(&mut b, &inner, &Pen::plain(&inner_fill, &border));
    b.push_str("</g>");
    (a, b, bbox(&outer), bbox(&inner))
}

/// `divider` in the hand-drawn look: its `<g>` and box.
pub(super) fn divider_frame(
    ctx: &Ctx,
    (x, y, w, h): (f64, f64, f64, f64),
) -> (String, Option<RectF>) {
    let fill = {
        let v = ctx.theme.get("altBackground");
        if v.is_nullish() {
            "#efefef".to_string()
        } else {
            v.to_js_string()
        }
    };
    let border = ctx.theme.s("nodeBorder");
    let mut o = Options::default();
    o.roughness = 0.5;
    o.fill = true;
    o.fill_style = FillStyle::Solid;
    o.seed = ctx.seed;
    let d = rough::rectangle(x, y, w, h, &o);
    let mut out = String::from(r#"<g class="divider">"#);
    let mut pen = Pen::plain(&fill, &border);
    pen.stroke_dash = Some("5");
    write_sets(&mut out, &d, &pen);
    out.push_str("</g>");
    (out, bbox(&d))
}

/// A transition in the hand-drawn look: `rc.path(linePath, { roughness:
/// 0.3, seed })`, its `d` and box.
pub(super) fn edge_path(ctx: &Ctx, d: &str) -> (String, Option<RectF>) {
    let mut o = Options::default();
    o.roughness = 0.3;
    o.seed = ctx.seed;
    let shape = rough::path(d, &o);
    let b = bbox(&shape);
    (
        shape.sets.first().map(|s| s.to_path()).unwrap_or_default(),
        b,
    )
}
