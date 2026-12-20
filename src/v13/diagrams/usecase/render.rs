//! Draws a laid-out usecase diagram.
//!
//! Ports `src/render/{render,paint,scene,boundaries,edges,markers,nodes,glyphs,assets,
//! accessible-names,metrics}.ts` of `@mermaid-js/diagram-usecase`. No icons extension is
//! ported, so an icon actor draws its frame alone (as Mermaid 13 does without one), and the
//! render's warnings are dropped.

use super::layout::{self, MarkerType, NodeView, Prepared, ViewKind, GLYPH_HEIGHT, NORMAL};
use super::{cls, UsecaseModel};
use crate::usecase::{ActorKind, Animation, NodeKind, RelationshipKind};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::EdgeCurve;
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::{check_style, CheckedStyle};
use crate::v13::core::svg::escape::js_max;
use crate::v13::core::svg::writer::{set_attr, Attrs, OutlineRole, OutlineTag};
use crate::v13::core::svg::{translate, Attr, PathBuilder, SvgWriter};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions};
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::route::route_path;

/// `DRAW`.
const SHAPE_STROKE: f64 = 2.0;
const BOUNDARY_STROKE: f64 = 1.0;
const NOTE_STROKE: f64 = 1.3;
const JSON_STROKE: f64 = 1.0;
const ICON_FRAME: f64 = 52.0;
const ICON_CENTRE_Y: f64 = -2.0;
const ICON_RADIUS: f64 = 4.0;
const BUSINESS_INSET: f64 = 2.0;
const BUSINESS_STROKE: f64 = 1.0;

/// `MARKER`.
const POINT_LENGTH: f64 = 8.0;
const POINT_WIDTH: f64 = 8.0;
const CIRCLE_SIZE: f64 = 11.0;
const CIRCLE_GAP: f64 = 1.1;
const CROSS_SIZE: f64 = 9.0;
const CROSS_GAP: f64 = 2.0;
const CROSS_STROKE: f64 = 2.0;
const EXTENSION_LENGTH: f64 = 17.0;
const EXTENSION_WIDTH: f64 = 12.0;
const EXTENSION_STROKE: f64 = 1.0;

/// A glyph command: `M`, `L`, `C` or `Z` and its numbers.
type Glyph = &'static [(char, &'static [f64])];

const STICK_FIGURE: Glyph = &[
    ('M', &[0.0, -12.0]),
    ('C', &[6.627, -12.0, 12.0, -17.373, 12.0, -24.0]),
    ('C', &[12.0, -30.627, 6.627, -36.0, 0.0, -36.0]),
    ('C', &[-6.627, -36.0, -12.0, -30.627, -12.0, -24.0]),
    ('C', &[-12.0, -17.373, -6.627, -12.0, 0.0, -12.0]),
    ('Z', &[]),
    ('M', &[0.0, -12.0]),
    ('L', &[0.0, 8.0]),
    ('M', &[-17.0, -5.0]),
    ('L', &[17.0, -5.0]),
    ('M', &[0.0, 8.0]),
    ('L', &[-15.0, 28.0]),
    ('M', &[0.0, 8.0]),
    ('L', &[15.0, 28.0]),
];

const HOLLOW_BODY: Glyph = &[
    ('M', &[-22.0, -10.0]),
    ('L', &[22.0, -10.0]),
    ('L', &[22.0, 0.0]),
    ('L', &[6.0, 0.0]),
    ('L', &[22.0, 17.0]),
    ('L', &[13.0, 28.0]),
    ('L', &[0.0, 13.0]),
    ('L', &[-13.0, 28.0]),
    ('L', &[-22.0, 17.0]),
    ('L', &[-6.0, 0.0]),
    ('L', &[-22.0, 0.0]),
    ('Z', &[]),
];

const HOLLOW_HEAD_CY: f64 = -23.0;
const HOLLOW_HEAD_R: f64 = 9.0;

const AWESOME_SILHOUETTE: Glyph = &[
    ('M', &[0.0, -34.0]),
    ('C', &[7.18, -34.0, 13.0, -28.18, 13.0, -21.0]),
    ('C', &[13.0, -13.82, 7.18, -8.0, 0.0, -8.0]),
    ('C', &[-7.18, -8.0, -13.0, -13.82, -13.0, -21.0]),
    ('C', &[-13.0, -28.18, -7.18, -34.0, 0.0, -34.0]),
    ('Z', &[]),
    ('M', &[-24.0, 25.0]),
    ('C', &[-24.0, 7.0, -14.0, -3.0, 0.0, -3.0]),
    ('C', &[14.0, -3.0, 24.0, 7.0, 24.0, 25.0]),
    ('C', &[24.0, 28.0, 21.0, 30.0, 18.0, 30.0]),
    ('L', &[-18.0, 30.0]),
    ('C', &[-21.0, 30.0, -24.0, 28.0, -24.0, 25.0]),
    ('Z', &[]),
];

/// `glyphPath`.
fn glyph_path(glyph: Glyph) -> String {
    let mut b = PathBuilder::new();
    for (op, n) in glyph {
        match op {
            'M' => b.move_to(n[0], n[1]),
            'L' => b.line_to(n[0], n[1]),
            'C' => b.curve_to(n[0], n[1], n[2], n[3], n[4], n[5]),
            _ => b.close(),
        };
    }
    b.done()
}

/// `chord`: a head's business chord.
fn chord(cy: f64, r: f64) -> [f64; 4] {
    const OFFSET: f64 = 0.6;
    let angle = std::f64::consts::PI / 3.0;
    let off = r * OFFSET;
    let half = r * (1.0 - OFFSET * OFFSET).sqrt();
    let dx = crate::fdlibm::cos(angle);
    let dy = -crate::fdlibm::sin(angle);
    let cx = off * -dy;
    let my = cy + off * dx;
    [
        cx - half * dx,
        my - half * dy,
        cx + half * dx,
        my + half * dy,
    ]
}

