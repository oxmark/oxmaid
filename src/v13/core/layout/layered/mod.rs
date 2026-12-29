//! Ports `packages/core/src/layout/layered/index.ts` (Mermaid 13.0.0): the
//! `layered` engine, [`LayoutGraph`] → [`LayoutModel`], over the compound
//! layout of [`compound`] and the flat layered layout of [`mod@layered`].
//!
//! The grid mode (`graph.grid`, character cells for the text output) is in
//! [`grid`].

// The port indexes parallel arrays as the original does, to keep the two diffable.
#![allow(clippy::needless_range_loop)]

pub(crate) mod compound;
pub(crate) mod compound_layer;
pub(crate) mod compound_levels;
pub(crate) mod compound_own;
pub(crate) mod compound_place;
pub(crate) mod crossings;
pub(crate) mod end_markers;
pub(crate) mod grid;
#[allow(clippy::module_inception)]
pub(crate) mod layered;
pub(crate) mod ports;
pub(crate) mod sides;
pub(crate) mod titles;

use super::types::{
    Dir, EdgeRouting, LayoutEdge, LayoutError, LayoutGraph, LayoutGroup, LayoutModel,
    LayoutModelEdge, LayoutModelGroup, LayoutModelNode, Point, RoutePoint, Side, Size,
};
use super::units::LayoutMetrics;
use compound::{cnode, compound_layout, inherit_crossed_directions, CEdge, CNode, EndRoom};
use end_markers::{hits, marker_rect, outward, rect_of, Rect};
use layered::{jmax, LayeredOptions};
use ports::{grow, misfits, plan_ports, port_ends, Plans, Sides};

/// Tight layouts (`availableWidth`): node and rank spacing and group padding
/// are scaled by these.
const TIGHT_NODE: f64 = 0.5;
const TIGHT_RANK: f64 = 0.75;
const TIGHT_PAD: f64 = 0.6;

/// The `layered` engine.
pub(crate) fn layered(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    check(graph)?;
    let m = graph.metrics.unwrap_or_default();
    let available = graph.available_width;
    let across = tighten(graph, graph.direction);
    let fits = |w: f64| match available {
        None => true,
        #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN widths do not wrap
        Some(a) => !(a > 0.0) || w <= a,
    };
    if fits(across.width) {
        return Ok(across);
    }
    let available = available.unwrap_or(0.0);
    if !graph.direction.runs_across() || available >= m.turn_breakpoint {
        return Ok(across);
    }
    let down = match graph.turned_spacing {
        Some(spacing) => {
            let turned = LayoutGraph {
                spacing,
                ..graph.clone()
            };
            tighten(&turned, Dir::TB)
        }
        None => tighten(graph, Dir::TB),
    };
    Ok(if down.width < across.width {
        down
    } else {
        across
    })
}

/// Lays out with room to spare, and tightly instead when that does not fit
/// and tight is narrower.
fn tighten(graph: &LayoutGraph, dir: Dir) -> LayoutModel {
    let loose = grown(graph, dir, false);
    match graph.available_width {
        Some(a) if a > 0.0 && loose.width > a => {}
        _ => return loose,
    }
    let tight = grown(graph, dir, true);
    if tight.width < loose.width {
        tight
    } else {
        loose
    }
}

fn finite(value: f64, what: &dyn Fn() -> String) -> Result<(), LayoutError> {
    if !value.is_finite() || value < 0.0 {
        return Err(LayoutError::new(format!(
            "layout: {} must be a finite number >= 0, got {}",
            what(),
            crate::v13::core::layout::js_number(value)
        )));
    }
    Ok(())
}

