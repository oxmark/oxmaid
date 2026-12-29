//! Draws a laid-out C4 diagram: the root and its accessible title and description, the drawn
//! title, the boundaries (frames and headers), the elements (outlines and text) and the
//! relations (lines, inline arrowheads and edge-label tags), in the colours of the theme and
//! the author's styles.
//!
//! Ports `packages/diagram-c4/src/render/render.ts`, `render/paint.ts`, `render/shapes.ts`,
//! `render/relations.ts`, `render/text.ts` and `render/metrics.ts`.

use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::check_style;
use crate::v13::core::svg::style::{check_css_color, js_trim};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{Attr, PathBuilder, SvgWriter};
use crate::v13::core::text::MeasuredLabel;
use crate::v13::core::theme::color::{composite, contrast_ratio, parse_color, Rgba};
use crate::v13::shared::shapes::kit::{
    cap_ry, cylinder_path, cylinder_rim, queue_path, queue_rim, queue_rx, segments, Barrel,
};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};

use super::layout::{
    layout, relation_path, section, BoundaryOut, C4Layout, ElementOut, End, LegendOut, PathCmd,
    Placed, RelationOut, BOLD, M, NORMAL,
};
use super::shapes::{person_parts, Form};
use super::{is_external, C4Model};

/// An element's outline is 2px; a boundary's frame and a relation's line 1px.
const ELEMENT_STROKE: f64 = 2.0;
const BOUNDARY_STROKE: f64 = 1.0;
const RELATION_STROKE: f64 = 1.0;
const BOUNDARY_DASH: &str = "7 7";
const ARROW_LENGTH: f64 = M::ARROW;
const ARROW_WIDTH: f64 = M::ARROW;
/// The least contrast of text on its fill (`TEXT_CONTRAST`).
const TEXT_CONTRAST: f64 = 4.5;

pub(super) struct ElementPaint {
    pub fill: String,
    pub stroke: String,
    pub text: String,
}

pub(super) struct BoundaryPaint {
    pub fill: String,
    pub stroke: String,
    pub text: Option<String>,
}

pub(super) struct RelationPaint {
    pub stroke: String,
    pub head: String,
    pub text: Option<String>,
    pub label_bkg: Option<String>,
    /// The line's `stroke-dasharray`, which a c4-beta style sets.
    pub dash: Option<&'static str>,
}

/// `Colours`: author and config colours checked, theme colours read.
pub(super) struct Colours<'c> {
    pub ctx: &'c RenderContext<'c>,
}

impl Colours<'_> {
    pub(super) fn theme(&self, name: &str) -> String {
        self.ctx.theme.color(name)
    }

    fn theme_rgba(&self, name: &str) -> Option<Rgba> {
        parse_color(&self.ctx.theme.value(name))
    }

    /// `checked`: an empty value is not given.
    fn checked(&self, value: Option<&str>) -> Option<String> {
        let v = value.filter(|v| !v.is_empty())?;
        check_css_color(v).map(str::to_string)
    }

    /// `inkOn`: the contrast of a theme variable on `fill`.
    fn ink_on(&self, fill: Option<&str>) -> Option<impl Fn(&str) -> f64 + '_> {
        let given = parse_color(fill?)?;
        let page = if given[3] < 1.0 {
            self.theme_rgba("background")
        } else {
            None
        };
        let on = match page {
            Some(p) => composite(given, p),
            None => given,
        };
        Some(move |name: &str| {
            self.theme_rgba(name)
                .map_or(f64::INFINITY, |c| contrast_ratio(c, on))
        })
    }

    /// `textOn`.
    pub(super) fn text_on(&self, fill: Option<&str>, name: &str) -> String {
        let Some(ink) = self.ink_on(fill) else {
            return self.theme(name);
        };
        if ink(name) >= TEXT_CONTRAST {
            return self.theme(name);
        }
        self.theme(if ink("background") >= ink("textColor") {
            "background"
        } else {
            "textColor"
        })
    }

    /// `elementText`.
    fn element_text(&self, chosen: Option<&str>) -> String {
        let own = "c4ElementTextColor";
        let alt = "c4ElementAltTextColor";
        match self.ink_on(chosen) {
            Some(ink) if !(ink(own) >= TEXT_CONTRAST || ink(own) >= ink(alt)) => self.theme(alt),
            _ => self.theme(own),
        }
    }
}

