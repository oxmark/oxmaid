//! `diagram-agentflow/src/layout/` (`prepare.ts`, `layout.ts`, `ends.ts`, `shapes.ts`,
//! `metrics.ts`, `config-length.ts`, `curve.ts`): the model measured into
//! a `LayoutGraph` (v12's `getData` rules over the nesting the model resolved), laid out by
//! core's `layered`, then each edge end moved onto the outline of what it meets
//! (not in cells: text routes end on the boxes' sides).

use std::collections::HashMap;
use std::rc::Rc;

use super::model::{AfEdge, AfFlow, AfShape, AfVertex, AgentflowModel};
use crate::fdlibm;
use crate::v13::core::config::{ConfigExt, Map, Value};
use crate::v13::core::layout::types::{
    Dir, EdgeCurve, EdgeRouting, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge,
    LayoutModelNode, RoutePoint, Size,
};
use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::declarations::CheckedStyle;
use crate::v13::core::svg::escape::{js_max, js_min};
use crate::v13::core::text::{label_source, layout_label, FontKey, LabelOptions, MeasuredLabel};
use crate::v13::diagrams::flowchart::document::{layout, StyleCache};
use crate::v13::shared::config::readers::config_length;
use crate::v13::shared::config::{title_group, GroupTitles};
use crate::v13::shared::layout::graph::{
    graph_spacing, group_padding, grown_box, labelled_edge, sideways,
};
use crate::v13::shared::layout::pin::{copy_placement, layout_node, with_config_pins};
use crate::v13::shared::parser::flow::model::LabelType;
use crate::v13::shared::shapes::basic::{
    COLLAPSED_GROUP, DIAMOND, FRAMED_RECT, HEXAGON, LEAN_RIGHT, LINED_DOCUMENT, ROUNDED,
};
use crate::v13::shared::shapes::kit::{flat, WAVE_CONTROL, WAVE_DEPTH};
use crate::v13::shared::shapes::{theme_pads, Pads, Shape, ShapeSize};
use crate::v13::shared::svg::graph::text_style;
use crate::v13::shared::svg::route::{curve_routing, resolve_curve};

/// v12's flow corner radius: the frame's and the collapsed card's.
pub(crate) const FLOW_RADIUS: f64 = 10.0;
/// Points per curved stretch of an outline.
const CURVE_STEPS: usize = 8;
/// How far an edge end may sit off a box side and still count as on it.
const ON_SIDE: f64 = 0.5;
/// The share of the input shape's slanted side edge ends spread along.
const SLANT_SPAN: f64 = 0.75;

type Pt = (f64, f64);

// ---- shapes ------------------------------------------------------------------------------------

/// The shared shape `shape` is sized as (`sharedShape`).
pub(crate) fn shared_shape(shape: AfShape) -> &'static Shape {
    match shape {
        AfShape::Rounded => &ROUNDED,
        AfShape::FrRect => &FRAMED_RECT,
        AfShape::LeanR => &LEAN_RIGHT,
        AfShape::Diam => &DIAMOND,
        AfShape::LinDoc => &LINED_DOCUMENT,
        AfShape::Hex => &HEXAGON,
        AfShape::CollapsedGroup => &COLLAPSED_GROUP,
    }
}

fn shape_size(shape: AfShape, tw: f64, th: f64, pads: &Pads) -> ShapeSize {
    (shared_shape(shape).size)(tw, th, pads)
}

fn shape_span(shape: AfShape, w: f64, h: f64, side: bool) -> f64 {
    let own = match shape {
        AfShape::LeanR => Some(if side {
            h * SLANT_SPAN
        } else {
            LEAN_RIGHT.span.map_or(0.0, |s| s(w, h, false))
        }),
        AfShape::LinDoc => Some(flat(w, h, side)),
        _ => None,
    };
    let v = own.unwrap_or_else(|| shared_shape(shape).span.map_or(0.0, |s| s(w, h, side)));
    js_max(0.0, v)
}