/// The input check of `layered` (`check` in index.ts).
pub(crate) fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let mut ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for n in &graph.nodes {
        if !ids.insert(&n.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate node id '{}'",
                n.id
            )));
        }
        finite(n.width, &|| format!("width of node '{}'", n.id))?;
        finite(n.height, &|| format!("height of node '{}'", n.id))?;
        if let Some(s) = n.span {
            finite(s, &|| format!("span of node '{}'", n.id))?;
        }
        if let Some(a) = n.anchor_y {
            finite(a, &|| format!("anchorY of node '{}'", n.id))?;
            if a > n.height {
                return Err(LayoutError::new(format!(
                    "layout: anchorY of node '{}' lies below its box",
                    n.id
                )));
            }
        }
    }
    for g in &graph.groups {
        if !ids.insert(&g.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate group id '{}'",
                g.id
            )));
        }
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, &|| format!("padding of group '{}'", g.id))?;
        }
        if let Some(t) = g.title {
            finite(t.width, &|| format!("title width of group '{}'", g.id))?;
            finite(t.height, &|| format!("title height of group '{}'", g.id))?;
        }
    }
    let mut edges: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for e in &graph.edges {
        if !edges.insert(&e.id) {
            return Err(LayoutError::new(format!(
                "layout: duplicate edge id '{}'",
                e.id
            )));
        }
        if !ids.contains(e.source.as_str()) {
            return Err(LayoutError::new(format!(
                "layout: edge '{}' has unknown source '{}'",
                e.id, e.source
            )));
        }
        if !ids.contains(e.target.as_str()) {
            return Err(LayoutError::new(format!(
                "layout: edge '{}' has unknown target '{}'",
                e.id, e.target
            )));
        }
        finite(e.min_len, &|| format!("minLen of edge '{}'", e.id))?;
        if let Some(l) = e.label {
            finite(l.width, &|| format!("label width of edge '{}'", e.id))?;
            finite(l.height, &|| format!("label height of edge '{}'", e.id))?;
        }
    }
    let s = graph.spacing;
    finite(s.node, &|| "spacing.node".into())?;
    finite(s.rank, &|| "spacing.rank".into())?;
    finite(s.edge, &|| "spacing.edge".into())?;
    if let Some(p) = graph.diagram_padding {
        finite(p, &|| "diagramPadding".into())?;
    }
    if let Some(h) = graph.head_room {
        finite(h, &|| "headRoom".into())?;
    }
    if let Some(g) = graph.grid {
        if g != 1.0 {
            return Err(LayoutError::new(format!(
                "layout: grid must be 1 (character cells), got {}",
                crate::v13::core::layout::js_number(g)
            )));
        }
    }
    Ok(())
}

/// Lays out the graph and places the edge-end labels.
fn grown(graph: &LayoutGraph, dir: Dir, tight: bool) -> LayoutModel {
    let mut first = run(graph, dir, tight, None);
    if graph.grid.is_some() {
        let (grown, mut model) = grid::grow_on_grid(graph, first, |g| run(g, dir, tight, None));
        end_labels(grown.as_ref().unwrap_or(graph), &mut model, 1.0);
        return model;
    }
    titles::clear_titles(graph, &mut first);
    end_labels(graph, &mut first, 0.0);
    first
}

/// The room along an edge before an end label (D102).
fn before(graph: &LayoutGraph, e: &LayoutEdge, head: bool) -> f64 {
    let marker = (if head { e.end_marker } else { e.start_marker }).map_or(0.0, |m| m.length);
    graph.metrics.unwrap_or_default().end_label_along
        + jmax(
            marker,
            if head {
                graph.head_room.unwrap_or(0.0)
            } else {
                0.0
            },
        )
}

/// The engine's edge for `e` from item `src` to `dst` (`toCEdge`).
fn to_cedge(
    graph: &LayoutGraph,
    e: &LayoutEdge,
    (src, dst): (usize, usize),
    gap: f64,
    plan: Option<&[Option<ports::PortPlan>; 2]>,
) -> CEdge {
    let mut ce = CEdge::new(src, dst);
    ce.minlen = jmax(1.0, crate::v13::core::layout::js_round(e.min_len));
    ce.label_w = e.label.map_or(0.0, |l| l.width);
    ce.label_h = e.label.map_or(0.0, |l| l.height);
    if let Some(h) = e.heads {
        ce.heads = Some(u8::from(h.target) | (2 * u8::from(h.source)));
    }
    if let Some(p) = plan {
        ce.src_dx = p[0].map(|p| p.dx);
        ce.dst_dx = p[1].map(|p| p.dx);
    }
    if let Some(s) = e.start_label {
        ce.start = Some(EndRoom {
            width: s.width,
            height: s.height,
            along: before(graph, e, false) + gap,
        });
    }
    if let Some(s) = e.end_label {
        ce.end = Some(EndRoom {
            width: s.width,
            height: s.height,
            along: before(graph, e, true) + gap,
        });
    }
    ce
}

