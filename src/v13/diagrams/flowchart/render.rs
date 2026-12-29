//! Draws a laid-out flowchart: `render/render.ts`.
//!
//! Structure follows v12's group classes (`clusters`, `edgePaths`, `edgeLabels`, `nodes`);
//! every vertex, edge and subgraph is one element with `data-id`, `data-ast` and semantic
//! classes. Under the `swimlane` layout the top-level groups are lanes ([`super::lanes`]).
//! Icon glyphs are not ported.

use std::collections::HashMap;

use super::assets::{draw_icon, draw_image, icon_inset};
use super::document::{
    animate_edge, click_cursor, cls, layout, place_title, titled_view_box, PaletteSlots,
    PaletteTint, ANIMATED_DASH,
};
use super::lanes::{self, LanePaint, Lanes};
use super::parser::FlowModel;
use super::prepare::{prepare, section, BlockView, EdgeView, NodeView, Prepared};
use super::shapes::{
    draw_shape, is_solid, is_symbol, shape_filled, shape_inset, shape_outline, shape_size,
    uses_plain,
};
use super::step;
use crate::v13::core::config::{ConfigExt, Value};
use crate::v13::core::embed::folded::{draw_folded, Fold, FoldedPaint};
use crate::v13::core::embed::framed::draw_framed;
use crate::v13::core::layout::types::{LayoutModel, LayoutModelNode, RoutePoint, Size};
use crate::v13::core::layout::units::PX_BUILDER;
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::svg::url::{check_link_target, check_url, SecurityLevel};
use crate::v13::core::svg::writer::{get_attr, OutlineRole, OutlineTag};
use crate::v13::core::svg::{set_attr, translate, Attr, Attrs, SvgWriter};
use crate::v13::shared::shapes::kit::{toward_centre, Frame};
use crate::v13::shared::shapes::Pads;
use crate::v13::shared::svg::arrowheads::{
    arrowheads, marker, marker_trim, Arrowheads, LineEnd, MarkerPaint,
};
use crate::v13::shared::svg::document::{bounds_view_box, open_svg_root_with, RootOptions};
use crate::v13::shared::svg::graph::{edge_label, EdgeLabelPaint};
use crate::v13::shared::svg::node_paint::{node_paint, plain_line, NodePaint};
use crate::v13::shared::svg::route::{draw_route, EdgePath};

const THICK: f64 = 3.5;
const DOTTED: &str = "2";

/// The cluster paint (`Paints.cluster`).
struct ClusterPaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
}

/// `Paints`: every theme variable the body uses, read before the root is written.
pub(crate) struct Paints {
    heads: Arrowheads,
    node: NodePaint,
    symbol: Option<String>,
    cluster: Option<ClusterPaint>,
    collapsed_line: Option<String>,
    /// A lane's border (`laneStroke`): clusterBorder as a colour, only under the swimlane layout.
    lane_stroke: Option<String>,
    /// Folded blocks: the icon's filled nodes and the type's muted grey.
    folded: Option<(String, String)>,
    /// Open blocks: the panel's fill (`embedBkg`).
    embed_bkg: Option<String>,
    /// An embedded diagram's frame fill where the theme sets one; else the node's fill.
    embed_frame: Option<String>,
    slots: PaletteSlots,
    /// `(fill, text)` of an edge label.
    edge_label: Option<(String, String)>,
}

impl Paints {
    fn slot_of(&self, view: &NodeView<'_>) -> Option<PaletteTint> {
        view.order.and_then(|o| self.slots.of(o))
    }

    fn shape(&self) -> Attrs<'_> {
        vec![
            ("fill", Attr::Str(&self.node.fill)),
            ("stroke", Attr::Str(&self.node.stroke)),
            ("stroke-width", Attr::Str(&self.node.stroke_width)),
            ("filter", self.node.shadow.as_deref().into()),
        ]
    }

    fn line(&self) -> Attrs<'_> {
        vec![
            ("stroke", Attr::Str(&self.node.stroke)),
            ("stroke-width", Attr::Str(&self.node.stroke_width)),
        ]
    }
}