/// `cornerRadius`: of the task box and the card, else 0.
pub(crate) fn corner_radius(shape: AfShape, w: f64, h: f64, pads: &Pads) -> f64 {
    match shape {
        AfShape::Rounded => js_min(js_min(pads.r, w / 2.0), h / 2.0),
        AfShape::CollapsedGroup => js_min(js_min(FLOW_RADIUS, w / 2.0), h / 2.0),
        _ => 0.0,
    }
}

/// A `w` × `h` box with corners of radius `r`, clockwise from the top left corner's arc.
fn rounded_box(w: f64, h: f64, r: f64, steps: usize) -> Vec<Pt> {
    let x = w / 2.0;
    let y = h / 2.0;
    if r <= 0.0 {
        return vec![(-x, -y), (x, -y), (x, y), (-x, y)];
    }
    let pi = std::f64::consts::PI;
    let corners = [
        (-x + r, -y + r, pi),
        (x - r, -y + r, -pi / 2.0),
        (x - r, y - r, 0.0),
        (-x + r, y - r, pi / 2.0),
    ];
    let mut out = Vec::with_capacity(4 * (steps + 1));
    for (cx, cy, start) in corners {
        for i in 0..=steps {
            let a = start + (i as f64 / steps as f64) * (pi / 2.0);
            out.push((cx + r * fdlibm::cos(a), cy + r * fdlibm::sin(a)));
        }
    }
    out
}

fn polygon(shape: &Shape, w: f64, h: f64, pads: &Pads) -> Vec<Pt> {
    let flat = match shape.outline {
        Some(o) => o(w, h, pads).into_iter().next().unwrap_or_default(),
        None => shape.points.map_or_else(Vec::new, |p| p(w, h, pads)),
    };
    flat.chunks_exact(2).map(|c| (c[0], c[1])).collect()
}

/// `shapeOutline`: the shape's outline in its own frame, a closed polygon.
pub(crate) fn shape_outline(shape: AfShape, w: f64, h: f64, pads: &Pads) -> Vec<Pt> {
    match shape {
        AfShape::Rounded | AfShape::CollapsedGroup => {
            rounded_box(w, h, corner_radius(shape, w, h, pads), CURVE_STEPS)
        }
        AfShape::FrRect => rounded_box(w, h, 0.0, 0),
        AfShape::LinDoc => {
            let x = w / 2.0;
            let base = h / 2.0 - WAVE_DEPTH;
            let k = 2.0 * WAVE_CONTROL;
            let n = 2 * CURVE_STEPS;
            let mut out = vec![(-x, -h / 2.0), (x, -h / 2.0)];
            for i in 0..=n {
                let t = i as f64 / n as f64;
                out.push((x * (1.0 - t), base - k * t * (1.0 - t)));
            }
            for i in 1..=n {
                let t = i as f64 / n as f64;
                out.push((-x * t, base + k * t * (1.0 - t)));
            }
            out
        }
        _ => polygon(shared_shape(shape), w, h, pads),
    }
}

// ---- ends --------------------------------------------------------------------------------------

/// Where the ray `o + k d` (k ≥ 0) first meets the closed polygon `poly`.
fn first_hit(o: Pt, d: Pt, poly: &[Pt]) -> Option<Pt> {
    let mut best = f64::INFINITY;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let ex = b.0 - a.0;
        let ey = b.1 - a.1;
        let den = d.0 * ey - d.1 * ex;
        if den == 0.0 {
            continue;
        }
        let ax = a.0 - o.0;
        let ay = a.1 - o.1;
        let k = (ax * ey - ay * ex) / den;
        let s = (ax * d.1 - ay * d.0) / den;
        if k >= 0.0 && (0.0..=1.0).contains(&s) && k < best {
            best = k;
        }
    }
    (best != f64::INFINITY).then_some((o.0 + best * d.0, o.1 + best * d.1))
}

fn nearest_on_segment(p: Pt, a: Pt, b: Pt) -> Pt {
    let ex = b.0 - a.0;
    let ey = b.1 - a.1;
    let len = ex * ex + ey * ey;
    let t = if len == 0.0 {
        0.0
    } else {
        js_max(
            0.0,
            js_min(1.0, ((p.0 - a.0) * ex + (p.1 - a.1) * ey) / len),
        )
    };
    (a.0 + t * ex, a.1 + t * ey)
}