/// A group's title band (`titleBand`): sets the group's padding above and
/// below, and returns the padding the title sits in.
fn title_band(g: &LayoutGroup, c: &mut CNode, pad_top: f64, pad_bottom: f64, cell: f64) -> f64 {
    let title_h = g.title.map_or(0.0, |t| t.height);
    let at = g.title_position;
    c.title_low = at.is_some_and(|p| p.low());
    c.title_side = at.map_or(0.0, |p| p.align() as f64);
    c.pad_top = pad_top + if c.title_low { 0.0 } else { title_h } + cell;
    c.pad_bottom = pad_bottom + if c.title_low { title_h } else { 0.0 } + cell;
    if c.title_low {
        pad_bottom
    } else {
        pad_top
    }
}

/// The groups as laid out; each group's model is also added to `boxes`.
fn group_models(
    graph: &LayoutGraph,
    cgroups: &[CNode],
    bands: &[f64],
    pad: f64,
    boxes: &mut Vec<LayoutModelNode>,
) -> super::types::IdMap<LayoutModelGroup> {
    let mut groups = super::types::IdMap::with_capacity(graph.groups.len());
    for (j, g) in graph.groups.iter().enumerate() {
        let c = &cgroups[j];
        let x = c.x + pad;
        let y = c.y + pad;
        let Size { width, height } = g.title.unwrap_or_default();
        let title = Point {
            x: x + c.title_side * (c.w / 2.0 - c.pad_x - width / 2.0),
            y: y + (if c.title_low { 1.0 } else { -1.0 })
                * (c.h / 2.0 - bands[j] / 2.0 - height / 2.0),
        };
        groups.set(
            &g.id,
            LayoutModelGroup {
                x,
                y,
                width: c.w,
                height: c.h,
                title,
            },
        );
        boxes.push(LayoutModelNode {
            x,
            y,
            width: c.w,
            height: c.h,
        });
    }
    groups
}

/// Reserves the room of a self-loop on its node (`reserveLoop`).
fn reserve_loop(c: &mut CNode, below: bool, label: f64, round: bool, far: bool, m: &LayoutMetrics) {
    let room = m.r#loop + if label > 0.0 { label + m.loop_gap } else { 0.0 };
    let shift = (if far { -room } else { room }) / 2.0;
    if below && round {
        c.loop_h += 2.0 * room;
    } else if round {
        c.loop_w += 2.0 * room;
    } else if below {
        c.h += room;
        c.bias_y += shift;
    } else {
        c.w += room;
        c.bias_x += shift;
    }
}

/// The direction of the nearest group around node `i` that names one.
fn direction_of(cnodes: &[CNode], i: usize) -> Option<Dir> {
    let mut dir = None;
    let mut p = cnodes[i].parent;
    let mut steps = 0;
    while p >= 0 && dir.is_none() && steps < cnodes.len() {
        dir = cnodes[p as usize].dir;
        p = cnodes[p as usize].parent;
        steps += 1;
    }
    dir
}