/// `paletteVariable`: `c4<Group>BgColor` or `c4<Group>BorderColor`.
fn palette_variable(kind: &str, part: &str) -> String {
    let base = kind
        .strip_suffix("_db")
        .or_else(|| kind.strip_suffix("_queue"))
        .unwrap_or(kind);
    let mut out = String::from("c4");
    for word in base.split('_') {
        let mut chars = word.chars();
        if let Some(c) = chars.next() {
            out.extend(c.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out.push_str(part);
    out
}

pub(super) struct Paints {
    pub boundaries: Vec<BoundaryPaint>,
    pub elements: Vec<ElementPaint>,
    pub relations: Vec<RelationPaint>,
    pub title: Option<String>,
    pub legend: Option<LegendPaint>,
}

/// The legend's text, and each row's swatch: its fill and outline.
pub(super) struct LegendPaint {
    pub text: String,
    pub rows: Vec<(String, String)>,
}

/// `paints`: every paint the layout's items need, read in drawing order.
fn paints(model: &C4Model, l: &C4Layout, ctx: &RenderContext<'_>) -> Paints {
    let colours = Colours { ctx };
    let boundaries = l
        .boundaries
        .iter()
        .map(|b| {
            let f = &model.boundaries[b.index].f;
            let bg = colours.checked(f.bg_color.as_deref());
            let fill = bg.clone().unwrap_or_else(|| "none".to_string());
            let stroke = colours
                .checked(f.border_color.as_deref())
                .unwrap_or_else(|| colours.theme("c4BoundaryColor"));
            let header = b.label.is_some() || b.ty.is_some() || b.descr.is_some();
            BoundaryPaint {
                fill,
                stroke,
                text: header.then(|| colours.text_on(bg.as_deref(), "c4BoundaryColor")),
            }
        })
        .collect();
    let section = section(ctx.config);
    // `kindPalette`: each kind's fill, outline and chosen fill, read once.
    let mut palette: Vec<(&str, String, String, Option<String>)> = Vec::new();
    let mut elements = Vec::with_capacity(l.elements.len());
    for e in &l.elements {
        let el = &model.elements[e.index];
        let kind = el.kind;
        let k = match palette.iter().position(|p| p.0 == kind) {
            Some(k) => k,
            None => {
                let set = |part: &str| {
                    let v = section.and_then(|m| m.get(&format!("{kind}_{part}_color")));
                    match v {
                        Some(crate::v13::core::config::value::Value::Str(s)) => {
                            colours.checked(Some(s))
                        }
                        _ => None,
                    }
                };
                let chosen = set("bg");
                let bg = chosen
                    .clone()
                    .unwrap_or_else(|| colours.theme(&palette_variable(kind, "BgColor")));
                let border = set("border")
                    .unwrap_or_else(|| colours.theme(&palette_variable(kind, "BorderColor")));
                palette.push((kind, bg, border, chosen));
                palette.len() - 1
            }
        };
        let (_, bg, border, chosen) = &palette[k];
        let styled = colours.checked(el.f.bg_color.as_deref());
        let fill = styled.clone().unwrap_or_else(|| bg.clone());
        let stroke = colours
            .checked(el.f.border_color.as_deref())
            .unwrap_or_else(|| border.clone());
        let text = colours
            .checked(el.f.font_color.as_deref())
            .unwrap_or_else(|| colours.element_text(styled.as_deref().or(chosen.as_deref())));
        elements.push(ElementPaint { fill, stroke, text });
    }
    let relations = l
        .relations
        .iter()
        .map(|r| {
            let rel = &model.relations[r.index];
            let stroke = colours
                .checked(rel.line_color.as_deref())
                .unwrap_or_else(|| colours.theme("c4RelationColor"));
            let given = colours.checked(rel.text_color.as_deref());
            let text = (r.label.is_some() || r.techn.is_some())
                .then(|| given.unwrap_or_else(|| colours.theme("c4EdgeLabelColor")));
            let head = colours.theme("textColor");
            let label_bkg = text
                .as_ref()
                .map(|_| colours.theme("c4EdgeLabelBackground"));
            RelationPaint {
                stroke,
                head,
                text,
                label_bkg,
                dash: None,
            }
        })
        .collect();
    let title = l.title.as_ref().map(|_| colours.theme("c4TitleColor"));
    Paints {
        boundaries,
        elements,
        relations,
        title,
        legend: None,
    }
}

/// Renders a C4 diagram (`renderC4`).
pub(crate) fn render(model: &C4Model, ctx: &RenderContext<'_>) -> String {
    let l = layout(model, ctx);
    let paint = paints(model, &l, ctx);
    let max_width = ctx.config.flag("c4.useMaxWidth") != Some(false);
    draw_scene("c4", max_width, model, &l, &paint, ctx)
}

/// `drawScene`: the document of a laid-out scene and the paints its items need, read before the
/// root is written. `name` is the root's class; the classic syntax and c4-beta both end here.
pub(super) fn draw_scene(
    name: &str,
    max_width: bool,
    model: &C4Model,
    l: &C4Layout,
    paint: &Paints,
    ctx: &RenderContext<'_>,
) -> String {
    let family = ctx.theme.value("fontFamily");
    let mut w = ctx.writer("c4");
    let font = ctx.theme.font("fontFamily");
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name,
            role_description: None,
            view_box: bounds_view_box(0.0, 0.0, l.width, l.height),
            max_width,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            attrs: &[("font-family", Attr::Str(&font))],
        },
    );
    if let (Some(t), Some(fill)) = (&l.title, &paint.title) {
        draw_text(&mut w, &family, t, "c4-title", fill, None);
    }
    if !l.boundaries.is_empty() {
        w.open("g", &[("class", Attr::Str("c4-boundaries"))]);
        for (b, p) in l.boundaries.iter().zip(&paint.boundaries) {
            draw_boundary(&mut w, model, &family, b, p);
        }
        w.close();
    }
    if !l.elements.is_empty() {
        w.open("g", &[("class", Attr::Str("c4-elements"))]);
        for (e, p) in l.elements.iter().zip(&paint.elements) {
            draw_element(&mut w, model, &family, e, p);
        }
        w.close();
    }
    if !l.relations.is_empty() {
        w.open("g", &[("class", Attr::Str("c4-relations"))]);
        for (r, p) in l.relations.iter().zip(&paint.relations) {
            draw_relation(&mut w, model, &family, r, p);
        }
        w.close();
    }
    if let (Some(legend), Some(p)) = (&l.legend, &paint.legend) {
        draw_legend(&mut w, &family, legend, p);
    }
    w.close();
    w.finish()
}

/// `drawLegend`: c4-beta's `g.c4-legend`, its heading and, per row, a swatch and text.
fn draw_legend(w: &mut SvgWriter, family: &str, l: &LegendOut, p: &LegendPaint) {
    w.open("g", &[("class", Attr::Str("c4-legend"))]);
    draw_text(w, family, &l.title, "c4-legend-title", &p.text, None);
    for (row, (fill, stroke)) in l.rows.iter().zip(&p.rows) {
        let r = &row.swatch;
        w.leaf(
            "rect",
            &[
                ("class", Attr::Str("c4-legend-swatch")),
                ("x", Attr::Num(r.x)),
                ("y", Attr::Num(r.y)),
                ("width", Attr::Num(r.width)),
                ("height", Attr::Num(r.height)),
                ("fill", Attr::Str(fill)),
                ("stroke", Attr::Str(stroke)),
                ("stroke-width", Attr::Num(ELEMENT_STROKE)),
            ],
        );
        draw_text(w, family, &row.label, "c4-legend-label", &p.text, None);
    }
    w.close();
}

/// `fontAttrs`: the font attributes of a label, beside the root's family.
fn font_attrs<'a>(family: &str, p: &'a Placed) -> [(&'static str, Attr<'a>); 3] {
    let f = &p.font;
    let fam = if f.family == family {
        Attr::None
    } else {
        match check_style(&[format!("font-family:{}", f.family)], false).text_get("font-family") {
            Some(v) => Attr::Owned(v.to_string()),
            None => Attr::None,
        }
    };
    let weight = if f.weight >= BOLD {
        Attr::Str("bold")
    } else if f.weight != NORMAL {
        Attr::Num(f.weight)
    } else {
        Attr::None
    };
    [
        ("font-family", fam),
        ("font-size", Attr::Num(f.size)),
        ("font-weight", weight),
    ]
}