fn nearest_on_outline(p: Pt, poly: &[Pt]) -> Pt {
    let mut best = p;
    let mut dist = f64::INFINITY;
    for i in 0..poly.len() {
        let q = nearest_on_segment(p, poly[i], poly[(i + 1) % poly.len()]);
        let d = fdlibm::hypot(q.0 - p.0, q.1 - p.1);
        if d < dist {
            dist = d;
            best = q;
        }
    }
    best
}

/// A box an edge ends on, and its outline in its own frame.
struct End {
    bx: LayoutModelNode,
    outline: Vec<Pt>,
    frame: bool,
}

fn frame_outline(w: f64, h: f64) -> Vec<Pt> {
    vec![
        (-w / 2.0, -h / 2.0),
        (w / 2.0, -h / 2.0),
        (w / 2.0, h / 2.0),
        (-w / 2.0, h / 2.0),
    ]
}

/// `endOnOutline`.
fn end_on_outline(p: RoutePoint, next: Option<Pt>, end: &End) -> RoutePoint {
    let bx = &end.bx;
    let outline = &end.outline;
    let local = (p.x - bx.x, p.y - bx.y);
    let hw = bx.width / 2.0;
    let hh = bx.height / 2.0;
    let at = if (local.1.abs() - hh).abs() < ON_SIDE && local.0.abs() <= hw + ON_SIDE {
        let dy = if local.1 < 0.0 { 1.0 } else { -1.0 };
        first_hit((local.0, -dy * (hh + ON_SIDE)), (0.0, dy), outline)
    } else if (local.0.abs() - hw).abs() < ON_SIDE && local.1.abs() <= hh + ON_SIDE {
        let dx = if local.0 < 0.0 { 1.0 } else { -1.0 };
        first_hit((-dx * (hw + ON_SIDE), local.1), (dx, 0.0), outline)
    } else if local.0.abs() < hw && local.1.abs() < hh {
        let d = next.map_or((0.0, 0.0), |n| (n.0 - p.x, n.1 - p.y));
        let len = fdlibm::hypot(d.0, d.1);
        if len > 0.0 {
            first_hit(local, (d.0 / len, d.1 / len), outline)
        } else {
            None
        }
    } else {
        return p;
    };
    let at = at.unwrap_or_else(|| nearest_on_outline(local, outline));
    RoutePoint {
        x: at.0 + bx.x,
        y: at.1 + bx.y,
        h: p.h,
    }
}

fn within(inner: &LayoutModelNode, outer: &LayoutModelNode) -> bool {
    (inner.x - outer.x).abs() + inner.width / 2.0 <= outer.width / 2.0
        && (inner.y - outer.y).abs() + inner.height / 2.0 <= outer.height / 2.0
}

/// `memberToFrame`.
fn member_to_frame(member: &End, frame: &LayoutModelNode) -> Vec<RoutePoint> {
    let m = &member.bx;
    let gaps = [
        (
            m.y - m.height / 2.0 - (frame.y - frame.height / 2.0),
            (0.0, -1.0),
        ),
        (
            frame.x + frame.width / 2.0 - (m.x + m.width / 2.0),
            (1.0, 0.0),
        ),
        (
            frame.y + frame.height / 2.0 - (m.y + m.height / 2.0),
            (0.0, 1.0),
        ),
        (
            m.x - m.width / 2.0 - (frame.x - frame.width / 2.0),
            (-1.0, 0.0),
        ),
    ];
    let (mut gap, mut d) = gaps[0];
    for (g, dir) in gaps {
        if g < gap {
            gap = g;
            d = dir;
        }
    }
    let h = d.0 != 0.0;
    let side = RoutePoint {
        x: m.x + (d.0 * m.width) / 2.0,
        y: m.y + (d.1 * m.height) / 2.0,
        h,
    };
    let start = end_on_outline(side, None, member);
    let end = RoutePoint {
        x: if d.0 == 0.0 {
            start.x
        } else {
            frame.x + (d.0 * frame.width) / 2.0
        },
        y: if d.1 == 0.0 {
            start.y
        } else {
            frame.y + (d.1 * frame.height) / 2.0
        },
        h,
    };
    vec![RoutePoint { h, ..start }, end]
}