/// The graph's nodes, then its groups, as the compound layout takes them,
/// the place of each id among them, and the band each group's title sits in.
fn compound_nodes(
    graph: &LayoutGraph,
    tight: bool,
) -> (Vec<CNode>, std::collections::HashMap<&str, usize>, Vec<f64>) {
    // On the grid the frame takes a cell of its own, and the padding is blank cells inside it.
    let cell = if graph.grid.is_some() { 1.0 } else { 0.0 };
    let pad = |v: f64| scaled(graph, v, if tight { TIGHT_PAD } else { 1.0 });
    let node_count = graph.nodes.len();
    let mut index: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::with_capacity(node_count + graph.groups.len());
    let mut cnodes: Vec<CNode> = Vec::with_capacity(node_count + graph.groups.len());
    for (i, n) in graph.nodes.iter().enumerate() {
        index.insert(&n.id, i);
        let mut c = cnode(n.width, n.height);
        c.seq = i as f64;
        cnodes.push(c);
    }
    let mut bands = Vec::with_capacity(graph.groups.len());
    for (j, g) in graph.groups.iter().enumerate() {
        index.insert(&g.id, node_count + j);
        let mut c = cnode(0.0, 0.0);
        c.is_group = true;
        c.dir = g.direction;
        c.pad_x = pad(jmax(g.padding.left, g.padding.right)) + cell;
        let pad_bottom = pad(g.padding.bottom);
        bands.push(title_band(g, &mut c, pad(g.padding.top), pad_bottom, cell));
        c.min_w = g.title.map_or(0.0, |t| t.width) + 2.0 * c.pad_x;
        c.seq = (node_count + j) as f64;
        c.span = f64::INFINITY;
        cnodes.push(c);
    }
    let parent_of = |id: Option<&String>| -> i32 {
        match id.and_then(|id| index.get(id.as_str())) {
            Some(&p) if p >= node_count => p as i32,
            _ => -1,
        }
    };
    for (i, n) in graph.nodes.iter().enumerate() {
        cnodes[i].parent = parent_of(n.parent.as_ref());
    }
    for (j, g) in graph.groups.iter().enumerate() {
        cnodes[node_count + j].parent = parent_of(g.parent.as_ref());
    }
    (cnodes, index, bands)
}

/// The self-loops of each node: side (2 below, 1 beside), count, how many
/// placed, and how far out those placed on each side reach.
struct Loops {
    side: Vec<u8>,
    count: Vec<i32>,
    seen: Vec<i32>,
    used: Vec<f64>,
}

/// A length scaled for a tight layout; on the grid it stays whole cells (`Scaled`).
fn scaled(graph: &LayoutGraph, v: f64, scale: f64) -> f64 {
    if graph.grid.is_some() && scale != 1.0 {
        grid::scale(v, scale)
    } else {
        v * scale
    }
}

fn layered_options(graph: &LayoutGraph, tight: bool, m: &LayoutMetrics) -> LayeredOptions {
    let routing = graph.routing.unwrap_or_default();
    // On the grid every edge runs at right angles on tracks, whatever routing asks (D78).
    let on_grid = graph.grid.is_some();
    LayeredOptions {
        node_sep: scaled(
            graph,
            graph.spacing.node,
            if tight { TIGHT_NODE } else { 1.0 },
        ),
        edge_sep: graph.spacing.edge,
        rank_sep: scaled(
            graph,
            graph.spacing.rank,
            if tight { TIGHT_RANK } else { 1.0 },
        ),
        port_sep: m.port_sep,
        tracks: routing == EdgeRouting::Stepped || on_grid,
        straight: routing == EdgeRouting::Straight && !on_grid,
        apart: false,
        head_room: graph.head_room.unwrap_or(0.0),
        groups: None,
        order_only: false,
        metrics: *m,
        grid: on_grid,
    }
}

/// A compound route (x, y, axis triples) as route points, moved by `pad`.
fn compound_route(route: &[f64], pad: f64) -> Vec<RoutePoint> {
    let mut points = Vec::with_capacity(route.len() / 3);
    let mut p = 0;
    while p + 2 < route.len() {
        points.push(RoutePoint {
            x: route[p] + pad,
            y: route[p + 1] + pad,
            h: route[p + 2] == 1.0,
        });
        p += 3;
    }
    points
}

