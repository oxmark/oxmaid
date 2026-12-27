//! Mermaid 12.4's `layout: layered` engine (`rendering-util/layout-algorithms/layered`).
//!
//! - [`engine`]: `layered.ts`, the layered layout of one flat graph.
//! - `compound`: `compound.ts`, nested groups laid out level by level.
//! - this module: `index.ts`, the `LayoutGraph` → `LayoutModel` engine.

// The port indexes parallel arrays as the original does, to keep the two diffable.
#![allow(clippy::needless_range_loop)]

pub(crate) mod compound;
pub(crate) mod engine;
#[cfg(all(test, feature = "mermaid12"))]
mod glue_tests;
pub(crate) mod mermaid;
pub(crate) mod route_path;
#[cfg(test)]
mod tests;

use compound::{cnode, compound_layout, inherit_crossed_directions, js_round, CEdge, CNode};
use engine::{jmax, jmin, LayeredOptions};

/// Flow direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir {
    TB,
    BT,
    LR,
    RL,
}

/// A side of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

/// A route point; `h` is true where the route runs into it horizontally.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RoutePoint {
    pub x: f64,
    pub y: f64,
    pub h: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutNode {
    pub id: String,
    pub width: f64,
    pub height: f64,
    pub parent: Option<String>,
    pub span: Option<f64>,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub min_len: f64,
    /// Label (width, height).
    pub label: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pad {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutGroup {
    pub id: String,
    pub parent: Option<String>,
    pub direction: Option<Dir>,
    pub padding: Pad,
    /// Title (width, height).
    pub title: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Routing {
    Curved,
    Stepped,
    Straight,
}

#[derive(Clone, Debug)]
pub(crate) struct LayoutGraph {
    pub direction: Dir,
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<LayoutEdge>,
    pub groups: Vec<LayoutGroup>,
    /// node, rank, edge spacing.
    pub spacing: (f64, f64, f64),
    pub diagram_padding: Option<f64>,
    pub routing: Option<Routing>,
    pub head_room: Option<f64>,
    pub available_width: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ModelBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

// `ports`, group titles, the height and the direction are checked against
// Mermaid by the oracle tests; the renderer does not need them.
#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct ModelEdge {
    pub points: Vec<RoutePoint>,
    pub label: Option<(f64, f64)>,
    pub ports: (Side, Side),
}

#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct ModelGroup {
    pub bbox: ModelBox,
    /// Centre of the title band.
    pub title: (f64, f64),
}

/// The engine's output. Maps are kept in insertion order, as JS `Map`s are.
#[derive(Clone, Debug)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct LayoutModel {
    pub width: f64,
    pub height: f64,
    pub nodes: Vec<(String, ModelBox)>,
    pub edges: Vec<(String, ModelEdge)>,
    pub groups: Vec<(String, ModelGroup)>,
    pub direction: Dir,
}

// The room between edge ends spread along one side of a node.
const PORT_SEP: f64 = 20.0;
// How far a self-loop reaches out from its node.
const LOOP: f64 = 26.0;
// Room between a self-loop and its label.
const LOOP_GAP: f64 = 6.0;
// The part of a side that edge ends keep clear of at each corner when the node sets no span.
const CORNER: f64 = 12.0;
// Room between the label of an edge from a group to a member and other edges at that member.
const LABEL_CLEAR: f64 = 4.0;
// How much of its label an edge from a group to a member keeps under it when the label slides.
const LABEL_HOLD: f64 = 4.0;
/// A drawing that runs across is turned to run down only when the width budget is under this.
pub(crate) const TURN_BREAKPOINT: f64 = 640.0;
// Tight layouts (`availableWidth`): node and rank spacing and group padding are scaled by these.
const TIGHT_NODE: f64 = 0.5;
const TIGHT_RANK: f64 = 0.75;
const TIGHT_PAD: f64 = 0.6;
/// The most ranks one edge may ask for.
pub(crate) const MAX_MIN_LEN: f64 = 1000.0;

/// `layered(graph)`: lays out the graph, or an error message where the JS
/// engine throws.
pub(crate) fn layered(graph: &LayoutGraph) -> Result<LayoutModel, String> {
    check(graph)?;
    let available = graph.available_width;
    let across = tighten(graph, graph.direction);
    let Some(available) = available else {
        return Ok(across);
    };
    if available.is_nan() || available <= 0.0 || across.width <= available {
        return Ok(across);
    }
    if !runs_across(graph.direction) || available >= TURN_BREAKPOINT {
        return Ok(across);
    }
    let down = tighten(graph, Dir::TB);
    Ok(if down.width < across.width {
        down
    } else {
        across
    })
}

fn runs_across(dir: Dir) -> bool {
    matches!(dir, Dir::LR | Dir::RL)
}

// Lays out with room to spare, and tightly instead when that does not fit and tight is narrower.
fn tighten(graph: &LayoutGraph, dir: Dir) -> LayoutModel {
    let loose = run(graph, dir, false);
    match graph.available_width {
        Some(available) if available > 0.0 && loose.width > available => {}
        _ => return loose,
    }
    let tight = run(graph, dir, true);
    if tight.width < loose.width {
        tight
    } else {
        loose
    }
}

fn finite(value: f64, what: impl FnOnce() -> String) -> Result<(), String> {
    if !value.is_finite() || value < 0.0 {
        return Err(format!(
            "layout: {} must be a finite number >= 0, got {}",
            what(),
            crate::dom::js_num(value)
        ));
    }
    Ok(())
}

fn check(graph: &LayoutGraph) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    for n in &graph.nodes {
        if !ids.insert(n.id.as_str()) {
            return Err(format!("layout: duplicate node id '{}'", n.id));
        }
        finite(n.width, || format!("width of node '{}'", n.id))?;
        finite(n.height, || format!("height of node '{}'", n.id))?;
        if let Some(span) = n.span {
            finite(span, || format!("span of node '{}'", n.id))?;
        }
    }
    for g in &graph.groups {
        if !ids.insert(g.id.as_str()) {
            return Err(format!("layout: duplicate group id '{}'", g.id));
        }
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, || format!("padding of group '{}'", g.id))?;
        }
        if let Some((w, h)) = g.title {
            finite(w, || format!("title width of group '{}'", g.id))?;
            finite(h, || format!("title height of group '{}'", g.id))?;
        }
    }
    let mut edges = std::collections::HashSet::new();
    for e in &graph.edges {
        if !edges.insert(e.id.as_str()) {
            return Err(format!("layout: duplicate edge id '{}'", e.id));
        }
        if !ids.contains(e.source.as_str()) {
            return Err(format!(
                "layout: edge '{}' has unknown source '{}'",
                e.id, e.source
            ));
        }
        if !ids.contains(e.target.as_str()) {
            return Err(format!(
                "layout: edge '{}' has unknown target '{}'",
                e.id, e.target
            ));
        }
        finite(e.min_len, || format!("minLen of edge '{}'", e.id))?;
        if let Some((w, h)) = e.label {
            finite(w, || format!("label width of edge '{}'", e.id))?;
            finite(h, || format!("label height of edge '{}'", e.id))?;
        }
    }
    let (node, rank, edge) = graph.spacing;
    finite(node, || "spacing.node".into())?;
    finite(rank, || "spacing.rank".into())?;
    finite(edge, || "spacing.edge".into())?;
    if let Some(v) = graph.diagram_padding {
        finite(v, || "diagramPadding".into())?;
    }
    if let Some(v) = graph.head_room {
        finite(v, || "headRoom".into())?;
    }
    Ok(())
}