fn next_distinct(points: &[RoutePoint], from: usize, forward: bool) -> Option<Pt> {
    let p = points[from];
    let mut i = from;
    loop {
        if forward {
            i += 1;
            if i >= points.len() {
                return None;
            }
        } else {
            if i == 0 {
                return None;
            }
            i -= 1;
        }
        let q = points[i];
        if q.x != p.x || q.y != p.y {
            return Some((q.x, q.y));
        }
    }
}

/// `endsOnOutlines`.
fn ends_on_outlines(prepared: &Prepared<'_>, laid: &mut LayoutModel) {
    let mut ends: HashMap<&str, Option<End>> = HashMap::new();
    for e in &prepared.edges {
        for id in [e.source.as_str(), e.target.as_str()] {
            if ends.contains_key(id) {
                continue;
            }
            let view = prepared.view(id);
            let node = laid.nodes.get(id);
            let group = laid.groups.get(id);
            let end = match (view, node) {
                (Some(view), Some(node)) => {
                    let drawn = grown_box(
                        Size {
                            width: view.w,
                            height: view.h,
                        },
                        Some(Size {
                            width: node.width,
                            height: node.height,
                        }),
                    );
                    Some(End {
                        bx: *node,
                        outline: shape_outline(
                            view.shape,
                            drawn.width,
                            drawn.height,
                            &prepared.pads,
                        ),
                        frame: false,
                    })
                }
                _ => group.map(|g| End {
                    bx: LayoutModelNode {
                        x: g.x,
                        y: g.y,
                        width: g.width,
                        height: g.height,
                    },
                    outline: frame_outline(g.width, g.height),
                    frame: true,
                }),
            };
            ends.insert(id, end);
        }
    }
    for e in &prepared.edges {
        let Some(route) = laid.edges.get(&e.id) else {
            continue;
        };
        let (Some(source), Some(target)) = (
            ends.get(e.source.as_str()).and_then(Option::as_ref),
            ends.get(e.target.as_str()).and_then(Option::as_ref),
        ) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        let points = if e.source != e.target && target.frame && within(&source.bx, &target.bx) {
            member_to_frame(source, &target.bx)
        } else if e.source != e.target && source.frame && within(&target.bx, &source.bx) {
            let mut p = member_to_frame(target, &source.bx);
            p.reverse();
            p
        } else {
            let mut points = route.points.clone();
            let last = points.len() - 1;
            points[0] = end_on_outline(points[0], next_distinct(&points, 0, true), source);
            points[last] =
                end_on_outline(points[last], next_distinct(&points, last, false), target);
            points
        };
        let route: LayoutModelEdge = LayoutModelEdge {
            points,
            ..route.clone()
        };
        laid.edges.set(&e.id, route);
    }
}

// ---- prepare -----------------------------------------------------------------------------------

/// A vertex or a collapsed flow drawn as a node, or a flow drawn as a frame.
pub(crate) struct View<'m> {
    pub id: &'m str,
    pub ast: &'m str,
    pub shape: AfShape,
    pub label: MeasuredLabel,
    pub w: f64,
    pub h: f64,
    pub dy: f64,
    pub style: Rc<CheckedStyle>,
    pub classes: &'m [String],
    pub parent: Option<&'m str>,
    pub vertex: Option<&'m AfVertex>,
    pub flow: Option<&'m AfFlow>,
    /// A frame's depth (0 at the top).
    pub depth: usize,
}

pub(crate) struct EdgeView<'m> {
    pub edge: &'m AfEdge,
    pub id: String,
    pub source: String,
    pub target: String,
    pub label: MeasuredLabel,
    pub style: Rc<CheckedStyle>,
    pub start: &'static str,
    pub end: &'static str,
    pub curve: EdgeCurve,
}

