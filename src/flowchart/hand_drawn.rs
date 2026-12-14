//! The `handDrawn` look of flowcharts: Mermaid's shapes at their classic
//! sizes (`flowchart.padding` around the label), drawn by rough.js with
//! `handDrawnSeed`. A node's size is the box `getBBox` gives its sketchy
//! outline, which is what the layout works with.

use std::fmt::Write;

use super::neo::{Label, Shape, NODE_PADDING};
use super::{Flowchart, Node, NodeShape};
use crate::browser_math::BrowserMath;
use crate::elk::js;
use crate::elk::mermaid::{Outline, P};
use crate::rough;
use crate::svg::esc;

/// The theme colors and seed of the hand-drawn look.
pub(crate) struct Hd {
    pub(crate) seed: i32,
    pub(crate) main_bkg: String,
    pub(crate) node_border: String,
    /// `themeVariables.radius`.
    pub(crate) radius: f64,
    /// `themeVariables.noteBkgColor` and `noteBorderColor`.
    pub(crate) note_bkg: String,
    pub(crate) note_border: String,
}

impl Hd {
    pub(crate) fn of(fc: &Flowchart) -> Option<Hd> {
        if fc.config.look.as_deref() != Some("handDrawn") {
            return None;
        }
        Some(Hd::any_look(fc))
    }

    /// The same values whatever the look: the neo look draws a few shapes
    /// with rough.js too.
    pub(crate) fn any_look(fc: &Flowchart) -> Hd {
        let theme = crate::theme::Theme::resolve(&fc.config, "flowchart");
        Hd {
            seed: fc.config.hand_drawn_seed(),
            main_bkg: theme.s("mainBkg"),
            node_border: theme.s("nodeBorder"),
            radius: {
                let r = theme.get("radius");
                if r.is_nullish() {
                    5.0
                } else {
                    r.to_num()
                }
            },
            note_bkg: theme.s("noteBkgColor"),
            note_border: theme.s("noteBorderColor"),
        }
    }
}

/// A node's styles, as Mermaid's shapes read them.
pub(crate) struct NodeStyles {
    /// `compileStyles`: class styles, then the node's own; the last value
    /// of a key wins.
    map: Vec<(String, String)>,
    /// `node.cssStyles`: the node's own `style` declarations, as written.
    pub(crate) css_styles: String,
    /// `styles2String(node).nodeStyles`.
    pub(crate) node_styles: String,
    /// The node's classes (`cssClasses`, after `default`).
    pub(crate) classes: Vec<String>,
}

/// `styles2Map`: the last value of a key wins, at the key's first place.
fn styles_map<'a>(props: impl Iterator<Item = &'a (String, String)>) -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::new();
    for (k, v) in props {
        match map.iter_mut().find(|(key, _)| key == k) {
            Some(e) => e.1 = v.clone(),
            None => map.push((k.clone(), v.clone())),
        }
    }
    map
}

/// `compileStyles` of a node: the classes `default`, `node` and its own,
/// then its `style` declarations.
pub(crate) fn compiled_styles(fc: &Flowchart, n: &Node) -> Vec<(String, String)> {
    let names = ["default", "node"]
        .into_iter()
        .chain(n.classes.iter().map(String::as_str));
    let props = names
        .filter_map(|name| fc.class_defs.iter().find(|c| c.name == name))
        .flat_map(|c| c.styles.iter())
        .chain(n.styles.iter());
    styles_map(props)
}

impl NodeStyles {
    pub(crate) fn new(fc: &Flowchart, n: &Node, node_styles: &str) -> Self {
        NodeStyles {
            map: compiled_styles(fc, n),
            css_styles: n.style_text.join(","),
            classes: n.classes.clone(),
            node_styles: node_styles.to_string(),
        }
    }

    pub(crate) fn get(&self, k: &str) -> Option<&str> {
        self.map
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    }
}

/// The paint of a rough.js node (`userNodeOverrides`).
#[derive(Clone)]
pub(crate) struct Paint {
    pub(crate) fill: String,
    pub(crate) stroke: String,
    pub(crate) stroke_width: String,
    pub(crate) dash: String,
}