/// `BUSINESS_MARK`.
fn business_mark(kind: &ActorKind) -> [f64; 4] {
    match kind {
        ActorKind::Normal => chord(-24.0, 12.0),
        ActorKind::Hollow => chord(HOLLOW_HEAD_CY, HOLLOW_HEAD_R),
        ActorKind::Awesome => chord(-21.0, 13.0),
        ActorKind::Icon(_) => [12.0, -8.0, 26.0, -26.0],
    }
}

fn actor_type(kind: &ActorKind) -> &'static str {
    match kind {
        ActorKind::Normal => "normal",
        ActorKind::Hollow => "hollow",
        ActorKind::Awesome => "awesome",
        ActorKind::Icon(_) => "icon",
    }
}

/// `GLYPH_CLASS`.
fn glyph_class(kind: &ActorKind) -> &'static str {
    match kind {
        ActorKind::Normal => "usecase-actor-shape usecase-actor-normal",
        ActorKind::Hollow => "usecase-actor-hollow",
        ActorKind::Awesome => "usecase-actor-awesome",
        ActorKind::Icon(_) => "usecase-actor-icon",
    }
}

/// A fill and an outline, and the ink of the labels.
struct Fill {
    fill: String,
    stroke: String,
    text: String,
}

struct EdgePaint {
    line: String,
    include: String,
    extend: String,
    width: String,
    hollow: Option<String>,
}

/// A palette slot (`PaletteTint`).
struct Tint {
    id: String,
    stroke: String,
    fill: Option<String>,
}

/// `Paints`.
struct Paints {
    font: String,
    font_size: String,
    family: String,
    rotate: bool,
    border: Vec<String>,
    bkg: Vec<String>,
    actor: Option<Fill>,
    usecase: Option<Fill>,
    boundary: Option<Fill>,
    note: Option<Fill>,
    json: Option<Fill>,
    edges: Option<EdgePaint>,
    edge_label: Option<(String, String)>,
    title: Option<String>,
}

impl Paints {
    /// `paletteSlots(theme, 'slot')`.
    fn slot_of(&self, order: usize) -> Option<Tint> {
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(Tint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[slot % self.bkg.len()].clone()),
        })
    }
}

/// `paints`: every variable the model needs, read in TypeScript's order.
fn paints(model: &UsecaseModel, p: &Prepared, ctx: &RenderContext<'_>) -> Paints {
    let theme = &ctx.theme;
    let c = |n: &str| theme.color(n);
    let uc = &model.uc;
    let actors = uc
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Actor(_)))
        .count();
    let cases = uc
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Ellipse | NodeKind::Rectangle))
        .count();
    let notes = uc
        .nodes
        .iter()
        .any(|n| matches!(n.kind, NodeKind::Note { .. }));
    let json = uc
        .nodes
        .iter()
        .any(|n| matches!(n.kind, NodeKind::Json { .. }));
    let text = (actors + cases > 0).then(|| c("primaryTextColor"));
    let labelled = p
        .edges
        .iter()
        .any(|e| e.relation.is_some() && e.label.as_ref().is_some_and(|l| l.width > 0.0));
    let has = |k: RelationshipKind| uc.relationships.iter().any(|r| r.kind == k);
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let family = theme.value("fontFamily");
    let text = text.unwrap_or_default();
    let actor = (actors > 0).then(|| Fill {
        fill: c("usecaseActorBkg"),
        stroke: c("usecaseActorBorder"),
        text: text.clone(),
    });
    let usecase = (cases > 0).then(|| Fill {
        fill: c("usecaseBkg"),
        stroke: c("usecaseBorder"),
        text: text.clone(),
    });
    let boundary = (!uc.boundaries.is_empty()).then(|| Fill {
        fill: c("usecaseBoundaryBkg"),
        stroke: c("usecaseBoundaryBorder"),
        text: c("titleColor"),
    });
    let note = notes.then(|| Fill {
        fill: c("noteBkgColor"),
        stroke: c("noteBorderColor"),
        text: c("noteTextColor"),
    });
    let json = json.then(|| Fill {
        fill: c("mainBkg"),
        stroke: c("nodeBorder"),
        text: c("primaryTextColor"),
    });
    let edges = (!p.edges.is_empty()).then(|| {
        let line = c("lineColor");
        let include = if has(RelationshipKind::Include) {
            c("usecaseIncludeLine")
        } else {
            c("lineColor")
        };
        let extend = if has(RelationshipKind::Extend) {
            c("usecaseExtendLine")
        } else {
            c("lineColor")
        };
        EdgePaint {
            line,
            include,
            extend,
            width: theme.length("strokeWidth"),
            hollow: has(RelationshipKind::Generalization).then(|| c("mainBkg")),
        }
    });
    let edge_label =
        labelled.then(|| (c("usecaseEdgeLabelBackground"), c("usecaseEdgeLabelColor")));
    let title = p.title.as_ref().map(|_| c("textColor"));
    Paints {
        font,
        font_size,
        family,
        rotate: p.config.rotate,
        border: theme.palette("borderColorArray"),
        bkg: theme.palette("bkgColorArray"),
        actor,
        usecase,
        boundary,
        note,
        json,
        edges,
        edge_label,
        title,
    }
}