/// What an unset colour variable resolves to.
const UNSET: &str = "currentColor";

fn paints(ctx: &RenderContext<'_>, flow: &Prepared<'_>, lanes: bool) -> Paints {
    let theme = &ctx.theme;
    let heads = arrowheads(theme);
    let node = node_paint(theme, || {
        flow.nodes.iter().any(|&k| uses_plain(flow.views[k].shape))
    });
    // Under the swimlane engine loose nodes sit in a lane, which flowchart's model does not have.
    let cluster = (!flow.groups.is_empty() || lanes).then(|| ClusterPaint {
        fill: theme.color("clusterBkg"),
        stroke: theme.outline("clusterBorder"),
        stroke_width: theme.length("clusterStrokeWidth"),
        text: theme.color("titleColor"),
    });
    let collapsed_line = flow
        .nodes
        .iter()
        .any(|&k| flow.views[k].shape == "collapsedGroup")
        .then(|| theme.color("clusterBorder"));
    let lane_stroke = lanes.then(|| theme.color("clusterBorder"));
    let blocks = || {
        flow.nodes
            .iter()
            .filter_map(|&k| flow.views[k].block.as_ref())
    };
    let folded = blocks()
        .any(|b| matches!(b, BlockView::Folded(_)))
        .then(|| (theme.color("nodeBorder"), theme.color("mutedBorder")));
    let embeds = blocks().any(|b| matches!(b, BlockView::Open(_)));
    let embed_bkg = embeds.then(|| theme.color("embedBkg"));
    let embed_frame = (embeds && theme.value("flowchartEmbedFrameBkg") != UNSET)
        .then(|| theme.color("flowchartEmbedFrameBkg"));
    let slots = PaletteSlots::new(theme);
    let edge_label = flow.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("flowchartEdgeLabelBackground"),
            theme.color("flowchartEdgeLabelColor"),
        )
    });
    let symbol = (flow.nodes.iter().any(|&k| is_solid(flow.views[k].shape))
        && theme.value("flowchartSymbolColor") != UNSET)
        .then(|| theme.color("flowchartSymbolColor"));
    Paints {
        heads,
        node,
        symbol,
        cluster,
        collapsed_line,
        lane_stroke,
        folded,
        embed_bkg,
        embed_frame,
        slots,
        edge_label,
    }
}

/// One render's state (`Scene`).
struct Scene<'s, 'm> {
    layout: &'s LayoutModel,
    flow: &'s Prepared<'m>,
    ctx: &'s RenderContext<'s>,
    paint: &'s Paints,
    level: SecurityLevel,
    inks: HashMap<String, Option<&'static str>>,
    steps: step::Steps,
    /// The lanes, on a render the `swimlane` layout laid out.
    lanes: Option<Lanes>,
    /// `model.subgraphs.length`: the palette slot of the first lane the engine made.
    subgraphs: usize,
}