impl Paint {
    pub(crate) fn new(st: &NodeStyles, hd: &Hd) -> Self {
        let dash = match st.get("stroke-dasharray") {
            None => "0 0".to_string(),
            Some(s) => {
                let nums: Vec<f64> = s
                    .split_whitespace()
                    .map(|v| v.parse::<f64>().unwrap_or(f64::NAN))
                    .collect();
                let f = |v: f64| if v.is_nan() { 0.0 } else { v };
                let (a, b) = if nums.len() == 1 {
                    (f(nums[0]), f(nums[0]))
                } else {
                    (f(nums[0]), f(nums.get(1).copied().unwrap_or(0.0)))
                };
                format!("{} {}", js(a), js(b))
            }
        };
        Paint {
            fill: st.get("fill").unwrap_or(&hd.main_bkg).to_string(),
            stroke: st.get("stroke").unwrap_or(&hd.node_border).to_string(),
            stroke_width: st
                .get("stroke-width")
                .map(|w| w.replacen("px", "", 1))
                .unwrap_or_else(|| "1.3".into()),
            dash,
        }
    }

    /// The rough.js options, for a shape drawn with `rc.<method>`. `path`
    /// draws no fill when the fill is `none`.
    pub(crate) fn options(&self, hd: &Hd, path: bool) -> rough::Options {
        let sw: f64 = self.stroke_width.trim().parse().unwrap_or(1.3);
        let mut o = rough::Options::mermaid_node(sw, hd.seed);
        o.stroke = self.stroke != "none";
        if path && (self.fill == "none" || self.fill == "transparent") {
            o.fill = false;
        }
        o
    }
}

/// The `<path>`s of a rough.js drawing, as `rc.draw` writes them.
pub(crate) fn write_sets(out: &mut String, shape: &rough::Drawable, p: &Paint) {
    write_sets_with(out, shape, p, false);
}

/// `write_sets`, for `rc.polygon` and `rc.curve` when `even_odd`: their
/// fills get `fill-rule="evenodd"`.
pub(crate) fn write_sets_with(
    out: &mut String,
    shape: &rough::Drawable,
    p: &Paint,
    even_odd: bool,
) {
    let rule = if even_odd {
        r#" fill-rule="evenodd""#
    } else {
        ""
    };
    for set in &shape.sets {
        let d = set.d();
        out.reserve(d.len() + 160);
        match set.kind {
            rough::SetKind::FillSketch => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="{}" stroke-width="1.5" fill="none" stroke-dasharray="0 0"></path>"#,
                    esc(&p.fill),
                );
            }
            rough::SetKind::FillPath => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="none" stroke-width="0" fill="{}"{rule}></path>"#,
                    esc(&p.fill),
                );
            }
            rough::SetKind::Path => {
                let _ = write!(
                    out,
                    r#"<path d="{d}" stroke="{}" stroke-width="{}" fill="none" stroke-dasharray="{}"></path>"#,
                    esc(&p.stroke),
                    esc(&p.stroke_width),
                    esc(&p.dash),
                );
            }
        }
    }
}

/// The neo look's shaded process (`shadedProcess.ts`, `lin-rect`): an
/// `rc.polygon` with no roughness, framed on the left. `w` is the full width.
pub(crate) fn neo_lined_rect(w: f64, h: f64, st: &NodeStyles, hd: &Hd, style: &str) -> String {
    const FRAME: f64 = 8.0;
    let (x, y, iw) = (FRAME - w / 2.0, -h / 2.0, w - FRAME);
    let pts = [
        (x, y),
        (x + iw, y),
        (x + iw, y + h),
        (x - FRAME, y + h),
        (x - FRAME, y),
        (x, y),
        (x, y + h),
    ]
    .map(|(x, y)| [x, y]);
    let attrs = format!(
        r#" class="basic label-container outer-path"{}"#,
        style_attr(&st.css_styles)
    );
    neo_polygon(&pts, &attrs, st, hd, style)
}

