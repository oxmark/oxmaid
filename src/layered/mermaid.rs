//! Mermaid's `layout: layered` glue (`layout-algorithms/layered/layoutData.ts`
//! and `render.ts`): the measured `LayoutData` → [`LayoutGraph`], the engine's
//! [`LayoutModel`] → positions and axis-tagged routes on the `LayoutData`,
//! and the route ends moved from the node boxes onto the drawn shapes.
//!
//! The drawing itself is the diagram renderers' (their ELK paint code), with
//! the edges drawn by [`super::route_path`].

use std::collections::HashMap;

use super::{
    Dir, LayoutEdge, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, Pad, RoutePoint, Routing,
};
use crate::elk::mermaid::{Bounds, LayoutData, Node, Outline, P};

/// Room around an edge label (`LABEL_W`, `LABEL_H`).
const LABEL_W: f64 = 12.0;
const LABEL_H: f64 = 4.0;
/// The room an arrowhead takes at an edge's head.
const HEAD_ROOM: f64 = 7.0;
/// Room between a subgraph's border and its content, and between its title
/// and its content.
const GROUP_PAD: f64 = 20.0;
const TITLE_GAP: f64 = 12.0;
/// v12's spacing defaults (`V12_SPACING`).
const NODE_SPACING: f64 = 50.0;
const RANK_SPACING: f64 = 50.0;
const EDGE_SPACING: f64 = 20.0;

/// `layered.edgeRouting`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum EdgeRouting {
    #[default]
    Rounded,
    Curved,
    Stepped,
    Straight,
}

impl EdgeRouting {
    /// The routing the diagram asks for; anything unknown uses rounded routes.
    pub(crate) fn from_config(value: Option<&str>) -> EdgeRouting {
        match value {
            Some("curved") => EdgeRouting::Curved,
            Some("stepped") => EdgeRouting::Stepped,
            Some("straight") => EdgeRouting::Straight,
            _ => EdgeRouting::Rounded,
        }
    }
}

/// `layered.lineHops`, as `normalizeLineHops` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineHops {
    Off,
    Arc,
    Gap,
}

impl LineHops {
    pub(crate) fn from_config(value: Option<&crate::config::Value>) -> LineHops {
        match value {
            Some(v) if v.as_bool() == Some(false) => LineHops::Off,
            Some(v) if v.as_str() == Some("gap") => LineHops::Gap,
            _ => LineHops::Arc,
        }
    }
}

/// The parts of the diagram's config the glue reads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Settings {
    /// `data.nodeSpacing` and `data.rankSpacing`.
    pub node_spacing: Option<f64>,
    pub rank_spacing: Option<f64>,
    /// `flowchart.nodeSpacing` and `flowchart.rankSpacing`.
    pub flowchart_node_spacing: Option<f64>,
    pub flowchart_rank_spacing: Option<f64>,
    /// `flowchart.subGraphTitleMargin`: top and bottom.
    pub title_margin: (f64, f64),
    pub routing: EdgeRouting,
}

impl Settings {
    /// The settings of a diagram's config, with its own `data.nodeSpacing`
    /// and `data.rankSpacing` (`None` where the renderer sets none).
    pub(crate) fn from_config(
        raw: Option<&crate::config::Value>,
        node_spacing: Option<f64>,
        rank_spacing: Option<f64>,
    ) -> Settings {
        // The glue reads numbers only (`size`).
        let num = |key: &str| match raw.and_then(|r| r.path(key)) {
            Some(crate::config::Value::Num(n)) => Some(*n),
            _ => None,
        };
        Settings {
            node_spacing,
            rank_spacing,
            flowchart_node_spacing: num("flowchart.nodeSpacing"),
            flowchart_rank_spacing: num("flowchart.rankSpacing"),
            title_margin: (
                num("flowchart.subGraphTitleMargin.top").unwrap_or(0.0),
                num("flowchart.subGraphTitleMargin.bottom").unwrap_or(0.0),
            ),
            routing: EdgeRouting::from_config(
                raw.and_then(|r| r.path("layered.edgeRouting"))
                    .and_then(|v| v.as_str()),
            ),
        }
    }
}