/// `renderFlowchart`: the whole `<svg>` document.
pub(crate) fn render(model: &FlowModel, ctx: &RenderContext<'_>) -> String {
    let flow = prepare(model, ctx);
    let swim = lanes::is_swimlane_layout(ctx.config);
    let laid = if swim {
        crate::v13::core::layout::swimlane::layout_call(&flow.graph, ctx.config)
    } else {
        crate::v13::layout::plugin_layout(ctx, &flow.graph).unwrap_or_else(|| layout(&flow.graph))
    };
    let lanes = swim.then(|| Lanes::new(&laid, &flow));
    let mut w = ctx.writer("flowchart");
    let paint = paints(ctx, &flow, swim);
    let conf = section(ctx.config);
    let steps = step::Steps::new(model, &laid, &flow, &paint.heads, &paint.node.line, ctx);
    let mut scene = Scene {
        layout: &laid,
        flow: &flow,
        ctx,
        paint: &paint,
        level: SecurityLevel::resolve(ctx.config.str("securityLevel")),
        inks: HashMap::new(),
        steps,
        lanes,
        subgraphs: model.subgraphs.len(),
    };
    let num = |key: &str, fallback: f64| match conf.and_then(|c| c.get(key)) {
        Some(Value::Num(n)) => *n,
        _ => fallback,
    };
    let title = place_title(
        model.title.as_deref(),
        laid.width,
        num("titleTopMargin", 25.0),
        ctx,
        18.0,
    );
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let view_box = titled_view_box(
        laid.width,
        laid.height,
        title.as_ref(),
        num("diagramPadding", 8.0),
    )
    .unwrap_or_else(|| bounds_view_box(0.0, 0.0, laid.width, laid.height));
    let view_box = scene.steps.expand_view_box(view_box);
    let max_width = !matches!(
        conf.and_then(|c| c.get("useMaxWidth")),
        Some(Value::Bool(false))
    );
    open_svg_root_with(
        &mut w,
        ctx,
        &RootOptions {
            name: "flowchart",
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
        scene.steps.count > 0.0,
    );
    if paint.cluster.is_some() {
        draw_clusters(&mut w, &mut scene);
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
    for e in &flow.edges {
        draw_edge(&mut w, &scene, e);
    }
    w.close();
    w.open("g", &[("class", Attr::Str("edgeLabels"))]);
    if paint.edge_label.is_some() {
        for e in &flow.edges {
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
    for &k in &flow.nodes {
        let view = &flow.views[k];
        draw_node(&mut w, &mut scene, view, tips.get(view.id).copied());
    }
    w.close();
    scene.steps.draw_badges(&mut w);
    if let (Some(title), Some(ink)) = (&title, &ink) {
        w.label(
            &title.label,
            title.x,
            title.y,
            &[
                ("class", Attr::Str("flowchartTitleText")),
                ("fill", Attr::Str(ink)),
                ("font-size", Attr::Num(18.0)),
            ],
        );
    }
    w.close();
    w.finish()
}

fn style_attrs<'a>(attrs: &mut Attrs<'a>, decls: &'a [(&'static str, String)]) {
    for (n, v) in decls {
        set_attr(attrs, n, Attr::Str(v));
    }
}

fn draw_clusters(w: &mut SvgWriter, scene: &mut Scene<'_, '_>) {
    let Scene {
        layout,
        flow,
        ctx,
        paint,
        ..
    } = *scene;
    let cluster = paint
        .cluster
        .as_ref()
        .expect("clusters drawn with a cluster paint");
    w.open("g", &[("class", Attr::Str("clusters"))]);
    if let Some(lanes) = &scene.lanes {
        let lane = LanePaint {
            fill: &cluster.fill,
            stroke: paint.lane_stroke.as_deref().unwrap_or(UNSET),
            stroke_width: &cluster.stroke_width,
            text: &cluster.text,
        };
        // Lanes the engine made (the default lane for loose nodes) have no subgraph: v12 gives
        // them the slots after every subgraph's.
        let mut made = scene.subgraphs;
        for id in lanes.made(flow) {
            if let Some(bx) = layout.groups.get(id) {
                let slot = paint.slots.of(made);
                made += 1;
                lanes::draw_lane(w, &ctx.theme, &lane, layout.direction, id, bx, None, slot);
            }
        }
        for &k in &flow.groups {
            let g = &flow.views[k];
            let Some(bx) = layout.groups.get(g.id) else {
                continue;
            };
            if lanes.has(g.id) {
                let slot = paint.slot_of(g);
                lanes::draw_lane(
                    w,
                    &ctx.theme,
                    &lane,
                    layout.direction,
                    g.id,
                    bx,
                    Some(g),
                    slot,
                );
            } else {
                draw_plain_cluster(w, scene, g, bx);
            }
        }
    } else {
        for &k in &flow.groups {
            let g = &flow.views[k];
            if let Some(bx) = layout.groups.get(g.id) {
                draw_plain_cluster(w, scene, g, bx);
            }
        }
    }
    w.close();
}

/// `plain`: one subgraph as a plain box.
fn draw_plain_cluster(
    w: &mut SvgWriter,
    scene: &Scene<'_, '_>,
    g: &NodeView<'_>,
    bx: &crate::v13::core::layout::types::LayoutModelGroup,
) {
    let Scene {
        flow, ctx, paint, ..
    } = *scene;
    let cluster = paint
        .cluster
        .as_ref()
        .expect("clusters drawn with a cluster paint");
    let fill = g.style.shape_get("fill");
    let slot = paint.slot_of(g);
    w.open(
        "g",
        &[
            ("class", Attr::Owned(format!("cluster{}", cls(g.classes)))),
            ("data-id", Attr::Str(g.id)),
            ("data-ast", Attr::Str(g.ast)),
            ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
        ],
    );
    let mut attrs: Attrs<'_> = vec![
        ("x", Attr::Num(bx.x - bx.width / 2.0)),
        ("y", Attr::Num(bx.y - bx.height / 2.0)),
        ("width", Attr::Num(bx.width)),
        ("height", Attr::Num(bx.height)),
        (
            "fill",
            Attr::Str(
                slot.as_ref()
                    .and_then(|s| s.fill.as_deref())
                    .unwrap_or(&cluster.fill),
            ),
        ),
        (
            "stroke",
            Attr::Str(
                slot.as_ref()
                    .map_or(cluster.stroke.as_str(), |s| s.stroke.as_str()),
            ),
        ),
        ("stroke-width", Attr::Str(&cluster.stroke_width)),
        ("filter", paint.node.shadow.as_deref().into()),
    ];
    style_attrs(&mut attrs, &g.style.shape);
    w.outline(OutlineRole::Group, OutlineTag::Rect, &attrs);
    let below = if bx.title.y < bx.y {
        flow.title_top
    } else {
        0.0
    };
    let ink = fill.and_then(|f| ctx.theme.ink(f));
    let mut text: Attrs<'_> = vec![
        ("class", Attr::Str("cluster-label")),
        ("fill", Attr::Str(ink.unwrap_or(&cluster.text))),
    ];
    style_attrs(&mut text, &g.style.text);
    w.label(&g.label, bx.title.x, bx.title.y + below, &text);
    w.close();
}

