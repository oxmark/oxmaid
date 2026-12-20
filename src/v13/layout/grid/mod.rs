//! Ports `packages/layout-grid` of Mermaid 13.0.0, the optional `grid` layout plugin
//! (`layout: grid`): `src/grid.ts` and `src/engine.ts` here, the files beside it one by one.
//!
//! Deterministic row and column placement (D879): each node and group sits in the cell its
//! placement names (`LayoutPlacement`, or `grid.placements`), or in the next free one; tracks
//! are collapsed; each group is a grid of its own, laid out innermost first; siblings that
//! name one cell stack in it. Then the router gives each edge a route at right angles around
//! the boxes (`router.rs`), the labels are placed on the routes (`labels.rs`), and routes that
//! run through another edge's label are moved off it (`avoid.rs`). `direction` does not turn
//! the grid; `spacing`, `routing`, `availableWidth`, `align`, edge `sides`, `ports` and
//! `border`, node `pin` and group `algorithm` are not read.
//!
//! Replayed bit for bit against calls recorded from Mermaid 13.0.0
//! (`tools/conformance/v13-layout/grid`, `tests.rs`).

mod avoid;
mod cells;
mod check;
mod curve;
mod edges;
mod frame;
mod labels;
mod lattice;
mod lines;
mod loops;
mod placements;
mod ports;
mod router;
mod scene;
mod search;
mod settings;
mod title;

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::HashMap;

use self::cells::{assign_cells, Item};
use self::edges::Rect;
use self::frame::{layout_frame, Frame, Insets, LabelledEdge};
use self::placements::{resolve_placements, Placements};
use self::router::{route_all, start_routing, Routing};
pub(crate) use self::router::{Limits, LIMITS};
use self::scene::{build_scene, group_rect, node_rect, rect_at};
use self::settings::{grid_settings, GridSettings};
use self::title::{group_title_centre, is_bottom_title};
use crate::v13::core::config::Value;
use crate::v13::core::layout::types::{
    LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge, LayoutModelGroup,
    LayoutModelNode, LayoutWarning, Point, Size,
};
use crate::v13::core::svg::escape::{js_max, js_min};

/// `codeUnits`: compares strings by UTF-16 code units, as `<` does in JavaScript.
pub(crate) fn cmp_units(a: &str, b: &str) -> Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.cmp(b);
    }
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Room between a group's padding and its content, on every side, that v12 keeps for routes
/// (`GROUP_ROUTING_GUTTER`).
const GUTTER: f64 = 24.0;

/// `nesting`: each group's depth (0 at the top level), walked up without recursion; a group
/// that holds itself fails.
fn nesting(graph: &LayoutGraph, groups: &HashMap<&str, usize>) -> Result<Vec<usize>, LayoutError> {
    let container = |g: &LayoutGroup| g.parent.as_deref().and_then(|p| groups.get(p).copied());
    let mut depth: Vec<Option<usize>> = vec![None; graph.groups.len()];
    let mut on_path = vec![false; graph.groups.len()];
    let mut path: Vec<usize> = Vec::new();
    for gi in 0..graph.groups.len() {
        path.clear();
        let mut at = Some(gi);
        while let Some(a) = at {
            if depth[a].is_some() {
                break;
            }
            if on_path[a] {
                return Err(LayoutError::new(format!(
                    "layout: group '{}' is nested inside itself",
                    graph.groups[a].id
                )));
            }
            path.push(a);
            on_path[a] = true;
            at = container(&graph.groups[a]);
        }
        let mut d: isize = match at {
            None => -1,
            Some(a) => depth[a].map_or(-1, |d| d as isize),
        };
        for &p in path.iter().rev() {
            d += 1;
            depth[p] = Some(d as usize);
            on_path[p] = false;
        }
    }
    Ok(depth.into_iter().map(|d| d.unwrap_or(0)).collect())
}

/// `insetsOf`: a group's insets (padding at least `containerPadding`, the gutter and its
/// title's band) and its padding.
fn insets_of(g: &LayoutGroup, s: &GridSettings) -> (Insets, Insets) {
    let p = g.padding;
    let pad = Insets {
        left: js_max(p.left, s.container_padding),
        top: js_max(p.top, s.container_padding),
        right: js_max(p.right, s.container_padding),
        bottom: js_max(p.bottom, s.container_padding),
        min_width: 0.0,
    };
    let band = match g.title {
        Some(t) if t.height > 0.0 => t.height + s.title_gap,
        _ => 0.0,
    };
    let low = is_bottom_title(g);
    let insets = Insets {
        left: pad.left + GUTTER,
        right: pad.right + GUTTER,
        top: pad.top + GUTTER + if low { 0.0 } else { band },
        bottom: pad.bottom + GUTTER + if low { band } else { 0.0 },
        min_width: g.title.map_or(0.0, |t| t.width) + pad.left + pad.right,
    };
    (insets, pad)
}

