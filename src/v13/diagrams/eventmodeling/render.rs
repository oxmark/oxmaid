//! The event modeling render: `src/render/{render,paint,curve}.ts`. One `g.em-swimlane` per
//! lane, one `g.em-box` per frame, then each relation's `path.em-relation` and its `polygon`
//! head, every paint an attribute (v12 had no style sheet).

use super::layout::{head_at, layout, pt, Pt, RelationLayout, Route, FONT_WEIGHT};
use super::{EventModel, Kind};
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::{EdgeCurve, RoutePoint};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::path::PathBuilder;
use crate::v13::core::svg::writer::{Attr, OutlineRole, OutlineTag, SvgWriter};
use crate::v13::shared::config::readers::{use_max_width, UseMaxWidthPolicy};
use crate::v13::shared::layout::PlacedLabel;
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::route::{resolve_curve, route_path, DEFAULT_CURVE};

/// `Paints`.
struct Paints {
    /// By kind: fill and stroke.
    kind: [(String, String); 5],
    lane_fill: String,
    lane_stroke: String,
    relation: String,
    arrowhead: String,
    text: String,
    lane_text: String,
    box_stroke_width: Option<f64>,
    relation_stroke_width: f64,
}

fn kind_slot(kind: Kind) -> usize {
    match kind {
        Kind::Ui => 0,
        Kind::Pcr => 1,
        Kind::Rmo => 2,
        Kind::Cmd => 3,
        Kind::Evt => 4,
    }
}

/// `paints`, in the order the TypeScript reads them.
fn paints(ctx: &RenderContext<'_>) -> Paints {
    let theme = &ctx.theme;
    let box_stroke = theme.number("emBoxStrokeWidth");
    let pair = |f: &str, s: &str| (theme.color(f), theme.color(s));
    let kind = [
        pair("emUiFill", "emUiStroke"),
        pair("emProcessorFill", "emProcessorStroke"),
        pair("emReadModelFill", "emReadModelStroke"),
        pair("emCommandFill", "emCommandStroke"),
        pair("emEventFill", "emEventStroke"),
    ];
    let lane_fill = theme.color("emSwimlaneBackgroundOdd");
    let lane_stroke = theme.color("emSwimlaneBackgroundStroke");
    let relation = theme.color("emRelationStroke");
    let arrowhead = theme.color("emArrowhead");
    let text = theme.color("emTextColor");
    let lane_text = if theme.value("emSwimlaneLabelColor") == theme.value("emTextColor") {
        text.clone()
    } else {
        theme.color("emSwimlaneLabelColor")
    };
    Paints {
        kind,
        lane_fill,
        lane_stroke,
        relation,
        arrowhead,
        text,
        lane_text,
        box_stroke_width: (box_stroke != 1.0).then_some(box_stroke),
        relation_stroke_width: theme.number("emRelationStrokeWidth"),
    }
}

/// `relationCurve`: the curve set by `eventmodeling.curve` or `curve`; `None` for neither.
fn relation_curve(ctx: &RenderContext<'_>) -> Option<EdgeCurve> {
    let own = ctx.config.at("eventmodeling.curve");
    let global = ctx.config.at("curve");
    if own.is_none() && global.is_none() {
        return None;
    }
    Some(resolve_curve(
        &[ctx.config.str("eventmodeling.curve")],
        ctx.config.str("curve"),
        DEFAULT_CURVE,
    ))
}