/// A neo-look shape drawn with `rc.polygon` and no roughness, in a `<g>`
/// with the given attributes.
pub(crate) fn neo_polygon(
    pts: &[rough::Point],
    attrs: &str,
    st: &NodeStyles,
    hd: &Hd,
    style: &str,
) -> String {
    let p = Paint::new(st, hd);
    let sw: f64 = p.stroke_width.trim().parse().unwrap_or(1.3);
    let mut o = rough::Options::mermaid_classic(sw, hd.seed);
    o.stroke = p.stroke != "none";
    let d = rough::polygon(pts, &o);
    let mut sets = String::new();
    write_sets_with(&mut sets, &d, &p, true);
    let path_style = format!(r#" style="{}"></path>"#, esc(style));
    format!("<g{attrs}>{}</g>", sets.replace("></path>", &path_style))
}

/// The neo look's fork and join bars (`forkJoin.ts`): an `rc.rectangle` in
/// the line color, across the flow.
pub(crate) fn neo_fork(vertical: bool, st: &NodeStyles, hd: &Hd, line_color: &str) -> Shape {
    let (w, h) = if vertical { (10.0, 70.0) } else { (70.0, 10.0) };
    let mut p = Paint::new(st, hd);
    p.fill = line_color.to_string();
    p.stroke = line_color.to_string();
    let sw: f64 = p.stroke_width.trim().parse().unwrap_or(1.3);
    let o = rough::Options::mermaid_classic(sw, hd.seed);
    let d = rough::rectangle(-w / 2.0, -h / 2.0, w, h, &o);
    let mut sets = String::new();
    write_sets(&mut sets, &d, &p);
    let path_style = format!(r#" style="{}"></path>"#, esc(&st.node_styles));
    Shape {
        w,
        h,
        svg: format!("<g>{}</g>", sets.replace("></path>", &path_style)),
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: None,
        draw: None,
        rough_at: None,
    }
}

/// A neo-look shape drawn with `rc.path` and no roughness: the paths styled
/// with the node's styles, in a `<g>` with the given attributes.
pub(crate) fn neo_path(d: &str, attrs: &str, st: &NodeStyles, hd: &Hd, style: &str) -> String {
    let p = Paint::new(st, hd);
    let sw: f64 = p.stroke_width.trim().parse().unwrap_or(1.3);
    let mut o = rough::Options::mermaid_classic(sw, hd.seed);
    o.stroke = p.stroke != "none";
    if p.fill == "none" || p.fill == "transparent" {
        o.fill = false;
    }
    let drawing = rough::path(d, &o);
    let mut sets = String::new();
    write_sets(&mut sets, &drawing, &p);
    let path_style = format!(r#" style="{}"></path>"#, esc(style));
    format!("<g{attrs}>{}</g>", sets.replace("></path>", &path_style))
}

/// `createPathFromPoints`, for the neo look's shapes.
pub(crate) fn neo_points_path(points: &[(f64, f64)]) -> String {
    points_path(points)
}

/// A `<g>` holding a rough.js drawing, with the given attributes.
fn group(shape: &rough::Drawable, p: &Paint, attrs: &str) -> String {
    let mut out = format!("<g{attrs}>");
    write_sets(&mut out, shape, p);
    out.push_str("</g>");
    out
}

fn style_attr(style: &str) -> String {
    format!(r#" style="{}""#, esc(style))
}

/// `createRoundedRectPathD`.
pub(crate) fn rounded_rect_path(x: f64, y: f64, w: f64, h: f64, r: f64) -> String {
    let v = [
        "M".to_string(),
        js(x + r).to_string(),
        js(y).to_string(),
        "H".into(),
        js(x + w - r).to_string(),
        "A".into(),
        js(r).to_string(),
        js(r).to_string(),
        "0".into(),
        "0".into(),
        "1".into(),
        js(x + w).to_string(),
        js(y + r).to_string(),
        "V".into(),
        js(y + h - r).to_string(),
        "A".into(),
        js(r).to_string(),
        js(r).to_string(),
        "0".into(),
        "0".into(),
        "1".into(),
        js(x + w - r).to_string(),
        js(y + h).to_string(),
        "H".into(),
        js(x + r).to_string(),
        "A".into(),
        js(r).to_string(),
        js(r).to_string(),
        "0".into(),
        "0".into(),
        "1".into(),
        js(x).to_string(),
        js(y + h - r).to_string(),
        "V".into(),
        js(y + r).to_string(),
        "A".into(),
        js(r).to_string(),
        js(r).to_string(),
        "0".into(),
        "0".into(),
        "1".into(),
        js(x + r).to_string(),
        js(y).to_string(),
        "Z".into(),
    ];
    v.join(" ")
}

/// `createPathFromPoints`.
fn points_path(points: &[(f64, f64)]) -> String {
    let mut d = String::with_capacity(points.len() * 40 + 1);
    for (i, (x, y)) in points.iter().enumerate() {
        let cmd = match i {
            0 => "M",
            _ => " L",
        };
        let _ = write!(d, "{cmd}{},{}", js(*x), js(*y));
    }
    if !points.is_empty() {
        d.push(' ');
    }
    d.push('Z');
    d
}

/// `generateCirclePoints`.
pub(crate) fn circle_points(
    cx: f64,
    cy: f64,
    r: f64,
    n: usize,
    start: f64,
    end: f64,
) -> Vec<(f64, f64)> {
    let a0 = start * std::f64::consts::PI / 180.0;
    let a1 = end * std::f64::consts::PI / 180.0;
    let step = (a1 - a0) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let (sin, cos) = crate::jsmath::sin_cos(a0 + i as f64 * step);
            (-(cx + r * cos), -(cy + r * sin))
        })
        .collect()
}

/// `collapsedGroup.ts` in the hand-drawn look: `rc.path` of the rounded
/// box, solid, and the drawing's `getBBox` (relative to the node's center).
pub(crate) fn collapsed_group(
    w: f64,
    h: f64,
    fill: &str,
    stroke: &str,
    hd: &Hd,
) -> (String, Option<(f64, f64, f64, f64)>) {
    let p = Paint {
        fill: fill.to_string(),
        stroke: stroke.to_string(),
        stroke_width: "1.3".into(),
        dash: "0 0".into(),
    };
    let mut o = p.options(hd, true);
    o.fill_style = rough::FillStyle::Solid;
    let d = rough::path(&rounded_rect_path(-w / 2.0, -h / 2.0, w, h, 8.0), &o);
    let svg = group(
        &d,
        &p,
        r#" class="basic label-container collapsed-group" style="""#,
    );
    let b = d.bbox().map(|(x, y, w, h)| {
        let r = rough::RectF::from_f64((x, y, w, h));
        (f64::from(r.x), f64::from(r.y), w, h)
    });
    (svg, b)
}

/// The size the layout gets: the outline's `getBBox`.
fn sized(d: &rough::Drawable, svg: String, fallback: (f64, f64)) -> Shape {
    sized_at(d, svg, fallback, (0.0, 0.0))
}

/// [`sized`] for an outline drawn with a `translate(dx, dy)`.
fn sized_at(d: &rough::Drawable, svg: String, fallback: (f64, f64), (dx, dy): (f64, f64)) -> Shape {
    let own = d.bbox();
    // `updateNodeBounds`: the outline's own box; the node's, through the
    // outline's `translate`.
    let (w, h) = own.map_or(fallback, |b| (b.2, b.3));
    let b = own.map(|b| {
        rough::RectF::from_f64(b)
            .translate(dx as f32, dy as f32)
            .to_f64()
    });
    Shape {
        w,
        h,
        svg,
        label_dx: 0.0,
        label_dy: 0.0,
        bbox: b,
        draw: Some(fallback),
        rough_at: None,
    }
}

/// A node's outline in the hand-drawn look.
pub(crate) fn shape(kind: NodeShape, label: &Label, st: &NodeStyles, hd: &Hd) -> Shape {
    let (lw, lh) = (label.width, label.height);
    let pad = NODE_PADDING;
    let p = Paint::new(st, hd);
    let css = style_attr(&st.css_styles);
    // `rc.path` of a polygon drawn with `translate(-w / 2, h / 2)`, styled
    // with `cssStyles`, then `nodeStyles` if any.
    let polygon = |d: &str, w: f64, h: f64, (tx, ty): (f64, f64)| {
        let drawing = rough::path(d, &p.options(hd, true));
        let mut attrs = format!(r#" transform="translate({}, {})""#, js(tx), js(ty));
        if st.node_styles.is_empty() {
            attrs.push_str(&css);
        } else {
            attrs.push_str(&style_attr(&st.node_styles));
        }
        let svg = group(&drawing, &p, &attrs);
        sized_at(&drawing, svg, (w, h), (tx, ty))
    };
    match kind {
        NodeShape::Rounded => {
            let (w, h) = (lw + pad * 2.0, lh + pad * 2.0);
            let d = rough::path(
                &rounded_rect_path(-w / 2.0, -h / 2.0, w, h, hd.radius),
                &p.options(hd, true),
            );
            let svg = group(&d, &p, &format!(r#" class="basic label-container"{css}"#));
            sized(&d, svg, (w, h))
        }
        NodeShape::Stadium => {
            let (w, h) = stadium_size(lw, lh);
            let d = rough::path(&points_path(&stadium_points(w, h)), &p.options(hd, true));
            let svg = group(&d, &p, r#" class="basic label-container outer-path""#);
            sized(&d, svg, (w, h))
        }
        NodeShape::Diamond => {
            let s = lw + pad + lh + pad;
            let path = format!(
                "M{},{} L{},{} L{},{} L{},{} Z",
                js(s / 2.0),
                0,
                js(s),
                js(-s / 2.0),
                js(s / 2.0),
                js(-s),
                0,
                js(-s / 2.0)
            );
            polygon(&path, s, s, (-s / 2.0 + 0.5, s / 2.0))
        }
        NodeShape::Hexagon => {
            let h = lh + pad;
            let m = h / 4.0;
            let w = lw + 2.0 * m + pad;
            let path = format!(
                "M{},0 L{},0 L{},{} L{},{} L{},{} L0,{} Z",
                js(m),
                js(w - m),
                js(w),
                js(-h / 2.0),
                js(w - m),
                js(-h),
                js(m),
                js(-h),
                js(-h / 2.0)
            );
            polygon(&path, w, h, (-w / 2.0, h / 2.0))
        }
        NodeShape::LeanRight
        | NodeShape::LeanLeft
        | NodeShape::TrapezoidBottom
        | NodeShape::TrapezoidTop => {
            let (w, h) = slanted_size(kind, lw, lh);
            let pts = slanted_points(kind, w, h);
            polygon(&points_path(&pts), w, h, (-w / 2.0, h / 2.0))
        }
        NodeShape::Odd => {
            let w = lw + pad;
            let h = lh + pad;
            let (x, y) = (-w / 2.0, -h / 2.0);
            let notch = y / 2.0;
            let pts = odd_points(w, h);
            let d = rough::path(&points_path(&pts), &p.options(hd, true));
            let attrs = format!(
                r#" class="basic label-container outer-path" transform="translate({},0)""#,
                js(-notch / 2.0)
            );
            let svg = group(&d, &p, &attrs);
            let _ = x;
            let mut s = sized_at(&d, svg, (w, h), (-notch / 2.0, 0.0));
            s.label_dx = -notch / 2.0;
            s
        }
        NodeShape::Subroutine => {
            let total_w = lw + 16.0 + pad;
            let h = lh + pad;
            let w = total_w - 16.0;
            let (x, y) = (-total_w / 2.0, -h / 2.0);
            let o = p.options(hd, false);
            let rect = rough::rectangle(x, y, w + 16.0, h, &o);
            let l1 = rough::line(x + 8.0, y, x + 8.0, y + h, &o);
            let l2 = rough::line(x + 8.0 + w, y, x + 8.0 + w, y + h, &o);
            let mut svg = group(
                &rect,
                &p,
                &format!(r#" class="basic label-container"{css}"#),
            );
            svg.push_str(&group(&l2, &p, ""));
            svg.push_str(&group(&l1, &p, ""));
            sized(&rect, svg, (total_w, h))
        }
        NodeShape::Cylinder => {
            let w = lw + pad;
            let rx = w / 2.0;
            let ry = rx / (2.5 + w / 50.0);
            let h = lh + pad + ry;
            let outer = [
                format!("M0,{}", js(ry)),
                format!("M{},{}", js(w), js(ry)),
                format!("a{},{} 0,0,0 {},0", js(rx), js(ry), js(-w)),
                format!("l0,{}", js(h)),
                format!("a{},{} 0,0,0 {},0", js(rx), js(ry), js(w)),
                format!("l0,{}", js(-h)),
            ]
            .join(" ");
            let inner = [
                format!("M{},{}", js(-w / 2.0), js(-h / 2.0)),
                format!("a{},{} 0,0,0 {},0", js(rx), js(ry), js(w)),
            ]
            .join(" ");
            let outer_d = rough::path(&outer, &p.options(hd, true));
            let mut inner_o = p.options(hd, true);
            inner_o.fill = false;
            let inner_d = rough::path(&inner, &inner_o);
            let (tx, ty) = (-w / 2.0, -(h / 2.0 + ry));
            let mut svg = group(
                &outer_d,
                &p,
                &format!(
                    // DOMPurify drops the `label-offset-y` Mermaid sets.
                    r#" class="basic label-container"{css} transform="translate({}, {})""#,
                    js(tx),
                    js(ty)
                ),
            );
            svg.push_str(&group(&inner_d, &p, ""));
            let mut s = sized_at(&outer_d, svg, (w, h), (tx, ty));
            s.label_dy = pad / 1.5;
            s
        }
        NodeShape::Circle => {
            let r = (lw * lw + lh * lh).sqrt() / 2.0 + pad / 2.0;
            let d = rough::circle(0.0, 0.0, r * 2.0, &p.options(hd, false));
            let svg = group(&d, &p, &format!(r#" class="basic label-container"{css}"#));
            sized(&d, svg, (2.0 * r, 2.0 * r))
        }
        NodeShape::DoubleCircle => {
            let inner = (lw * lw + lh * lh).sqrt() / 2.0 + pad;
            let outer = inner + 5.0;
            let mut oo = p.options(hd, false);
            oo.roughness = 0.2;
            oo.stroke_width = 2.5;
            let mut io = oo.clone();
            io.stroke_width = 1.5;
            let od = rough::circle(0.0, 0.0, outer * 2.0, &oo);
            let id = rough::circle(0.0, 0.0, inner * 2.0, &io);
            let po = Paint {
                stroke_width: "2.5".into(),
                ..p.clone()
            };
            let pi = Paint {
                stroke_width: "1.5".into(),
                ..p.clone()
            };
            let classes = std::iter::once("default".to_string())
                .chain(st.classes.iter().cloned())
                .collect::<Vec<_>>()
                .join(" ");
            let mut svg = format!(r#"<g class="{}"{css}>"#, esc(&classes));
            svg.push_str(&group(&od, &po, ""));
            svg.push_str(&group(&id, &pi, ""));
            svg.push_str("</g>");
            // The group's box: both circles.
            let b = match (od.bbox(), id.bbox()) {
                (Some(a), Some(b)) => Some(
                    rough::RectF::from_f64(a)
                        .union(rough::RectF::from_f64(b))
                        .to_f64(),
                ),
                (a, b) => a.or(b),
            };
            let mut s = sized(&od, svg, (2.0 * outer, 2.0 * outer));
            if let Some(b) = b {
                s.w = b.2;
                s.h = b.3;
                s.bbox = Some(b);
            }
            s
        }
        // Square corners: `A[text]` and the shapes not drawn specially yet.
        _ => {
            let (w, h) = (lw + pad * 4.0, lh + pad * 2.0);
            let d = rough::rectangle(-w / 2.0, -h / 2.0, w, h, &p.options(hd, false));
            let svg = group(&d, &p, &format!(r#" class="basic label-container"{css}"#));
            sized(&d, svg, (w, h))
        }
    }
}

/// A stadium in the neo look: `rc.path` with no roughness and a solid
/// fill, sized by its `getBBox`.
pub(crate) fn neo_stadium(label: &Label, st: &NodeStyles, hd: &Hd) -> Shape {
    let (lw, lh) = (label.width, label.height);
    let h = lh + 24.0;
    let inscribed = h * (std::f64::consts::PI / 98.0).browser_cos();
    let cap = (inscribed * inscribed - lh * lh).max(0.0).sqrt();
    let w = (lw + h / 4.0 + 40.0)
        .max(1.5 * h + (h - inscribed))
        .max(lw + 40.0 + h - cap);
    let p = Paint::new(st, hd);
    let mut o = p.options(hd, true);
    o.roughness = 0.0;
    o.fill_style = rough::FillStyle::Solid;
    let d = rough::path(&points_path(&stadium_points(w, h)), &o);
    // `cssStyles`, then `nodeStyles` if any, on each path.
    let style = if st.node_styles.is_empty() {
        &st.css_styles
    } else {
        &st.node_styles
    };
    let mut paths = String::new();
    write_sets(&mut paths, &d, &p);
    let paths = paths.replace("></path>", &format!("{}></path>", style_attr(style)));
    let svg = format!(r#"<g class="basic label-container outer-path">{paths}</g>"#);
    let mut s = sized(&d, svg, (w, h));
    s.draw = None;
    s.rough_at = Some((w, h));
    s
}

/// `stadiumDimensions` with the classic padding.
fn stadium_size(lw: f64, lh: f64) -> (f64, f64) {
    let pad = NODE_PADDING;
    let h = lh + pad;
    let inscribed = h * (std::f64::consts::PI / 98.0).browser_cos();
    let cap = (inscribed * inscribed - lh * lh).max(0.0).sqrt();
    let w = (lw + h / 4.0 + pad)
        .max(1.5 * h + (h - inscribed))
        .max(lw + pad + h - cap);
    (w, h)
}

fn stadium_points(w: f64, h: f64) -> Vec<(f64, f64)> {
    let r = h / 2.0;
    let mut pts = vec![(-w / 2.0 + r, -h / 2.0), (w / 2.0 - r, -h / 2.0)];
    pts.extend(circle_points(-w / 2.0 + r, 0.0, r, 50, 90.0, 270.0));
    pts.push((w / 2.0 - r, h / 2.0));
    pts.extend(circle_points(w / 2.0 - r, 0.0, r, 50, 270.0, 450.0));
    pts
}

/// `lean_right`, `lean_left`, `trapezoid` and `inv_trapezoid`: drawing size.
fn slanted_size(kind: NodeShape, lw: f64, lh: f64) -> (f64, f64) {
    let pad = NODE_PADDING;
    if kind == NodeShape::TrapezoidTop {
        (lw + 2.0 * pad, lh + 2.0 * pad)
    } else {
        (lw + pad, lh + pad)
    }
}

fn slanted_points(kind: NodeShape, w: f64, h: f64) -> Vec<(f64, f64)> {
    let k = 3.0 * h / 6.0;
    match kind {
        NodeShape::LeanRight => vec![(-k, 0.0), (w, 0.0), (w + k, -h), (0.0, -h)],
        NodeShape::LeanLeft => vec![(0.0, 0.0), (w + k, 0.0), (w, -h), (-k, -h)],
        NodeShape::TrapezoidBottom => vec![(-k, 0.0), (w + k, 0.0), (w, -h), (0.0, -h)],
        _ => vec![(0.0, 0.0), (w, 0.0), (w + k, -h), (-k, -h)],
    }
}

fn odd_points(w: f64, h: f64) -> Vec<(f64, f64)> {
    let (x, y) = (-w / 2.0, -h / 2.0);
    let notch = y / 2.0;
    vec![(x + notch, y), (x, 0.0), (x + notch, -y), (-x, -y), (-x, y)]
}

/// The outline a hand-drawn node intersects links with: the drawing's
/// points (or radii) in the box `getBBox` gave the node.
pub(crate) fn outline(kind: NodeShape, label: &Label, shape: &Shape) -> Option<Outline> {
    let (dw, dh) = shape.draw.or(shape.rough_at)?;
    let (lw, lh) = (label.width, label.height);
    let pts =
        |v: Vec<(f64, f64)>| Outline::Polygon(v.into_iter().map(|(x, y)| P::new(x, y)).collect());
    Some(match kind {
        NodeShape::Diamond => {
            Outline::Polygon(crate::elk::mermaid::intersect::question_points(shape.w))
        }
        NodeShape::Stadium => pts(stadium_points(dw, dh)),
        NodeShape::Hexagon => {
            let m = dh / 4.0;
            pts(vec![
                (m, 0.0),
                (dw - m, 0.0),
                (dw, -dh / 2.0),
                (dw - m, -dh),
                (m, -dh),
                (0.0, -dh / 2.0),
            ])
        }
        NodeShape::LeanRight
        | NodeShape::LeanLeft
        | NodeShape::TrapezoidBottom
        | NodeShape::TrapezoidTop => pts(slanted_points(kind, dw, dh)),
        NodeShape::Odd => pts(odd_points(dw, dh)),
        NodeShape::Subroutine => {
            let w = dw - 16.0;
            pts(vec![
                (0.0, 0.0),
                (w, 0.0),
                (w, -dh),
                (0.0, -dh),
                (0.0, 0.0),
                (-8.0, 0.0),
                (w + 8.0, 0.0),
                (w + 8.0, -dh),
                (-8.0, -dh),
                (-8.0, 0.0),
            ])
        }
        NodeShape::Cylinder => {
            let rx = dw / 2.0;
            Outline::Cylinder {
                rx,
                ry: rx / (2.5 + dw / 50.0),
            }
        }
        NodeShape::Circle | NodeShape::DoubleCircle => {
            let r = (lw * lw + lh * lh).sqrt() / 2.0
                + if kind == NodeShape::Circle {
                    NODE_PADDING / 2.0
                } else {
                    NODE_PADDING + 5.0
                };
            Outline::Ellipse { rx: r, ry: r }
        }
        _ => Outline::Rect,
    })
}

/// A subgraph's frame in the hand-drawn look (`clusters.js` `rect`): its
/// `<g>` and the frame's `getBBox`.
pub(crate) fn cluster(
    fc: &Flowchart,
    sg: &super::Subgraph,
    (x, y, w, h): (f64, f64, f64, f64),
    hd: &Hd,
) -> (String, Option<(f64, f64, f64, f64)>) {
    let props = super::neo::class_props(fc, &sg.classes).chain(sg.styles.iter());
    let st = NodeStyles {
        map: styles_map(props),
        css_styles: String::new(),
        node_styles: String::new(),
        classes: Vec::new(),
    };
    let theme = crate::theme::Theme::resolve(&fc.config, "flowchart");
    let mut p = Paint::new(&st, hd);
    p.fill = theme.s("clusterBkg");
    p.stroke = theme.s("clusterBorder");
    let mut o = p.options(hd, true);
    o.fill_weight = 3.0;
    let d = rough::path(&rounded_rect_path(x, y, w, h, 0.0), &o);
    // `styles2String`: the border and background declarations.
    let (mut border, mut background) = (Vec::new(), Vec::new());
    for (k, v) in &st.map {
        if is_label_style(k) {
            continue;
        }
        let decl = format!("{k}:{v} !important");
        if k.contains("stroke") {
            border.push(decl.clone());
        }
        if k == "fill" {
            background.push(decl);
        }
    }
    let background = background.join(";").replacen("fill", "stroke", 1);
    let border = border.join(";");
    let mut out = String::from("<g>");
    for (i, set) in d.sets.iter().enumerate() {
        let path = set.to_path();
        let style = if i == 0 { &background } else { &border };
        let (stroke, width) = match set.kind {
            rough::SetKind::FillSketch => (&p.fill, "3".to_string()),
            _ => (&p.stroke, p.stroke_width.clone()),
        };
        let _ = write!(
            out,
            r#"<path d="{path}" stroke="{}" stroke-width="{}" fill="none" stroke-dasharray="{}" style="{}"></path>"#,
            esc(stroke),
            esc(&width),
            if set.kind == rough::SetKind::FillSketch {
                "0 0"
            } else {
                &p.dash
            },
            esc(style)
        );
    }
    out.push_str("</g>");
    let b = d.bbox().map(|(x, y, w, h)| {
        let r = rough::RectF::from_f64((x, y, w, h));
        (f64::from(r.x), f64::from(r.y), w, h)
    });
    (out, b)
}

/// `isLabelStyle`.
fn is_label_style(k: &str) -> bool {
    matches!(
        k,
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