/// `conf.<key> || 50`, as the renderers set `data.nodeSpacing` and
/// `data.rankSpacing` (a string is kept, and `size` then drops it).
pub(crate) fn or_50(raw: Option<&crate::config::Value>, key: &str) -> Option<f64> {
    or_default(raw, key, 50.0)
}

/// `conf.<key> || default`, read as [`or_50`] reads it.
pub(crate) fn or_default(
    raw: Option<&crate::config::Value>,
    key: &str,
    default: f64,
) -> Option<f64> {
    match raw.and_then(|r| r.path(key)) {
        Some(crate::config::Value::Num(n)) if *n != 0.0 && !n.is_nan() => Some(*n),
        Some(crate::config::Value::Str(s)) if !s.is_empty() => None,
        _ => Some(default),
    }
}

/// The ELK config the line hops read, set from `layered.lineHops`
/// (`lineHops.ts`).
pub(crate) fn line_hops_config(
    raw: Option<&crate::config::Value>,
) -> crate::elk::mermaid::ElkConfig {
    use crate::elk::mermaid::OptValue;
    let hops = LineHops::from_config(raw.and_then(|r| r.path("layered.lineHops")));
    crate::elk::mermaid::ElkConfig {
        line_hops: Some(match hops {
            LineHops::Off => OptValue::Bool(false),
            LineHops::Gap => OptValue::str("gap"),
            LineHops::Arc => OptValue::str("arc"),
        }),
        ..crate::elk::mermaid::ElkConfig::default()
    }
}

/// `size`: a positive finite number, else 0.
fn size(value: Option<f64>) -> f64 {
    match value {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => 0.0,
    }
}

/// `size(a) || size(b) || default`.
fn spacing(a: Option<f64>, b: Option<f64>, default: f64) -> f64 {
    let a = size(a);
    if a != 0.0 {
        return a;
    }
    let b = size(b);
    if b != 0.0 {
        b
    } else {
        default
    }
}

/// `DIRS[String(dir).toUpperCase()]`.
fn parse_dir(dir: &str) -> Option<Dir> {
    match dir.to_ascii_uppercase().as_str() {
        "TB" | "TD" => Some(Dir::TB),
        "BT" => Some(Dir::BT),
        "LR" => Some(Dir::LR),
        "RL" => Some(Dir::RL),
        _ => None,
    }
}

/// `SPANS`: how much of the side edges meet may be shared out between edge
/// ends, for shapes narrower there than their box.
fn span(shape: &str, w: f64, h: f64, sideways: bool) -> Option<f64> {
    Some(match shape {
        "circle" | "circ" | "doublecircle" | "double-circle" | "dbl-circ" | "ellipse"
        | "diamond" | "diam" | "decision" | "question" | "sm-circ" | "small-circle" | "start"
        | "fr-circ" | "framed-circle" | "stop" | "f-circ" | "filled-circle" | "junction"
        | "cross-circ" | "crossed-circle" | "summary" | "stateStart" | "stateEnd" | "choice"
        | "cloud" | "bang" => (if sideways { h } else { w }) * 0.6,
        "stadium" | "terminal" | "pill" => {
            if sideways {
                h * 0.6
            } else {
                w - h
            }
        }
        "hexagon" | "hex" | "prepare" => {
            if sideways {
                h * 0.5
            } else {
                w - h / 2.0 - 12.0
            }
        }
        _ => return None,
    })
}