pub(crate) struct Prepared<'m> {
    pub graph: LayoutGraph,
    /// Frames, outermost first.
    pub groups: Vec<View<'m>>,
    pub nodes: Vec<View<'m>>,
    pub edges: Vec<EdgeView<'m>>,
    node_index: HashMap<&'m str, usize>,
    pub pads: Pads,
    /// `flowchart.subGraphTitleMargin.top`.
    pub title_margin_top: f64,
    pub title_top_margin: f64,
}

impl<'m> Prepared<'m> {
    pub(crate) fn view(&self, id: &str) -> Option<&View<'m>> {
        self.node_index.get(id).map(|&k| &self.nodes[k])
    }
}

/// `layoutDir`.
fn layout_dir(d: Option<&str>) -> Option<Dir> {
    Some(match d? {
        "TB" | "TD" => Dir::TB,
        "BT" => Dir::BT,
        "LR" => Dir::LR,
        "RL" => Dir::RL,
        _ => return None,
    })
}

fn section<'c>(config: &'c Map, key: &str) -> Option<&'c Map> {
    match config.get(key) {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    }
}

struct Measure<'c, 'm> {
    ctx: &'c RenderContext<'c>,
    font: FontKey,
    pads: Pads,
    wrap: f64,
    min_width: f64,
    always: bool,
    styles: StyleCache<'m>,
}

impl Measure<'_, '_> {
    fn label(&self, text: &str, markdown: bool, f: &FontKey, max: f64, bits: u32) -> MeasuredLabel {
        let source = label_source(text, markdown, self.always);
        layout_label(
            &source.text,
            f,
            max,
            &self.ctx.measurer,
            LabelOptions {
                markup: source.markup,
                style: bits,
                keep_words: !self.ctx.units.cells,
                inline: Some(&self.ctx.inline),
            },
        )
    }
}

/// `agentflowLength(key)`: the section's value, else the generated default.
fn agentflow_length(config: &Map, key: &str) -> f64 {
    static DEFAULTS: std::sync::OnceLock<Option<Value>> = std::sync::OnceLock::new();
    let default = match DEFAULTS.get_or_init(super::generated::agentflow_config_defaults) {
        Some(Value::Obj(m)) => m.get(key).and_then(Value::as_f64),
        _ => None,
    };
    config_length(section(config, "agentflow"), key, default)
        .or(default)
        .unwrap_or(0.0)
}

const NODE_CLASSES: [&str; 2] = ["default", "node"];

/// `prepareAgentflow`, then `ctx.layout` and `endsOnOutlines` (`layoutAgentflow`).
pub(crate) fn lay_out<'m>(
    model: &'m AgentflowModel,
    ctx: &'m RenderContext<'m>,
) -> (Prepared<'m>, LayoutModel) {
    let prepared = prepare(model, ctx);
    let mut laid = crate::v13::layout::plugin_layout(ctx, &prepared.graph)
        .unwrap_or_else(|| layout(&prepared.graph));
    if !ctx.units.cells {
        ends_on_outlines(&prepared, &mut laid);
    }
    (prepared, laid)
}