fn edge_class(e: &EdgeView<'_>) -> String {
    let edge = e.edge;
    let mut s = String::from("edge flowchart-link");
    if edge.stroke == "invisible" {
        s.push_str(" edge-thickness-invisible");
    } else {
        s.push_str(if edge.stroke == "thick" {
            " edge-thickness-thick"
        } else {
            " edge-thickness-normal"
        });
        s.push_str(if edge.stroke == "dotted" {
            " edge-pattern-dotted"
        } else {
            " edge-pattern-solid"
        });
    }
    if edge.animate == Some(true) || edge.animation.is_some() {
        s.push_str(" edge-animation-");
        s.push_str(edge.animation.as_deref().unwrap_or("fast"));
    }
    s.push_str(&cls(&edge.classes));
    s
}

/// `edgeLine`: the edge's line, its weight and pattern, the author's style, an animation's dashes.
fn edge_line<'a>(
    e: &'a EdgeView<'_>,
    d: &'a str,
    style: &'a CheckedStyle,
    animated: bool,
) -> Attrs<'a> {
    let dotted = e.edge.stroke == "dotted";
    let mut a: Attrs<'a> = vec![
        ("d", Attr::Str(d)),
        (
            "stroke-width",
            if e.edge.stroke == "thick" {
                Attr::Num(THICK)
            } else {
                Attr::None
            },
        ),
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
    style_attrs(&mut a, &style.shape);
    if animated {
        set_attr(&mut a, "stroke-dasharray", Attr::Str(ANIMATED_DASH));
        set_attr(&mut a, "stroke-dashoffset", Attr::None);
    }
    set_attr(&mut a, "fill", Attr::Str("none"));
    a
}

