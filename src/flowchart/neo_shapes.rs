//! The neo look's rough.js shapes (`rendering-elements/shapes/*.ts`): drawn
//! with `roughness: 0` and a solid fill, sized by their `getBBox`.

use std::fmt::Write;

use super::hand_drawn::{
    circle_points, neo_points_path, write_sets, write_sets_with, Hd, NodeStyles, Paint,
};
use super::neo::{Label, Shape};
use super::NodeShape;
use crate::elk::js;
use crate::elk::mermaid::{Outline, P};
use crate::rough::{self, Drawable, RectF};
use crate::svg::esc;

/// What a shape reads off its node.
pub(crate) struct Ctx<'a> {
    /// The node's styles, the look's colors and `nodeStyles` (set on the
    /// outline's paths); `None` to get the outline alone.
    pub(crate) paint: Option<(NodeStyles, &'a Hd, &'a str)>,
    pub(crate) label: &'a Label,
    /// `node.padding` (`flowchart.padding`).
    pub(crate) padding: f64,
}

impl Ctx<'_> {
    /// `bbox.x - (bbox.left ?? 0)` and `bbox.y - (bbox.top ?? 0)`: zero for
    /// an HTML label, the `<text>` box's origin otherwise.
    fn label_origin(&self) -> (f64, f64) {
        self.label
            .svg
            .as_ref()
            .map_or((0.0, 0.0), |t| (t.bbox.x, t.bbox.y))
    }

    /// `rc.path(d, options)` with `options.roughness = 0` and a solid fill;
    /// `fill_none`: `userNodeOverrides(node, { fill: 'none' })`.
    fn path(&self, d: &str, fill_none: bool) -> (Drawable, Paint) {
        let (st, hd, _) = self.paint.as_ref().expect("a drawing context");
        let mut p = Paint::new(st, hd);
        if fill_none {
            p.fill = "none".into();
        }
        let mut o = p.options(hd, true);
        o.roughness = 0.0;
        o.fill_style = rough::FillStyle::Solid;
        (rough::path(d, &o), p)
    }

    /// `rc.polygon(points, options)`, likewise.
    fn polygon(&self, points: &[(f64, f64)]) -> (Drawable, Paint) {
        let (st, hd, _) = self.paint.as_ref().expect("a drawing context");
        let p = Paint::new(st, hd);
        let mut o = p.options(hd, false);
        o.roughness = 0.0;
        o.fill_style = rough::FillStyle::Solid;
        let pts: Vec<rough::Point> = points.iter().map(|&(x, y)| [x, y]).collect();
        (rough::polygon(&pts, &o), p)
    }

    /// `rc.circle(0, 0, diameter, options)`, likewise.
    fn circle(&self, diameter: f64) -> (Drawable, Paint) {
        let (st, hd, _) = self.paint.as_ref().expect("a drawing context");
        let p = Paint::new(st, hd);
        let mut o = p.options(hd, false);
        o.roughness = 0.0;
        o.fill_style = rough::FillStyle::Solid;
        (rough::circle(0.0, 0.0, diameter, &o), p)
    }

    fn style(&self) -> String {
        let style = self.paint.as_ref().map_or("", |p| p.2);
        format!(r#" style="{}"></path>"#, esc(style))
    }

    /// The paths `rc.path` draws, styled with `nodeStyles`.
    fn paths(&self, d: &Drawable, p: &Paint) -> String {
        let mut sets = String::new();
        write_sets(&mut sets, d, p);
        sets.replace("></path>", &self.style())
    }

    /// The `<g>` `rc.path` draws, its paths styled with `nodeStyles`.
    fn group(&self, d: &Drawable, p: &Paint, attrs: &str) -> String {
        format!("<g{attrs}>{}</g>", self.paths(d, p))
    }

    /// The `<g>` `rc.polygon` draws (its fill `evenodd`).
    fn polygon_group(&self, d: &Drawable, p: &Paint, attrs: &str) -> String {
        let mut sets = String::new();
        write_sets_with(&mut sets, d, p, true);
        format!("<g{attrs}>{}</g>", sets.replace("></path>", &self.style()))
    }

    /// `mergePaths(rc.path(...))`: one `<path>` with all the `d`s, the fill
    /// and stroke of the fill and outline paths, in a `<g>`.
    fn merged(&self, d: &Drawable, p: &Paint) -> String {
        let all: Vec<String> = d.sets.iter().map(|s| s.d().to_string()).collect();
        let mut out = format!(r#"<g><path d="{}""#, all.join(" "));
        if d.sets.iter().any(|s| s.kind != rough::SetKind::Path) {
            let _ = write!(out, r#" fill="{}" fill-opacity="1""#, esc(&p.fill));
        }
        if d.sets.iter().any(|s| s.kind == rough::SetKind::Path) {
            let _ = write!(
                out,
                r#" stroke="{}" stroke-width="{}" stroke-opacity="1""#,
                esc(&p.stroke),
                esc(&p.stroke_width)
            );
        }
        out.push_str(&self.style());
        out.push_str("</g>");
        out
    }
}

/// The union of drawings' boxes, as a container's `getBBox` takes it.
fn union_box(ds: &[&Drawable]) -> Option<RectF> {
    ds.iter()
        .filter_map(|d| d.bbox())
        .map(RectF::from_f64)
        .reduce(RectF::union)
}

/// A shape sized by its outline's box, drawn with a `translate(dx, dy)`.
fn sized(b: Option<RectF>, svg: String, fallback: (f64, f64), (dx, dy): (f64, f64)) -> Shape {
    let (w, h) = b.map_or(fallback, |b| (f64::from(b.w), f64::from(b.h)));
    Shape {
        w,
        h,
        svg,
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: b.map(|b| {
            (
                f64::from(b.x) + dx,
                f64::from(b.y) + dy,
                f64::from(b.w),
                f64::from(b.h),
            )
        }),
        draw: None,
        rough_at: Some(fallback),
    }
}

/// Appends the label's own `transform` (see `write_node`).
fn with_label(mut s: Shape, x: f64, y: f64) -> Shape {
    let _ = write!(s.svg, "\u{2}translate({},{})", js(x), js(y));
    s
}

fn pts(v: &[(f64, f64)]) -> Vec<P> {
    v.iter().map(|&(x, y)| P::new(x, y)).collect()
}

/// `generateFullSineWavePoints`.
fn sine_wave(x1: f64, y1: f64, x2: f64, y2: f64, amplitude: f64, cycles: f64) -> Vec<(f64, f64)> {
    let steps = 50;
    let dx = x2 - x1;
    let dy = y2 - y1;
    let cycle = dx / cycles;
    let frequency = (2.0 * std::f64::consts::PI) / cycle;
    let mid = y1 + dy / 2.0;
    (0..=steps)
        .map(|i| {
            let t = f64::from(i) / f64::from(steps);
            let x = x1 + t * dx;
            (
                x,
                mid + amplitude * crate::jsmath::sin(frequency * (x - x1)),
            )
        })
        .collect()
}

/// The curly braces' own `generateCirclePoints`: `negate` as `curlyBraceLeft`
/// and `curlyBraces`, plain as `curlyBraceRight`.
fn brace_points(
    cx: f64,
    cy: f64,
    r: f64,
    n: usize,
    a0: f64,
    a1: f64,
    negate: bool,
) -> Vec<(f64, f64)> {
    let v = circle_points(cx, cy, r, n, a0, a1);
    if negate {
        v
    } else {
        v.into_iter().map(|(x, y)| (-x, -y)).collect()
    }
}

/// Whether [`shape`] draws this kind.
pub(crate) fn handles(kind: NodeShape) -> bool {
    matches!(
        kind,
        NodeShape::Brace
            | NodeShape::BraceRight
            | NodeShape::Braces
            | NodeShape::Document
            | NodeShape::Delay
            | NodeShape::CurvedTrapezoid
            | NodeShape::NotchedPentagon
            | NodeShape::LinedDocument
            | NodeShape::Documents
            | NodeShape::StackedRect
            | NodeShape::Flag
            | NodeShape::BowTieRect
            | NodeShape::CrossedCircle
            | NodeShape::TaggedDocument
            | NodeShape::TaggedRect
            | NodeShape::HorizontalCylinder
            | NodeShape::LinedCylinder
            | NodeShape::Text
            | NodeShape::Odd
            | NodeShape::Note
            | NodeShape::Choice
    )
}

/// The outline a node of this module's links end on.
pub(crate) fn outline(
    kind: NodeShape,
    label: &Label,
    drawn: &Shape,
    padding: f64,
) -> Option<Outline> {
    if drawn.draw.is_some() || !handles(kind) {
        return None;
    }
    let ctx = Ctx {
        paint: None,
        label,
        padding,
    };
    shape(kind, &ctx).map(|(_, o)| o)
}

/// A neo-look node drawn by this module, and the outline its links end on
/// (with no drawing context, the outline alone and an empty shape).
pub(crate) fn shape(kind: NodeShape, c: &Ctx) -> Option<(Shape, Outline)> {
    let (lw, lh) = (c.label.width, c.label.height);
    let (ox, oy) = c.label_origin();
    let empty = || Shape {
        w: 0.0,
        h: 0.0,
        svg: String::new(),
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: None,
        draw: None,
        rough_at: None,
    };
    // The outline alone: no drawing.
    macro_rules! outline_only {
        ($o:expr) => {
            if c.paint.is_none() {
                return Some((empty(), $o));
            }
        };
    }
    Some(match kind {
        NodeShape::Brace | NodeShape::BraceRight | NodeShape::Braces => {
            let (px, py) = (18.0, 12.0);
            let (w, h) = if kind == NodeShape::Brace {
                (lw + px, lh + py)
            } else {
                (lw + 2.0 * px, lh + 2.0 * py)
            };
            let r = (h * 0.1).max(5.0);
            let cp = |cx, cy, n, a0, a1| {
                brace_points(cx, cy, r, n, a0, a1, kind != NodeShape::BraceRight)
            };
            let mut braces: Vec<Vec<(f64, f64)>> = Vec::new();
            let mut rect: Vec<(f64, f64)> = Vec::new();
            let left = |n0: usize| {
                let mut v = cp(w / 2.0, -h / 2.0, n0, -90.0, 0.0);
                v.push((-w / 2.0 - r, r));
                v.extend(cp(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
                v.extend(cp(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
                v.push((-w / 2.0 - r, -h / 2.0));
                v.extend(cp(w / 2.0, h / 2.0, 20, 0.0, 90.0));
                v
            };
            let (dx, label_x) = match kind {
                NodeShape::Brace => {
                    braces.push(left(30));
                    rect.push((w / 2.0, -h / 2.0 - r));
                    rect.push((-w / 2.0, -h / 2.0 - r));
                    rect.extend(cp(w / 2.0, -h / 2.0, 20, -90.0, 0.0));
                    rect.push((-w / 2.0 - r, -r));
                    rect.extend(cp(w / 2.0 + w * 0.1, -r, 20, -180.0, -270.0));
                    rect.extend(cp(w / 2.0 + w * 0.1, r, 20, -90.0, -180.0));
                    rect.push((-w / 2.0 - r, h / 2.0));
                    rect.extend(cp(w / 2.0, h / 2.0, 20, 0.0, 90.0));
                    rect.push((-w / 2.0, h / 2.0 + r));
                    rect.push((w / 2.0, h / 2.0 + r));
                    (r, -w / 2.0 + r - ox)
                }
                NodeShape::BraceRight => {
                    let mut v = cp(w / 2.0, -h / 2.0, 20, -90.0, 0.0);
                    v.push((w / 2.0 + r, -r));
                    v.extend(cp(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
                    v.extend(cp(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
                    v.push((w / 2.0 + r, h / 2.0));
                    v.extend(cp(w / 2.0, h / 2.0, 20, 0.0, 90.0));
                    braces.push(v);
                    rect.push((-w / 2.0, -h / 2.0 - r));
                    rect.push((w / 2.0, -h / 2.0 - r));
                    rect.extend(cp(w / 2.0, -h / 2.0, 20, -90.0, 0.0));
                    rect.push((w / 2.0 + r, -r));
                    rect.extend(cp(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
                    rect.extend(cp(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
                    rect.push((w / 2.0 + r, h / 2.0));
                    rect.extend(cp(w / 2.0, h / 2.0, 20, 0.0, 90.0));
                    rect.push((w / 2.0, h / 2.0 + r));
                    rect.push((-w / 2.0, h / 2.0 + r));
                    (-r, -lw / 2.0 - ox)
                }
                _ => {
                    // `curlyBraces`: the right brace is drawn (inserted) last,
                    // so it comes first.
                    let mut right = cp(-w / 2.0 + r + r / 2.0, -h / 2.0, 20, -90.0, -180.0);
                    right.push((w / 2.0 - r / 2.0, r));
                    right.extend(cp(-w / 2.0 - r / 2.0, -r, 20, 0.0, 90.0));
                    right.extend(cp(-w / 2.0 - r / 2.0, r, 20, -90.0, 0.0));
                    right.push((w / 2.0 - r / 2.0, -r));
                    right.extend(cp(-w / 2.0 + r + r / 2.0, h / 2.0, 30, -180.0, -270.0));
                    braces.push(right.clone());
                    braces.push(left(30));
                    rect.push((w / 2.0, -h / 2.0 - r));
                    rect.push((-w / 2.0, -h / 2.0 - r));
                    rect.extend(cp(w / 2.0, -h / 2.0, 20, -90.0, 0.0));
                    rect.push((-w / 2.0 - r, -r));
                    rect.extend(cp(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
                    rect.extend(cp(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
                    rect.push((-w / 2.0 - r, h / 2.0));
                    rect.extend(cp(w / 2.0, h / 2.0, 20, 0.0, 90.0));
                    rect.push((-w / 2.0, h / 2.0 + r));
                    rect.push((w / 2.0 - r - r / 2.0, h / 2.0 + r));
                    rect.extend(right);
                    (r - r / 4.0, -lw / 2.0 - ox)
                }
            };
            outline_only!(Outline::Polygon(pts(&rect)));
            let mut svg = format!(r#"<g class="text" transform="translate({}, 0)">"#, js(dx));
            let mut drawn = Vec::new();
            for b in &braces {
                let d = neo_points_path(b).replace('Z', "");
                let (d, p) = c.path(&d, true);
                svg.push_str(&c.group(&d, &p, ""));
                drawn.push(d);
            }
            let (rd, rp) = c.path(&neo_points_path(&rect), true);
            svg.push_str(&c.group(&rd, &rp, r#" stroke-opacity="0""#));
            svg.push_str("</g>");
            drawn.push(rd);
            let b = union_box(&drawn.iter().collect::<Vec<_>>());
            let s = sized(b, svg, (w, h), (dx, 0.0));
            (
                with_label(s, label_x, -lh / 2.0 - oy),
                Outline::Polygon(pts(&rect)),
            )
        }
        NodeShape::Document => {
            let (px, py) = (16.0, 12.0);
            let w = lw + px * 2.0;
            let h = lh + py * 2.0;
            let a = h / 4.0;
            let fh = h + a;
            let extra = if 14.0 - w > 0.0 {
                (14.0 - w) / 2.0
            } else {
                0.0
            };
            let mut points = vec![(-w / 2.0 - extra, fh / 2.0)];
            points.extend(sine_wave(
                -w / 2.0 - extra,
                fh / 2.0,
                w / 2.0 + extra,
                fh / 2.0,
                a,
                0.8,
            ));
            points.push((w / 2.0 + extra, -fh / 2.0));
            points.push((-w / 2.0 - extra, -fh / 2.0));
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let attrs = format!(
                r#" class="basic label-container outer-path" transform="translate(0,{})""#,
                js(-a / 2.0)
            );
            let svg = c.group(&d, &p, &attrs);
            let s = sized(union_box(&[&d]), svg, (w, fh), (0.0, -a / 2.0));
            (
                with_label(s, -w / 2.0 + c.padding - ox, -h / 2.0 + c.padding - a - oy),
                Outline::Polygon(pts(&points)),
            )
        }
        NodeShape::Delay => {
            let (px, py) = (16.0, 12.0);
            let h = lh.max(10.0) + py * 2.0;
            let r = h / 2.0;
            let cap = r - (r * r - (lh / 2.0) * (lh / 2.0)).max(0.0).sqrt();
            let w = lw.max(15.0) + cap * 2.0 + px * 2.0;
            let mut points = vec![(-w / 2.0, -h / 2.0), (w / 2.0 - r, -h / 2.0)];
            points.extend(circle_points(-w / 2.0 + r, 0.0, r, 50, 90.0, 270.0));
            points.push((w / 2.0 - r, h / 2.0));
            points.push((-w / 2.0, h / 2.0));
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let svg = c.group(&d, &p, r#" class="basic label-container outer-path""#);
            let s = sized(union_box(&[&d]), svg, (w, h), (0.0, 0.0));
            (s, Outline::Polygon(pts(&points)))
        }
        NodeShape::CurvedTrapezoid => {
            let (px, py) = (16.0, 12.0);
            let h = (lh + py * 2.0).max(5.0);
            let r = h / 2.0;
            let cap = r - (r * r - (lh / 2.0) * (lh / 2.0)).max(0.0).sqrt();
            let side = (h / 4.0).max(cap);
            let w = (lw + px * 2.0 + side * 2.0)
                .max((lw + px * 2.0) * 1.25)
                .max(20.0);
            let rw = w - r;
            let tw = h / 4.0;
            let mut points = vec![(rw, 0.0), (tw, 0.0), (0.0, h / 2.0), (tw, h), (rw, h)];
            points.extend(circle_points(-rw, -h / 2.0, r, 50, 270.0, 90.0));
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let attrs = format!(
                r#" class="basic label-container outer-path" transform="translate({}, {})""#,
                js(-w / 2.0),
                js(-h / 2.0)
            );
            let svg = c.group(&d, &p, &attrs);
            let s = sized(union_box(&[&d]), svg, (w, h), (-w / 2.0, -h / 2.0));
            (s, Outline::Polygon(pts(&points)))
        }
        NodeShape::NotchedPentagon => {
            let (px, py) = (16.0, 12.0);
            let w = lw + px * 2.0;
            let h = lh + py * 2.0;
            let points = [
                ((-w / 2.0) * 0.8, -h / 2.0),
                ((w / 2.0) * 0.8, -h / 2.0),
                (w / 2.0, (-h / 2.0) * 0.6),
                (w / 2.0, h / 2.0),
                (-w / 2.0, h / 2.0),
                (-w / 2.0, (-h / 2.0) * 0.6),
            ];
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let svg = c.group(&d, &p, r#" class="basic label-container outer-path""#);
            let s = sized(union_box(&[&d]), svg, (w, h), (0.0, 0.0));
            (s, Outline::Polygon(pts(&points)))
        }
        NodeShape::LinedDocument => {
            let (px, py) = (16.0, 12.0);
            let w = lw + px * 2.0;
            let h = lh + py * 2.0;
            let a = h / 4.0;
            let fh = h + a;
            let e = (w / 2.0) * 0.1;
            let mut points = vec![(-w / 2.0 - e, -fh / 2.0), (-w / 2.0 - e, fh / 2.0)];
            points.extend(sine_wave(
                -w / 2.0 - e,
                fh / 2.0,
                w / 2.0 + e,
                fh / 2.0,
                a,
                0.8,
            ));
            points.extend([
                (w / 2.0 + e, -fh / 2.0),
                (-w / 2.0 - e, -fh / 2.0),
                (-w / 2.0, -fh / 2.0),
                (-w / 2.0, (fh / 2.0) * 1.1),
                (-w / 2.0, -fh / 2.0),
            ]);
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.polygon(&points);
            let attrs = format!(
                r#" class="basic label-container outer-path" transform="translate(0,{})""#,
                js(-a / 2.0)
            );
            let svg = c.polygon_group(&d, &p, &attrs);
            let s = sized(union_box(&[&d]), svg, (w, fh), (0.0, -a / 2.0));
            (
                with_label(
                    s,
                    -w / 2.0 + c.padding + e / 2.0 - ox,
                    -h / 2.0 + c.padding - a - oy,
                ),
                Outline::Polygon(pts(&points)),
            )
        }
        NodeShape::Documents => {
            let (px, py) = (16.0, 12.0);
            let w = lw + px * 2.0;
            let h = lh + py * 3.0;
            let a = h / 4.0;
            let fh = h + a / 2.0;
            let (x, y) = (-w / 2.0, -fh / 2.0);
            const O: f64 = 10.0;
            let wave = sine_wave(x - O, y + fh + O, x + w - O, y + fh + O, a, 0.8);
            let last = wave[wave.len() - 1];
            let mut outer = vec![(x - O, y + O), (x - O, y + fh + O)];
            outer.extend(wave);
            outer.extend([
                (x + w - O, last.1 - O),
                (x + w, last.1 - O),
                (x + w, last.1 - 2.0 * O),
                (x + w + O, last.1 - 2.0 * O),
                (x + w + O, y - O),
                (x + O, y - O),
                (x + O, y),
                (x, y),
                (x, y + O),
            ]);
            let inner = [
                (x, y + O),
                (x + w - O, y + O),
                (x + w - O, last.1 - O),
                (x + w, last.1 - O),
                (x + w, y),
                (x, y),
            ];
            outline_only!(Outline::Polygon(pts(&outer)));
            let (od, op) = c.path(&neo_points_path(&outer), false);
            let (id, ip) = c.path(&neo_points_path(&inner), false);
            let svg = format!(
                r#"<g class="basic label-container outer-path" transform="translate(0,{})">{}{}</g>"#,
                js(-a / 2.0),
                c.paths(&od, &op),
                c.group(&id, &ip, "")
            );
            let s = sized(union_box(&[&od, &id]), svg, (w, fh), (0.0, -a / 2.0));
            let mut s = s;
            let _ = write!(
                s.svg,
                "\u{2}translate({}, {})",
                js(-(lw / 2.0) - O - ox),
                js(-(lh / 2.0) + O - a - oy)
            );
            (s, Outline::Polygon(pts(&outer)))
        }
        NodeShape::StackedRect => {
            let (px, py) = (16.0, 12.0);
            const O: f64 = 10.0;
            let w = lw + px * 2.0;
            let h = lh + py * 2.0;
            let (x, y) = (-w / 2.0, -h / 2.0);
            let outer = [
                (x - O, y + O),
                (x - O, y + h + O),
                (x + w - O, y + h + O),
                (x + w - O, y + h),
                (x + w, y + h),
                (x + w, y + h - O),
                (x + w + O, y + h - O),
                (x + w + O, y - O),
                (x + O, y - O),
                (x + O, y),
                (x, y),
                (x, y + O),
            ];
            let inner = [
                (x, y + O),
                (x + w - O, y + O),
                (x + w - O, y + h),
                (x + w, y + h),
                (x + w, y),
                (x, y),
            ];
            outline_only!(Outline::Polygon(pts(&outer)));
            let (od, op) = c.path(&neo_points_path(&outer), false);
            let (id, ip) = c.path(&neo_points_path(&inner), false);
            let svg = format!(
                r#"<g class="basic label-container outer-path">{}{}</g>"#,
                c.merged(&od, &op),
                c.merged(&id, &ip)
            );
            let b = [od.merged_bbox(), id.merged_bbox()]
                .into_iter()
                .flatten()
                .map(RectF::from_f64)
                .reduce(RectF::union);
            let mut s = sized(b, svg, (w + 2.0 * O, h + 2.0 * O), (0.0, 0.0));
            let _ = write!(
                s.svg,
                "\u{2}translate({}, {})",
                js(-(lw / 2.0) - O - ox),
                js(-(lh / 2.0) + O - oy)
            );
            (s, Outline::Polygon(pts(&outer)))
        }
        NodeShape::Flag => {
            let (px, py) = (16.0, 20.0);
            let w = lw + px * 2.0;
            let h = lh + py;
            let a = h / 8.0;
            let fh = h + a * 2.0;
            let mut points = vec![(-w / 2.0, fh / 2.0)];
            points.extend(sine_wave(-w / 2.0, fh / 2.0, w / 2.0, fh / 2.0, a, 1.0));
            points.push((w / 2.0, -fh / 2.0));
            points.extend(sine_wave(w / 2.0, -fh / 2.0, -w / 2.0, -fh / 2.0, a, -1.0));
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let svg = c.group(&d, &p, r#" class="basic label-container""#);
            (
                sized(union_box(&[&d]), svg, (w, fh), (0.0, 0.0)),
                Outline::Polygon(pts(&points)),
            )
        }
        NodeShape::BowTieRect => {
            let (px, py) = (16.0, 12.0);
            let h = lh + py;
            let ry = h / 2.0;
            let rx = ry / (2.5 + h / 50.0);
            let (major, minor) = if rx >= ry { (rx, ry) } else { (ry, rx) };
            let q = h / major / 2.0;
            let sagitta = minor * (1.0 - (1.0 - q * q).sqrt());
            let w = lw + px * 2.0 + sagitta - sagitta;
            let mut points = vec![(w / 2.0, -h / 2.0), (-w / 2.0, -h / 2.0)];
            points.extend(arc_points(
                -w / 2.0,
                -h / 2.0,
                -w / 2.0,
                h / 2.0,
                rx,
                ry,
                false,
            ));
            points.push((w / 2.0, h / 2.0));
            points.extend(arc_points(
                w / 2.0,
                h / 2.0,
                w / 2.0,
                -h / 2.0,
                rx,
                ry,
                true,
            ));
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let attrs = format!(
                r#" class="basic label-container outer-path" transform="translate({}, 0)""#,
                js(rx / 2.0)
            );
            let svg = c.group(&d, &p, &attrs);
            (
                sized(union_box(&[&d]), svg, (w, h), (rx / 2.0, 0.0)),
                Outline::Polygon(pts(&points)),
            )
        }
        NodeShape::CrossedCircle => {
            const R: f64 = 30.0;
            outline_only!(Outline::Ellipse { rx: R, ry: R });
            let (cd, cp) = c.circle(R * 2.0);
            let (sin, cos) = crate::jsmath::sin_cos(std::f64::consts::PI / 4.0);
            let (x, y) = (R * cos, R * sin);
            let line = format!(
                "M {},{} L {},{}\n                   M {},{} L {},{}",
                js(-x),
                js(y),
                js(x),
                js(-y),
                js(x),
                js(y),
                js(-x),
                js(-y)
            );
            let (ld, lp) = c.path(&line, false);
            let svg = format!(
                r#"<g class="outer-path">{}{}</g>"#,
                c.paths(&cd, &cp),
                c.group(&ld, &lp, "")
            );
            (
                sized(union_box(&[&cd, &ld]), svg, (2.0 * R, 2.0 * R), (0.0, 0.0)),
                Outline::Ellipse { rx: R, ry: R },
            )
        }
        NodeShape::TaggedDocument => {
            let w = lw + c.padding * 2.0;
            let h = lh + c.padding * 2.0;
            let a = h / 8.0;
            let (tw, th) = (0.2 * w, 0.2 * h);
            let fh = h + a;
            let e = (w / 2.0) * 0.1;
            let mut points = vec![(-w / 2.0 - e, fh / 2.0)];
            points.extend(sine_wave(
                -w / 2.0 - e,
                fh / 2.0,
                w / 2.0 + e,
                fh / 2.0,
                a,
                0.8,
            ));
            points.push((w / 2.0 + e, -fh / 2.0));
            points.push((-w / 2.0 - e, -fh / 2.0));
            let x = -w / 2.0 + e;
            let y = -fh / 2.0 - th * 0.4;
            let mut tag = vec![
                (x + w - tw, (y + h) * 1.3),
                (x + w, y + h - th),
                (x + w, (y + h) * 0.9),
            ];
            tag.extend(sine_wave(
                x + w,
                (y + h) * 1.25,
                x + w - tw,
                (y + h) * 1.3,
                -h * 0.02,
                0.5,
            ));
            outline_only!(Outline::Polygon(pts(&points)));
            let (rd, rp) = c.path(&neo_points_path(&points), false);
            let (td, tp) = c.path(&neo_points_path(&tag), false);
            let svg = format!(
                r#"<g class="basic label-container outer-path" transform="translate(0,{})">{}{}</g>"#,
                js(-a / 2.0),
                c.group(&rd, &rp, ""),
                c.paths(&td, &tp)
            );
            let s = sized(union_box(&[&rd, &td]), svg, (w, fh), (0.0, -a / 2.0));
            (
                with_label(
                    s,
                    -w / 2.0 + c.padding - ox,
                    -h / 2.0 + c.padding - a / 2.0 - oy,
                ),
                Outline::Polygon(pts(&points)),
            )
        }
        NodeShape::TaggedRect => {
            let (px, py) = (16.0, 12.0);
            let h = lh + py * 2.0;
            let tw = 0.2 * h;
            let th = 0.2 * h;
            let w = lw + px * 2.0 + tw - tw;
            let (x, y) = (-w / 2.0, -h / 2.0);
            let rect = [
                (x - tw / 2.0, y),
                (x + w + tw / 2.0, y),
                (x + w + tw / 2.0, y + h),
                (x - tw / 2.0, y + h),
            ];
            let tag = [
                (x + w - tw / 2.0, y + h),
                (x + w + tw / 2.0, y + h),
                (x + w + tw / 2.0, y + h - th),
            ];
            outline_only!(Outline::Polygon(pts(&rect)));
            let (rd, rp) = c.path(&neo_points_path(&rect), false);
            let (td, tp) = c.path(&neo_points_path(&tag), false);
            let svg = format!(
                r#"<g class="basic label-container outer-path">{}{}</g>"#,
                c.group(&rd, &rp, ""),
                c.paths(&td, &tp)
            );
            (
                sized(union_box(&[&rd, &td]), svg, (w + tw, h), (0.0, 0.0)),
                Outline::Polygon(pts(&rect)),
            )
        }
        NodeShape::HorizontalCylinder => {
            // `tiltedCylinder.ts`: a plain path, not rough.js.
            let pad = 12.0;
            let h = lh + pad;
            let ry = h / 2.0;
            let rx = ry / (2.5 + h / 50.0);
            let w = lw + rx + pad;
            let outline = Outline::TiltedCylinder { rx, ry };
            outline_only!(outline);
            let d = format!(
                "M0,0\n    a{rx},{ry} 0,0,1 0,{mh}\n    l{w},0\n    a{rx},{ry} 0,0,1 0,{h}\n    M{w},{mh}\n    a{rx},{ry} 0,0,0 0,{h}\n    l{mw},0",
                rx = js(rx),
                ry = js(ry),
                h = js(h),
                mh = js(-h),
                w = js(w),
                mw = js(-w)
            );
            let style = c.paint.as_ref().map_or("", |p| p.2);
            let svg = format!(
                r#"<path d="{d}" class="basic label-container outer-path" style="{}" transform="translate({}, {} )"></path>"#,
                esc(style),
                js(-w / 2.0),
                js(h / 2.0)
            );
            // The arcs reach `rx` past either end.
            let b = RectF::from_path_bounds(-rx as f32, -h as f32, (w + rx) as f32, 0.0);
            let mut s = sized(Some(b), svg, (w, h), (-w / 2.0, h / 2.0));
            let _ = write!(
                s.svg,
                "\u{2}translate({}, {})",
                js(-(lw / 2.0) - rx - ox),
                js(-(lh / 2.0) - oy)
            );
            (s, outline)
        }
        NodeShape::LinedCylinder => {
            // `linedCylinder.ts`: a plain path, not rough.js.
            let w = lw + 32.0;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let h = lh + ry + 48.0;
            let outer = h * 0.1;
            let outline = Outline::Cylinder { rx, ry };
            outline_only!(outline);
            let d = format!(
                "M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {mw},0 l0,{h} a{rx},{ry} 0,0,0 {w},0 l0,{mh} M0,{off} a{rx},{ry} 0,0,0 {w},0",
                rx = js(rx),
                ry = js(ry),
                w = js(w),
                mw = js(-w),
                h = js(h),
                mh = js(-h),
                off = js(ry + outer)
            );
            let style = c.paint.as_ref().map_or("", |p| p.2);
            let (dx, dy) = (-w / 2.0, -(h / 2.0 + ry));
            let svg = format!(
                r#"<path d="{d}" class="basic label-container outer-path" style="{}" transform="translate({}, {})"></path>"#,
                esc(style),
                js(dx),
                js(dy)
            );
            // Chromium walks the relative path in `f32`.
            let bottom = (ry as f32 + h as f32) + ry as f32;
            let b = RectF::from_path_bounds(0.0, 0.0, w as f32, bottom);
            let mut s = sized(Some(b), svg, (w, h + 2.0 * ry), (dx, dy));
            let _ = write!(
                s.svg,
                "\u{2}translate({}, {})",
                js(-(lw / 2.0) - ox),
                js(-(lh / 2.0) + ry - oy)
            );
            (s, outline)
        }
        NodeShape::Text => {
            // `text.ts`: the label plus `node.padding`, a plain rect.
            outline_only!(Outline::Rect);
            let (w, h) = (lw + c.padding, lh + c.padding);
            let style = c.paint.as_ref().map_or("", |p| p.2);
            let svg = format!(
                r#"<rect class="text" style="{}" rx="0" ry="0" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                esc(style),
                js(-w / 2.0),
                js(-h / 2.0),
                js(w),
                js(h)
            );
            (
                Shape {
                    w,
                    h,
                    svg,
                    label_dx: 0.0,
                    label_dy: 0.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                },
                Outline::Rect,
            )
        }
        NodeShape::Odd => {
            // `rectLeftInvArrow.ts`.
            let w = lw + 42.0;
            let h = lh + 24.0;
            let (x, y) = (-w / 2.0, -h / 2.0);
            let notch = y / 2.0;
            let points = [(x + notch, y), (x, 0.0), (x + notch, -y), (-x, -y), (-x, y)];
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let attrs = format!(
                r#" class="basic label-container outer-path" transform="translate({},0)""#,
                js(-notch / 2.0)
            );
            let svg = c.group(&d, &p, &attrs);
            let mut s = sized(union_box(&[&d]), svg, (w - notch, h), (-notch / 2.0, 0.0));
            let _ = write!(
                s.svg,
                "\u{2}translate({}, {})",
                js(-notch / 2.0 - lw / 2.0 - ox),
                js(-(lh / 2.0) - oy)
            );
            (s, Outline::Polygon(pts(&points)))
        }
        NodeShape::Note => {
            // `note.ts`: `rc.rectangle` in the note colors.
            let (w, h) = (lw + c.padding * 2.0, lh + c.padding * 2.0);
            let (x, y) = (-w / 2.0, -h / 2.0);
            outline_only!(Outline::Rect);
            let (st, hd, _) = c.paint.as_ref().expect("a drawing context");
            let mut p = Paint::new(st, hd);
            if st.get("fill").is_none() {
                p.fill.clone_from(&hd.note_bkg);
            }
            if st.get("stroke").is_none() {
                p.stroke.clone_from(&hd.note_border);
            }
            let mut o = p.options(hd, false);
            o.roughness = 0.0;
            o.fill_style = rough::FillStyle::Solid;
            let d = rough::rectangle(x, y, w, h, &o);
            let svg = c.group(&d, &p, r#" class="basic label-container outer-path""#);
            let mut s = sized(union_box(&[&d]), svg, (w, h), (0.0, 0.0));
            let _ = write!(
                s.svg,
                "\u{2}translate({}, {})",
                js(-lw / 2.0 - ox),
                js(-(lh / 2.0) - oy)
            );
            (s, Outline::Rect)
        }
        NodeShape::Choice => {
            // `choice.ts`: no label, 28 wide whatever the drawing's box.
            let points = [(0.0, 14.0), (14.0, 0.0), (0.0, -14.0), (-14.0, 0.0)];
            outline_only!(Outline::Polygon(pts(&points)));
            let (d, p) = c.path(&neo_points_path(&points), false);
            let svg = c.group(&d, &p, "");
            (
                Shape {
                    w: 28.0,
                    h: 28.0,
                    svg,
                    label_dx: 0.0,
                    label_dy: 0.0,
                    bbox: None,
                    draw: None,
                    rough_at: None,
                },
                Outline::Polygon(pts(&points)),
            )
        }
        _ => return None,
    })
}

/// `bowTieRect`'s `generateArcPoints`.
fn arc_points(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    rx: f64,
    ry: f64,
    clockwise: bool,
) -> Vec<(f64, f64)> {
    use crate::jsmath::{atan2, sin_cos};
    let n = 20;
    let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let angle = atan2(y2 - y1, x2 - x1);
    let (dx, dy) = ((x2 - x1) / 2.0, (y2 - y1) / 2.0);
    let (tx, ty) = (dx / rx, dy / ry);
    let distance = (tx * tx + ty * ty).sqrt();
    let scaled = (1.0 - distance * distance).sqrt();
    let sign = if clockwise { -1.0 } else { 1.0 };
    let (sa, ca) = sin_cos(angle);
    let cx = mx + scaled * ry * sa * sign;
    let cy = my - scaled * rx * ca * sign;
    let start = atan2((y1 - cy) / ry, (x1 - cx) / rx);
    let end = atan2((y2 - cy) / ry, (x2 - cx) / rx);
    let mut range = end - start;
    if clockwise && range < 0.0 {
        range += 2.0 * std::f64::consts::PI;
    }
    if !clockwise && range > 0.0 {
        range -= 2.0 * std::f64::consts::PI;
    }
    (0..n)
        .map(|i| {
            let t = f64::from(i) / f64::from(n - 1);
            let (s, c) = sin_cos(start + t * range);
            (cx + rx * c, cy + ry * s)
        })
        .collect()
}