/// `toLayoutGroup`.
fn to_layout_group(n: &Node, s: &Settings, group_ids: &HashMap<&str, ()>) -> LayoutGroup {
    let (title_width, title_height) = n
        .label_bbox
        .map_or((0.0, 0.0), |b| (size(Some(b.width)), size(Some(b.height))));
    let titled = title_width > 0.0 && title_height > 0.0;
    LayoutGroup {
        id: n.id.clone(),
        parent: n
            .parent_id
            .as_ref()
            .filter(|p| group_ids.contains_key(p.as_str()))
            .cloned(),
        direction: n.dir.as_deref().and_then(parse_dir),
        padding: Pad {
            top: if titled {
                size(Some(s.title_margin.0)) + size(Some(s.title_margin.1)) + TITLE_GAP
            } else {
                GROUP_PAD
            },
            right: GROUP_PAD,
            bottom: GROUP_PAD,
            left: GROUP_PAD,
        },
        title: titled.then_some((title_width, title_height)),
    }
}

/// `checkNesting`: a subgraph inside one of its own descendants cannot be
/// drawn as nested boxes.
fn check_nesting(groups: &[LayoutGroup]) -> Result<(), String> {
    let parent_of: HashMap<&str, Option<&str>> = groups
        .iter()
        .map(|g| (g.id.as_str(), g.parent.as_deref()))
        .collect();
    // Each id is walked once: `Done` ids end in a root, `Path` ids are on the
    // walk in progress, so meeting one again is the first repeated id.
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        Path,
        Done,
    }
    let mut mark: HashMap<&str, Mark> = HashMap::with_capacity(parent_of.len());
    let mut path = Vec::new();
    for g in groups {
        if mark.contains_key(g.id.as_str()) {
            continue;
        }
        path.clear();
        let mut p = Some(g.id.as_str());
        while let Some(id) = p {
            match mark.get(id) {
                Some(Mark::Path) => {
                    return Err(format!("layered: subgraph '{id}' is nested inside itself"));
                }
                Some(Mark::Done) => break,
                None => {}
            }
            mark.insert(id, Mark::Path);
            path.push(id);
            p = parent_of.get(id).copied().flatten();
        }
        for id in &path {
            mark.insert(id, Mark::Done);
        }
    }
    Ok(())
}

/// `toLayoutGraph`: the engine's input for a measured `LayoutData`.
pub(crate) fn to_layout_graph(data: &LayoutData, s: &Settings) -> Result<LayoutGraph, String> {
    let direction = data
        .direction
        .as_deref()
        .and_then(parse_dir)
        .unwrap_or(Dir::TB);
    let sideways = matches!(direction, Dir::LR | Dir::RL);
    let group_ids: HashMap<&str, ()> = data
        .nodes
        .iter()
        .filter(|n| n.is_group)
        .map(|n| (n.id.as_str(), ()))
        .collect();
    let groups: Vec<LayoutGroup> = data
        .nodes
        .iter()
        .filter(|n| n.is_group)
        .map(|n| to_layout_group(n, s, &group_ids))
        .collect();
    check_nesting(&groups)?;
    let mut ids = group_ids.clone();
    let mut nodes = Vec::with_capacity(data.nodes.len() - groups.len());
    for n in data.nodes.iter().filter(|n| !n.is_group) {
        ids.insert(n.id.as_str(), ());
        let width = size(n.width);
        let height = size(n.height);
        nodes.push(LayoutNode {
            id: n.id.clone(),
            width,
            height,
            parent: n
                .parent_id
                .as_ref()
                .filter(|p| group_ids.contains_key(p.as_str()))
                .cloned(),
            span: n
                .shape
                .as_deref()
                .and_then(|shape| span(shape, width, height, sideways))
                .map(|v| v.max(0.0)),
        });
    }
    let mut edges = Vec::with_capacity(data.edges.len());
    for e in &data.edges {
        let (Some(start), Some(end)) = (e.start.as_deref(), e.end.as_deref()) else {
            continue;
        };
        if start.is_empty() || end.is_empty() || !ids.contains_key(start) || !ids.contains_key(end)
        {
            continue;
        }
        let minlen = size(e.render.minlen);
        let minlen = if minlen == 0.0 { 1.0 } else { minlen };
        let lw = size(e.width);
        let has_label = e.label.as_deref().is_some_and(|l| !l.trim().is_empty());
        edges.push(LayoutEdge {
            id: e.id.clone(),
            source: start.to_string(),
            target: end.to_string(),
            min_len: js_round(minlen).max(1.0),
            label: (has_label && lw > 0.0).then(|| (lw + LABEL_W, size(e.height) + LABEL_H)),
        });
    }
    let routing = match s.routing {
        // Rounded corners need the same right-angle tracks as stepped routes.
        EdgeRouting::Rounded | EdgeRouting::Stepped => Routing::Stepped,
        EdgeRouting::Curved => Routing::Curved,
        EdgeRouting::Straight => Routing::Straight,
    };
    Ok(LayoutGraph {
        direction,
        nodes,
        edges,
        groups,
        spacing: (
            spacing(s.node_spacing, s.flowchart_node_spacing, NODE_SPACING),
            spacing(s.rank_spacing, s.flowchart_rank_spacing, RANK_SPACING),
            EDGE_SPACING,
        ),
        // Mermaid's renderers add the padding themselves.
        diagram_padding: Some(0.0),
        routing: Some(routing),
        head_room: Some(HEAD_ROOM),
        available_width: None,
    })
}

