//! Draws a laid-out requirement diagram: `packages/diagram-requirement/src/render/`
//! `{render,markers}.ts`.

use super::layout::{layout, m, BoxView, MarkerGeometry, RelationView, RequirementLayout};
use super::RequirementModel;
use crate::v13::core::config::value::Value;
use crate::v13::core::config::ConfigExt;
use crate::v13::core::layout::types::Size;
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::spread_style;
use crate::v13::core::svg::writer::{get_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, translate, Attr, Attrs, PathBuilder, SvgWriter};
use crate::v13::diagrams::erreq_kit::{cls, title_at, titled_view_box, Palette};
use crate::v13::shared::config::authored_colours;
use crate::v13::shared::layout::graph::grown_box;
use crate::v13::shared::svg::document::{open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::route::draw_edge_route;

/// The dash of every relation but `contains`.
const DASH: &str = "10,7";

struct BoxPaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    shadow: Option<String>,
    lift: f64,
    authored_fill: bool,
    authored_stroke: bool,
}

struct Paints {
    font: String,
    font_size: String,
    boxes: BoxPaint,
    line: Option<(String, String)>,
    label: Option<(String, String)>,
    title: Option<String>,
    palette: Palette,
}

fn paints(ctx: &RenderContext<'_>, p: &RequirementLayout<'_>) -> Paints {
    let theme = &ctx.theme;
    let authored = authored_colours(ctx.config);
    let relations = !p.relations.is_empty();
    let font = theme.font("fontFamily");
    let font_size = theme.length("fontSize");
    let boxes = BoxPaint {
        fill: theme.color("requirementBackground"),
        stroke: theme.outline("requirementBorderColor"),
        stroke_width: theme.length("requirementBorderSize"),
        text: theme.color("requirementTextColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
        lift: if theme.gradient().is_some() {
            m::DIVIDER_LIFT
        } else {
            0.0
        },
        authored_fill: authored.iter().any(|a| a == "requirementBackground"),
        authored_stroke: authored.iter().any(|a| a == "requirementBorderColor"),
    };
    let line = relations.then(|| {
        (
            theme.color("relationColor"),
            theme.length("relationStrokeWidth"),
        )
    });
    let label = relations.then(|| {
        (
            theme.color("relationLabelBackground"),
            theme.color("relationLabelColor"),
        )
    });
    let title = p.title.as_ref().map(|_| theme.color("textColor"));
    Paints {
        font,
        font_size,
        boxes,
        line,
        label,
        title,
        palette: Palette::new(theme),
    }
}

/// Renders a requirement diagram.
pub(crate) fn render(model: &RequirementModel, ctx: &RenderContext<'_>) -> String {
    let p = layout(model, ctx);
    let mut w = ctx.writer("requirement");
    let paint = paints(ctx, &p);
    let title = p
        .title
        .clone()
        .map(|t| title_at(t, p.model.width, m::TITLE_MARGIN));
    let view_box = titled_view_box(
        p.model.width,
        p.model.height,
        title.as_ref(),
        m::VIEW_BOX_PADDING,
    );
    let max_width = !matches!(
        ctx.config.at("requirement.useMaxWidth"),
        Some(Value::Bool(false))
    );
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "requirement requirementDiagram",
            role_description: None,
            view_box,
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", Attr::Str(&paint.font)),
                ("font-size", Attr::Str(&paint.font_size)),
            ],
        },
    );
    w.open(
        "g",
        &[
            ("class", Attr::Str("edgePaths")),
            ("fill", Attr::Str("none")),
        ],
    );
    for r in &p.relations {
        draw_relation(&mut w, &p, r, &paint);
    }
    w.close();
    w.open("g", &[("class", Attr::Str("edgeLabels"))]);
    for r in &p.relations {
        draw_relation_label(&mut w, &p, r, &paint);
    }
    w.close();
    w.open(
        "g",
        &[
            ("class", Attr::Str("nodes")),
            ("fill", Attr::Str(&paint.boxes.text)),
        ],
    );
    for b in &p.boxes {
        draw_box(&mut w, &p, b, ctx, &paint);
    }
    w.close();
    if let (Some(t), Some(fill)) = (&title, &paint.title) {
        w.label(
            &t.label,
            t.x,
            t.y,
            &[
                ("class", Attr::Str("requirementDiagramTitleText")),
                ("fill", Attr::Str(fill)),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_relation(
    w: &mut SvgWriter,
    p: &RequirementLayout<'_>,
    r: &RelationView<'_>,
    paint: &Paints,
) {
    let Some(route) = p.model.edges.get(&r.relation.ast) else {
        return;
    };
    if route.points.len() < 2 {
        return;
    }
    let Some((stroke, stroke_width)) = &paint.line else {
        return;
    };
    let path = draw_edge_route(route, &r.source, &r.target, p.curve, 0.0, 0.0);
    let class = format!(
        "edge-thickness-normal edge-pattern-{} relationshipLine",
        if r.contains { "solid" } else { "dashed" }
    );
    w.outline(
        OutlineRole::Edge,
        OutlineTag::Path,
        &[
            ("class", Attr::Str(&class)),
            ("data-id", Attr::Str(&r.data_id)),
            ("data-ast", Attr::Str(&r.relation.ast)),
            ("d", Attr::Str(&path.d)),
            ("stroke", Attr::Str(stroke)),
            ("stroke-width", Attr::Str(stroke_width)),
            (
                "stroke-dasharray",
                if r.contains {
                    Attr::None
                } else {
                    Attr::Str(DASH)
                },
            ),
        ],
    );
    let end = if r.contains {
        (path.sx, path.sy, -path.sdx, -path.sdy)
    } else {
        (path.ex, path.ey, -path.edx, -path.edy)
    };
    draw_marker(w, r.contains, end, stroke, p.markers, &r.data_id);
}

/// `drawMarker`.
fn draw_marker(
    w: &mut SvgWriter,
    contains: bool,
    (x, y, ux, uy): (f64, f64, f64, f64),
    stroke: &str,
    g: MarkerGeometry,
    data_id: &str,
) {
    let nx = -uy;
    let ny = ux;
    if contains {
        let (cx, r) = (m::CIRCLE_CX, m::CIRCLE_R);
        let ox = x + ux * cx;
        let oy = y + uy * cx;
        let mut b = PathBuilder::new();
        b.move_to(ox - ux * r, oy - uy * r)
            .line_to(ox + ux * r, oy + uy * r)
            .move_to(ox - nx * r, oy - ny * r)
            .line_to(ox + nx * r, oy + ny * r);
        let plus = b.done();
        w.open(
            "g",
            &[
                ("class", Attr::Str("marker requirement_contains")),
                ("data-id", Attr::Str(data_id)),
            ],
        );
        w.leaf(
            "circle",
            &[
                ("cx", Attr::Num(ox)),
                ("cy", Attr::Num(oy)),
                ("r", Attr::Num(r)),
                ("fill", Attr::Str("none")),
                ("stroke", Attr::Str(stroke)),
                ("stroke-width", Attr::Num(g.stroke)),
            ],
        );
        w.leaf(
            "path",
            &[
                ("d", Attr::Str(&plus)),
                ("fill", Attr::Str("none")),
                ("stroke", Attr::Str(stroke)),
                ("stroke-width", Attr::Num(g.stroke)),
            ],
        );
        w.close();
        return;
    }
    let k = g.arrow_scale;
    let bx = x + ux * m::CHEVRON_LENGTH * k;
    let by = y + uy * m::CHEVRON_LENGTH * k;
    let hx = (nx * m::CHEVRON_WIDTH * k) / 2.0;
    let hy = (ny * m::CHEVRON_WIDTH * k) / 2.0;
    let mut b = PathBuilder::new();
    b.move_to(bx + hx, by + hy)
        .line_to(x, y)
        .move_to(x, y)
        .line_to(bx - hx, by - hy);
    let d = b.done();
    w.leaf(
        "path",
        &[
            ("class", Attr::Str("marker requirement_arrow")),
            ("data-id", Attr::Str(data_id)),
            ("d", Attr::Str(&d)),
            ("fill", Attr::Str("none")),
            ("stroke", Attr::Str(stroke)),
            ("stroke-width", Attr::Num(g.stroke * k)),
        ],
    );
}

fn draw_relation_label(
    w: &mut SvgWriter,
    p: &RequirementLayout<'_>,
    r: &RelationView<'_>,
    paint: &Paints,
) {
    let Some(at) = p.model.edges.get(&r.relation.ast).and_then(|e| e.label) else {
        return;
    };
    if r.label.width == 0.0 {
        return;
    }
    let (Some((fill, text)), Some((stroke, _))) = (&paint.label, &paint.line) else {
        return;
    };
    let text_attrs = [("fill", Attr::Str(text))];
    edge_label(
        w,
        &r.label,
        at.x,
        at.y,
        &r.data_id,
        &EdgeLabelPaint {
            fill: Attr::Str(fill),
            stroke: Attr::Str(stroke),
            text: &text_attrs,
            patch_x: PX_BUILDER.label_patch.0,
            patch_y: PX_BUILDER.label_patch.1,
        },
    );
}

fn draw_box(
    w: &mut SvgWriter,
    p: &RequirementLayout<'_>,
    view: &BoxView<'_>,
    ctx: &RenderContext<'_>,
    paint: &Paints,
) {
    let Some(placed) = p.model.nodes.get(&view.def.ast) else {
        return;
    };
    let slot = paint.palette.slot(view.def.slot);
    let bp = &paint.boxes;
    let class = format!("node{}", cls(&view.def.classes));
    let transform = translate(placed.x, placed.y);
    w.open(
        "g",
        &[
            ("class", Attr::Str(&class)),
            ("data-id", Attr::Str(&view.def.name)),
            ("data-ast", Attr::Str(&view.def.ast)),
            ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
            ("transform", Attr::Str(&transform)),
        ],
    );
    let frame = grown_box(
        Size {
            width: view.width,
            height: view.height,
        },
        Some(Size {
            width: placed.width,
            height: placed.height,
        }),
    );
    let left = -view.width / 2.0;
    let top = -view.height / 2.0;
    let fill = if bp.authored_fill {
        bp.fill.as_str()
    } else {
        slot.as_ref()
            .and_then(|s| s.fill.as_deref())
            .unwrap_or(&bp.fill)
    };
    let stroke = if bp.authored_stroke {
        bp.stroke.as_str()
    } else {
        slot.as_ref()
            .map_or(bp.stroke.as_str(), |s| s.stroke.as_str())
    };
    let mut outline: Attrs<'_> = vec![
        ("fill", Attr::Str(fill)),
        ("stroke", Attr::Str(stroke)),
        ("stroke-width", Attr::Str(&bp.stroke_width)),
    ];
    spread_style(&mut outline, &view.style.shape);
    let mut rect: Attrs<'_> = vec![
        ("class", Attr::Str("basic label-container outer-path")),
        ("x", Attr::Num(left - frame.dx)),
        ("y", Attr::Num(top - frame.dy)),
        ("width", Attr::Num(frame.width)),
        ("height", Attr::Num(frame.height)),
        ("filter", bp.shadow.as_deref().into()),
    ];
    for (n, v) in &outline {
        set_attr(&mut rect, n, v.clone());
    }
    w.outline(OutlineRole::Node, OutlineTag::Rect, &rect);
    let ink = view.style.shape_get("fill").and_then(|f| ctx.theme.ink(f));
    let mut text: Attrs<'_> = vec![("fill", ink.into())];
    spread_style(&mut text, &view.style.text);
    for line in &view.lines {
        let class = format!("label {}", line.part.as_str());
        let mut attrs: Attrs<'_> = vec![("class", Attr::Str(&class))];
        for (n, v) in &text {
            set_attr(&mut attrs, n, v.clone());
        }
        let x = left + line.x + line.label.width / 2.0;
        let y = top + line.y + line.label.height / 2.0;
        if line.start {
            let mut label = line.label.clone();
            label.left = true;
            w.label(&label, x, y, &attrs);
        } else {
            w.label(&line.label, x, y, &attrs);
        }
    }
    if let Some(divider) = view.divider {
        let plain = matches!(get_attr(&outline, "stroke"), Some(Attr::Str(s)) if *s == bp.stroke);
        let lift = if plain { bp.lift } else { 0.0 };
        let y = top + divider;
        let l = left - frame.dx;
        let mut b = PathBuilder::new();
        b.move_to(l, y).line_to(l + frame.width, y - lift);
        let d = b.done();
        let pick = |n: &str| get_attr(&outline, n).cloned().unwrap_or(Attr::None);
        w.open("g", &[("class", Attr::Str("divider"))]);
        w.outline(
            OutlineRole::Divider,
            OutlineTag::Path,
            &[
                ("d", Attr::Str(&d)),
                ("fill", Attr::Str("none")),
                ("stroke", pick("stroke")),
                ("stroke-width", pick("stroke-width")),
                ("stroke-dasharray", pick("stroke-dasharray")),
                ("stroke-opacity", pick("stroke-opacity")),
                ("opacity", pick("opacity")),
            ],
        );
        w.close();
    }
    w.close();
}