/// `fontAttrs`: a part's font size always, family and weight where they differ from the root's.
fn font_attrs(root_family: &str, font: &FontKey) -> Attrs<'static> {
    let family = (font.family != root_family)
        .then(|| {
            check_style(&[format!("font-family:{}", font.family)], true)
                .text_get("font-family")
                .map(str::to_string)
        })
        .flatten();
    let weight = (font.weight != NORMAL)
        .then(|| {
            check_style(
                &[format!(
                    "font-weight:{}",
                    crate::v13::core::svg::escape::js_number(font.weight)
                )],
                true,
            )
            .text_get("font-weight")
            .map(str::to_string)
        })
        .flatten();
    vec![
        ("font-size", Attr::Num(font.size)),
        ("font-family", family.map_or(Attr::None, Attr::Owned)),
        ("font-weight", weight.map_or(Attr::None, Attr::Owned)),
    ]
}

struct Scene<'a, 'c> {
    model: &'a UsecaseModel,
    p: &'a Prepared,
    ctx: &'a RenderContext<'c>,
    paint: Paints,
    /// The spoken label of each node, by model index (actors, use cases, tables).
    spoken: Vec<String>,
}

impl Scene<'_, '_> {
    fn style(&self, i: usize) -> &CheckedStyle {
        &self.p.styles[i]
    }

    fn font_of(&self, font: &FontKey) -> Attrs<'static> {
        font_attrs(&self.paint.family, font)
    }

    /// `speaker`: a label's words, a line at a time.
    fn speak(&self, text: &str, markdown: bool) -> String {
        let source = label_source(
            text,
            markdown,
            self.ctx.config.flag("markdownAlwaysOn") == Some(true),
        );
        let font = FontKey {
            family: "sans-serif".to_string(),
            size: 16.0,
            weight: 400.0,
        };
        let label = layout_label(
            &source.text,
            &font,
            f64::INFINITY,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                ..Default::default()
            },
        );
        let lines: Vec<String> = label
            .lines
            .iter()
            .map(|runs| {
                let line: String = runs.iter().map(|r| r.text.as_str()).collect();
                if markdown {
                    line.split(|c: char| c.is_whitespace())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                } else {
                    line
                }
            })
            .collect();
        lines.join("\n")
    }
}

/// Writes the whole `<svg>` document.
pub(crate) fn render(model: &UsecaseModel, ctx: &RenderContext<'_>) -> String {
    let p = layout::layout(model, ctx);
    let paint = paints(model, &p, ctx);
    let mut scene = Scene {
        model,
        p: &p,
        ctx,
        paint,
        spoken: Vec::new(),
    };
    scene.spoken = model
        .uc
        .nodes
        .iter()
        .map(|n| match n.kind {
            NodeKind::Actor(_) | NodeKind::Ellipse | NodeKind::Rectangle => {
                scene.speak(&n.label.text, n.label.markdown)
            }
            _ => n.id.clone(),
        })
        .collect();
    let mut w = ctx.writer("usecase");
    let layout = &p.layout;
    let padding = p.config.diagram_padding;
    let title_width = p.title.as_ref().map_or(0.0, |t| t.width + 2.0 * padding);
    let band = p.title.as_ref().map_or(0.0, |t| t.height + padding);
    let width = js_max(1.0, js_max(layout.width, title_width).ceil());
    let height = js_max(1.0, (layout.height + band).ceil());
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "usecase",
            role_description: None,
            view_box: [0.0, 0.0, width, height],
            max_width: p.config.use_max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", scene.paint.font.as_str().into()),
                ("font-size", scene.paint.font_size.as_str().into()),
            ],
        },
    );
    if let Some(title) = &p.title {
        w.label(
            title,
            width / 2.0,
            padding + title.height / 2.0,
            &[
                ("class", "usecaseDiagramTitleText".into()),
                ("data-id", "title".into()),
                ("fill", scene.paint.title.as_deref().unwrap_or("").into()),
            ],
        );
    }
    let dx = js_max(0.0, (title_width - layout.width) / 2.0);
    let moved = band > 0.0 || dx > 0.0;
    if moved {
        w.open("g", &[("transform", translate(dx, band).into())]);
    }
    draw_boundaries(&scene, &mut w);
    draw_edges(&scene, &mut w);
    draw_edge_labels(&scene, &mut w);
    draw_nodes(&scene, &mut w);
    if moved {
        w.close();
    }
    w.close();
    w.finish()
}