// An edge between a group and a node or group inside it.
#[derive(Clone, Copy, Debug)]
struct InnerEdge {
    group: usize,
    member: usize,
    // The group is the source: the edge runs from the group's border in to the member.
    out: bool,
    // The direction the group's content flows in.
    dir: Dir,
    // The group's padding on the side the edge is drawn at, before room for a label is added.
    band: f64,
    // How far in from the border the group's title reaches on that side, 0 without one there.
    skip: f64,
    // The width of the title on that border, 0 without one there.
    title_w: f64,
    // The label's size along the flow, 0 without a label.
    label_len: f64,
}

#[derive(Clone, Copy)]
struct Slot {
    index: f64,
    reach: f64,
}

fn run(graph: &LayoutGraph, root_dir: Dir, tight: bool) -> LayoutModel {
    let pad_scale = if tight { TIGHT_PAD } else { 1.0 };
    let node_count = graph.nodes.len();
    let mut index: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::with_capacity(node_count + graph.groups.len());
    let mut cnodes: Vec<CNode> = Vec::with_capacity(node_count + graph.groups.len());
    for (i, n) in graph.nodes.iter().enumerate() {
        index.insert(n.id.as_str(), i);
        let mut c = cnode(n.width, n.height);
        c.seq = i as f64;
        cnodes.push(c);
    }
    let mut pad_tops: Vec<f64> = Vec::with_capacity(graph.groups.len());
    for (j, g) in graph.groups.iter().enumerate() {
        index.insert(g.id.as_str(), node_count + j);
        let mut c = cnode(0.0, 0.0);
        c.is_group = true;
        c.dir = g.direction;
        c.pad_x = jmax(g.padding.left, g.padding.right) * pad_scale;
        let pad_top = g.padding.top * pad_scale;
        pad_tops.push(pad_top);
        c.pad_top = pad_top + g.title.map_or(0.0, |t| t.1);
        c.pad_bottom = g.padding.bottom * pad_scale;
        c.min_w = g.title.map_or(0.0, |t| t.0) + 2.0 * c.pad_x;
        c.seq = (node_count + j) as f64;
        c.span = f64::INFINITY;
        cnodes.push(c);
    }
    let parent_of = |id: &Option<String>| -> i32 {
        match id.as_deref().and_then(|id| index.get(id)) {
            Some(&p) if p >= node_count => p as i32,
            _ => -1,
        }
    };
    for (i, n) in graph.nodes.iter().enumerate() {
        cnodes[i].parent = parent_of(&n.parent);
    }
    for (j, g) in graph.groups.iter().enumerate() {
        cnodes[node_count + j].parent = parent_of(&g.parent);
    }

    let ends: Vec<(usize, usize)> = graph
        .edges
        .iter()
        .map(|e| (index[e.source.as_str()], index[e.target.as_str()]))
        .collect();
    inherit_crossed_directions(&mut cnodes, &ends);

    // An edge between a group and something inside it has no rank to span, so the engine has no
    // route for it. It is drawn here instead.
    let inner: Vec<Option<InnerEdge>> = ends
        .iter()
        .enumerate()
        .map(|(k, &(src, dst))| {
            let out = holds(&cnodes, src, dst);
            if !out && !holds(&cnodes, dst, src) {
                return None;
            }
            let group = if out { src } else { dst };
            let dir = flow_in(&cnodes, group, root_dir);
            let down = !runs_across(dir);
            let label = graph.edges[k].label;
            let label_len = label.map_or(0.0, |(w, h)| if down { h } else { w });
            let c = &cnodes[group];
            let at_top = down && out == (dir == Dir::TB);
            let band = if !down {
                c.pad_x
            } else if at_top {
                c.pad_top
            } else {
                c.pad_bottom
            };
            let j = group - node_count;
            let title = if at_top { graph.groups[j].title } else { None };
            let skip = title.map_or(0.0, |t| pad_tops[j] / 2.0 + t.1);
            let title_w = title.map_or(0.0, |t| t.0);
            Some(InnerEdge {
                group,
                member: if out { dst } else { src },
                out,
                dir,
                band,
                skip,
                title_w,
                label_len,
            })
        })
        .collect();
    for edge in inner.iter().flatten() {
        if edge.label_len == 0.0 && edge.skip == 0.0 {
            continue;
        }
        let c = &mut cnodes[edge.group];
        let room = edge.band + edge.label_len + graph.head_room.unwrap_or(0.0);
        if runs_across(edge.dir) {
            c.min_w += 2.0 * jmax(0.0, room - c.pad_x);
            c.pad_x = jmax(c.pad_x, room);
        } else if edge.out == (edge.dir == Dir::TB) {
            c.pad_top = jmax(c.pad_top, room);
        } else {
            c.pad_bottom = jmax(c.pad_bottom, room);
        }
    }

    let sideways = |cnodes: &[CNode], i: usize| -> bool {
        let mut dir: Option<Dir> = None;
        let mut seen: Vec<i32> = Vec::new();
        let mut p = cnodes[i].parent;
        while p >= 0 && dir.is_none() && !seen.contains(&p) {
            seen.push(p);
            dir = cnodes[p as usize].dir;
            p = cnodes[p as usize].parent;
        }
        runs_across(dir.unwrap_or(root_dir))
    };
    for (i, n) in graph.nodes.iter().enumerate() {
        let across = if sideways(&cnodes, i) {
            n.height
        } else {
            n.width
        };
        cnodes[i].span = n.span.unwrap_or_else(|| jmax(0.0, across - 2.0 * CORNER));
    }

    // A self-loop sits beside its node, across the flow; the box laid out grows to hold it.
    let mut loop_side = vec![0u8; cnodes.len()];
    let mut loop_count = vec![0u16; cnodes.len()];
    let mut loop_reach = vec![0f64; cnodes.len()];
    let mut loop_slot: Vec<Option<Slot>> = vec![None; graph.edges.len()];
    let mut cedges: Vec<CEdge> = Vec::with_capacity(graph.edges.len());
    for (k, e) in graph.edges.iter().enumerate() {
        let (src, dst) = ends[k];
        let (label_w, label_h) = e.label.unwrap_or((0.0, 0.0));
        if src == dst && src < node_count {
            let side = sideways(&cnodes, src);
            let across = if side { label_h } else { label_w };
            let grow = LOOP + if across > 0.0 { across + LOOP_GAP } else { 0.0 };
            loop_slot[k] = Some(Slot {
                index: loop_count[src] as f64,
                reach: loop_reach[src],
            });
            loop_count[src] = loop_count[src].wrapping_add(1);
            loop_reach[src] += grow;
            let c = &mut cnodes[src];
            if side {
                c.h += 2.0 * grow;
                loop_side[src] = 2;
            } else {
                c.w += 2.0 * grow;
                loop_side[src] = 1;
            }
        }
        cedges.push(CEdge {
            src,
            dst,
            minlen: jmin(MAX_MIN_LEN, jmax(1.0, js_round(e.min_len))),
            label_w,
            label_h,
            route: Vec::new(),
            label_x: 0.0,
            label_y: 0.0,
        });
    }

    let routing = graph.routing.unwrap_or(Routing::Curved);
    let opt = LayeredOptions {
        node_sep: graph.spacing.0 * if tight { TIGHT_NODE } else { 1.0 },
        edge_sep: graph.spacing.2,
        rank_sep: graph.spacing.1 * if tight { TIGHT_RANK } else { 1.0 },
        port_sep: PORT_SEP,
        tracks: routing == Routing::Stepped,
        straight: routing == Routing::Straight,
        apart: false,
        head_room: graph.head_room.unwrap_or(0.0),
        groups: None,
        order_only: false,
    };
    let total = compound_layout(&mut cnodes, &mut cedges, root_dir, &opt);

    let pad = graph.diagram_padding.unwrap_or(0.0);
    let nodes: Vec<(String, ModelBox)> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let c = &cnodes[i];
            (
                n.id.clone(),
                ModelBox {
                    x: c.x + pad,
                    y: c.y + pad,
                    width: n.width,
                    height: n.height,
                },
            )
        })
        .collect();
    let groups: Vec<(String, ModelGroup)> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(j, g)| {
            let c = &cnodes[node_count + j];
            let x = c.x + pad;
            let y = c.y + pad;
            let top = y - c.h / 2.0;
            let title_y = top + pad_tops[j] / 2.0 + g.title.map_or(0.0, |t| t.1) / 2.0;
            (
                g.id.clone(),
                ModelGroup {
                    bbox: ModelBox {
                        x,
                        y,
                        width: c.w,
                        height: c.h,
                    },
                    title: (x, title_y),
                },
            )
        })
        .collect();

    let bx = |i: usize| -> ModelBox {
        let c = &cnodes[i];
        let (width, height) = if i < node_count {
            (graph.nodes[i].width, graph.nodes[i].height)
        } else {
            (c.w, c.h)
        };
        ModelBox {
            x: c.x + pad,
            y: c.y + pad,
            width,
            height,
        }
    };
    let mut edges: Vec<(String, ModelEdge)> = Vec::with_capacity(graph.edges.len());
    // Edges between a group and a member are drawn last, clear of the edges already at the member.
    let mut deferred: Vec<usize> = Vec::new();
    for (k, e) in graph.edges.iter().enumerate() {
        let ce = &cedges[k];
        let (src, dst) = ends[k];
        if src == dst {
            let slot = loop_slot[k].unwrap_or(Slot {
                index: 0.0,
                reach: 0.0,
            });
            let count = if loop_count[src] == 0 {
                1.0
            } else {
                loop_count[src] as f64
            };
            edges.push((
                e.id.clone(),
                self_loop(
                    bx(src),
                    loop_side[src] == 2,
                    e.label,
                    slot.reach,
                    slot.index,
                    count,
                ),
            ));
            continue;
        }
        if inner[k].is_some() {
            deferred.push(k);
            continue;
        }
        let mut points: Vec<RoutePoint> = Vec::with_capacity(ce.route.len() / 3);
        let mut p = 0;
        while p + 2 < ce.route.len() {
            points.push(RoutePoint {
                x: ce.route[p] + pad,
                y: ce.route[p + 1] + pad,
                h: ce.route[p + 2] == 1.0,
            });
            p += 3;
        }
        let ports = (
            side_of(bx(src), points.first(), flow_end(root_dir)),
            side_of(bx(dst), points.last(), flow_start(root_dir)),
        );
        let label = if ce.label_w > 0.0 || ce.label_h > 0.0 {
            Some((ce.label_x + pad, ce.label_y + pad))
        } else {
            None
        };
        edges.push((
            e.id.clone(),
            ModelEdge {
                points,
                label,
                ports,
            },
        ));
    }
    for k in deferred {
        let within = inner[k].unwrap();
        let member = bx(within.member);
        let group = bx(within.group);
        let label = graph.edges[k].label;
        let taken = ends_at(member, &within, edges.iter().map(|(_, e)| e));
        let across = free_across(member, &within, &taken);
        let label_at = match label {
            Some(l) => label_across(group, &within, l, across, &taken),
            None => across,
        };
        edges.push((
            graph.edges[k].id.clone(),
            inner_edge(group, member, &within, label, across, label_at),
        ));
    }

    LayoutModel {
        width: total.width + 2.0 * pad,
        height: total.height + 2.0 * pad,
        nodes,
        edges,
        groups,
        direction: root_dir,
    }
}

