//! `@mermaid-js/plugin-hand-drawn`: the hand-drawn look (D300). Ports `index.ts`, `drawer.ts`,
//! `roles.ts`, `sketch.ts` and `border.ts`.
//!
//! Its outline drawer (D302) sketches every outline a diagram draws with
//! `SvgWriter::outline`, with rough.js 4.6.6 (`crate::rough`) and the render's `handDrawnSeed`
//! (D304). It is active when the resolved config has `handDrawn: true` (`look: handDrawn` is an
//! alias). `RenderContext::writer` installs it.

use crate::rough::{self, Drawable, FillStyle, Op, Options, SetKind};
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::svg::writer::{get_attr, OutlineDraw, OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::core::theme::Theme;
use crate::v13::plugins::jsnum::{parse_float, string_to_number, to_int32};

/// A role's rough.js options (`SketchOptions`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SketchOptions {
    pub roughness: f64,
    pub solid: bool,
    pub fill_weight: f64,
    pub hachure_gap: f64,
    pub hachure_angle: Option<f64>,
}

/// v12 `userNodeOverrides`.
pub(crate) const NODE: SketchOptions = SketchOptions {
    roughness: 0.7,
    solid: false,
    fill_weight: 1.5,
    hachure_gap: 1.5,
    hachure_angle: None,
};
/// v12 cluster `rect`.
pub(crate) const GROUP: SketchOptions = SketchOptions {
    fill_weight: 3.0,
    ..NODE
};
/// v12 `roundedWithTitle`.
pub(crate) const COMPOSITE: SketchOptions = SketchOptions {
    roughness: 0.7,
    solid: true,
    fill_weight: -1.0,
    hachure_gap: -1.0,
    hachure_angle: None,
};
/// An edge label's box.
pub(crate) const LABEL: SketchOptions = COMPOSITE;
/// v12 `solidStateFill`.
pub(crate) const MARK: SketchOptions = SketchOptions {
    roughness: 0.7,
    solid: false,
    fill_weight: 1.5,
    hachure_gap: 1.5,
    hachure_angle: Some(120.0),
};
/// v12 `edges.js`.
pub(crate) const EDGE: SketchOptions = SketchOptions {
    roughness: 0.3,
    solid: false,
    fill_weight: -1.0,
    hachure_gap: -1.0,
    hachure_angle: None,
};