/// Lays the graph out; `again` holds the sides of the facing ports when a
/// layout put one on the wrong side, and how many more tries are left (D841).
fn run(
    graph: &LayoutGraph,
    root_dir: Dir,
    tight: bool,
    again: Option<(Sides, u32)>,
) -> LayoutModel {
    let m = graph.metrics.unwrap_or_default();
    let on_grid = graph.grid.is_some();
    let node_count = graph.nodes.len();
    let (mut cnodes, index, bands) = compound_nodes(graph, tight);
    let ends: Vec<(usize, usize)> = graph
        .edges
        .iter()
        .map(|e| (index[e.source.as_str()], index[e.target.as_str()]))
        .collect();
    if on_grid {
        grid::room_for_members(&mut cnodes, &ends);
    }
    inherit_crossed_directions(&mut cnodes, &ends);

    let dirs: Vec<Dir> = (0..cnodes.len())
        .map(|i| direction_of(&cnodes, i).unwrap_or(root_dir))
        .collect();
    let dir_of = |i: usize| dirs[i];
    let sideways = |i: usize| dirs[i].runs_across();
    let plans: Option<Plans> = if on_grid {
        None
    } else {
        let cn = &mut cnodes;
        let mut widen = |i: usize, room: f64| {
            let n = &graph.nodes[i];
            if sideways(i) {
                cn[i].h = jmax(cn[i].h, n.height + 2.0 * room);
            } else {
                cn[i].w = jmax(cn[i].w, n.width + 2.0 * room);
            }
        };
        plan_ports(
            graph,
            &ends,
            &dir_of,
            &m,
            &mut widen,
            again.as_ref().map(|a| &a.0),
        )
    };
    for (i, n) in graph.nodes.iter().enumerate() {
        cnodes[i].span = n.span.unwrap_or_else(|| {
            jmax(
                0.0,
                (if sideways(i) { n.height } else { n.width }) - 2.0 * m.corner,
            )
        });
    }

    let mut loops: Option<Loops> = None;
    let mut cedges: Vec<CEdge> = Vec::with_capacity(graph.edges.len());
    for (k, e) in graph.edges.iter().enumerate() {
        let (src, dst) = ends[k];
        if src == dst {
            let l = loops.get_or_insert_with(|| Loops {
                side: vec![0; cnodes.len()],
                count: vec![0; cnodes.len()],
                seen: vec![0; cnodes.len()],
                used: vec![0.0; 2 * cnodes.len()],
            });
            l.count[src] += 1;
            let round = src >= node_count || on_grid;
            let far = (l.count[src] & 1) == 0;
            let below = sideways(src);
            let label = (if below {
                e.label.map(|l| l.height)
            } else {
                e.label.map(|l| l.width)
            })
            .unwrap_or(0.0);
            reserve_loop(&mut cnodes[src], below, label, round, far, &m);
            l.side[src] = if below { 2 } else { 1 };
        }
        let gap = if e.label.is_some() {
            m.end_label_along
        } else {
            0.0
        };
        cedges.push(to_cedge(
            graph,
            e,
            (src, dst),
            gap,
            plans.as_ref().map(|p| &p[k]),
        ));
    }

    let opt = layered_options(graph, tight, &m);
    let total = compound_layout(&mut cnodes, &mut cedges, root_dir, &opt);

    let mut margin = graph.diagram_padding.unwrap_or(0.0);
    let mut pad = margin;
    if on_grid {
        // A coordinate is a cell index (D78).
        margin = margin.ceil();
        pad = margin - 0.5;
    }
    let mut nodes = super::types::IdMap::with_capacity(node_count);
    let mut boxes: Vec<LayoutModelNode> = Vec::with_capacity(cnodes.len());
    for (i, n) in graph.nodes.iter().enumerate() {
        let c = &cnodes[i];
        let b = LayoutModelNode {
            x: c.x + pad,
            y: c.y + pad,
            width: n.width,
            height: n.height,
        };
        boxes.push(b);
        nodes.set(&n.id, b);
    }
    let groups = group_models(graph, &cnodes[node_count..], &bands, pad, &mut boxes);

    let mut edges = super::types::IdMap::with_capacity(graph.edges.len());
    for (k, e) in graph.edges.iter().enumerate() {
        let ce = &cedges[k];
        let (src, dst) = ends[k];
        if src == dst {
            let l = loops.as_mut().expect("loops");
            let nth = l.seen[src];
            l.seen[src] += 1;
            let below = l.side[src] == 2;
            if on_grid {
                let (nth, count) = (f64::from(nth), f64::from(l.count[src]));
                let model = grid::grid_loop(&boxes[src], below, e.label, &m, nth, count);
                edges.set(&e.id, model);
                continue;
            }
            let used = &mut l.used[2 * src..2 * src + 2];
            edges.set(&e.id, self_loop(&boxes[src], below, e.label, &m, nth, used));
            continue;
        }
        let mut points = compound_route(&ce.route, pad);
        let mut source = side_of(&boxes[src], points.first(), flow_end(root_dir));
        let mut target = side_of(&boxes[dst], points.last(), flow_start(root_dir));
        if on_grid {
            // An edge between a group and its own member runs down from the group's top border
            // into the member's top, whatever side the ends lie nearest.
            if grid::is_own_edge(&cnodes, src, dst) {
                (source, target) = (Side::Top, Side::Top);
            }
            points = grid::onto_cells(points, source, target);
        }
        let mut model = LayoutModelEdge {
            points,
            label: None,
            start_label: None,
            end_label: None,
            ports: (source, target),
            curve: None,
            radius: None,
        };
        if ce.label_w > 0.0 || ce.label_h > 0.0 {
            model.label = Some(Point {
                x: ce.label_x + pad,
                y: ce.label_y + pad,
            });
        }
        if let Some(p) = plans.as_ref() {
            port_ends(&mut model, &p[k], [&boxes[src], &boxes[dst]], &m);
        }
        edges.set(&e.id, model);
    }

    let mut laid = LayoutModel {
        width: total.width + 2.0 * margin,
        height: total.height + 2.0 * margin,
        nodes,
        edges,
        groups,
        direction: root_dir,
    };
    let tries = again.as_ref().map_or(4, |a| a.1);
    if let Some(p) = plans.as_ref() {
        if tries > 0 {
            if let Some(sides) = misfits(graph, p, &ends, &dir_of, &|i| boxes[i]) {
                return run(graph, root_dir, tight, Some((sides, tries - 1)));
            }
        }
        grow(&mut laid, margin);
    }
    laid
}

