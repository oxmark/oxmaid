//! Draws a laid-out agentflow: `diagram-agentflow/src/render/` (`render.ts`, `paint.ts`,
//! `slots.ts`, `shapes.ts`). Flows as `g.cluster.flow-cluster`, edges as `path.flowchart-link`
//! with inline arrowheads, vertices as `g.node.default.af-kind-<kind>`, a collapsed flow as a
//! `g.node` card, and the front-matter title as `text.agentflowTitleText`.

use std::collections::HashMap;

use super::layout::{corner_radius, lay_out, shared_shape, EdgeView, Prepared, View};
use super::model::{AfShape, AgentflowModel};
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::layout::types::{LayoutModel, Size};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::url::{check_link_target, check_url, SecurityLevel};
use crate::v13::core::svg::writer::{OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, translate, Attr, Attrs, SvgWriter};
use crate::v13::diagrams::flowchart::document::{
    animate_edge, cls, place_title, titled_view_box, PaletteSlots, PaletteTint, ANIMATED_DASH,
};
use crate::v13::shared::layout::graph::grown_box;
use crate::v13::shared::shapes::kit::{lines, wave, RULE, WAVE_CONTROL, WAVE_DEPTH};
use crate::v13::shared::shapes::Pads;
use crate::v13::shared::svg::arrowheads::{
    arrowheads, marker, marker_trim, Arrowheads, LineEnd, MarkerPaint,
};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::node_paint::{node_paint, plain_line, NodePaint};
use crate::v13::shared::svg::route::draw_edge_route;

/// v12's frame stroke width.
const FRAME_WIDTH: f64 = 0.75;
/// `.agentflowTitleText`: 18 px.
const TITLE_SIZE: f64 = 18.0;
const DOTTED: &str = "2";
/// The kinds' slots; flows cycle the ones above.
const KIND_COUNT: usize = 7;

/// `Paints`, read in the TypeScript's order before the root is written.
struct Paints {
    heads: Arrowheads,
    node: NodePaint,
    /// A frame's stroke and title ink.
    frame: Option<(String, String)>,
    /// A card's separator and dots.
    card: Option<(String, String)>,
    /// The border palette's length and its slots.
    palette: Option<(usize, PaletteSlots)>,
    /// An edge label's fill and ink.
    edge_label: Option<(String, String)>,
    title: Option<String>,
}

fn uses_plain(shape: AfShape) -> bool {
    shared_shape(shape).plain
}

fn paints(ctx: &RenderContext<'_>, p: &Prepared<'_>, titled: bool) -> Paints {
    let theme = &ctx.theme;
    let heads = arrowheads(theme);
    let node = node_paint(theme, || p.nodes.iter().any(|v| uses_plain(v.shape)));
    let frame =
        (!p.groups.is_empty()).then(|| (theme.outline("nodeBorder"), theme.color("titleColor")));
    let card = p
        .nodes
        .iter()
        .any(|v| v.shape == AfShape::CollapsedGroup)
        .then(|| {
            (
                theme.color("flowContainerStroke"),
                theme.color("nodeBorder"),
            )
        });
    let size = theme.palette("borderColorArray").len();
    let palette = (size > 0).then(|| (size, PaletteSlots::new(theme)));
    let edge_label = p.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("agentflowEdgeLabelBackground"),
            theme.color("agentflowEdgeLabelColor"),
        )
    });
    let title = titled.then(|| theme.color("textColor"));
    Paints {
        heads,
        node,
        frame,
        card,
        palette,
        edge_label,
        title,
    }
}

/// `flowOrder`: each flow's number in a pre-order walk of the containment forest.
fn flow_order(model: &AgentflowModel) -> HashMap<&str, usize> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for f in &model.flows {
        if let Some(p) = &f.parent {
            children.entry(p.as_str()).or_default().push(&f.id);
        }
    }
    let mut order: HashMap<&str, usize> = HashMap::new();
    for f in &model.flows {
        if f.parent.is_some() {
            continue;
        }
        let mut stack = vec![f.id.as_str()];
        while let Some(id) = stack.pop() {
            if order.contains_key(id) {
                continue;
            }
            let n = order.len();
            order.insert(id, n);
            if let Some(kids) = children.get(id) {
                stack.extend(kids.iter().rev());
            }
        }
    }
    for f in &model.flows {
        if !order.contains_key(f.id.as_str()) {
            let n = order.len();
            order.insert(&f.id, n);
        }
    }
    order
}