/// `optionsFor`.
pub(crate) fn options_for(role: OutlineRole, attrs: &[(&str, Attr<'_>)]) -> SketchOptions {
    match role {
        OutlineRole::Group => GROUP,
        OutlineRole::Mark => MARK,
        OutlineRole::Edge => EDGE,
        OutlineRole::Label => LABEL,
        OutlineRole::Part => {
            let class = get_attr(attrs, "class").and_then(Attr::as_str);
            if matches!(class, Some("outer" | "inner")) {
                COMPOSITE
            } else {
                NODE
            }
        }
        OutlineRole::Node | OutlineRole::Divider => NODE,
    }
}

/// `roughSeed`: `seed | 0`, and 0 is 2147483647.
pub(crate) fn rough_seed(seed: f64) -> i32 {
    match to_int32(seed) {
        0 => 2_147_483_647,
        s => s,
    }
}

/// `seedOf`: `Number(config.handDrawnSeed ?? 0)`, 0 when not finite.
pub(crate) fn seed_of(config: &Map) -> f64 {
    let s = match config.at("handDrawnSeed") {
        None | Some(Value::Null) => 0.0,
        Some(Value::Num(n)) => *n,
        Some(Value::Str(s)) => string_to_number(s),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(_) => f64::NAN,
    };
    if s.is_finite() {
        s
    } else {
        0.0
    }
}

/// A number attribute or the `parseFloat` of a string one.
fn float_of(v: Option<&Attr<'_>>) -> f64 {
    match v {
        Some(Attr::Num(n)) => *n,
        Some(a) => a.as_str().map_or(f64::NAN, parse_float),
        None => parse_float(""),
    }
}

fn radius(v: Option<&Attr<'_>>) -> f64 {
    let n = float_of(v);
    if n.is_finite() {
        n.max(0.0)
    } else {
        0.0
    }
}

/// `strokeWidth`: the leaf's number, else 1.3.
fn stroke_width(v: Option<&Attr<'_>>) -> f64 {
    let n = float_of(v);
    if n.is_finite() && n > 0.0 {
        n
    } else {
        1.3
    }
}

fn is_num(v: Option<&Attr<'_>>) -> Option<f64> {
    match v {
        Some(Attr::Num(n)) if n.is_finite() => Some(*n),
        _ => None,
    }
}

fn num_or_zero(attrs: &[(&str, Attr<'_>)], name: &str) -> f64 {
    get_attr(attrs, name).and_then(Attr::as_num).unwrap_or(0.0)
}

/// `toPath`: rough.js's ops through `PathBuilder`, every number through `num()`.
fn to_path(ops: &[Op]) -> String {
    // About 40 bytes per curve, the most common op.
    let mut p = PathBuilder::with_capacity(ops.len() * 40);
    for op in ops {
        match *op {
            Op::Move(x, y) => {
                p.move_to(x, y);
            }
            Op::LineTo(x, y) => {
                p.line_to(x, y);
            }
            Op::Curve([a, b, c, d, e, f]) => {
                p.curve_to(a, b, c, d, e, f);
            }
        }
    }
    p.done()
}

/// The `String()` of a number in v12's `createRoundedRectPathD` (`[..].flat().join(' ')`).
fn js(n: f64) -> String {
    crate::v13::core::svg::js_number(n)
}

/// v12's `createRoundedRectPathD`.
fn rounded_rect_path(x: f64, y: f64, w: f64, h: f64, r: f64) -> String {
    format!(
        "M {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} Z",
        js(x + r),
        js(y),
        js(x + w - r),
        js(r),
        js(r),
        js(x + w),
        js(y + r),
        js(y + h - r),
        js(r),
        js(r),
        js(x + w - r),
        js(y + h),
        js(x + r),
        js(r),
        js(r),
        js(x),
        js(y + h - r),
        js(y + r),
        js(r),
        js(r),
        js(x + r),
        js(y),
    )
}

fn generate(tag: OutlineTag, a: &[(&str, Attr<'_>)], o: &Options) -> Option<Drawable> {
    match tag {
        OutlineTag::Rect => {
            let w = is_num(get_attr(a, "width"))?;
            let h = is_num(get_attr(a, "height"))?;
            let x = num_or_zero(a, "x");
            let y = num_or_zero(a, "y");
            let rv = get_attr(a, "rx").or_else(|| get_attr(a, "ry"));
            let r = radius(rv).min(w / 2.0).min(h / 2.0);
            Some(if r > 0.0 {
                rough::path(&rounded_rect_path(x, y, w, h, r), o)
            } else {
                rough::rectangle(x, y, w, h, o)
            })
        }
        OutlineTag::Circle => {
            let r = is_num(get_attr(a, "r"))?;
            Some(rough::circle(
                num_or_zero(a, "cx"),
                num_or_zero(a, "cy"),
                2.0 * r,
                o,
            ))
        }
        OutlineTag::Ellipse => {
            let rx = is_num(get_attr(a, "rx"))?;
            let ry = is_num(get_attr(a, "ry"))?;
            Some(rough::ellipse(
                num_or_zero(a, "cx"),
                num_or_zero(a, "cy"),
                2.0 * rx,
                2.0 * ry,
                o,
            ))
        }
        OutlineTag::Polygon => {
            let n = match get_attr(a, "points") {
                Some(Attr::Points(p)) | Some(Attr::List(p)) => p.as_slice(),
                _ => &[],
            };
            let pts: Vec<[f64; 2]> = n.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
            (pts.len() > 1).then(|| rough::polygon(&pts, o))
        }
        OutlineTag::Line => Some(rough::line(
            num_or_zero(a, "x1"),
            num_or_zero(a, "y1"),
            num_or_zero(a, "x2"),
            num_or_zero(a, "y2"),
            o,
        )),
        OutlineTag::Path => {
            let d = get_attr(a, "d").and_then(Attr::as_str)?;
            (!d.is_empty()).then(|| rough::path(d, o))
        }
    }
}

/// One `<path>` of a sketch (`SketchPath`).
#[derive(Debug, Clone)]
pub(crate) struct SketchPath<'a> {
    pub set: SetKind,
    pub attrs: Attrs<'a>,
}

/// `sketch`: one outline's paths, `None` when its geometry cannot be sketched.
pub(crate) fn sketch<'a>(
    tag: OutlineTag,
    attrs: &[(&'a str, Attr<'a>)],
    options: SketchOptions,
    seed: f64,
) -> Option<Vec<SketchPath<'a>>> {
    let fill = get_attr(attrs, "fill").cloned();
    let stroke = get_attr(attrs, "stroke").cloned();
    let filled = fill.as_ref().is_some_and(|f| f.as_str() != Some("none"));
    let stroked = stroke.as_ref().is_some_and(|s| s.as_str() != Some("none"));
    let mut o = Options::default();
    o.roughness = options.roughness;
    o.fill_style = if options.solid {
        FillStyle::Solid
    } else {
        FillStyle::Hachure
    };
    o.fill_weight = options.fill_weight;
    o.hachure_gap = options.hachure_gap;
    o.seed = rough_seed(seed);
    o.stroke_width = stroke_width(get_attr(attrs, "stroke-width"));
    o.fill = filled;
    o.stroke = stroked;
    if let Some(angle) = options.hachure_angle {
        o.hachure_angle = angle;
    }
    let drawable = generate(tag, attrs, &o)?;
    let fill = fill.unwrap_or(Attr::None);
    let stroke = stroke.unwrap_or(Attr::None);
    Some(
        drawable
            .sets
            .iter()
            .map(|set| {
                let d = Attr::Owned(to_path(&set.ops));
                let attrs: Attrs<'a> = match set.kind {
                    SetKind::FillPath => vec![
                        ("d", d),
                        ("fill", fill.clone()),
                        ("stroke", Attr::Str("none")),
                    ],
                    SetKind::FillSketch => vec![
                        ("d", d),
                        ("fill", Attr::Str("none")),
                        ("stroke", fill.clone()),
                        ("stroke-width", Attr::Num(options.fill_weight)),
                    ],
                    SetKind::Path => vec![
                        ("d", d),
                        ("fill", Attr::Str("none")),
                        ("stroke", stroke.clone()),
                        (
                            "stroke-width",
                            get_attr(attrs, "stroke-width")
                                .cloned()
                                .unwrap_or(Attr::None),
                        ),
                        (
                            "stroke-dasharray",
                            get_attr(attrs, "stroke-dasharray")
                                .cloned()
                                .unwrap_or(Attr::None),
                        ),
                    ],
                };
                SketchPath {
                    set: set.kind,
                    attrs,
                }
            })
            .collect(),
    )
}

/// The attributes that place each tag: the sketch's `d` replaces them.
fn geometry(tag: OutlineTag) -> &'static [&'static str] {
    match tag {
        OutlineTag::Rect => &["x", "y", "width", "height", "rx", "ry"],
        OutlineTag::Circle => &["cx", "cy", "r"],
        OutlineTag::Ellipse => &["cx", "cy", "rx", "ry"],
        OutlineTag::Polygon => &["points"],
        OutlineTag::Line => &["x1", "y1", "x2", "y2"],
        OutlineTag::Path => &["d"],
    }
}

const SKETCH_PAINT: &[&str] = &["fill", "stroke", "stroke-width", "stroke-dasharray"];
const STROKE_ONLY: &[&str] = &[
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dashoffset",
    "stroke-miterlimit",
];

fn without<'a>(attrs: &[(&'a str, Attr<'a>)], names: &[&[&str]]) -> Attrs<'a> {
    attrs
        .iter()
        .filter(|(n, _)| !names.iter().any(|set| set.contains(n)))
        .cloned()
        .collect()
}

/// `pathAttrs`: one of rough.js's paths with the leaf's stroke or fill extras.
fn path_attrs<'a>(p: &SketchPath<'a>, attrs: &[(&'a str, Attr<'a>)]) -> Attrs<'a> {
    let mut out = p.attrs.clone();
    match p.set {
        SetKind::Path => {
            for n in STROKE_ONLY {
                let v = get_attr(attrs, n).cloned().unwrap_or(Attr::None);
                set_attr(&mut out, n, v);
            }
        }
        SetKind::FillPath => {
            let v = get_attr(attrs, "fill-opacity")
                .cloned()
                .unwrap_or(Attr::None);
            set_attr(&mut out, "fill-opacity", v);
        }
        SetKind::FillSketch => {
            let v = get_attr(attrs, "fill-opacity")
                .cloned()
                .unwrap_or(Attr::None);
            set_attr(&mut out, "stroke-opacity", v);
        }
    }
    out
}