fn flow_start(dir: Dir) -> Side {
    match dir {
        Dir::TB => Side::Top,
        Dir::BT => Side::Bottom,
        Dir::LR => Side::Left,
        Dir::RL => Side::Right,
    }
}

fn flow_end(dir: Dir) -> Side {
    match dir {
        Dir::TB => Side::Bottom,
        Dir::BT => Side::Top,
        Dir::LR => Side::Right,
        Dir::RL => Side::Left,
    }
}

/// The side of a box that a route end lies on, or the nearest one.
fn side_of(b: &LayoutModelNode, p: Option<&RoutePoint>, fallback: Side) -> Side {
    let Some(p) = p else { return fallback };
    let dx = p.x - b.x;
    let dy = p.y - b.y;
    let rx = if b.width > 0.0 {
        dx.abs() / (b.width / 2.0)
    } else {
        dx.abs()
    };
    let ry = if b.height > 0.0 {
        dy.abs() / (b.height / 2.0)
    } else {
        dy.abs()
    };
    if rx < 1e-6 && ry < 1e-6 {
        return fallback;
    }
    if ry >= rx {
        return if dy < 0.0 { Side::Top } else { Side::Bottom };
    }
    if dx < 0.0 {
        Side::Left
    } else {
        Side::Right
    }
}