/// JavaScript's `Math.round`.
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// `drawnCurve`: the curve an edge is drawn with, so each routing reads as
/// its name.
fn drawn_curve(mode: EdgeRouting, curve: Option<String>) -> Option<String> {
    match mode {
        EdgeRouting::Rounded => Some("rounded".into()),
        EdgeRouting::Straight => Some("linear".into()),
        EdgeRouting::Stepped => match curve.as_deref() {
            Some("step" | "stepBefore" | "stepAfter") => curve,
            _ => Some("step".into()),
        },
        EdgeRouting::Curved => curve,
    }
}

/// The routes of the laid out edges, by `LayoutData` edge.
pub(crate) type Routes = Vec<Option<Vec<RoutePoint>>>;

/// `applyLayoutModel`: writes the engine's positions, routes and label
/// centres back onto the `LayoutData`; the routes keep their axis tags in the
/// returned list (and lose them in `edge.points`).
pub(crate) fn apply_layout_model(
    data: &mut LayoutData,
    model: &LayoutModel,
    mode: EdgeRouting,
) -> Routes {
    let nodes: HashMap<&str, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.as_str(), i))
        .collect();
    let groups: HashMap<&str, usize> = model
        .groups
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.as_str(), i))
        .collect();
    for n in &mut data.nodes {
        if let Some(&i) = nodes.get(n.id.as_str()) {
            let placed = &model.nodes[i].1;
            n.x = Some(placed.x);
            n.y = Some(placed.y);
            continue;
        }
        // Clusters are sized by the engine.
        if let Some(&i) = groups.get(n.id.as_str()).filter(|_| n.is_group) {
            let b = &model.groups[i].1.bbox;
            n.x = Some(b.x);
            n.y = Some(b.y);
            n.width = Some(b.width);
            n.height = Some(b.height);
        }
    }
    let edges: HashMap<&str, usize> = model
        .edges
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (id.as_str(), i))
        .collect();
    data.edges
        .iter_mut()
        .map(|e| {
            let &i = edges.get(e.id.as_str())?;
            let routed = &model.edges[i].1;
            e.points = Some(routed.points.iter().map(|p| P::new(p.x, p.y)).collect());
            e.curve = drawn_curve(mode, e.curve.take());
            if let Some((x, y)) = routed.label {
                e.x = Some(x);
                e.y = Some(y);
            }
            Some(routed.points.clone())
        })
        .collect()
}

/// A drawn node's centre, size and outline.
#[derive(Clone, Copy)]
struct Shape<'a> {
    b: Bounds,
    outline: &'a Outline,
}