fn draw_boundaries(scene: &Scene<'_, '_>, w: &mut SvgWriter) {
    let p = scene.p;
    if p.boundaries.is_empty() {
        return;
    }
    let Some(role) = scene.paint.boundary.as_ref() else {
        return;
    };
    w.open("g", &[("class", "clusters".into())]);
    for (order, view) in p.boundaries.iter().enumerate() {
        let ast = &scene.model.boundary_ast[order];
        let Some(bx) = p.layout.groups.get(ast) else {
            continue;
        };
        let b = &scene.model.uc.boundaries[order];
        let ty = if b.package { "package" } else { "rect" };
        let slot = scene.paint.slot_of(order);
        let name = format!(
            "{ty} system boundary {}",
            scene.speak(&b.label.text, b.label.markdown)
        );
        let class = format!(
            "cluster usecase-system-boundary usecase-system-boundary-{ty} default system-boundary system-boundary-{ty}{}",
            cls(&b.style.classes)
        );
        w.open(
            "g",
            &[
                ("class", class.into()),
                ("data-id", b.id.as_str().into()),
                ("data-ast", ast.as_str().into()),
                ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
                ("role", "img".into()),
                ("aria-label", name.into()),
            ],
        );
        let style = scene.style(view.style);
        let mut shape: Attrs<'_> = vec![
            (
                "fill",
                slot.as_ref()
                    .and_then(|s| s.fill.as_deref())
                    .unwrap_or(&role.fill)
                    .into(),
            ),
            (
                "stroke",
                slot.as_ref()
                    .map_or(role.stroke.as_str(), |s| s.stroke.as_str())
                    .into(),
            ),
            ("stroke-width", BOUNDARY_STROKE.into()),
        ];
        for (n, v) in &style.shape {
            set_attr(&mut shape, n, Attr::Str(v));
        }
        let x = bx.x - bx.width / 2.0;
        let y = bx.y - bx.height / 2.0;
        let top = view.tab.map_or(0.0, |t| t.height);
        let mut body: Attrs<'_> = vec![
            ("class", "boundary-body label-container".into()),
            ("data-id", b.id.as_str().into()),
            ("x", x.into()),
            ("y", (y + top).into()),
            ("width", bx.width.into()),
            ("height", (bx.height - top).into()),
        ];
        body.extend(shape.iter().cloned());
        w.outline(OutlineRole::Group, OutlineTag::Rect, &body);
        let tab_width = view.tab.map(|t| bx.width.min(t.width));
        if let (Some(t), Some(tw)) = (view.tab, tab_width) {
            let mut tab: Attrs<'_> = vec![
                (
                    "class",
                    "boundary-tab system-boundary-package-tab label-container".into(),
                ),
                ("data-id", b.id.as_str().into()),
                ("x", x.into()),
                ("y", y.into()),
                ("width", tw.into()),
                ("height", t.height.into()),
            ];
            tab.extend(shape.iter().cloned());
            w.outline(OutlineRole::Group, OutlineTag::Rect, &tab);
        }
        let (ax, ay) = match (view.tab, tab_width) {
            (Some(t), Some(tw)) => (x + tw / 2.0, y + t.height / 2.0),
            _ => (bx.title.x, bx.title.y),
        };
        w.open(
            "g",
            &[("class", "cluster-label system-boundary-title".into())],
        );
        let mut attrs: Attrs<'_> = vec![
            ("data-id", b.id.as_str().into()),
            ("fill", role.text.as_str().into()),
        ];
        attrs.extend(scene.font_of(&view.font));
        for (n, v) in &style.text {
            set_attr(&mut attrs, n, Attr::Str(v));
        }
        w.label(&view.label, ax, ay, &attrs);
        w.close();
        w.close();
    }
    w.close();
}

/// `markerTrim`.
fn marker_trim(t: MarkerType) -> f64 {
    match t {
        MarkerType::Point => POINT_LENGTH - 1.0,
        MarkerType::Circle => CIRCLE_GAP + CIRCLE_SIZE / 2.0,
        MarkerType::Cross => CROSS_GAP + CROSS_SIZE / 2.0,
        MarkerType::Extension => EXTENSION_LENGTH,
        MarkerType::None => 0.0,
    }
}

/// `marker`: the marker of a line meeting the outline at (`x`, `y`) along (`dx`, `dy`).
#[allow(clippy::too_many_arguments)]
fn marker(
    w: &mut SvgWriter,
    t: MarkerType,
    (x, y, dx, dy): (f64, f64, f64, f64),
    line: &str,
    hollow: Option<&str>,
    opacity: Option<&str>,
) {
    if t == MarkerType::None {
        return;
    }
    let (ax, ay) = (-dy, dx);
    let at = |back: f64, across: f64| (x - dx * back + ax * across, y - dy * back + ay * across);
    let class = format!("marker {}", t.name());
    let base: Attrs<'_> = vec![("class", class.into()), ("opacity", opacity.into())];
    match t {
        MarkerType::Point | MarkerType::Extension => {
            let point = t == MarkerType::Point;
            let len = if point {
                POINT_LENGTH
            } else {
                EXTENSION_LENGTH
            };
            let half = if point { POINT_WIDTH } else { EXTENSION_WIDTH } / 2.0;
            let (x0, y0) = at(0.0, 0.0);
            let (x1, y1) = at(len, half);
            let (x2, y2) = at(len, -half);
            let d = PathBuilder::new()
                .move_to(x0, y0)
                .line_to(x1, y1)
                .line_to(x2, y2)
                .close()
                .done();
            let mut a = base;
            a.push(("d", d.into()));
            if point {
                a.push(("fill", line.into()));
                a.push(("stroke", "none".into()));
            } else {
                a.push(("fill", hollow.unwrap_or(line).into()));
                a.push(("stroke", line.into()));
                a.push(("stroke-width", EXTENSION_STROKE.into()));
                a.push(("stroke-linejoin", "miter".into()));
            }
            w.leaf("path", &a);
        }
        MarkerType::Circle => {
            let r = CIRCLE_SIZE / 2.0;
            let (cx, cy) = at(CIRCLE_GAP + r, 0.0);
            let d = PathBuilder::new()
                .move_to(cx - r, cy)
                .arc_to(r, r, 0.0, false, true, cx + r, cy)
                .arc_to(r, r, 0.0, false, true, cx - r, cy)
                .close()
                .done();
            let mut a = base;
            a.push(("d", d.into()));
            a.push(("fill", line.into()));
            a.push(("stroke", "none".into()));
            w.leaf("path", &a);
        }
        _ => {
            let half = CROSS_SIZE / 2.0;
            let back = CROSS_GAP + half;
            let (x0, y0) = at(back - half, half);
            let (x1, y1) = at(back + half, -half);
            let (x2, y2) = at(back - half, -half);
            let (x3, y3) = at(back + half, half);
            let d = PathBuilder::new()
                .move_to(x0, y0)
                .line_to(x1, y1)
                .move_to(x2, y2)
                .line_to(x3, y3)
                .done();
            let mut a = base;
            a.push(("d", d.into()));
            a.push(("fill", "none".into()));
            a.push(("stroke", line.into()));
            a.push(("stroke-width", CROSS_STROKE.into()));
            w.leaf("path", &a);
        }
    }
}

/// `lineColour`: include's and extend's own colours.
fn line_colour(paint: &EdgePaint, kind: Option<RelationshipKind>) -> Option<&str> {
    match kind {
        Some(RelationshipKind::Include) => Some(&paint.include),
        Some(RelationshipKind::Extend) => Some(&paint.extend),
        _ => None,
    }
}