/// A loop out of one side of a node and back, beside it across the flow.
fn self_loop(
    b: &LayoutModelNode,
    below: bool,
    label: Option<Size>,
    m: &LayoutMetrics,
    nth: i32,
    used: &mut [f64],
) -> LayoutModelEdge {
    let i = (nth & 1) as usize;
    let s = 1.0 - 2.0 * i as f64;
    let off = used[i];
    let size = label.map(|l| if below { l.height } else { l.width });
    used[i] = off
        + m.r#loop
        + match size {
            Some(sz) if sz != 0.0 && !sz.is_nan() => sz + m.loop_gap,
            _ => 0.0,
        };
    let f = 0.5 - 0.25 / ((nth >> 1) + 1) as f64;
    if below {
        let y = b.y + (s * b.height) / 2.0;
        let out = y + s * (off + m.r#loop);
        let x0 = b.x - b.width * f;
        let x1 = b.x + b.width * f;
        return LayoutModelEdge {
            points: vec![
                RoutePoint { x: x0, y, h: false },
                RoutePoint {
                    x: x0,
                    y: out,
                    h: false,
                },
                RoutePoint {
                    x: x1,
                    y: out,
                    h: true,
                },
                RoutePoint { x: x1, y, h: false },
            ],
            label: label.map(|l| Point {
                x: b.x,
                y: out + s * m.loop_gap + (s * l.height) / 2.0,
            }),
            start_label: None,
            end_label: None,
            ports: if s > 0.0 {
                (Side::Bottom, Side::Bottom)
            } else {
                (Side::Top, Side::Top)
            },
            curve: None,
            radius: None,
        };
    }
    let x = b.x + (s * b.width) / 2.0;
    let out = x + s * (off + m.r#loop);
    let y0 = b.y - b.height * f;
    let y1 = b.y + b.height * f;
    LayoutModelEdge {
        points: vec![
            RoutePoint { x, y: y0, h: true },
            RoutePoint {
                x: out,
                y: y0,
                h: true,
            },
            RoutePoint {
                x: out,
                y: y1,
                h: false,
            },
            RoutePoint { x, y: y1, h: true },
        ],
        label: label.map(|l| Point {
            x: out + s * m.loop_gap + (s * l.width) / 2.0,
            y: b.y,
        }),
        start_label: None,
        end_label: None,
        ports: if s > 0.0 {
            (Side::Right, Side::Right)
        } else {
            (Side::Left, Side::Left)
        },
        curve: None,
        radius: None,
    }
}

/// Edge-end labels (D102), placed once the routes are final (`endLabels`).
pub(crate) fn end_labels(graph: &LayoutGraph, model: &mut LayoutModel, grid: f64) {
    if !graph
        .edges
        .iter()
        .any(|e| e.start_label.is_some() || e.end_label.is_some())
    {
        return;
    }
    let m = graph.metrics.unwrap_or_default();
    let mut walls: Vec<Rect> = model
        .nodes
        .values()
        .map(|b| {
            rect_of(
                Point { x: b.x, y: b.y },
                Size {
                    width: b.width,
                    height: b.height,
                },
            )
        })
        .collect();
    for g in &graph.groups {
        if let (Some(t), Some(placed)) = (g.title, model.groups.get(&g.id)) {
            walls.push(rect_of(placed.title, t));
        }
    }
    let mut taken: Vec<Rect> = Vec::new();
    let straight = graph.routing == Some(EdgeRouting::Straight);
    for e in &graph.edges {
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        if let (Some(l), Some(at)) = (e.label, placed.label) {
            taken.push(rect_of(at, l));
        }
        if placed.points.len() < 2 {
            continue;
        }
        let points = &placed.points;
        if let Some(mk) = e.start_marker {
            taken.push(marker_rect(points, outward(placed.ports.0), mk, straight));
        }
        if let Some(mk) = e.end_marker {
            let back: Vec<RoutePoint> = points.iter().rev().copied().collect();
            taken.push(marker_rect(&back, outward(placed.ports.1), mk, straight));
        }
    }
    let around = if grid != 0.0 {
        grid::grid_obstacles(&model.edges, &model.groups)
    } else {
        grid::GridObstacles::default()
    };
    taken.extend_from_slice(&around.ends);
    let across = m.end_label_across;
    for e in &graph.edges {
        if e.start_label.is_none() && e.end_label.is_none() {
            continue;
        }
        let Some(placed) = model.edges.get(&e.id) else {
            continue;
        };
        if placed.points.is_empty() {
            continue;
        }
        let points = placed.points.clone();
        let ports = placed.ports;
        let mut start = None;
        let mut end = None;
        if let Some(size) = e.start_label {
            let along = before(graph, e, false);
            let at = {
                let taken = past_borders(&taken, &around, ports.0);
                end_label_at(&points, ports.0, size, along, across, grid, &walls, &taken)
            };
            start = Some(at);
            taken.push(rect_of(at, size));
        }
        if let Some(size) = e.end_label {
            let back: Vec<RoutePoint> = points.iter().rev().copied().collect();
            let along = before(graph, e, true);
            let at = {
                let taken = past_borders(&taken, &around, ports.1);
                end_label_at(&back, ports.1, size, along, across, grid, &walls, &taken)
            };
            end = Some(at);
            taken.push(rect_of(at, size));
        }
        let placed = model.edges.get_mut(&e.id).expect("placed");
        if start.is_some() {
            placed.start_label = start;
        }
        if end.is_some() {
            placed.end_label = end;
        }
    }
}

/// The labels `taken`, then the group borders a label beside an end on `side` moves across.
fn past_borders<'a>(
    taken: &'a [Rect],
    around: &grid::GridObstacles,
    side: Side,
) -> std::borrow::Cow<'a, [Rect]> {
    let borders = if outward(side).x {
        &around.columns
    } else {
        &around.rows
    };
    if borders.is_empty() {
        return taken.into();
    }
    [taken, borders].concat().into()
}