fn prepare<'m>(model: &'m AgentflowModel, ctx: &'m RenderContext<'m>) -> Prepared<'m> {
    let theme = &ctx.theme;
    let config = ctx.config;
    let flowchart = section(config, "flowchart");
    let pad = config_length(flowchart, "padding", Some(15.0)).unwrap_or(15.0);
    let margin = flowchart.and_then(|f| match f.get("subGraphTitleMargin") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    });
    let title_margin = (
        config_length(margin, "top", Some(0.0)).unwrap_or(0.0),
        config_length(margin, "bottom", Some(0.0)).unwrap_or(0.0),
    );
    let font = FontKey {
        family: theme.value("fontFamily"),
        size: theme.number("fontSize"),
        weight: 400.0,
    };
    let global_curve = config.str("curve");
    let own_curve = section(config, "agentflow")
        .and_then(|s| s.get("curve"))
        .and_then(Value::as_str);
    let curve = resolve_curve(
        &[model.default_interpolate.as_deref(), own_curve],
        global_curve,
        EdgeCurve::Rounded,
    );
    let units = ctx.units;
    let wrap = units.x_from_px(agentflow_length(config, "wrappingWidth"), 0.0);
    let m = Measure {
        ctx,
        font,
        pads: theme_pads(theme, pad),
        wrap: if wrap == 0.0 || wrap.is_nan() {
            units.builder.wrap_width
        } else {
            wrap
        },
        min_width: units.x_from_px(agentflow_length(config, "minNodeWidth"), 0.0),
        always: config.flag("markdownAlwaysOn") == Some(true),
        styles: StyleCache::new(
            model
                .classes
                .iter()
                .map(|c| (c.id.as_str(), c.styles.as_slice())),
        ),
    };
    let root_dir = layout_dir(Some(&model.direction)).unwrap_or(Dir::TB);
    let (mut groups, mut nodes) = node_views(model, &m);
    let group_index: HashMap<&str, usize> =
        groups.iter().enumerate().map(|(k, g)| (g.id, k)).collect();
    let is_frame = |p: Option<&'m String>| {
        p.map(String::as_str)
            .filter(|p| group_index.contains_key(p))
    };
    for view in &mut nodes {
        view.parent = is_frame(
            view.flow
                .and_then(|f| f.parent.as_ref())
                .or(view.vertex.and_then(|v| v.parent.as_ref())),
        );
    }
    for g in &mut groups {
        g.parent = is_frame(g.flow.and_then(|f| f.parent.as_ref()));
    }
    // `flowDir` and `depthOf`, memoised up the frame tree.
    let mut dirs: Vec<Option<Dir>> = vec![None; groups.len()];
    let mut depths: Vec<usize> = vec![0; groups.len()];
    for k in 0..groups.len() {
        let mut chain = Vec::new();
        let mut at = Some(k);
        let mut base = (root_dir, 0usize);
        while let Some(i) = at {
            if let Some(d) = dirs[i] {
                base = (d, depths[i]);
                break;
            }
            if chain.len() > groups.len() {
                break;
            }
            chain.push(i);
            at = groups[i].parent.and_then(|p| group_index.get(p).copied());
        }
        let (mut d, mut depth) = base;
        for &i in chain.iter().rev() {
            d = layout_dir(groups[i].flow.and_then(|f| f.dir.as_deref())).unwrap_or(d);
            depth += 1;
            dirs[i] = Some(d);
            depths[i] = depth;
        }
    }
    let flow_dir = |parent: Option<&str>| -> Dir {
        parent
            .and_then(|p| group_index.get(p))
            .and_then(|&k| dirs[k])
            .unwrap_or(root_dir)
    };
    for view in &mut nodes {
        measure_node(view, &m);
    }
    for (k, g) in groups.iter_mut().enumerate() {
        g.depth = depths[k].saturating_sub(1);
        let (f, bits) = text_style(&g.style, &m.font);
        let flow = g.flow.expect("a frame is a flow");
        g.label = m.label(
            &flow.title,
            flow.label_type == LabelType::Markdown,
            &f,
            f64::INFINITY,
            bits,
        );
    }
    // Spans read the flow direction before the frames are sorted.
    let spans: Vec<f64> = nodes
        .iter()
        .map(|n| shape_span(n.shape, n.w, n.h, sideways(flow_dir(n.parent))))
        .collect();
    groups.sort_by_key(|g| g.depth);
    let node_index: HashMap<&str, usize> =
        nodes.iter().enumerate().map(|(k, n)| (n.id, k)).collect();
    let edges = edge_views(model, &node_index, &groups, &m, curve, global_curve);
    let b = &units.builder;
    let (spacing, turned_spacing) = graph_spacing(
        ctx.units,
        root_dir,
        |k| Some(agentflow_length(config, k)),
        0.0,
    );
    let titles = GroupTitles::new(config, "agentflow", false, false);
    let title_room = if units.cells {
        0.0
    } else {
        title_margin.0 + title_margin.1
    };
    let mut graph = LayoutGraph {
        direction: root_dir,
        nodes: nodes
            .iter()
            .zip(&spans)
            .map(|(n, &span)| {
                layout_node(
                    n.id,
                    n.w,
                    n.h,
                    n.shape.name(),
                    n.parent,
                    (!units.cells).then_some(span),
                    n.vertex.and_then(|v| v.pin).filter(|_| !units.cells),
                    n.vertex.and_then(|v| v.metadata.as_ref()),
                )
            })
            .collect(),
        groups: groups
            .iter()
            .map(|g| {
                let flow = g.flow.expect("a frame is a flow");
                let mut group = LayoutGroup {
                    id: g.id.to_string(),
                    padding: group_padding(b, g.label.height > 0.0, title_room),
                    ..Default::default()
                };
                title_group(
                    &mut group,
                    Size {
                        width: g.label.width,
                        height: g.label.height,
                    },
                    if units.cells { None } else { titles.read(None) },
                );
                group.parent = g.parent.map(str::to_string);
                copy_placement(&mut group.placement, flow.metadata.as_ref());
                group.direction = layout_dir(flow.dir.as_deref());
                if let Some(Value::Str(a)) =
                    flow.metadata.as_ref().and_then(|md| md.get("algorithm"))
                {
                    group.algorithm = Some(a.clone());
                }
                group
            })
            .collect(),
        edges: edges
            .iter()
            .map(|e| {
                labelled_edge(
                    b,
                    &e.id,
                    &e.source,
                    &e.target,
                    Some(Size {
                        width: e.label.width,
                        height: e.label.height,
                    }),
                    e.edge.length.map_or(1.0, |l| l as f64),
                )
            })
            .collect(),
        spacing,
        turned_spacing,
        diagram_padding: Some(if units.cells {
            b.diagram_padding
        } else {
            js_max(0.0, agentflow_length(config, "diagramPadding"))
        }),
        routing: Some(if units.cells {
            EdgeRouting::Stepped
        } else {
            curve_routing(curve)
        }),
        metrics: Some(units.engine),
        grid: units.grid,
        head_room: Some(b.head_room),
        ..Default::default()
    };
    with_config_pins(&mut graph, config, |id| vec![id.to_string()]);
    let titled = model.title.as_deref().is_some_and(|t| !t.trim().is_empty());
    let title_top_margin = if titled {
        agentflow_length(config, "titleTopMargin")
    } else {
        25.0
    };
    Prepared {
        graph,
        groups,
        nodes,
        edges,
        node_index,
        pads: m.pads,
        title_margin_top: title_margin.0,
        title_top_margin,
    }
}