fn draw_edges(scene: &Scene<'_, '_>, w: &mut SvgWriter) {
    let p = scene.p;
    let Some(paint) = scene.paint.edges.as_ref() else {
        return;
    };
    let uc = &scene.model.uc;
    w.open(
        "g",
        &[
            ("class", "edgePaths".into()),
            ("fill", "none".into()),
            ("stroke", paint.line.as_str().into()),
            ("stroke-width", paint.width.as_str().into()),
        ],
    );
    for e in &p.edges {
        let rel = e.relation.map(|r| &uc.relationships[r]);
        let animation = rel.and_then(|r| r.animation);
        let class = match rel {
            None => "relationship relationship-note".to_string(),
            Some(r) => {
                let kind = match r.kind {
                    RelationshipKind::Association => "association",
                    RelationshipKind::Include => "include",
                    RelationshipKind::Extend => "extend",
                    RelationshipKind::Generalization => "generalization",
                };
                let anim = match animation {
                    Some(Animation::Slow) => " edge-animation-slow",
                    Some(Animation::Fast) => " edge-animation-fast",
                    None => "",
                };
                format!(
                    "relationship relationship-{kind}{}{anim}",
                    cls(&r.style.classes)
                )
            }
        };
        let data_id = match (rel, e.note) {
            (Some(r), _) => r.id.clone(),
            (None, Some(n)) => format!("{}-edge", uc.nodes[n].id),
            _ => String::new(),
        };
        w.open(
            "g",
            &[
                ("class", class.into()),
                ("data-id", data_id.into()),
                (
                    "data-ast",
                    e.relation.map(|r| scene.model.rel_ast[r].as_str()).into(),
                ),
            ],
        );
        let style = scene.style(e.style);
        if let Some(route) = p.layout.edges.get(&e.id).filter(|r| r.points.len() > 1) {
            let kind = route.curve.unwrap_or(if e.source == e.target {
                EdgeCurve::Rounded
            } else {
                p.curve
            });
            let path = route_path(
                &route.points,
                kind,
                marker_trim(e.start),
                marker_trim(e.end),
                route.radius,
            );
            let animated = animation.is_some();
            if animated {
                w.leaf(
                    "animate",
                    &[
                        ("attributeName", "stroke-dashoffset".into()),
                        ("from", 900.0.into()),
                        ("to", 0.0.into()),
                        (
                            "dur",
                            if animation == Some(Animation::Slow) {
                                50.0
                            } else {
                                20.0
                            }
                            .into(),
                        ),
                        ("repeatCount", "indefinite".into()),
                    ],
                );
            }
            let colour = line_colour(paint, rel.map(|r| r.kind));
            let mut a: Attrs<'_> = vec![
                ("d", path.d.as_str().into()),
                (
                    "stroke-dasharray",
                    if e.dotted { Attr::Str("3") } else { Attr::None },
                ),
            ];
            match rel {
                None => a.push(("aria-hidden", "true".into())),
                Some(r) => {
                    let s = scene.node_index(&r.source);
                    let t = scene.node_index(&r.target);
                    let source = s.map_or(r.source.as_str(), |i| scene.spoken[i].as_str());
                    let target = t.map_or(r.target.as_str(), |i| scene.spoken[i].as_str());
                    let relation = match (r.kind, &r.label, &e.label) {
                        (RelationshipKind::Association, Some(l), Some(_)) if !l.text.is_empty() => {
                            format!("association {}", scene.speak(&l.text, l.markdown))
                        }
                        (RelationshipKind::Association, ..) => "association".to_string(),
                        (RelationshipKind::Include, ..) => "include".to_string(),
                        (RelationshipKind::Extend, ..) => "extend".to_string(),
                        (RelationshipKind::Generalization, ..) => "generalization".to_string(),
                    };
                    a.push(("stroke", colour.into()));
                    a.push((
                        "stroke-linecap",
                        if animated {
                            Attr::Str("round")
                        } else {
                            Attr::None
                        },
                    ));
                    a.push(("role", "img".into()));
                    a.push((
                        "aria-label",
                        format!("{relation} from {source} to {target}").into(),
                    ));
                }
            }
            for (n, v) in &style.shape {
                set_attr(&mut a, n, Attr::Str(v));
            }
            if animated {
                set_attr(&mut a, "stroke-dasharray", Attr::Str("9,5"));
                set_attr(&mut a, "stroke-dashoffset", Attr::None);
            }
            set_attr(&mut a, "fill", Attr::Str("none"));
            w.outline(OutlineRole::Edge, OutlineTag::Path, &a);
            let ink = style.shape_get("stroke").or(colour).unwrap_or(&paint.line);
            let opacity = style.shape_get("opacity");
            let hollow = paint.hollow.as_deref();
            marker(
                w,
                e.start,
                (path.sx, path.sy, path.sdx, path.sdy),
                ink,
                hollow,
                opacity,
            );
            marker(
                w,
                e.end,
                (path.ex, path.ey, path.edx, path.edy),
                ink,
                hollow,
                opacity,
            );
        }
        w.close();
    }
    w.close();
}

impl Scene<'_, '_> {
    /// The model index of an actor, use case or table, by id.
    fn node_index(&self, id: &str) -> Option<usize> {
        self.p.index_of.get(id).copied()
    }
}