impl Shape<'_> {
    fn of(n: &Node) -> Option<Shape<'_>> {
        let (x, y) = (n.x?, n.y?);
        if n.is_group || !n.outline.is_some() || !x.is_finite() || !y.is_finite() {
            return None;
        }
        Some(Shape {
            b: Bounds {
                x,
                y,
                width: n.width.unwrap_or(f64::NAN),
                height: n.height.unwrap_or(f64::NAN),
            },
            outline: &n.outline,
        })
    }
    fn intersect(&self, p: P) -> P {
        self.outline
            .intersect(self.b, p)
            .unwrap_or(P::new(self.b.x, self.b.y))
    }
    fn width(&self) -> f64 {
        size(Some(self.b.width))
    }
    fn height(&self) -> f64 {
        size(Some(self.b.height))
    }
}

/// `inside`: whether `p` lies inside the shape, asking its `intersect` where
/// the outline is on the ray from the centre through `p`.
fn inside(n: Shape, p: P) -> bool {
    let d = crate::jsmath::hypot(p.x - n.b.x, p.y - n.b.y);
    if d < 1e-6 {
        return true;
    }
    let o = n.intersect(p);
    let r = crate::jsmath::hypot(o.x - n.b.x, o.y - n.b.y);
    r.is_finite() && d <= r + 1e-6
}

/// `onOutline`: moves a route end from the node's box onto its outline,
/// square to the box side it sits on.
fn on_outline(n: Shape, end: RoutePoint) -> RoutePoint {
    let on_top_or_bottom = ((end.y - n.b.y).abs() - n.height() / 2.0).abs() < 0.5;
    let on_left_or_right = ((end.x - n.b.x).abs() - n.width() / 2.0).abs() < 0.5;
    if !on_top_or_bottom && !on_left_or_right {
        return end;
    }
    if let Some(met) = first_met(n, end, on_top_or_bottom) {
        return met;
    }
    let at = P::new(end.x, end.y);
    if inside(n, at) {
        return end;
    }
    // Towards the centre line, from the box side.
    let to = if on_top_or_bottom {
        P::new(end.x, n.b.y)
    } else {
        P::new(n.b.x, end.y)
    };
    if !inside(n, to) {
        // The port lies outside the shape altogether: meet the outline on
        // the way to the centre.
        let o = n.intersect(at);
        return if o.x.is_finite() && o.y.is_finite() {
            RoutePoint {
                x: o.x,
                y: o.y,
                h: end.h,
            }
        } else {
            end
        };
    }
    let (mut outside, mut within) = (0.0, 1.0);
    for _ in 0..40 {
        let t = (outside + within) / 2.0;
        let p = P::new(end.x + (to.x - end.x) * t, end.y + (to.y - end.y) * t);
        if inside(n, p) {
            within = t;
        } else {
            outside = t;
        }
    }
    RoutePoint {
        x: end.x + (to.x - end.x) * within,
        y: end.y + (to.y - end.y) * within,
        h: end.h,
    }
}

/// `firstMet`: where the route, carried on along the flow from its end on
/// the box side, first meets the outline.
fn first_met(n: Shape, end: RoutePoint, on_top_or_bottom: bool) -> Option<RoutePoint> {
    // The same point on the box's opposite side.
    let far = if on_top_or_bottom {
        P::new(end.x, 2.0 * n.b.y - end.y)
    } else {
        P::new(2.0 * n.b.x - end.x, end.y)
    };
    let o = n
        .outline
        .intersect_from(n.b, P::new(end.x, end.y), far)
        .unwrap_or(P::new(n.b.x, n.b.y));
    if !o.x.is_finite() || !o.y.is_finite() {
        return None;
    }
    // No crossing at all comes back as the node itself, its centre.
    if o.x == n.b.x && o.y == n.b.y {
        return None;
    }
    let on_route = if on_top_or_bottom {
        (o.x - end.x).abs() < 0.5
    } else {
        (o.y - end.y).abs() < 0.5
    };
    let in_box = (o.x - n.b.x).abs() <= n.width() / 2.0 + 0.5
        && (o.y - n.b.y).abs() <= n.height() / 2.0 + 0.5;
    if !on_route || !in_box {
        return None;
    }
    // Only moved along the flow.
    Some(if on_top_or_bottom {
        RoutePoint { y: o.y, ..end }
    } else {
        RoutePoint { x: o.x, ..end }
    })
}