/// `nodeViews`: frames (unsorted) and nodes, not yet measured.
fn node_views<'m>(
    model: &'m AgentflowModel,
    m: &Measure<'_, 'm>,
) -> (Vec<View<'m>>, Vec<View<'m>>) {
    let mut groups: Vec<View<'m>> = Vec::new();
    let mut nodes: Vec<View<'m>> = Vec::new();
    let mut seen: HashMap<&'m str, ()> = HashMap::new();
    let blank = |id: &'m str, ast: &'m str, shape: AfShape, style, classes| View {
        id,
        ast,
        shape,
        label: MeasuredLabel::default(),
        w: 0.0,
        h: 0.0,
        dy: 0.0,
        style,
        classes,
        parent: None,
        vertex: None,
        flow: None,
        depth: 0,
    };
    for flow in &model.flows {
        if flow.collapsed_into.is_some() {
            continue;
        }
        let style = m
            .styles
            .style_of::<String>(&[], &flow.classes, Some(&flow.styles));
        let shape = if flow.collapsed {
            AfShape::CollapsedGroup
        } else {
            AfShape::Rounded
        };
        let mut view = blank(&flow.id, &flow.ast, shape, style, &flow.classes);
        view.flow = Some(flow);
        seen.insert(&flow.id, ());
        if flow.collapsed {
            nodes.push(view);
        } else {
            groups.push(view);
        }
    }
    for v in &model.vertices {
        if v.collapsed_into.is_some() || seen.contains_key(v.id.as_str()) {
            continue;
        }
        let style = m
            .styles
            .style_of(&NODE_CLASSES, &v.classes, Some(&v.styles));
        let mut view = blank(&v.id, &v.ast, v.shape, style, &v.classes);
        view.vertex = Some(v);
        seen.insert(&v.id, ());
        nodes.push(view);
    }
    (groups, nodes)
}