fn draw_edge_labels(scene: &Scene<'_, '_>, w: &mut SvgWriter) {
    let Some((bg, text)) = scene.paint.edge_label.as_ref() else {
        return;
    };
    let Some(paint) = scene.paint.edges.as_ref() else {
        return;
    };
    let uc = &scene.model.uc;
    w.open("g", &[("class", "edgeLabels".into())]);
    for e in &scene.p.edges {
        let Some(ri) = e.relation else { continue };
        let Some(at) = scene.p.layout.edges.get(&e.id).and_then(|r| r.label) else {
            continue;
        };
        let Some(label) = e.label.as_ref().filter(|l| l.width != 0.0) else {
            continue;
        };
        let r = &uc.relationships[ri];
        let style = scene.style(e.style);
        let ink = style
            .shape_get("stroke")
            .or(line_colour(paint, Some(r.kind)))
            .unwrap_or(&paint.line);
        let mut attrs: Attrs<'_> = vec![
            ("class", "relationship-label".into()),
            ("data-id", r.id.as_str().into()),
            ("fill", text.as_str().into()),
        ];
        attrs.extend(scene.font_of(&e.font));
        for (n, v) in &style.text {
            set_attr(&mut attrs, n, Attr::Str(v));
        }
        edge_label(
            w,
            label,
            at.x,
            at.y,
            &r.id,
            &EdgeLabelPaint {
                fill: bg.as_str().into(),
                stroke: ink.into(),
                text: &attrs,
                patch_x: PX_BUILDER.label_patch.0,
                patch_y: PX_BUILDER.label_patch.1,
            },
        );
    }
    w.close();
}

/// A label's text attributes: class, `data-id`, ink, font, the style's text.
fn text_attrs<'a>(
    scene: &Scene<'_, '_>,
    view: &NodeView,
    style: &'a CheckedStyle,
    class: &'a str,
    id: &'a str,
    ink: &'a str,
) -> Attrs<'a> {
    let mut a: Attrs<'a> = vec![
        ("class", class.into()),
        ("data-id", id.into()),
        ("fill", ink.into()),
    ];
    a.extend(scene.font_of(&view.font));
    for (n, v) in &style.text {
        set_attr(&mut a, n, Attr::Str(v));
    }
    a
}

/// `shapeOf`: the slot's colours under `rotate`, else the role's; the style wins.
fn shape_of<'a>(
    scene: &Scene<'_, '_>,
    role: &'a Fill,
    slot: Option<&'a Tint>,
    style: &'a CheckedStyle,
) -> Attrs<'a> {
    let tint = if scene.paint.rotate { slot } else { None };
    let mut a: Attrs<'a> = vec![
        (
            "fill",
            tint.and_then(|t| t.fill.as_deref())
                .unwrap_or(&role.fill)
                .into(),
        ),
        (
            "stroke",
            tint.map_or(role.stroke.as_str(), |t| t.stroke.as_str())
                .into(),
        ),
        ("stroke-width", SHAPE_STROKE.into()),
    ];
    for (n, v) in &style.shape {
        set_attr(&mut a, n, Attr::Str(v));
    }
    a
}

/// Opens a node's group, centred on its box.
fn open_node(
    w: &mut SvgWriter,
    scene: &Scene<'_, '_>,
    layout_id: &str,
    classes: String,
    id: &str,
    name: String,
    slot: Option<&Tint>,
) -> Option<(f64, f64)> {
    let b = scene.p.layout.nodes.get(layout_id)?;
    w.open(
        "g",
        &[
            ("class", classes.into()),
            ("data-id", id.into()),
            ("data-ast", layout_id.into()),
            ("data-color-id", slot.map(|s| s.id.as_str()).into()),
            ("role", "img".into()),
            ("aria-label", name.into()),
            ("transform", translate(b.x, b.y).into()),
        ],
    );
    Some((b.width, b.height))
}

fn with_shape<'a>(mut head: Attrs<'a>, shape: &[(&'a str, Attr<'a>)]) -> Attrs<'a> {
    for (n, v) in shape {
        set_attr(&mut head, n, v.clone());
    }
    head
}