/// A placed label, centred on its box.
fn label(w: &mut SvgWriter, p: &PlacedLabel, attrs: &[(&str, Attr<'_>)]) {
    w.label(&p.text, p.x + p.width / 2.0, p.y + p.height / 2.0, attrs);
}

/// Renders an event model.
pub(crate) fn render(model: &EventModel, ctx: &RenderContext<'_>) -> String {
    let laid = layout(model, ctx);
    let mut w = ctx.writer("eventmodeling");
    let theme = &ctx.theme;
    let paint = paints(ctx);
    let lane_weight =
        (laid.lane_font.weight != FONT_WEIGHT).then(|| theme.font("emSwimlaneLabelFontWeight"));
    let name_weight = laid
        .name_weight
        .filter(|&w| w != FONT_WEIGHT)
        .map(|_| theme.font("emNameFontWeight"));
    let font = theme.font("fontFamily");
    let b = laid.bounds;
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "eventmodeling",
            role_description: None,
            view_box: bounds_view_box(b.x, b.y, b.width, b.height),
            max_width: use_max_width(
                ctx.config.at("eventmodeling.useMaxWidth"),
                UseMaxWidthPolicy::Boolean,
                true,
            ),
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[("font-family", Attr::Str(&font))],
        },
    );
    let font_size = laid.font.size;
    for lane in &laid.lanes {
        let id = lane.id.as_str();
        w.open(
            "g",
            &[("class", "em-swimlane".into()), ("data-id", id.into())],
        );
        let r = &lane.rect;
        w.outline(
            OutlineRole::Group,
            OutlineTag::Rect,
            &[
                ("data-id", id.into()),
                ("x", r.x.into()),
                ("y", r.y.into()),
                ("rx", laid.lane_radius.into()),
                ("width", r.width.into()),
                ("height", r.height.into()),
                ("fill", Attr::Str(&paint.lane_fill)),
                ("stroke", Attr::Str(&paint.lane_stroke)),
            ],
        );
        let text = &lane.label.text;
        w.label_with(
            text,
            true,
            lane.label_at.x + text.width / 2.0,
            lane.label.y + text.height / 2.0,
            &[
                ("data-id", id.into()),
                ("fill", Attr::Str(&paint.lane_text)),
                ("font-size", laid.lane_font.size.into()),
                ("font-weight", lane_weight.as_deref().into()),
                (
                    "letter-spacing",
                    (laid.lane_spacing != 0.0)
                        .then_some(laid.lane_spacing)
                        .into(),
                ),
            ],
        );
        w.close();
    }
    for bx in &laid.boxes {
        let id = bx.ast.as_str();
        let (fill, stroke) = &paint.kind[kind_slot(bx.kind)];
        w.open(
            "g",
            &[
                ("class", "em-box".into()),
                ("data-id", id.into()),
                ("data-ast", id.into()),
            ],
        );
        let r = &bx.rect;
        w.outline(
            OutlineRole::Node,
            OutlineTag::Rect,
            &[
                ("data-id", id.into()),
                ("x", r.x.into()),
                ("y", r.y.into()),
                ("rx", laid.radius.into()),
                ("width", r.width.into()),
                ("height", r.height.into()),
                ("fill", Attr::Str(fill)),
                ("stroke", Attr::Str(stroke)),
                ("stroke-width", paint.box_stroke_width.into()),
            ],
        );
        label(
            &mut w,
            &bx.name,
            &[
                ("data-id", id.into()),
                ("fill", Attr::Str(&paint.text)),
                ("font-size", font_size.into()),
                ("font-weight", name_weight.as_deref().into()),
            ],
        );
        if let Some(d) = &bx.data {
            label(
                &mut w,
                d,
                &[
                    ("data-id", id.into()),
                    ("fill", Attr::Str(&paint.text)),
                    ("font-size", font_size.into()),
                ],
            );
        }
        w.close();
    }
    let curve = relation_curve(ctx);
    for r in &laid.relations {
        draw_relation(&mut w, r, &paint, curve);
    }
    w.close();
    w.finish()
}

/// `drawRelation`: the line, then its head.
fn draw_relation(w: &mut SvgWriter, r: &RelationLayout, paint: &Paints, curve: Option<EdgeCurve>) {
    let routed = match curve {
        Some(kind) if r.route != Route::SelfLoop => {
            let route: Vec<RoutePoint> = r
                .points
                .iter()
                .enumerate()
                .map(|(i, p)| RoutePoint {
                    x: p.x,
                    y: p.y,
                    h: r.route == Route::Along || (r.route == Route::Under && i == 2),
                })
                .collect();
            Some(route_path(
                &route,
                kind,
                0.0,
                super::layout::m::HEAD_LENGTH,
                None,
            ))
        }
        _ => None,
    };
    let d = match &routed {
        Some(e) => e.d.clone(),
        None => {
            let mut d = PathBuilder::new();
            for (i, p) in r.points.iter().enumerate() {
                if i == 0 {
                    d.move_to(p.x, p.y);
                } else {
                    d.line_to(p.x, p.y);
                }
            }
            d.done()
        }
    };
    w.outline(
        OutlineRole::Edge,
        OutlineTag::Path,
        &[
            ("class", "em-relation".into()),
            ("data-id", r.id.as_str().into()),
            ("data-ast", r.ast.as_deref().into()),
            ("d", Attr::Owned(d)),
            ("fill", "none".into()),
            ("stroke", Attr::Str(&paint.relation)),
            ("stroke-width", paint.relation_stroke_width.into()),
        ],
    );
    let head: [Pt; 3] = match &routed {
        Some(e) => head_at(pt(e.ex, e.ey), e.edx, e.edy),
        None => r.head,
    };
    w.leaf(
        "polygon",
        &[
            ("data-id", r.id.as_str().into()),
            (
                "points",
                Attr::Points(head.iter().flat_map(|p| [p.x, p.y]).collect()),
            ),
            ("fill", Attr::Str(&paint.arrowhead)),
        ],
    );
}