/// `drawText`: a label as a `<text>`, centred in its box.
fn draw_text(
    w: &mut SvgWriter,
    family: &str,
    p: &Placed,
    cls: &str,
    fill: &str,
    data_id: Option<&str>,
) {
    let [a, b, c] = font_attrs(family, p);
    w.label(
        &p.text,
        p.x + p.width / 2.0,
        p.y + p.height / 2.0,
        &[
            ("class", Attr::Str(cls)),
            ("data-id", data_id.map_or(Attr::None, Attr::Str)),
            ("fill", Attr::Str(fill)),
            a,
            b,
            c,
        ],
    );
}

/// `drawBoundary`: the frame (dashed but for a deployment node) and the header.
fn draw_boundary(
    w: &mut SvgWriter,
    model: &C4Model,
    family: &str,
    b: &BoundaryOut,
    p: &BoundaryPaint,
) {
    let m = &model.boundaries[b.index];
    let node = m.node_kind.is_some();
    w.open(
        "g",
        &[
            (
                "class",
                Attr::Str(if node {
                    "c4-boundary c4-deployment-node"
                } else {
                    "c4-boundary"
                }),
            ),
            ("data-id", Attr::Str(&m.alias)),
            ("data-ast", Attr::Str(&m.ast)),
        ],
    );
    w.leaf(
        "rect",
        &[
            ("x", Attr::Num(b.rect.x)),
            ("y", Attr::Num(b.rect.y)),
            ("width", Attr::Num(b.rect.width)),
            ("height", Attr::Num(b.rect.height)),
            ("rx", Attr::Num(M::BOUNDARY_RADIUS)),
            ("fill", Attr::Str(&p.fill)),
            ("stroke", Attr::Str(&p.stroke)),
            ("stroke-width", Attr::Num(BOUNDARY_STROKE)),
            (
                "stroke-dasharray",
                if node {
                    Attr::None
                } else {
                    Attr::Str(BOUNDARY_DASH)
                },
            ),
        ],
    );
    if let Some(fill) = &p.text {
        let id = Some(m.alias.as_str());
        for (label, cls) in [
            (&b.label, "c4-boundary-label"),
            (&b.ty, "c4-boundary-type"),
            (&b.descr, "c4-boundary-descr"),
        ] {
            if let Some(l) = label {
                draw_text(w, family, l, cls, fill, id);
            }
        }
    }
    w.close();
}