/// `clipRouteEnds`: moves each route's ends from the bounding box onto the
/// shape outline.
pub(crate) fn clip_route_ends(data: &mut LayoutData, routes: &mut Routes) {
    let by_id: HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let shape = |id: Option<&str>| {
        by_id
            .get(id.unwrap_or(""))
            .and_then(|&i| Shape::of(&data.nodes[i]))
    };
    for (e, route) in data.edges.iter_mut().zip(routes.iter_mut()) {
        let Some(points) = route.as_mut().filter(|p| p.len() >= 2) else {
            continue;
        };
        let last = points.len() - 1;
        if let Some(src) = shape(e.start.as_deref()) {
            points[0] = on_outline(src, points[0]);
        }
        if let Some(dst) = shape(e.end.as_deref()) {
            points[last] = on_outline(dst, points[last]);
        }
        if let Some(p) = e.points.as_mut() {
            p[0] = P::new(points[0].x, points[0].y);
            p[last] = P::new(points[last].x, points[last].y);
        }
    }
}

/// A stand-in for the engine.
#[cfg(test)]
pub(crate) type Engine = Box<dyn Fn(&LayoutGraph) -> Result<LayoutModel, String>>;

#[cfg(test)]
thread_local! {
    /// Test hook: stands in for the engine (the recorded JS models).
    pub(crate) static ENGINE: std::cell::RefCell<Option<Engine>> =
        const { std::cell::RefCell::new(None) };
}

fn engine(graph: &LayoutGraph) -> Result<LayoutModel, String> {
    #[cfg(test)]
    {
        let hooked = ENGINE.with(|e| e.borrow().as_ref().map(|f| f(graph)));
        if let Some(result) = hooked {
            return result;
        }
    }
    super::layered(graph)
}

/// The routes of [`run`] as `insertEdge` draws them, by `LayoutData` edge.
pub(crate) fn routed_edges(
    data: &LayoutData,
    routes: Routes,
) -> Vec<Option<super::route_path::RoutedEdge>> {
    routes
        .into_iter()
        .zip(&data.edges)
        .map(|(route, e)| {
            route.map(|route| {
                super::route_path::RoutedEdge::new(
                    route,
                    e.curve.as_deref(),
                    e.arrow_type_start.as_deref(),
                    e.arrow_type_end.as_deref(),
                )
            })
        })
        .collect()
}

/// `runLayeredLayoutCore`: translate, run the engine, write back, and put the
/// route ends on the shapes. `Err` where Mermaid falls back to dagre.
pub(crate) fn run(data: &mut LayoutData, s: &Settings) -> Result<Routes, String> {
    let graph = to_layout_graph(data, s)?;
    let model = engine(&graph)?;
    let mut routes = apply_layout_model(data, &model, s.routing);
    clip_route_ends(data, &mut routes);
    Ok(routes)
}

/// `render.ts` `paintOrder`: the indices of `nodes` as they are painted,
/// every subgraph before the subgraphs inside it (outermost first, ties in
/// data order), then the other nodes in data order.
pub(crate) fn paint_order(nodes: &[Node]) -> Vec<usize> {
    let parent_of: HashMap<&str, Option<&str>> = nodes
        .iter()
        .filter(|n| n.is_group)
        .map(|n| (n.id.as_str(), n.parent_id.as_deref()))
        .collect();
    let depth = group_depths(&parent_of);
    let mut groups: Vec<(usize, usize)> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.is_group)
        .map(|(i, n)| (depth[n.id.as_str()], i))
        .collect();
    groups.sort_unstable();
    let mut order: Vec<usize> = Vec::with_capacity(nodes.len());
    order.extend(groups.into_iter().map(|(_, i)| i));
    order.extend((0..nodes.len()).filter(|&i| !nodes[i].is_group));
    order
}