struct Scene<'s, 'm> {
    layout: &'s LayoutModel,
    prepared: &'s Prepared<'m>,
    ctx: &'s RenderContext<'s>,
    paint: &'s Paints,
    order: HashMap<&'m str, usize>,
    level: SecurityLevel,
}

impl Scene<'_, '_> {
    /// `flowSlot`: a flow's (or its card's) tint under a palette.
    fn flow_slot(&self, id: &str) -> Option<PaletteTint> {
        let (size, slots) = self.paint.palette.as_ref()?;
        let n = *self.order.get(id)?;
        let k = (KIND_COUNT + n % (size.saturating_sub(KIND_COUNT)).max(1)) % size;
        slots.of(k)
    }

    fn node_tint(&self, view: &View<'_>) -> Option<PaletteTint> {
        if view.shape == AfShape::CollapsedGroup {
            return self.flow_slot(view.id);
        }
        let (_, slots) = self.paint.palette.as_ref()?;
        slots.of(view.vertex?.kind.slot())
    }
}

fn style_attrs<'a>(attrs: &mut Attrs<'a>, decls: &'a [(&'static str, String)]) {
    for (n, v) in decls {
        set_attr(attrs, n, Attr::Str(v));
    }
}

/// `renderAgentflow`: the whole `<svg>` document.
pub(crate) fn render(model: &AgentflowModel, ctx: &RenderContext<'_>) -> String {
    let (prepared, laid) = lay_out(model, ctx);
    let title = place_title(
        model.title.as_deref(),
        laid.width,
        prepared.title_top_margin,
        ctx,
        TITLE_SIZE,
    );
    let mut w = ctx.writer("agentflow");
    let paint = paints(ctx, &prepared, title.is_some());
    let scene = Scene {
        layout: &laid,
        prepared: &prepared,
        ctx,
        paint: &paint,
        order: flow_order(model),
        level: SecurityLevel::resolve(ctx.config.str("securityLevel")),
    };
    let pad = prepared.graph.diagram_padding.unwrap_or(0.0);
    let view_box = titled_view_box(laid.width, laid.height, title.as_ref(), pad)
        .unwrap_or_else(|| bounds_view_box(0.0, 0.0, laid.width, laid.height));
    let max_width = !matches!(
        ctx.config
            .get("agentflow")
            .and_then(|s| s.get("useMaxWidth")),
        Some(Value::Bool(false))
    );
    open_svg_root(
        &mut w,
        ctx,
        &RootOptions {
            name: "agentflow",
            role_description: None,
            view_box,
            max_width,
            title: &model.acc_title,
            desc: &model.acc_descr,
            attrs: &[
                ("font-family", Attr::Str(&paint.node.font)),
                ("font-size", Attr::Str(&paint.node.font_size)),
            ],
        },
    );
    if paint.frame.is_some() {
        draw_frames(&mut w, &scene);
    }
    w.open(
        "g",
        &[
            ("class", Attr::Str("edgePaths")),
            ("fill", Attr::Str("none")),
            ("stroke", Attr::Str(&paint.node.line)),
            ("stroke-width", Attr::Str(&paint.node.stroke_width)),
            ("stroke-linecap", Attr::Str("round")),
        ],
    );
    for e in &prepared.edges {
        draw_edge(&mut w, &scene, e);
    }
    w.close();
    w.open("g", &[("class", Attr::Str("edgeLabels"))]);
    if paint.edge_label.is_some() {
        for e in &prepared.edges {
            draw_edge_label(&mut w, &scene, e);
        }
    }
    w.close();
    let tips: HashMap<&str, &str> = model
        .tooltips
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    w.open(
        "g",
        &[
            ("class", Attr::Str("nodes")),
            ("fill", Attr::Str(&paint.node.text)),
        ],
    );
    for view in &prepared.nodes {
        draw_node(&mut w, &scene, view, tips.get(view.id).copied());
    }
    w.close();
    if let (Some(title), Some(ink)) = (&title, &paint.title) {
        w.label(
            &title.label,
            title.x,
            title.y,
            &[
                ("class", Attr::Str("agentflowTitleText")),
                ("fill", Attr::Str(ink)),
                ("font-size", Attr::Num(TITLE_SIZE)),
            ],
        );
    }
    w.close();
    w.finish()
}