// Whether group `g` holds `i`, at any depth.
fn holds(cnodes: &[CNode], g: usize, i: usize) -> bool {
    if g == i || !cnodes[g].is_group {
        return false;
    }
    let mut seen: Vec<i32> = Vec::new();
    let mut p = cnodes[i].parent;
    while p >= 0 && !seen.contains(&p) {
        if p as usize == g {
            return true;
        }
        seen.push(p);
        p = cnodes[p as usize].parent;
    }
    false
}

// The direction the content of group `g` flows in.
fn flow_in(cnodes: &[CNode], g: usize, root_dir: Dir) -> Dir {
    let mut seen: Vec<i32> = Vec::new();
    let mut p = g as i32;
    while p >= 0 && !seen.contains(&p) {
        seen.push(p);
        if let Some(dir) = cnodes[p as usize].dir {
            return dir;
        }
        p = cnodes[p as usize].parent;
    }
    root_dir
}

// Draws an edge between a group and a member along the flow.
fn inner_edge(
    group: ModelBox,
    member: ModelBox,
    e: &InnerEdge,
    label: Option<(f64, f64)>,
    across: f64,
    label_at: f64,
) -> ModelEdge {
    let (down, side, face) = inner_face(member, e.out, e.dir);
    let centre = if down { group.y } else { group.x };
    let border = centre + (side * if down { group.height } else { group.width }) / 2.0;
    let at = |along: f64| -> RoutePoint {
        if down {
            RoutePoint {
                x: across,
                y: along,
                h: false,
            }
        } else {
            RoutePoint {
                x: along,
                y: across,
                h: true,
            }
        }
    };
    let under_title = down && (across - group.x).abs() < e.title_w / 2.0;
    let edge = if under_title {
        border - side * e.skip
    } else {
        border
    };
    let (from, to) = if e.out { (edge, face) } else { (face, edge) };
    let port = if e.out {
        flow_start(e.dir)
    } else {
        flow_end(e.dir)
    };
    let label = label.map(|(_, _)| {
        let along = border - side * (e.band + e.label_len / 2.0);
        if down {
            (label_at, along)
        } else {
            (along, label_at)
        }
    });
    ModelEdge {
        points: vec![at(from), at(to)],
        label,
        ports: (port, port),
    }
}