/// How many distinct subgraphs lie above each subgraph: its parent chain
/// followed while the parent is a subgraph, stopping before the first id met
/// twice (a subgraph nested inside itself). Each id is walked once.
fn group_depths<'a>(parent_of: &HashMap<&'a str, Option<&'a str>>) -> HashMap<&'a str, usize> {
    let mut depth: HashMap<&str, usize> = HashMap::with_capacity(parent_of.len());
    // Where each id of the walk in progress sits on it.
    let mut on_path: HashMap<&str, usize> = HashMap::new();
    let mut path: Vec<&str> = Vec::new();
    for &start in parent_of.keys() {
        if depth.contains_key(start) {
            continue;
        }
        path.clear();
        on_path.clear();
        let mut p = Some(start);
        // The depth of the id the walk ended on, or the first id of a cycle.
        let mut below = None;
        let mut cycle_at = None;
        while let Some(id) = p.filter(|q| parent_of.contains_key(q)) {
            if let Some(&d) = depth.get(id) {
                below = Some(d);
                break;
            }
            if let Some(&at) = on_path.get(id) {
                cycle_at = Some(at);
                break;
            }
            on_path.insert(id, path.len());
            path.push(id);
            p = parent_of.get(id).copied().flatten();
        }
        let mut end = path.len();
        if let Some(at) = cycle_at {
            // Every subgraph on the cycle sees the whole cycle above it.
            for &id in &path[at..] {
                depth.insert(id, end - at - 1);
            }
            below = Some(end - at - 1);
            end = at;
        }
        let first = below.map_or(0, |d| d + 1);
        for (d, &id) in (first..).zip(path[..end].iter().rev()) {
            depth.insert(id, d);
        }
    }
    depth
}

#[cfg(test)]
mod nesting_tests {
    use super::*;

    #[test]
    fn group_depths_stop_before_a_repeated_subgraph() {
        // a <- b <- c, a cycle d -> e -> f -> d with g below f, and h whose
        // parent is not a subgraph.
        let parent_of: HashMap<&str, Option<&str>> = [
            ("a", None),
            ("b", Some("a")),
            ("c", Some("b")),
            ("d", Some("e")),
            ("e", Some("f")),
            ("f", Some("d")),
            ("g", Some("f")),
            ("h", Some("node")),
            ("s", Some("s")),
        ]
        .into_iter()
        .collect();
        let depth = group_depths(&parent_of);
        let want = [
            ("a", 0),
            ("b", 1),
            ("c", 2),
            ("d", 2),
            ("e", 2),
            ("f", 2),
            ("g", 3),
            ("h", 0),
            ("s", 0),
        ];
        for (id, d) in want {
            assert_eq!(depth[id], d, "{id}");
        }
    }

    #[test]
    fn check_nesting_names_the_first_repeated_subgraph() {
        let group = |id: &str, parent: Option<&str>| LayoutGroup {
            id: id.into(),
            parent: parent.map(Into::into),
            direction: None,
            padding: Pad {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            },
            title: None,
        };
        let ok = [
            group("a", None),
            group("b", Some("a")),
            group("c", Some("b")),
        ];
        assert_eq!(check_nesting(&ok), Ok(()));
        let looped = [
            group("a", None),
            group("x", Some("y")),
            group("y", Some("z")),
            group("z", Some("y")),
        ];
        assert_eq!(
            check_nesting(&looped),
            Err("layered: subgraph 'y' is nested inside itself".to_string())
        );
    }
}