fn measure_node(view: &mut View<'_>, m: &Measure<'_, '_>) {
    let (f, bits) = text_style(&view.style, &m.font);
    let (text, ty) = match (view.vertex, view.flow) {
        (Some(v), _) => (v.text.as_str(), v.label_type),
        (None, Some(fl)) => (fl.title.as_str(), fl.label_type),
        _ => ("", LabelType::Text),
    };
    let keep = view.shape == AfShape::CollapsedGroup;
    view.label = m.label(text, ty == LabelType::Markdown, &f, m.wrap, bits);
    let lw = view.label.width;
    if m.ctx.units.cells {
        // A text-form box; an empty label keeps its row, so a side's mark never lands on a
        // corner.
        let pad = m.ctx.units.builder.node_pad;
        view.w = lw + 2.0 * (pad.0 + 1.0);
        view.h = (view.label.lines.len() as f64).max(1.0) + 2.0 * (pad.1 + 1.0);
        view.dy = 0.0;
        return;
    }
    let s = shape_size(
        view.shape,
        if lw > 0.0 && !keep {
            js_max(lw, m.min_width)
        } else {
            lw
        },
        view.label.height,
        &m.pads,
    );
    view.w = s.w;
    view.h = s.h;
    view.dy = s.dy;
}

/// `edgeViews`.
fn edge_views<'m>(
    model: &'m AgentflowModel,
    node_index: &HashMap<&'m str, usize>,
    groups: &[View<'m>],
    m: &Measure<'_, 'm>,
    curve: EdgeCurve,
    global_curve: Option<&str>,
) -> Vec<EdgeView<'m>> {
    let mut into: HashMap<&str, &str> = HashMap::new();
    for v in &model.vertices {
        if let Some(c) = &v.collapsed_into {
            into.insert(&v.id, c);
        }
    }
    for f in &model.flows {
        if let Some(c) = &f.collapsed_into {
            into.insert(&f.id, c);
        }
    }
    let frames: std::collections::HashSet<&str> = groups.iter().map(|g| g.id).collect();
    let drawn = |id: &str| node_index.contains_key(id) || frames.contains(id);
    let mut edges = Vec::with_capacity(model.edges.len());
    let mut ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in &model.edges {
        let source = into.get(e.start.as_str()).copied().unwrap_or(&e.start);
        let target = into.get(e.end.as_str()).copied().unwrap_or(&e.end);
        if !drawn(source) || !drawn(target) {
            continue;
        }
        if source == target && e.start != e.end {
            continue;
        }
        let mut id = e.id.clone();
        let mut n = 2;
        while ids.contains(&id) {
            id = format!("{}#{n}", e.id);
            n += 1;
        }
        ids.insert(id.clone());
        let (start, end) = match e.ty.as_str() {
            "arrow_open" => ("none", "none"),
            "arrow_cross" => ("none", "arrow_cross"),
            _ => ("none", "arrow_point"),
        };
        let own: Option<Vec<String>> = if model.default_style.is_some() || e.style.is_some() {
            let mut o = model.default_style.clone().unwrap_or_default();
            o.extend(e.style.iter().flatten().cloned());
            Some(o)
        } else {
            None
        };
        let style = m.styles.style_of::<String>(&[], &e.classes, own.as_deref());
        let (f, bits) = text_style(&style, &m.font);
        let label = m.label(
            &e.text,
            e.label_type == LabelType::Markdown,
            &f,
            m.ctx.units.builder.edge_wrap,
            bits,
        );
        let edge_curve = match &e.interpolate {
            Some(i) => resolve_curve(&[Some(i.as_str())], global_curve, EdgeCurve::Rounded),
            None => curve,
        };
        edges.push(EdgeView {
            edge: e,
            id,
            source: source.to_string(),
            target: target.to_string(),
            label,
            style,
            start,
            end,
            curve: edge_curve,
        });
    }
    edges
}