fn draw_nodes(scene: &Scene<'_, '_>, w: &mut SvgWriter) {
    let p = scene.p;
    if p.nodes.is_empty() {
        return;
    }
    let uc = &scene.model.uc;
    w.open("g", &[("class", "nodes".into())]);
    let mut counted = 0;
    for (layout_id, view) in &p.nodes {
        let n = &uc.nodes[view.node];
        let style = scene.style(view.style);
        match &view.kind {
            ViewKind::Actor {
                label,
                stereotype,
                glyph_top,
                stereotype_top,
                label_top,
            } => {
                let slot = scene.paint.slot_of(counted);
                counted += 1;
                let NodeKind::Actor(kind) = &n.kind else {
                    continue;
                };
                let ty = actor_type(kind);
                let classes = format!(
                    "node default usecase-actor usecase-actor-{ty}{}{}",
                    if n.business { " usecase-business" } else { "" },
                    cls(&n.style.classes)
                );
                let name = format!(
                    "{}{}actor {}{}",
                    if n.business { "business " } else { "" },
                    if ty == "normal" {
                        String::new()
                    } else {
                        format!("{ty} ")
                    },
                    scene.spoken[view.node],
                    n.stereotype
                        .as_ref()
                        .map_or(String::new(), |s| format!(", stereotype {s}"))
                );
                let Some((_, h)) =
                    open_node(w, scene, layout_id, classes, &n.id, name, slot.as_ref())
                else {
                    continue;
                };
                let Some(role) = scene.paint.actor.as_ref() else {
                    continue;
                };
                let shape = shape_of(scene, role, slot.as_ref(), style);
                let top = -h / 2.0;
                w.open(
                    "g",
                    &[
                        (
                            "class",
                            format!("usecase-actor-glyph {}", glyph_class(kind)).into(),
                        ),
                        ("data-id", n.id.as_str().into()),
                        (
                            "transform",
                            translate(0.0, top + glyph_top + GLYPH_HEIGHT / 2.0).into(),
                        ),
                    ],
                );
                match kind {
                    ActorKind::Normal => {
                        let d = glyph_path(STICK_FIGURE);
                        let a = with_shape(
                            vec![("class", "usecase-actor-stick".into()), ("d", d.into())],
                            &shape,
                        );
                        w.outline(OutlineRole::Node, OutlineTag::Path, &a);
                    }
                    ActorKind::Hollow => {
                        let mut a = with_shape(
                            vec![
                                ("class", "usecase-actor-hollow-head".into()),
                                ("cx", 0.0.into()),
                                ("cy", HOLLOW_HEAD_CY.into()),
                                ("r", HOLLOW_HEAD_R.into()),
                            ],
                            &shape,
                        );
                        set_attr(&mut a, "fill", "none".into());
                        w.outline(OutlineRole::Node, OutlineTag::Circle, &a);
                        let mut a = with_shape(
                            vec![
                                ("class", "usecase-actor-hollow-body".into()),
                                ("d", glyph_path(HOLLOW_BODY).into()),
                            ],
                            &shape,
                        );
                        set_attr(&mut a, "fill", "none".into());
                        w.outline(OutlineRole::Node, OutlineTag::Path, &a);
                    }
                    ActorKind::Awesome => {
                        let a = with_shape(
                            vec![
                                ("class", "usecase-actor-awesome-silhouette".into()),
                                ("d", glyph_path(AWESOME_SILHOUETTE).into()),
                            ],
                            &shape,
                        );
                        w.outline(OutlineRole::Node, OutlineTag::Path, &a);
                    }
                    ActorKind::Icon(_) => {
                        let half = ICON_FRAME / 2.0;
                        let a = with_shape(
                            vec![
                                ("class", "usecase-actor-icon-frame".into()),
                                ("x", (-half).into()),
                                ("y", (ICON_CENTRE_Y - half).into()),
                                ("width", ICON_FRAME.into()),
                                ("height", ICON_FRAME.into()),
                                ("rx", ICON_RADIUS.into()),
                                ("ry", ICON_RADIUS.into()),
                            ],
                            &shape,
                        );
                        w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
                    }
                }
                if n.business {
                    let [x1, y1, x2, y2] = business_mark(kind);
                    let stroke = shape
                        .iter()
                        .find(|(k, _)| *k == "stroke")
                        .map_or(Attr::None, |(_, v)| v.clone());
                    let sw = shape
                        .iter()
                        .find(|(k, _)| *k == "stroke-width")
                        .map_or(Attr::None, |(_, v)| v.clone());
                    w.leaf(
                        "path",
                        &[
                            (
                                "class",
                                "usecase-business-marker usecase-actor-business-marker".into(),
                            ),
                            (
                                "d",
                                PathBuilder::new()
                                    .move_to(x1, y1)
                                    .line_to(x2, y2)
                                    .done()
                                    .into(),
                            ),
                            ("fill", "none".into()),
                            ("stroke", stroke),
                            ("stroke-width", sw),
                        ],
                    );
                }
                w.close();
                if let Some(st) = stereotype {
                    let a = text_attrs(scene, view, style, "usecase-stereotype", &n.id, &role.text);
                    w.label(st, 0.0, top + stereotype_top + st.height / 2.0, &a);
                }
                let a = text_attrs(
                    scene,
                    view,
                    style,
                    "actor-label usecase-actor-label",
                    &n.id,
                    &role.text,
                );
                w.label(label, 0.0, top + label_top + label.height / 2.0, &a);
                w.close();
            }
            ViewKind::UseCase {
                ellipse,
                label,
                stereotype,
                stereotype_gap,
                block,
            } => {
                let slot = scene.paint.slot_of(counted);
                counted += 1;
                let business = *ellipse && n.business;
                let classes = format!(
                    "node default usecase-element usecase-{}{}{}",
                    if *ellipse { "ellipse" } else { "rect" },
                    if n.business { " usecase-business" } else { "" },
                    cls(&n.style.classes)
                );
                let name = format!(
                    "{}use case {}{}",
                    if n.business { "business " } else { "" },
                    scene.spoken[view.node],
                    n.stereotype
                        .as_ref()
                        .map_or(String::new(), |s| format!(", stereotype {s}"))
                );
                let Some((bw, bh)) =
                    open_node(w, scene, layout_id, classes, &n.id, name, slot.as_ref())
                else {
                    continue;
                };
                let Some(role) = scene.paint.usecase.as_ref() else {
                    continue;
                };
                let shape = shape_of(scene, role, slot.as_ref(), style);
                let (rx, ry) = (bw / 2.0, bh / 2.0);
                if *ellipse {
                    let a = with_shape(
                        vec![
                            (
                                "class",
                                if business {
                                    "basic label-container usecase-business-ellipse"
                                } else {
                                    "basic label-container"
                                }
                                .into(),
                            ),
                            ("cx", 0.0.into()),
                            ("cy", 0.0.into()),
                            ("rx", rx.into()),
                            ("ry", ry.into()),
                        ],
                        &shape,
                    );
                    w.outline(OutlineRole::Node, OutlineTag::Ellipse, &a);
                } else {
                    let a = with_shape(
                        vec![
                            ("class", "basic label-container".into()),
                            ("x", (-rx).into()),
                            ("y", (-ry).into()),
                            ("width", bw.into()),
                            ("height", bh.into()),
                        ],
                        &shape,
                    );
                    w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
                }
                if business {
                    let sx = block.width / 2.0 + BUSINESS_INSET;
                    let ex = rx - BUSINESS_INSET;
                    let on_oval = |x: f64| ry * js_max(0.0, 1.0 - (x / rx).powi(2)).sqrt();
                    let get = |k: &str| {
                        shape
                            .iter()
                            .find(|(n, _)| *n == k)
                            .map_or(Attr::None, |(_, v)| v.clone())
                    };
                    w.leaf(
                        "path",
                        &[
                            ("class", "usecase-business-marker".into()),
                            (
                                "d",
                                PathBuilder::new()
                                    .move_to(sx, on_oval(sx))
                                    .line_to(ex, -on_oval(ex))
                                    .done()
                                    .into(),
                            ),
                            ("fill", "none".into()),
                            ("stroke", get("stroke")),
                            (
                                "stroke-width",
                                style
                                    .shape_get("stroke-width")
                                    .map_or(Attr::Num(BUSINESS_STROKE), Attr::Str),
                            ),
                            ("opacity", get("opacity")),
                        ],
                    );
                }
                let top = -block.height / 2.0;
                if let Some(st) = stereotype {
                    let a = text_attrs(scene, view, style, "usecase-stereotype", &n.id, &role.text);
                    w.label(st, 0.0, top + st.height / 2.0, &a);
                }
                let label_top = top
                    + stereotype
                        .as_ref()
                        .map_or(0.0, |s| s.height + stereotype_gap);
                let a = text_attrs(scene, view, style, "usecase-label", &n.id, &role.text);
                w.label(label, 0.0, label_top + label.height / 2.0, &a);
                w.close();
            }
            ViewKind::Note { label, target } => {
                let NodeKind::Note { .. } = &n.kind else {
                    continue;
                };
                let name = format!(
                    "Note for {}: {}",
                    scene.spoken[*target],
                    scene.speak(&n.label.text, n.label.markdown)
                );
                let Some((bw, bh)) = open_node(
                    w,
                    scene,
                    layout_id,
                    "node default usecase-note".to_string(),
                    &n.id,
                    name,
                    None,
                ) else {
                    continue;
                };
                let Some(note) = scene.paint.note.as_ref() else {
                    continue;
                };
                let mut a: Attrs<'_> = vec![
                    ("class", "basic label-container outer-path".into()),
                    ("x", (-bw / 2.0).into()),
                    ("y", (-bh / 2.0).into()),
                    ("width", bw.into()),
                    ("height", bh.into()),
                    ("fill", note.fill.as_str().into()),
                    ("stroke", note.stroke.as_str().into()),
                    ("stroke-width", NOTE_STROKE.into()),
                ];
                for (k, v) in &style.shape {
                    set_attr(&mut a, k, Attr::Str(v));
                }
                w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
                let a = text_attrs(scene, view, style, "noteLabel", &n.id, &note.text);
                w.label(label, 0.0, 0.0, &a);
                w.close();
            }
            ViewKind::Json {
                title,
                title_height,
                key_width,
                value_width,
                rows,
            } => {
                let NodeKind::Json { rows: model_rows } = &n.kind else {
                    continue;
                };
                let listed: Vec<String> = model_rows
                    .iter()
                    .map(|r| format!("{}: {}", r.accessible_key, r.value))
                    .collect();
                let name = if listed.is_empty() {
                    n.id.clone()
                } else {
                    format!("{}: {}", n.id, listed.join("; "))
                };
                let classes = format!("node default usecase-json-table{}", cls(&n.style.classes));
                let Some((bw, bh)) = open_node(w, scene, layout_id, classes, &n.id, name, None)
                else {
                    continue;
                };
                let Some(json) = scene.paint.json.as_ref() else {
                    continue;
                };
                let mut shape: Attrs<'_> = vec![
                    ("fill", json.fill.as_str().into()),
                    ("stroke", json.stroke.as_str().into()),
                    ("stroke-width", JSON_STROKE.into()),
                ];
                for (k, v) in &style.shape {
                    set_attr(&mut shape, k, Attr::Str(v));
                }
                let border = 1.0;
                let left = -bw / 2.0;
                let top = -bh / 2.0;
                let a = with_shape(
                    vec![
                        ("class", "label-container usecase-json-border".into()),
                        ("x", left.into()),
                        ("y", top.into()),
                        ("width", bw.into()),
                        ("height", bh.into()),
                    ],
                    &shape,
                );
                w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
                let inner = bw - 2.0 * border;
                let x0 = left + border;
                w.open("g", &[("class", "usecase-json-table-grid".into())]);
                cell(
                    w,
                    "usecase-json-cell usecase-json-title-cell",
                    (x0, top + border, inner, *title_height),
                    &shape,
                );
                let a = text_attrs(scene, view, style, "usecase-json-title", &n.id, &json.text);
                w.label(title, 0.0, top + border + title_height / 2.0, &a);
                for row in rows {
                    let y = top + row.top;
                    let cy = y + row.height / 2.0;
                    w.open("g", &[("class", "usecase-json-row".into())]);
                    cell(
                        w,
                        "usecase-json-cell usecase-json-key-cell",
                        (x0, y, *key_width, row.height),
                        &shape,
                    );
                    cell(
                        w,
                        "usecase-json-cell usecase-json-value-cell",
                        (x0 + key_width, y, *value_width, row.height),
                        &shape,
                    );
                    let a = text_attrs(scene, view, style, "usecase-json-key", &n.id, &json.text);
                    w.label(&row.key, x0 + key_width / 2.0, cy, &a);
                    let a = text_attrs(scene, view, style, "usecase-json-value", &n.id, &json.text);
                    w.label(&row.value, x0 + key_width + value_width / 2.0, cy, &a);
                    w.close();
                }
                w.close();
                w.close();
            }
        }
    }
    w.close();
}

/// A JSON cell.
fn cell(
    w: &mut SvgWriter,
    class: &str,
    (x, y, width, height): (f64, f64, f64, f64),
    shape: &[(&str, Attr<'_>)],
) {
    let a = with_shape(
        vec![
            ("class", class.into()),
            ("x", x.into()),
            ("y", y.into()),
            ("width", width.into()),
            ("height", height.into()),
        ],
        shape,
    );
    w.outline(OutlineRole::Part, OutlineTag::Rect, &a);
}