/// An element: its `g.node`, its outline, then its text in a `g.label`.
fn draw_element(
    w: &mut SvgWriter,
    model: &C4Model,
    family: &str,
    e: &ElementOut,
    p: &ElementPaint,
) {
    let m = &model.elements[e.index];
    let class = format!(
        "node c4-shape c4-{}{}",
        m.kind,
        if is_external(m.kind) {
            " c4-external"
        } else {
            ""
        }
    );
    w.open(
        "g",
        &[
            ("class", Attr::Owned(class)),
            ("data-id", Attr::Str(&m.alias)),
            ("data-ast", Attr::Str(&m.ast)),
        ],
    );
    draw_shape(w, e, p);
    w.open(
        "g",
        &[
            ("class", Attr::Str("label")),
            ("data-id", Attr::Str(&m.alias)),
        ],
    );
    for (label, cls) in [
        (&e.name, "c4-name"),
        (&e.ty, "c4-type"),
        (&e.descr, "c4-descr"),
    ] {
        if let Some(l) = label {
            draw_text(w, family, l, cls, &p.text, None);
        }
    }
    w.close();
    w.close();
}

/// `drawShape`: the shape filling its box, inner lines as dividers.
fn draw_shape(w: &mut SvgWriter, e: &ElementOut, p: &ElementPaint) {
    let (x, y, ww, hh) = (e.rect.x, e.rect.y, e.rect.width, e.rect.height);
    let outline = |rest: &[(&'static str, Attr<'static>)]| -> Vec<(&'static str, Attr<'_>)> {
        let mut a: Vec<(&str, Attr<'_>)> = vec![
            ("class", Attr::Str("label-container")),
            ("stroke", Attr::Str(&p.stroke)),
            ("stroke-width", Attr::Num(ELEMENT_STROKE)),
            ("fill", Attr::Str(&p.fill)),
        ];
        a.extend(rest.iter().cloned());
        a
    };
    let inner = |d: String| -> Vec<(&'static str, Attr<'_>)> {
        vec![
            ("stroke", Attr::Str(&p.stroke)),
            ("stroke-width", Attr::Num(ELEMENT_STROKE)),
            ("fill", Attr::Str("none")),
            ("d", Attr::Owned(d)),
        ]
    };
    match e.shape {
        Form::Person => {
            let parts = person_parts(&e.rect);
            let b = parts.body;
            w.outline(
                OutlineRole::Node,
                OutlineTag::Rect,
                &outline(&[
                    ("x", Attr::Num(b.x)),
                    ("y", Attr::Num(b.y)),
                    ("width", Attr::Num(b.width)),
                    ("height", Attr::Num(b.height)),
                    ("rx", Attr::Num(M::SHAPE_RADIUS)),
                ]),
            );
            w.outline(
                OutlineRole::Node,
                OutlineTag::Circle,
                &outline(&[
                    ("cx", Attr::Num(parts.cx)),
                    ("cy", Attr::Num(parts.cy)),
                    ("r", Attr::Num(parts.r)),
                ]),
            );
        }
        Form::Cyl => {
            let rx = ww / 2.0;
            let ry = crate::v13::core::svg::escape::js_min(cap_ry(ww), hh / 2.0);
            let barrel = Barrel {
                left: x,
                right: x + ww,
                top: y + ry,
                bottom: y + hh - ry,
                rx,
                ry,
            };
            w.outline(
                OutlineRole::Node,
                OutlineTag::Path,
                &outline(&[("d", Attr::Owned(cylinder_path(&barrel)))]),
            );
            w.outline(
                OutlineRole::Divider,
                OutlineTag::Path,
                &inner(cylinder_rim(&barrel, 0.0)),
            );
        }
        Form::HCyl => {
            let ry = hh / 2.0;
            let rx = crate::v13::core::svg::escape::js_min(queue_rx(hh), ww / 2.0);
            let barrel = Barrel {
                left: x + rx,
                right: x + ww - rx,
                top: y,
                bottom: y + hh,
                rx,
                ry,
            };
            w.outline(
                OutlineRole::Node,
                OutlineTag::Path,
                &outline(&[("d", Attr::Owned(queue_path(&barrel)))]),
            );
            w.outline(
                OutlineRole::Divider,
                OutlineTag::Path,
                &inner(queue_rim(&barrel)),
            );
        }
        Form::FrRect => {
            w.outline(
                OutlineRole::Node,
                OutlineTag::Rect,
                &outline(&[
                    ("x", Attr::Num(x)),
                    ("y", Attr::Num(y)),
                    ("width", Attr::Num(ww)),
                    ("height", Attr::Num(hh)),
                ]),
            );
            let left = x + M::FRAME_INSET;
            let right = x + ww - M::FRAME_INSET;
            let d = segments(&[left, y, left, y + hh, right, y, right, y + hh]);
            w.outline(OutlineRole::Divider, OutlineTag::Path, &inner(d));
        }
        _ => {
            w.outline(
                OutlineRole::Node,
                OutlineTag::Rect,
                &outline(&[
                    ("x", Attr::Num(x)),
                    ("y", Attr::Num(y)),
                    ("width", Attr::Num(ww)),
                    ("height", Attr::Num(hh)),
                    ("rx", Attr::Num(M::SHAPE_RADIUS)),
                ]),
            );
        }
    }
}