// The side of the member an edge between it and its group runs to.
fn inner_face(member: ModelBox, out: bool, dir: Dir) -> (bool, f64, f64) {
    let down = !runs_across(dir);
    let sign = if dir == Dir::TB || dir == Dir::LR {
        1.0
    } else {
        -1.0
    };
    let side = if out { -sign } else { sign };
    let face = (if down { member.y } else { member.x })
        + (side * if down { member.height } else { member.width }) / 2.0;
    (down, side, face)
}

// Where across the member's side the edges already drawn end.
fn ends_at<'a>(
    member: ModelBox,
    e: &InnerEdge,
    drawn: impl Iterator<Item = &'a ModelEdge>,
) -> Vec<f64> {
    let (down, _, face) = inner_face(member, e.out, e.dir);
    let centre = if down { member.x } else { member.y };
    let half = (if down { member.width } else { member.height }) / 2.0;
    let along = |p: &RoutePoint| if down { p.y } else { p.x };
    let across_of = |p: &RoutePoint| if down { p.x } else { p.y };
    let mut taken = Vec::new();
    for edge in drawn {
        for p in [edge.points.first(), edge.points.last()] {
            let Some(p) = p else { continue };
            if (along(p) - face).abs() > 1.0 || (across_of(p) - centre).abs() > half + 1.0 {
                continue;
            }
            taken.push(across_of(p));
        }
    }
    taken
}