/// `outlineInset`: from the node's box to the outline drawn in it.
fn outline_inset(
    view: &NodeView<'_>,
    w: f64,
    h: f64,
    frame: Option<Frame>,
    side: u8,
    t: f64,
    pads: &Pads,
) -> f64 {
    if let Some(v) = view
        .vertex
        .filter(|v| v.icon.as_deref().is_some_and(|i| !i.is_empty()))
    {
        return icon_inset(view, v, side, t, pads.pad);
    }
    let p = Pads { frame, ..*pads };
    shape_inset(view.shape, w, h, side, t, &p)
}

/// `grownFrame`: the frame of a framed shape (the cloud) whose drawing covers `w` × `h`.
fn grown_frame(view: &NodeView<'_>, w: f64, h: f64, pads: &Pads) -> Option<Frame> {
    let frame = view.frame?;
    let mut tw = frame.w - pads.pad;
    let mut th = frame.h - pads.pad;
    let mut size = shape_size(view.shape, tw, th, pads);
    let mut i = 0;
    while i < 8 && ((size.w - w).abs() > 0.01 || (size.h - h).abs() > 0.01) {
        tw *= w / size.w;
        th = (th + (h - size.h)).max(0.0);
        size = shape_size(view.shape, tw, th, pads);
        i += 1;
    }
    Some(size.frame.unwrap_or(frame))
}

/// `drawnView`: the node's size and frame as it is drawn in its layout box.
fn drawn_view(
    view: &NodeView<'_>,
    bx: Option<&LayoutModelNode>,
    pads: &Pads,
) -> (f64, f64, Option<Frame>) {
    let own = (view.w, view.h, view.frame);
    let Some(bx) = bx else { return own };
    let asset = view
        .vertex
        .is_some_and(|v| v.img.is_some() || v.icon.as_deref().is_some_and(|i| !i.is_empty()));
    if view.group || asset {
        return own;
    }
    if (bx.width <= view.w && bx.height <= view.h) || is_symbol(view.shape) {
        return own;
    }
    let w = view.w.max(bx.width);
    let h = view.h.max(bx.height);
    (w, h, grown_frame(view, w, h, pads))
}

/// `symbolEnd`.
fn symbol_end(p: RoutePoint, view: &NodeView<'_>, bx: &LayoutModelNode, pads: &Pads) -> RoutePoint {
    let fp = Pads {
        frame: view.frame,
        ..*pads
    };
    let polygons = shape_outline(view.shape, view.w, view.h, &fp).unwrap_or_default();
    let (lx, ly) = (p.x - bx.x, p.y - bx.y);
    let s = toward_centre(lx, ly, &polygons);
    RoutePoint {
        x: p.x - s * lx,
        y: p.y - s * ly,
        h: p.h,
    }
}

/// `inset`: moves a route end from the node's box onto the outline of the shape drawn in it.
fn inset(
    p: RoutePoint,
    measured: Option<&NodeView<'_>>,
    bx: Option<&LayoutModelNode>,
    pads: &Pads,
) -> RoutePoint {
    let (Some(m), Some(bx)) = (measured, bx) else {
        return p;
    };
    if m.group {
        return p;
    }
    if (bx.width > m.w + 1.0 || bx.height > m.h + 1.0) && is_symbol(m.shape) {
        return symbol_end(p, m, bx, pads);
    }
    let (vw, vh, frame) = drawn_view(m, Some(bx), pads);
    let dx = p.x - bx.x;
    let dy = p.y - bx.y;
    if (dy.abs() - bx.height / 2.0).abs() < 0.5 {
        let side = if dy < 0.0 { 0 } else { 2 };
        let a = outline_inset(m, vw, vh, frame, side, dx, pads) + (bx.height - vh) / 2.0;
        return RoutePoint {
            y: p.y + if side == 0 { a } else { -a },
            ..p
        };
    }
    if (dx.abs() - bx.width / 2.0).abs() < 0.5 {
        let side = if dx < 0.0 { 3 } else { 1 };
        let a = outline_inset(m, vw, vh, frame, side, dy, pads) + (bx.width - vw) / 2.0;
        return RoutePoint {
            x: p.x + if side == 3 { a } else { -a },
            ..p
        };
    }
    p
}