/// v12's relation kinds; any other kind draws as `rel`.
fn kind_of(kind: &str) -> &str {
    match kind {
        "rel" | "birel" | "rel_u" | "rel_d" | "rel_l" | "rel_r" | "rel_b" => kind,
        _ => "rel",
    }
}

/// One relation: `g.c4-relation` holding its title, line, arrowheads and text.
fn draw_relation(
    w: &mut SvgWriter,
    model: &C4Model,
    family: &str,
    r: &RelationOut,
    p: &RelationPaint,
) {
    let rel = &model.relations[r.index];
    let data_id = format!("{}->{}", rel.from, rel.to);
    w.open(
        "g",
        &[
            ("class", Attr::Str("c4-relation")),
            ("data-id", Attr::Str(&data_id)),
        ],
    );
    if let Some(descr) = rel.descr.as_deref().map(js_trim).filter(|d| !d.is_empty()) {
        w.open("title", &[]);
        w.text(descr);
        w.close();
    }
    let trim = |arrow: bool| if arrow { ARROW_LENGTH } else { 0.0 };
    let mut path = PathBuilder::new();
    for c in relation_path(r, trim(r.start_arrow), trim(r.end_arrow)) {
        match c {
            PathCmd::M(x, y) => path.move_to(x, y),
            PathCmd::L(x, y) => path.line_to(x, y),
            PathCmd::Q(x1, y1, x, y) => path.quad_to(x1, y1, x, y),
            PathCmd::C(x1, y1, x2, y2, x, y) => path.curve_to(x1, y1, x2, y2, x, y),
        };
    }
    w.plain_edge(&[
        (
            "class",
            Attr::Owned(format!("c4-rel c4-rel-{}", kind_of(&rel.kind))),
        ),
        ("data-id", Attr::Str(&data_id)),
        ("data-ast", Attr::Str(&rel.ast)),
        ("d", Attr::Owned(path.done())),
        ("fill", Attr::Str("none")),
        ("stroke", Attr::Str(&p.stroke)),
        ("stroke-width", Attr::Num(RELATION_STROKE)),
        ("stroke-dasharray", p.dash.map_or(Attr::None, Attr::Str)),
    ]);
    if r.start_arrow {
        arrowhead(w, &r.start, &p.head);
    }
    if r.end_arrow {
        arrowhead(w, &r.end, &p.head);
    }
    let lines: Vec<&Placed> = [&r.label, &r.techn].into_iter().flatten().collect();
    if let (Some(text), Some(bkg), Some(b)) = (&p.text, &p.label_bkg, &r.label_box) {
        if let Some(first) = lines.first() {
            let block = stacked(&lines);
            let [fa, fb, fc] = font_attrs(family, first);
            let attrs = [("fill", Attr::Str(text)), fa, fb, fc];
            edge_label(
                w,
                &block,
                b.x + b.width / 2.0,
                b.y + b.height / 2.0,
                &data_id,
                &EdgeLabelPaint {
                    fill: Attr::Str(bkg),
                    stroke: Attr::Str(&p.stroke),
                    text: &attrs,
                    patch_x: PX_BUILDER.label_patch.0,
                    patch_y: PX_BUILDER.label_patch.1,
                },
            );
        }
    }
    w.close();
}