// How far `x` is from the nearest of `taken`; Infinity when there are none.
fn gap_to(x: f64, taken: &[f64]) -> f64 {
    taken
        .iter()
        .fold(f64::INFINITY, |min, &t| jmin(min, (x - t).abs()))
}

// Where across the member's side an edge between it and its group runs (#8824).
fn free_across(member: ModelBox, e: &InnerEdge, taken: &[f64]) -> f64 {
    let down = !runs_across(e.dir);
    let centre = if down { member.x } else { member.y };
    let half = (if down { member.width } else { member.height }) / 2.0;
    let gap = |x: f64| gap_to(x, taken);
    if gap(centre) >= PORT_SEP {
        return centre;
    }
    let reach = jmax(0.0, half - jmin(CORNER, half / 2.0));
    let mut best = centre;
    let mut step = 1.0;
    while step * PORT_SEP <= reach + 1e-6 {
        for x in [centre + step * PORT_SEP, centre - step * PORT_SEP] {
            if gap(x) >= PORT_SEP {
                return x;
            }
            if gap(x) > gap(best) {
                best = x;
            }
        }
        step += 1.0;
    }
    for x in [centre + reach, centre - reach] {
        if gap(x) > gap(best) {
            best = x;
        }
    }
    best
}

// Where across the label of an edge between a group and a member is centred.
fn label_across(
    group: ModelBox,
    e: &InnerEdge,
    label: (f64, f64),
    across: f64,
    taken: &[f64],
) -> f64 {
    let down = !runs_across(e.dir);
    let half = (if down { label.0 } else { label.1 }) / 2.0;
    let clear = half + LABEL_CLEAR;
    let room = (if down { group.width } else { group.height }) / 2.0 - half;
    let centre = if down { group.x } else { group.y };
    let (lo, hi) = if room >= 0.0 {
        (centre - room, centre + room)
    } else {
        (centre, centre)
    };
    let slide = jmax(0.0, half - LABEL_HOLD);
    let fits = |x: f64| x >= lo - 1e-6 && x <= hi + 1e-6 && (x - across).abs() <= slide + 1e-6;
    let gap = |x: f64| gap_to(x, taken);
    if taken.is_empty() || (gap(across) >= clear && fits(across)) {
        return across;
    }
    let mut options: Vec<f64> = vec![across];
    for &t in taken {
        options.push(t - clear);
        options.push(t + clear);
    }
    options.retain(|&x| fits(x));
    options.sort_by(|a, b| engine::js_order((a - across).abs() - (b - across).abs()));
    if let Some(&free) = options.iter().find(|&&x| gap(x) >= clear) {
        return free;
    }
    let clamp = |x: f64| jmin(hi, jmax(lo, x));
    let mut best = clamp(across);
    for &x in &options {
        if gap(x) > gap(best) {
            best = x;
        }
    }
    best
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

// The side of a box that a route end lies on, or the nearest one.
fn side_of(b: ModelBox, p: Option<&RoutePoint>, fallback: Side) -> Side {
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

// A loop out of one side of a node and back, beside it across the flow.
fn self_loop(
    b: ModelBox,
    below: bool,
    label: Option<(f64, f64)>,
    reach: f64,
    index: f64,
    count: f64,
) -> ModelEdge {
    let spread = (index + 1.0) / (count + 1.0) / 2.0;
    if below {
        let y = b.y + b.height / 2.0;
        let out = y + reach + LOOP;
        let x0 = b.x - b.width * spread;
        let x1 = b.x + b.width * spread;
        let pt = |x: f64, y: f64, h: bool| RoutePoint { x, y, h };
        return ModelEdge {
            points: vec![
                pt(x0, y, false),
                pt(x0, out, false),
                pt(x1, out, true),
                pt(x1, y, false),
            ],
            label: label.map(|(_, h)| (b.x, out + LOOP_GAP + h / 2.0)),
            ports: (Side::Bottom, Side::Bottom),
        };
    }
    let x = b.x + b.width / 2.0;
    let out = x + reach + LOOP;
    let y0 = b.y - b.height * spread;
    let y1 = b.y + b.height * spread;
    let pt = |x: f64, y: f64, h: bool| RoutePoint { x, y, h };
    ModelEdge {
        points: vec![
            pt(x, y0, true),
            pt(out, y0, true),
            pt(out, y1, false),
            pt(x, y1, true),
        ],
        label: label.map(|(w, _)| (out + LOOP_GAP + w / 2.0, b.y)),
        ports: (Side::Right, Side::Right),
    }
}