/// `insetRoutePoints`.
pub(crate) fn inset_route_points(
    layout: &LayoutModel,
    flow: &Prepared<'_>,
    e: &EdgeView<'_>,
) -> Option<Vec<RoutePoint>> {
    let route = layout.edges.get(&e.id)?;
    if route.points.len() <= 1 || e.edge.stroke == "invisible" {
        return None;
    }
    let mut points = route.points.clone();
    let last = points.len() - 1;
    points[0] = inset(
        points[0],
        flow.view(&e.source),
        layout.nodes.get(&e.source),
        &flow.pads,
    );
    points[last] = inset(
        points[last],
        flow.view(&e.target),
        layout.nodes.get(&e.target),
        &flow.pads,
    );
    Some(points)
}

/// `computeEdgePath`.
pub(crate) fn compute_edge_path(
    layout: &LayoutModel,
    flow: &Prepared<'_>,
    heads: &Arrowheads,
    e: &EdgeView<'_>,
    points: Option<Vec<RoutePoint>>,
) -> Option<EdgePath> {
    let route = layout.edges.get(&e.id)?;
    let points = points.or_else(|| inset_route_points(layout, flow, e))?;
    let kind = route.curve.unwrap_or(if e.source == e.target {
        crate::v13::core::layout::types::EdgeCurve::Rounded
    } else {
        e.curve
    });
    Some(draw_route(
        points,
        kind,
        marker_trim(e.start, heads),
        marker_trim(e.end, heads),
        route.radius,
    ))
}

fn draw_edge(w: &mut SvgWriter, scene: &Scene<'_, '_>, e: &EdgeView<'_>) {
    let edge = e.edge;
    let paint = scene.paint;
    let computed;
    let path = if scene.steps.has_paths() {
        scene.steps.path(&e.id)
    } else {
        computed = compute_edge_path(scene.layout, scene.flow, &paint.heads, e, None);
        computed.as_ref()
    };
    w.open(
        "g",
        &[
            ("class", Attr::Owned(edge_class(e))),
            ("data-id", Attr::Str(&edge.id)),
            ("data-ast", Attr::Str(&edge.ast)),
        ],
    );
    if let Some(path) = path {
        let style = &*e.style;
        let animated = animate_edge(w, edge.animate, edge.animation.as_deref());
        w.outline(
            OutlineRole::Edge,
            OutlineTag::Path,
            &edge_line(e, &path.d, style, animated),
        );
        let stroke = style.shape_get("stroke");
        let opacity = style.shape_get("opacity");
        let stroke_opacity = style.shape_get("stroke-opacity");
        let head = if stroke.is_none() && opacity.is_none() && stroke_opacity.is_none() {
            MarkerPaint::fill(Attr::Str(&paint.node.arrow))
        } else {
            MarkerPaint {
                fill: Attr::Str(stroke.unwrap_or(&paint.node.arrow)),
                opacity: opacity.into(),
                fill_opacity: stroke_opacity.into(),
            }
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
            &paint.heads,
            false,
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
            &paint.heads,
            false,
        );
        if scene.steps.count > 0.0 {
            if let Some(s) = step::edge_step(e) {
                scene.steps.draw_marks(
                    w,
                    s,
                    &path.d,
                    stroke.unwrap_or(&paint.node.line),
                    opacity,
                    stroke_opacity,
                );
            }
        }
    }
    w.close();
}