/// What an edge's sketch is drawn with when the edge inherits its stroke.
const PLACEHOLDER_STROKE: &str = "currentColor";

/// The hand-drawn outline drawer of one render.
#[derive(Debug, Clone)]
pub(crate) struct HandDrawn {
    /// `handDrawnSeed` as `seedOf` reads it.
    pub seed: f64,
    /// `nodeBorder`'s reference where a mindmap node needs v12's sketch outline (D693).
    pub node_border: Option<String>,
}

impl HandDrawn {
    /// The drawer for a render, when `handDrawn` is true (`activate`). Reads `nodeBorder` for
    /// a mindmap whose theme outlines no node (`declareNodeBorder`, the plugin's `postLayout`):
    /// call it after layout and before anything is drawn, as the TypeScript's hook runs.
    pub(crate) fn activate(config: &Map, diagram: &str, theme: &Theme) -> Option<HandDrawn> {
        if config.flag("handDrawn") != Some(true) {
            return None;
        }
        let needs_border = diagram == "mindmap" && theme.value("mindmapOutlinedNodes") != "true";
        Some(HandDrawn {
            seed: seed_of(config),
            node_border: needs_border.then(|| theme.color("nodeBorder")),
        })
    }

    /// `withNodeBorder`.
    fn with_node_border<'a>(
        &'a self,
        role: OutlineRole,
        attrs: &[(&'a str, Attr<'a>)],
    ) -> Option<Attrs<'a>> {
        let border = self.node_border.as_deref()?;
        if role != OutlineRole::Node {
            return None;
        }
        let fill = get_attr(attrs, "fill");
        if get_attr(attrs, "stroke").is_some()
            || fill.is_none()
            || fill.and_then(Attr::as_str) == Some("none")
        {
            return None;
        }
        let class = get_attr(attrs, "class")
            .and_then(Attr::as_str)
            .unwrap_or("");
        if class
            .split(crate::v13::core::svg::style::is_js_space)
            .any(|c| c == "node-default")
        {
            return None;
        }
        let mut out = attrs.to_vec();
        set_attr(&mut out, "stroke", Attr::Str(border));
        let sw = get_attr(attrs, "stroke-width")
            .cloned()
            .unwrap_or(Attr::Num(1.3));
        set_attr(&mut out, "stroke-width", sw);
        Some(out)
    }

    fn draw_edge(&self, tag: OutlineTag, attrs: &[(&str, Attr<'_>)], sink: &mut SvgWriter) -> bool {
        if get_attr(attrs, "stroke").and_then(Attr::as_str) == Some("none") {
            return false;
        }
        let mut a = attrs.to_vec();
        set_attr(&mut a, "fill", Attr::None);
        let stroke = get_attr(attrs, "stroke")
            .cloned()
            .unwrap_or(Attr::Str(PLACEHOLDER_STROKE));
        set_attr(&mut a, "stroke", stroke);
        let Some(paths) = sketch(tag, &a, options_for(OutlineRole::Edge, attrs), self.seed) else {
            return false;
        };
        let Some(outline) = paths.into_iter().find(|p| p.set == SetKind::Path) else {
            return false;
        };
        let d = get_attr(&outline.attrs, "d").cloned().unwrap_or(Attr::None);
        let mut rest = if tag == OutlineTag::Path {
            attrs.to_vec()
        } else {
            without(attrs, &[geometry(tag)])
        };
        set_attr(&mut rest, "d", d);
        sink.leaf("path", &rest);
        true
    }
}

impl OutlineDraw for HandDrawn {
    fn draw(
        &self,
        role: OutlineRole,
        tag: OutlineTag,
        attrs: &[(&str, Attr<'_>)],
        sink: &mut SvgWriter,
    ) -> bool {
        let bordered = self.with_node_border(role, attrs);
        let attrs: &[(&str, Attr<'_>)] = bordered.as_deref().unwrap_or(attrs);
        if role == OutlineRole::Edge {
            return self.draw_edge(tag, attrs, sink);
        }
        let Some(paths) = sketch(tag, attrs, options_for(role, attrs), self.seed) else {
            return false;
        };
        if paths.is_empty() {
            return false;
        }
        let g = without(
            attrs,
            &[geometry(tag), SKETCH_PAINT, STROKE_ONLY, &["fill-opacity"]],
        );
        sink.open("g", &g);
        for p in &paths {
            sink.leaf("path", &path_attrs(p, attrs));
        }
        sink.close();
        true
    }
}