/// A node or a group, by index.
#[derive(Clone, Copy, Debug)]
enum Of {
    Node(usize),
    Group(usize),
}

/// `Laid`: every container's frame (the top level's and each group's) and each group's title
/// centre from its top left.
struct Laid<'g> {
    top: Frame<'g>,
    groups: Vec<Frame<'g>>,
    titles: Vec<Point>,
}

/// `layoutContainers`: every container's frame, innermost groups first, the top level last.
fn layout_containers<'g>(
    graph: &'g LayoutGraph,
    places: &Placements,
    s: &GridSettings,
    depth: &[usize],
    groups: &HashMap<&str, usize>,
) -> Result<Laid<'g>, LayoutError> {
    let container_of = |parent: Option<&str>| parent.and_then(|p| groups.get(p).copied());
    // The children of each container: the top level at 0, group `g` at `g + 1`.
    let slot = |c: Option<usize>| c.map_or(0, |g| g + 1);
    let mut children: Vec<Vec<Of>> = vec![Vec::new(); graph.groups.len() + 1];
    for (gi, g) in graph.groups.iter().enumerate() {
        children[slot(container_of(g.parent.as_deref()))].push(Of::Group(gi));
    }
    for (ni, n) in graph.nodes.iter().enumerate() {
        children[slot(container_of(n.parent.as_deref()))].push(Of::Node(ni));
    }
    // Groups before nodes, each in graph order; then, stably, by `order`.
    let rank = |x: &Of| -> f64 {
        match *x {
            Of::Node(i) => graph.nodes[i].order,
            Of::Group(i) => graph.groups[i].order,
        }
        .unwrap_or(9_007_199_254_740_991.0)
    };
    for list in &mut children {
        list.sort_by(|a, b| rank(a).partial_cmp(&rank(b)).unwrap_or(Ordering::Equal));
    }
    let parent_of = |id: &str| -> Option<Option<usize>> {
        if let Some(&g) = groups.get(id) {
            return Some(container_of(graph.groups[g].parent.as_deref()));
        }
        None
    };
    let node_index: HashMap<&str, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let container_of_id = |id: &str| -> Option<usize> {
        match parent_of(id) {
            Some(c) => c,
            None => node_index
                .get(id)
                .and_then(|&n| container_of(graph.nodes[n].parent.as_deref())),
        }
    };
    let mut labelled: Vec<Vec<LabelledEdge<'g>>> = vec![Vec::new(); graph.groups.len() + 1];
    for e in &graph.edges {
        let Some(label) = e.label else { continue };
        if e.source == e.target {
            continue;
        }
        let c = container_of_id(&e.source);
        if c != container_of_id(&e.target) {
            continue;
        }
        labelled[slot(c)].push(LabelledEdge {
            source: &e.source,
            target: &e.target,
            label,
        });
    }
    let mut group_frames: Vec<Option<Frame<'g>>> = vec![None; graph.groups.len()];
    let mut titles: Vec<Point> = vec![Point::default(); graph.groups.len()];
    let lay = |c: Option<usize>,
               insets: &Insets,
               group_frames: &[Option<Frame<'g>>]|
     -> Result<Frame<'g>, LayoutError> {
        let items: Vec<Item<'g>> = children[slot(c)]
            .iter()
            .map(|x| match *x {
                Of::Node(i) => {
                    let n = &graph.nodes[i];
                    Item {
                        id: &n.id,
                        width: n.width,
                        height: n.height,
                        placement: places.nodes[i],
                    }
                }
                Of::Group(i) => {
                    let f = group_frames[i].as_ref();
                    Item {
                        id: &graph.groups[i].id,
                        width: f.map_or(0.0, |f| f.width),
                        height: f.map_or(0.0, |f| f.height),
                        placement: places.groups[i],
                    }
                }
            })
            .collect();
        let name = match c {
            None => "the diagram".to_string(),
            Some(g) => format!("group \"{}\"", graph.groups[g].id),
        };
        let cells = assign_cells(&items, s, &name)?;
        Ok(layout_frame(&cells, &labelled[slot(c)], insets, s))
    };
    let mut inner: Vec<usize> = (0..graph.groups.len()).collect();
    inner.sort_by(|&a, &b| depth[b].cmp(&depth[a]));
    for g in inner {
        let group = &graph.groups[g];
        let (insets, pad) = insets_of(group, s);
        let frame = lay(Some(g), &insets, &group_frames)?;
        let low = is_bottom_title(group);
        let drop =
            (if low { pad.bottom } else { pad.top }) + group.title.map_or(0.0, |t| t.height) / 2.0;
        titles[g] = group_title_centre(group, frame.width, frame.height, drop, pad.left);
        group_frames[g] = Some(frame);
    }
    let top = lay(None, &Insets::default(), &group_frames)?;
    Ok(Laid {
        top,
        groups: group_frames
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect(),
        titles,
    })
}