/// `drawEdgeLabel`: an edge's label as a tag, bordered in the edge's own stroke.
fn draw_edge_label(w: &mut SvgWriter, scene: &Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(at) = scene.layout.edges.get(&e.id).and_then(|r| r.label) else {
        return;
    };
    if e.label.width == 0.0 {
        return;
    }
    let (fill, text) = scene.paint.edge_label.as_ref().expect("edge label paint");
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

fn node_class(view: &NodeView<'_>) -> &'static str {
    if view.shape == "collapsedGroup" {
        return "node cluster collapsed";
    }
    match view.block {
        Some(BlockView::Open(_) | BlockView::Text(_)) => "node embed",
        Some(BlockView::Folded(_)) => "node embed folded",
        None => "node default",
    }
}

/// `nodeAttrs`: the fill, stroke and inner-line attributes of a node.
fn node_attrs<'a>(
    paint: &'a Paints,
    view: &'a NodeView<'_>,
    slot: Option<&'a PaletteTint>,
) -> (Attrs<'a>, Attrs<'a>) {
    // `themeOwn`: the panel's colour fills an embedded diagram's frame, where the theme says so.
    let own_fill = match &view.block {
        Some(BlockView::Open(_)) => paint.embed_frame.as_deref(),
        _ => None,
    };
    let own_stroke = paint.symbol.as_deref().filter(|_| is_solid(view.shape));
    let plain = slot.is_none() && view.style.shape.is_empty();
    // `shapeAttrsOf`.
    let shape_attrs: Attrs<'a> = if plain {
        let mut a = paint.shape();
        if let Some(s) = own_stroke {
            set_attr(&mut a, "stroke", Attr::Str(s));
        }
        if let Some(f) = own_fill {
            set_attr(&mut a, "fill", Attr::Str(f));
        }
        a
    } else {
        let mut a: Attrs<'a> = vec![
            (
                "fill",
                Attr::Str(
                    slot.and_then(|s| s.fill.as_deref())
                        .or(own_fill)
                        .unwrap_or(&paint.node.fill),
                ),
            ),
            (
                "stroke",
                Attr::Str(
                    slot.map(|s| s.stroke.as_str())
                        .or(own_stroke)
                        .unwrap_or(&paint.node.stroke),
                ),
            ),
            ("stroke-width", Attr::Str(&paint.node.stroke_width)),
            ("filter", paint.node.shadow.as_deref().into()),
        ];
        style_attrs(&mut a, &view.style.shape);
        a
    };
    if let Some(s) = own_stroke {
        if plain {
            let ink: Attrs<'a> = vec![
                ("stroke", Attr::Str(s)),
                ("stroke-width", Attr::Str(&paint.node.stroke_width)),
            ];
            return (shape_attrs, ink);
        }
    }
    // `lineAttrsOf`.
    let mut line: Attrs<'a> = if plain {
        paint.line()
    } else {
        let get = |n: &str| {
            shape_attrs
                .iter()
                .find(|(k, _)| *k == n)
                .map_or(Attr::None, |(_, v)| v.clone())
        };
        vec![
            ("stroke", get("stroke")),
            ("stroke-width", get("stroke-width")),
        ]
    };
    if let Some(cl) = &paint.collapsed_line {
        if view.shape == "collapsedGroup" {
            line = vec![(
                "stroke",
                Attr::Str(slot.map_or(cl.as_str(), |s| s.stroke.as_str())),
            )];
        }
    }
    let line = plain_line(&paint.node, &line, uses_plain(view.shape));
    (shape_attrs, line)
}

fn ink_of(scene: &mut Scene<'_, '_>, fill: &str) -> Option<&'static str> {
    if let Some(i) = scene.inks.get(fill) {
        return *i;
    }
    let ink = scene.ctx.theme.ink(fill);
    scene.inks.insert(fill.to_string(), ink);
    ink
}