/// `stacked`: the label and `[techn]` as one block.
fn stacked(parts: &[&Placed]) -> MeasuredLabel {
    let first = &parts[0].text;
    let mut baselines = Vec::new();
    let mut top = 0.0;
    let mut lines = Vec::new();
    let mut width = f64::NEG_INFINITY;
    for p in parts {
        let t = &p.text;
        for i in 0..t.lines.len() {
            baselines.push(
                top + t
                    .baselines
                    .as_ref()
                    .and_then(|b| b.get(i).copied())
                    .unwrap_or(i as f64 * t.line_height + t.baseline),
            );
        }
        lines.extend(t.lines.iter().cloned());
        top += t.height;
        width = crate::v13::core::svg::escape::js_max(width, t.width);
    }
    MeasuredLabel {
        lines,
        indents: Vec::new(),
        widths: Vec::new(),
        width,
        height: top,
        line_height: first.line_height,
        baseline: first.baseline,
        left: false,
        baselines: parts
            .iter()
            .any(|p| p.text.baselines.is_some())
            .then_some(baselines),
    }
}

/// v12's arrowhead inline: its tip on the outline at `end`, pointing the way the end does.
fn arrowhead(w: &mut SvgWriter, end: &End, fill: &str) {
    let half = ARROW_WIDTH / 2.0;
    let bx = end.x - end.dx * ARROW_LENGTH;
    let by = end.y - end.dy * ARROW_LENGTH;
    let d = PathBuilder::new()
        .move_to(end.x, end.y)
        .line_to(bx - end.dy * half, by + end.dx * half)
        .line_to(bx + end.dy * half, by - end.dx * half)
        .close()
        .done();
    w.leaf(
        "path",
        &[
            ("class", Attr::Str("marker")),
            ("d", Attr::Owned(d)),
            ("fill", Attr::Str(fill)),
            ("stroke", Attr::Str("none")),
        ],
    );
}