/// `place`: the boxes of every node and group, from the top level down, at their places.
fn place<'g>(
    graph: &'g LayoutGraph,
    laid: &Laid<'g>,
    by_depth: &[usize],
) -> (Vec<LayoutModelNode>, Vec<LayoutModelGroup>) {
    let mut centres: HashMap<&'g str, Point> =
        HashMap::with_capacity(graph.nodes.len() + graph.groups.len());
    let corner = |centres: &HashMap<&'g str, Point>, g: Option<usize>| -> Point {
        match g {
            None => Point::default(),
            Some(g) => {
                let c = centres
                    .get(graph.groups[g].id.as_str())
                    .copied()
                    .unwrap_or_default();
                let f = &laid.groups[g];
                Point {
                    x: c.x - f.width / 2.0,
                    y: c.y - f.height / 2.0,
                }
            }
        }
    };
    let enter = |centres: &mut HashMap<&'g str, Point>, g: Option<usize>| {
        let at = corner(centres, g);
        let frame = match g {
            None => &laid.top,
            Some(g) => &laid.groups[g],
        };
        for &(child, c) in &frame.centres {
            centres.insert(
                child,
                Point {
                    x: at.x + c.x,
                    y: at.y + c.y,
                },
            );
        }
    };
    enter(&mut centres, None);
    for &g in by_depth {
        enter(&mut centres, Some(g));
    }
    let nodes = graph
        .nodes
        .iter()
        .map(|n| {
            let c = centres.get(n.id.as_str()).copied().unwrap_or_default();
            LayoutModelNode {
                x: c.x,
                y: c.y,
                width: n.width,
                height: n.height,
            }
        })
        .collect();
    let groups = graph
        .groups
        .iter()
        .enumerate()
        .map(|(gi, g)| {
            let f = &laid.groups[gi];
            let at = corner(&centres, Some(gi));
            let t = laid.titles[gi];
            let c = centres.get(g.id.as_str()).copied().unwrap_or_default();
            LayoutModelGroup {
                x: c.x,
                y: c.y,
                width: f.width,
                height: f.height,
                title: Point {
                    x: at.x + t.x,
                    y: at.y + t.y,
                },
            }
        })
        .collect();
    (nodes, groups)
}