/// `drawFoldedNode`: a folded block's frame, marks, title and type.
fn draw_folded_node(w: &mut SvgWriter, paint: &Paints, view: &NodeView<'_>, fold: &Fold) {
    let mut frame: Attrs<'_> = vec![
        ("fill", "none".into()),
        ("stroke", Attr::Str(&paint.node.stroke)),
        ("stroke-width", Attr::Str(&paint.node.stroke_width)),
    ];
    style_attrs(&mut frame, &view.style.shape);
    let mark = get_attr(&frame, "stroke").cloned().unwrap_or(Attr::None);
    let mut title: Attrs<'_> = Vec::new();
    style_attrs(&mut title, &view.style.text);
    let (ink, muted) = paint
        .folded
        .as_ref()
        .map_or(("", ""), |(a, b)| (a.as_str(), b.as_str()));
    draw_folded(
        w,
        Size {
            width: view.w,
            height: view.h,
        },
        &view.label,
        fold,
        &FoldedPaint {
            frame,
            mark,
            ink,
            title,
            muted,
        },
    );
}

fn draw_node(w: &mut SvgWriter, scene: &mut Scene<'_, '_>, view: &NodeView<'_>, tip: Option<&str>) {
    let Some(bx) = scene.layout.nodes.get(view.id) else {
        return;
    };
    let paint = scene.paint;
    let pads = scene.flow.pads;
    let v = view.vertex;
    let slot = paint.slot_of(view);
    // A block is one image to assistive technology, named by its title.
    let block_name = view.block.as_ref().map(|_| match v {
        Some(v) if !v.text.is_empty() => v.text.as_str(),
        _ => view.id,
    });
    w.open(
        "g",
        &[
            (
                "class",
                Attr::Owned(format!("{}{}", node_class(view), cls(view.classes))),
            ),
            ("data-id", Attr::Str(view.id)),
            ("data-ast", Attr::Str(view.ast)),
            ("data-color-id", slot.as_ref().map(|s| s.id.as_str()).into()),
            ("transform", Attr::Owned(translate(bx.x, bx.y))),
            ("role", view.block.as_ref().map(|_| "img").into()),
            ("aria-label", block_name.into()),
            ("cursor", click_cursor(view.classes).into()),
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
    if let Some(BlockView::Folded(fold)) = &view.block {
        draw_folded_node(w, paint, view, fold);
        if href.is_some() {
            w.close();
        }
        w.close();
        return;
    }
    let (shape_attrs, line_attrs) = node_attrs(paint, view, slot.as_ref());
    match v {
        _ if view.block.is_some() => {
            if let Some(BlockView::Open(inner)) = &view.block {
                let rx = if pads.r > 0.0 {
                    pads.r.into()
                } else {
                    Attr::None
                };
                let mut frame: Attrs<'_> = vec![("rx", rx)];
                for (name, value) in &shape_attrs {
                    set_attr(&mut frame, name, value.clone());
                }
                let size = Size {
                    width: view.w,
                    height: view.h,
                };
                let panel = paint.embed_bkg.as_deref().unwrap_or("");
                draw_framed(w, size, view.label.height, inner, &frame, panel);
            }
        }
        Some(vx) if vx.img.is_some() => {
            draw_image(w, view, vx, vx.img.as_deref().unwrap_or(""), scene.level)
        }
        Some(vx) if vx.icon.as_deref().is_some_and(|i| !i.is_empty()) => {
            draw_icon(w, view, vx, &shape_attrs, pads.pad)
        }
        _ => {
            let (dw, dh, frame) = drawn_view(view, Some(bx), &pads);
            let p = Pads { frame, ..pads };
            draw_shape(w, view.shape, dw, dh, &shape_attrs, &line_attrs, &p);
        }
    }
    // `nodeLabelAttrs`.
    let fill = view.style.shape_get("fill");
    let asset =
        v.is_some_and(|v| v.img.is_some() || v.icon.as_deref().is_some_and(|i| !i.is_empty()));
    let ink = match fill {
        Some(f) if !f.is_empty() && shape_filled(view.shape) && !asset => ink_of(scene, f),
        _ => None,
    };
    let mut label: Attrs<'_> = Vec::new();
    if ink.is_some() || !view.style.text.is_empty() {
        label.push(("fill", ink.into()));
        style_attrs(&mut label, &view.style.text);
    }
    w.label(&view.label, view.dx, view.dy, &label);
    if href.is_some() {
        w.close();
    }
    w.close();
}