fn draw_frames(w: &mut SvgWriter, scene: &Scene<'_, '_>) {
    let Some((stroke, text)) = &scene.paint.frame else {
        return;
    };
    let title_pad = PX_BUILDER.title_pad;
    w.open("g", &[("class", Attr::Str("clusters"))]);
    for g in &scene.prepared.groups {
        let Some(bx) = scene.layout.groups.get(g.id) else {
            continue;
        };
        let slot = scene.flow_slot(g.id);
        let top = bx.y - bx.height / 2.0;
        w.open(
            "g",
            &[
                (
                    "class",
                    Attr::Owned(format!("cluster flow-cluster{}", cls(g.classes))),
                ),
                ("data-id", Attr::Str(g.id)),
                ("data-ast", Attr::Str(g.ast)),
                ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
            ],
        );
        let mut attrs: Attrs<'_> = vec![
            ("x", Attr::Num(bx.x - bx.width / 2.0)),
            ("y", Attr::Num(top)),
            ("width", Attr::Num(bx.width)),
            ("height", Attr::Num(bx.height)),
            ("rx", Attr::Num(super::layout::FLOW_RADIUS)),
            (
                "fill",
                Attr::Str(
                    slot.as_ref()
                        .and_then(|s| s.fill.as_deref())
                        .unwrap_or("none"),
                ),
            ),
            (
                "stroke",
                Attr::Str(slot.as_ref().map_or(stroke.as_str(), |s| s.stroke.as_str())),
            ),
            ("stroke-width", Attr::Num(FRAME_WIDTH)),
            ("filter", scene.paint.node.shadow.as_deref().into()),
        ];
        style_attrs(&mut attrs, &g.style.shape);
        w.outline(OutlineRole::Group, OutlineTag::Rect, &attrs);
        let label_top = top + scene.prepared.title_margin_top + title_pad / 2.0;
        let fill = g.style.shape_get("fill").filter(|f| !f.is_empty());
        let ink = fill.and_then(|f| scene.ctx.theme.ink(f));
        let mut t: Attrs<'_> = vec![
            ("class", Attr::Str("cluster-label")),
            ("fill", Attr::Str(ink.unwrap_or(text))),
        ];
        style_attrs(&mut t, &g.style.text);
        w.label(&g.label, bx.title.x, label_top + g.label.height / 2.0, &t);
        w.close();
    }
    w.close();
}

fn edge_class(e: &EdgeView<'_>, animated: bool) -> String {
    let edge = e.edge;
    let mut s = String::from("flowchart-link edge-thickness-normal edge-pattern-");
    s.push_str(if edge.stroke == "dotted" {
        "dotted"
    } else {
        "solid"
    });
    if animated {
        s.push_str(" edge-animation-");
        s.push_str(edge.animation.as_deref().unwrap_or("fast"));
    }
    s.push_str(&cls(&edge.classes));
    s
}

fn draw_edge(w: &mut SvgWriter, scene: &Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(route) = scene.layout.edges.get(&e.id) else {
        return;
    };
    if route.points.len() < 2 {
        return;
    }
    let edge = e.edge;
    let heads = &scene.paint.heads;
    let path = draw_edge_route(
        route,
        &e.source,
        &e.target,
        e.curve,
        marker_trim(e.start, heads),
        marker_trim(e.end, heads),
    );
    let animated = edge.animate == Some(true) || edge.animation.is_some();
    if animated {
        w.open("g", &[]);
        animate_edge(w, edge.animate, edge.animation.as_deref());
    }
    let dotted = edge.stroke == "dotted";
    let mut a: Attrs<'_> = vec![
        ("class", Attr::Owned(edge_class(e, animated))),
        ("data-id", Attr::Str(&edge.id)),
        ("data-ast", Attr::Str(&edge.ast)),
        ("d", Attr::Str(&path.d)),
        (
            "stroke-dasharray",
            if dotted {
                Attr::Str(DOTTED)
            } else {
                Attr::None
            },
        ),
        (
            "stroke-linecap",
            if dotted && !animated {
                Attr::Str("butt")
            } else {
                Attr::None
            },
        ),
    ];
    style_attrs(&mut a, &e.style.shape);
    if animated {
        set_attr(&mut a, "stroke-dasharray", Attr::Str(ANIMATED_DASH));
        set_attr(&mut a, "stroke-dashoffset", Attr::None);
    }
    set_attr(&mut a, "fill", Attr::Str("none"));
    w.outline(OutlineRole::Edge, OutlineTag::Path, &a);
    let style = &e.style;
    let head = MarkerPaint {
        fill: Attr::Str(style.shape_get("stroke").unwrap_or(&scene.paint.node.arrow)),
        opacity: style.shape_get("opacity").into(),
        fill_opacity: style.shape_get("stroke-opacity").into(),
    };
    marker(
        w,
        e.start,
        LineEnd {
            x: path.sx,
            y: path.sy,
            dx: path.sdx,
            dy: path.sdy,
        },
        &head,
        heads,
        true,
    );
    marker(
        w,
        e.end,
        LineEnd {
            x: path.ex,
            y: path.ey,
            dx: path.edx,
            dy: path.edy,
        },
        &head,
        heads,
        true,
    );
    if animated {
        w.close();
    }
}