/// The centre of a label of `size` at the end `points[0]`, whose route
/// leaves through `side`, clear of `walls` and of the labels `taken`.
#[allow(clippy::too_many_arguments)]
fn end_label_at(
    points: &[RoutePoint],
    side: Side,
    size: Size,
    along: f64,
    across: f64,
    grid: f64,
    walls: &[Rect],
    taken: &[Rect],
) -> Point {
    let p = points[0];
    let o = outward(side);
    let sign = o.sign;
    let cross_of = |q: &RoutePoint| if o.x { q.y } else { q.x };
    let mut lean = 0.0;
    for q in points {
        let d = cross_of(q) - cross_of(&p);
        if d.abs() > 1e-6 {
            lean = if d > 0.0 { 1.0 } else { -1.0 };
            break;
        }
    }
    let deep = if o.x { size.width } else { size.height };
    let wide = if o.x { size.height } else { size.width };
    let at = |away: f64, push: f64| -> Point {
        let out = (if o.x { p.x } else { p.y }) + sign * (along + push + deep / 2.0 - grid / 2.0);
        let off = cross_of(&p) + away * (grid / 2.0 + across + wide / 2.0);
        if o.x {
            Point { x: out, y: off }
        } else {
            Point { x: off, y: out }
        }
    };
    let push_for = |away: f64| -> Option<f64> {
        let mut push = 0.0;
        for _ in 0..=taken.len() {
            let r = rect_of(at(away, push), size);
            if walls.iter().any(|w| hits(&r, w)) {
                return None;
            }
            let Some(hit) = taken.iter().find(|t| hits(&r, t)) else {
                return Some(push);
            };
            let by = if o.x {
                if sign > 0.0 {
                    hit.x1 - r.x0
                } else {
                    r.x1 - hit.x0
                }
            } else if sign > 0.0 {
                hit.y1 - r.y0
            } else {
                r.y1 - hit.y0
            };
            push += if grid != 0.0 {
                ((by / grid - 1e-9).ceil()) * grid
            } else {
                by
            };
        }
        None
    };
    let first = if lean > 0.0 { -1.0 } else { 1.0 };
    let a = push_for(first);
    let b = push_for(-first);
    if let Some(a) = a {
        if b.is_none_or(|b| a <= b) {
            return at(first, a);
        }
    }
    if let Some(b) = b {
        return at(-first, b);
    }
    at(first, 0.0)
}