/// `frameDrawing`: moves the drawing so it starts at `pad`, and sizes it to hold every box,
/// route and label.
fn frame_drawing(
    graph: &LayoutGraph,
    nodes: &[LayoutModelNode],
    groups: &[LayoutModelGroup],
    edges: &[Option<LayoutModelEdge>],
) -> LayoutModel {
    let pad = graph.diagram_padding.unwrap_or(0.0);
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut take = |r: Rect| {
        x0 = js_min(x0, r.x0);
        y0 = js_min(y0, r.y0);
        x1 = js_max(x1, r.x1);
        y1 = js_max(y1, r.y1);
    };
    for n in nodes {
        take(node_rect(n));
    }
    for g in groups {
        take(group_rect(g));
    }
    for (gi, g) in graph.groups.iter().enumerate() {
        if let Some(t) = g.title {
            take(rect_at(groups[gi].title, t));
        }
    }
    let zero = Size::default();
    for (i, e) in graph.edges.iter().enumerate() {
        let Some(m) = &edges[i] else { continue };
        for p in &m.points {
            take(rect_at(Point { x: p.x, y: p.y }, zero));
        }
        for (at, size) in [
            (m.label, e.label),
            (m.start_label, e.start_label),
            (m.end_label, e.end_label),
        ] {
            if let (Some(at), Some(size)) = (at, size) {
                take(rect_at(at, size));
            }
        }
    }
    let mut model = LayoutModel {
        direction: graph.direction,
        ..LayoutModel::default()
    };
    // `x0 > x1`: nothing was drawn; the boxes stay where they are.
    let (dx, dy) = if x0 > x1 {
        model.width = 2.0 * pad;
        model.height = 2.0 * pad;
        (None, None)
    } else {
        model.width = x1 - x0 + 2.0 * pad;
        model.height = y1 - y0 + 2.0 * pad;
        (Some(pad - x0), Some(pad - y0))
    };
    let mv = |p: Point| match (dx, dy) {
        (Some(dx), Some(dy)) => Point {
            x: p.x + dx,
            y: p.y + dy,
        },
        _ => p,
    };
    model.nodes = crate::v13::core::layout::types::IdMap::with_capacity(nodes.len());
    for (n, b) in graph.nodes.iter().zip(nodes) {
        let p = mv(Point { x: b.x, y: b.y });
        model.nodes.set(
            &n.id,
            LayoutModelNode {
                x: p.x,
                y: p.y,
                ..*b
            },
        );
    }
    for (g, b) in graph.groups.iter().zip(groups) {
        let p = mv(Point { x: b.x, y: b.y });
        model.groups.set(
            &g.id,
            LayoutModelGroup {
                x: p.x,
                y: p.y,
                title: mv(b.title),
                ..*b
            },
        );
    }
    for (e, m) in graph.edges.iter().zip(edges) {
        let Some(m) = m else { continue };
        model.edges.set(
            &e.id,
            LayoutModelEdge {
                points: m
                    .points
                    .iter()
                    .map(|p| {
                        let q = mv(Point { x: p.x, y: p.y });
                        crate::v13::core::layout::types::RoutePoint {
                            x: q.x,
                            y: q.y,
                            h: p.h,
                        }
                    })
                    .collect(),
                label: m.label.map(mv),
                start_label: m.start_label.map(mv),
                end_label: m.end_label.map(mv),
                ports: m.ports,
                curve: None,
                radius: None,
            },
        );
    }
    model
}

/// `layoutGrid`: the `grid` engine. `grid` is `ctx.config.grid`; `limits` bounds the router's
/// work ([`LIMITS`] in a render).
pub(crate) fn layout_grid(
    graph: &LayoutGraph,
    grid: Option<&Value>,
    limits: &Limits,
    warn: &mut Vec<LayoutWarning>,
) -> Result<LayoutModel, LayoutError> {
    let places = resolve_placements(graph, grid, warn)?;
    check::check_grid_graph(graph)?;
    let groups: HashMap<&str, usize> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let depth = nesting(graph, &groups)?;
    let laid = layout_containers(graph, &places, &grid_settings(grid), &depth, &groups)?;
    let mut by_depth: Vec<usize> = (0..graph.groups.len()).collect();
    by_depth.sort_by_key(|&g| depth[g]);
    let (nodes, placed_groups) = place(graph, &laid, &by_depth);
    let scene = build_scene(graph, &nodes, &placed_groups, &by_depth, &groups);
    let mut r = start_routing(graph, scene, limits);
    route_all(&mut r, warn)?;
    let node_rects: Vec<Rect> = nodes.iter().map(node_rect).collect();
    let title_rects: Vec<Rect> = graph
        .groups
        .iter()
        .enumerate()
        .filter_map(|(gi, g)| g.title.map(|t| rect_at(placed_groups[gi].title, t)))
        .collect();
    let label = |r: &mut Routing<'_>| {
        labels::place_labels(
            graph,
            &mut r.edges,
            &node_rects,
            &title_rects,
            &r.loop_labels,
        );
    };
    label(&mut r);
    avoid::avoid_labels(&mut r, &label, warn)?;
    let mut model = frame_drawing(graph, &nodes, &placed_groups, &r.edges);
    curve::draw_with(&mut model, grid, warn);
    Ok(model)
}

/// `grid` (`engine.ts`): the engine as `ctx.layout` calls it, with `ctx.config.grid`.
pub(crate) fn grid(
    graph: &LayoutGraph,
    config: &crate::v13::core::config::Map,
    warn: &mut Vec<LayoutWarning>,
) -> Result<LayoutModel, LayoutError> {
    layout_grid(graph, config.get("grid"), &LIMITS, warn)
}