fn draw_edge_label(w: &mut SvgWriter, scene: &Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(at) = scene.layout.edges.get(&e.id).and_then(|r| r.label) else {
        return;
    };
    if e.label.width == 0.0 {
        return;
    }
    let Some((fill, text)) = &scene.paint.edge_label else {
        return;
    };
    let mut own: Attrs<'_> = vec![("fill", Attr::Str(text))];
    style_attrs(&mut own, &e.style.text);
    edge_label(
        w,
        &e.label,
        at.x,
        at.y,
        &e.edge.id,
        &EdgeLabelPaint {
            fill: Attr::Str(fill),
            stroke: Attr::Str(
                e.style
                    .shape_get("stroke")
                    .unwrap_or(&scene.paint.node.line),
            ),
            text: &own,
            patch_x: PX_BUILDER.label_patch.0,
            patch_y: PX_BUILDER.label_patch.1,
        },
    );
}

/// The shape drawers (`shapes.ts`).
fn draw_shape(
    w: &mut SvgWriter,
    shape: AfShape,
    ww: f64,
    hh: f64,
    outline: &[(&str, Attr<'_>)],
    line: &[(&str, Attr<'_>)],
    pads: &Pads,
) {
    match shape {
        AfShape::Rounded => {
            let rx = corner_radius(shape, ww, hh, pads);
            let mut a: Attrs<'_> = vec![
                ("x", Attr::Num(-ww / 2.0)),
                ("y", Attr::Num(-hh / 2.0)),
                ("width", Attr::Num(ww)),
                ("height", Attr::Num(hh)),
                ("rx", if rx > 0.0 { Attr::Num(rx) } else { Attr::None }),
            ];
            for (n, v) in outline {
                set_attr(&mut a, n, v.clone());
            }
            w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
        }
        AfShape::LinDoc => {
            let x = ww / 2.0;
            let base = hh / 2.0 - WAVE_DEPTH;
            let k = WAVE_CONTROL;
            wave(w, ww, hh, outline);
            let rx = -x + RULE;
            let t = if x > 0.0 {
                (x - RULE).max(0.0) / x
            } else {
                0.0
            };
            lines(
                w,
                &[rx, -hh / 2.0, rx, base + 2.0 * k * t * (1.0 - t)],
                line,
            );
        }
        AfShape::CollapsedGroup => {
            let mut a: Attrs<'_> = vec![
                ("class", Attr::Str("flow-collapsed")),
                ("x", Attr::Num(-ww / 2.0)),
                ("y", Attr::Num(-hh / 2.0)),
                ("width", Attr::Num(ww)),
                ("height", Attr::Num(hh)),
                ("rx", Attr::Num(corner_radius(shape, ww, hh, pads))),
            ];
            for (n, v) in outline {
                set_attr(&mut a, n, v.clone());
            }
            w.outline(OutlineRole::Node, OutlineTag::Rect, &a);
        }
        _ => (shared_shape(shape).draw)(w, ww, hh, outline, line, pads),
    }
}

/// `drawCardTrim`: the card's dashed separator and three dots.
fn draw_card_trim(
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    separator: &str,
    dots: &str,
    shadow: Option<&str>,
) {
    let sy = hh / 2.0 - 8.0 - 20.0;
    w.outline(
        OutlineRole::Divider,
        OutlineTag::Line,
        &[
            ("class", Attr::Str("collapsed-separator")),
            ("x1", Attr::Num(-ww / 2.0 + 8.0)),
            ("y1", Attr::Num(sy)),
            ("x2", Attr::Num(ww / 2.0 - 8.0)),
            ("y2", Attr::Num(sy)),
            ("stroke-width", Attr::Num(0.75)),
            ("stroke-dasharray", Attr::Str("3, 3")),
            ("stroke", Attr::Str(separator)),
        ],
    );
    for i in -1i32..=1 {
        w.outline(
            OutlineRole::Mark,
            OutlineTag::Circle,
            &[
                ("class", Attr::Str("collapsed-indicator")),
                ("cx", Attr::Num(f64::from(i) * 10.0)),
                ("cy", Attr::Num(sy + 10.0)),
                ("r", Attr::Num(2.5)),
                ("opacity", Attr::Num(0.5)),
                ("fill", Attr::Str(dots)),
                ("filter", shadow.into()),
            ],
        );
    }
}

fn draw_node(w: &mut SvgWriter, scene: &Scene<'_, '_>, view: &View<'_>, tip: Option<&str>) {
    let Some(bx) = scene.layout.nodes.get(view.id) else {
        return;
    };
    let paint = scene.paint;
    let v = view.vertex;
    let card = view.shape == AfShape::CollapsedGroup;
    let slot = scene.node_tint(view);
    let class = if card {
        format!("node{}", cls(view.classes))
    } else {
        format!(
            "node default af-kind-{}{}",
            v.map_or("task", |v| v.kind.name()),
            cls(view.classes)
        )
    };
    w.open(
        "g",
        &[
            ("class", Attr::Owned(class)),
            ("data-id", Attr::Str(view.id)),
            ("data-ast", Attr::Str(view.ast)),
            (
                "data-color-id",
                if card {
                    slot.as_ref().map(|s| s.id.as_str()).into()
                } else {
                    Attr::None
                },
            ),
            ("transform", Attr::Owned(translate(bx.x, bx.y))),
        ],
    );
    if let Some(tip) = tip.filter(|t| !t.is_empty()) {
        w.open("title", &[]);
        w.text(tip);
        w.close();
    }
    let href = v
        .and_then(|v| v.link.as_deref())
        .and_then(|l| check_url(l, scene.level, None));
    if let Some(href) = &href {
        w.open(
            "a",
            &[
                ("href", Attr::Str(href)),
                (
                    "target",
                    check_link_target(v.and_then(|v| v.link_target.as_deref())).into(),
                ),
            ],
        );
    }
    let mut outline: Attrs<'_> = vec![
        (
            "fill",
            Attr::Str(
                slot.as_ref()
                    .and_then(|s| s.fill.as_deref())
                    .unwrap_or(&paint.node.fill),
            ),
        ),
        (
            "stroke",
            Attr::Str(
                slot.as_ref()
                    .map_or(paint.node.stroke.as_str(), |s| s.stroke.as_str()),
            ),
        ),
        ("stroke-width", Attr::Str(&paint.node.stroke_width)),
        ("filter", paint.node.shadow.as_deref().into()),
    ];
    style_attrs(&mut outline, &view.style.shape);
    let get = |n: &str| {
        outline
            .iter()
            .find(|(k, _)| *k == n)
            .map_or(Attr::None, |(_, v)| v.clone())
    };
    let line_base: Attrs<'_> = vec![
        ("stroke", get("stroke")),
        ("stroke-width", get("stroke-width")),
    ];
    let line = plain_line(&paint.node, &line_base, uses_plain(view.shape));
    let drawn = grown_box(
        Size {
            width: view.w,
            height: view.h,
        },
        Some(Size {
            width: bx.width,
            height: bx.height,
        }),
    );
    draw_shape(
        w,
        view.shape,
        drawn.width,
        drawn.height,
        &outline,
        &line,
        &scene.prepared.pads,
    );
    if card {
        if let Some((sep, dots)) = &paint.card {
            draw_card_trim(
                w,
                drawn.width,
                drawn.height,
                sep,
                dots,
                paint.node.shadow.as_deref(),
            );
        }
    }
    let fill = view.style.shape_get("fill").filter(|f| !f.is_empty());
    let mut label: Attrs<'_> = vec![("fill", fill.and_then(|f| scene.ctx.theme.ink(f)).into())];
    style_attrs(&mut label, &view.style.text);
    w.label(&view.label, 0.0, view.dy, &label);
    if href.is_some() {
        w.close();
    }
    w.close();
}
