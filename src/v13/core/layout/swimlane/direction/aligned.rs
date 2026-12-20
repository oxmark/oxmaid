//! `direction/alignedEdgeStraightening.ts` and `direction/terminalLegAlignment.ts`:
//! straight lines between aligned nodes, and terminal legs moved onto the port.

use super::super::config::{has_vertex_faces, is_diamond_shape, MIN_ARROWHEAD_SPACING};
use super::super::{jmin, pt, Axis, Edge, Node, Pt, RSide, Rect};
use super::endpoint_clip::CORNER_CLEARANCE;
use super::geometry::{collect_node_rect_entries, dedupe, rect_of_node, same_x, same_y, simplify};
use super::label_anchoring::NodeMap;
use super::terminal_geometry::{
    clear_of_nodes, clear_of_other_edges, clear_of_other_edges_except, face_is_own,
    face_is_own_except, runs_along_face, Face, Obstacles, EPS,
};

const ALIGNED_CENTRE_TOLERANCE: f64 = 1.0;

struct Placed {
    index: usize,
    rect: Rect,
    cx: f64,
    cy: f64,
}

fn placed(nodes: &[Node], map: &NodeMap, id: &str) -> Option<Placed> {
    let &index = map.by_id.get(id)?;
    let node = &nodes[index];
    if node.is_group {
        return None;
    }
    let rect = rect_of_node(node)?;
    Some(Placed {
        index,
        rect,
        cx: node.x.unwrap_or(0.0),
        cy: node.y.unwrap_or(0.0),
    })
}

struct Line {
    from: (usize, Rect, RSide),
    to: (usize, Rect, RSide),
    points: Vec<Pt>,
}

fn vertical_line(src: &Placed, dst: &Placed) -> Option<Line> {
    let down = dst.rect.top > src.rect.bottom;
    if !down && dst.rect.bottom >= src.rect.top {
        return None;
    }
    let (ss, ds) = if down {
        (RSide::Bottom, RSide::Top)
    } else {
        (RSide::Top, RSide::Bottom)
    };
    Some(Line {
        from: (src.index, src.rect, ss),
        to: (dst.index, dst.rect, ds),
        points: vec![
            pt(src.cx, if down { src.rect.bottom } else { src.rect.top }),
            pt(src.cx, if down { dst.rect.top } else { dst.rect.bottom }),
        ],
    })
}

fn horizontal_line(src: &Placed, dst: &Placed) -> Option<Line> {
    let right = dst.rect.left > src.rect.right;
    if !right && dst.rect.right >= src.rect.left {
        return None;
    }
    let (ss, ds) = if right {
        (RSide::Right, RSide::Left)
    } else {
        (RSide::Left, RSide::Right)
    };
    Some(Line {
        from: (src.index, src.rect, ss),
        to: (dst.index, dst.rect, ds),
        points: vec![
            pt(if right { src.rect.right } else { src.rect.left }, src.cy),
            pt(if right { dst.rect.left } else { dst.rect.right }, src.cy),
        ],
    })
}

fn straight_line_for(edge: &Edge, nodes: &[Node], map: &NodeMap) -> Option<Line> {
    let src = placed(nodes, map, &edge.start)?;
    let dst = placed(nodes, map, &edge.end)?;
    if src.index == dst.index || nodes[src.index].parent_id == nodes[dst.index].parent_id {
        return None;
    }
    if (src.cx - dst.cx).abs() <= ALIGNED_CENTRE_TOLERANCE {
        return vertical_line(&src, &dst);
    }
    if (src.cy - dst.cy).abs() <= ALIGNED_CENTRE_TOLERANCE {
        horizontal_line(&src, &dst)
    } else {
        None
    }
}

fn face<'a>(nodes: &'a [Node], f: &(usize, Rect, RSide)) -> Face<'a> {
    Face {
        node_id: &nodes[f.0].id,
        rect: f.1,
        side: f.2,
    }
}

fn straighten(
    k: usize,
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
    obstacles: &Obstacles,
) -> bool {
    let Some(line) = straight_line_for(&edges[k], nodes, map) else {
        return false;
    };
    let current = dedupe(edges[k].pts(), EPS);
    if current.len() < 2 {
        return false;
    }
    let already = current.len() == line.points.len()
        && current
            .iter()
            .zip(&line.points)
            .all(|(p, q)| (p.x - q.x).abs() < EPS && (p.y - q.y).abs() < EPS);
    if already {
        return false;
    }
    let clear = face_is_own(&face(nodes, &line.from), k, edges)
        && face_is_own(&face(nodes, &line.to), k, edges)
        && clear_of_nodes(&edges[k], &line.points, obstacles)
        && clear_of_other_edges(k, &current, &line.points, edges);
    if !clear {
        return false;
    }
    edges[k].points = Some(line.points);
    true
}

fn straighten_opposed_pair(
    k: usize,
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
    obstacles: &Obstacles,
) -> bool {
    let e = &edges[k];
    let twins: Vec<usize> = (0..edges.len())
        .filter(|&o| {
            o != k && !edges[o].is_layout_only && edges[o].start == e.end && edges[o].end == e.start
        })
        .collect();
    let line = straight_line_for(e, nodes, map);
    let current = dedupe(e.pts(), EPS);
    let twin = twins.first().copied();
    let twin_current = dedupe(twin.map_or(&[][..], |t| edges[t].pts()), EPS);
    let (Some(twin), Some(line)) = (twin, line) else {
        return false;
    };
    if twins.len() > 1
        || current.len() < 3
        || twin_current.len() < 2
        || [line.from.0, line.to.0]
            .iter()
            .any(|&n| has_vertex_faces(nodes[n].shape.as_deref()))
    {
        return false;
    }
    let except = [k, twin];
    if !face_is_own_except(&face(nodes, &line.from), &except, edges)
        || !face_is_own_except(&face(nodes, &line.to), &except, edges)
    {
        return false;
    }
    let axis = if line.points[0].x == line.points[1].x {
        Axis::X
    } else {
        Axis::Y
    };
    let half = MIN_ARROWHEAD_SPACING / 2.0;
    let centre = line.points[0].get(axis);
    let fits = [line.from.1, line.to.1].iter().all(|r| {
        let (lo, hi) = (r.lo(axis), r.hi(axis));
        centre - 2.0 * half >= lo && centre + 2.0 * half <= hi
    });
    if !fits {
        return false;
    }
    let shifted = |d: f64| -> Vec<Pt> {
        line.points
            .iter()
            .map(|p| p.with(axis, p.get(axis) + d))
            .collect()
    };
    for sign in [-1.0, 1.0] {
        let mine = shifted(sign * half);
        let mut theirs = shifted(-sign * half);
        theirs.reverse();
        if clear_of_nodes(&edges[k], &mine, obstacles)
            && clear_of_nodes(&edges[twin], &theirs, obstacles)
            && clear_of_other_edges_except(&except, &current, &mine, edges)
            && clear_of_other_edges_except(&except, &twin_current, &theirs, edges)
        {
            edges[k].points = Some(mine);
            edges[twin].points = Some(theirs);
            return true;
        }
    }
    false
}

fn obstacles_of(nodes: &[Node], map: &NodeMap) -> Obstacles {
    let (real, labels) = collect_node_rect_entries(&map.values(nodes));
    Obstacles { real, labels }
}

/// `straightenAlignedCrossLaneEdges`.
pub(crate) fn straighten_aligned_cross_lane_edges(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) -> bool {
    let obstacles = obstacles_of(nodes, map);
    let mut changed = false;
    for k in 0..edges.len() {
        if !edges[k].is_layout_only
            && (straighten(k, edges, nodes, map, &obstacles)
                || straighten_opposed_pair(k, edges, nodes, map, &obstacles))
        {
            changed = true;
        }
    }
    changed
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

fn within(v: f64, lo: f64, hi: f64) -> bool {
    v >= lo - EPS && v <= hi + EPS
}

fn face_of_leg(endpoint: Pt, next: Pt, r: &Rect) -> Option<RSide> {
    if same_x(endpoint, next, EPS) && within(endpoint.x, r.left, r.right) {
        if near(endpoint.y, r.bottom) && next.y > endpoint.y {
            return Some(RSide::Bottom);
        }
        if near(endpoint.y, r.top) && next.y < endpoint.y {
            return Some(RSide::Top);
        }
    }
    if !same_y(endpoint, next, EPS) || !within(endpoint.y, r.top, r.bottom) {
        return None;
    }
    if near(endpoint.x, r.right) && next.x > endpoint.x {
        return Some(RSide::Right);
    }
    (near(endpoint.x, r.left) && next.x < endpoint.x).then_some(RSide::Left)
}

fn align_terminal(
    k: usize,
    at_start: bool,
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
    obstacles: &Obstacles,
) -> bool {
    let e = &edges[k];
    let mut route = dedupe(e.pts(), EPS);
    let id = if at_start { &e.start } else { &e.end };
    let Some(&ni) = map.by_id.get(id.as_str()) else {
        return false;
    };
    let node = &nodes[ni];
    let Some(rect) = rect_of_node(node) else {
        return false;
    };
    if route.len() < 3 {
        return false;
    }
    if !at_start {
        route.reverse();
    }
    let Some(side) = face_of_leg(route[0], route[1], &rect) else {
        return false;
    };
    let axis = runs_along_face(side);
    if near(route[1].get(axis), route[2].get(axis)) {
        return false;
    }
    // `alignedCoord`.
    let centre = node.at(axis).unwrap_or(0.0);
    let along = route[0].get(axis);
    if (along - centre).abs() < EPS {
        return false;
    }
    let target = if is_diamond_shape(node.shape.as_deref()) {
        centre
    } else if jmin(along - rect.lo(axis), rect.hi(axis) - along) <= CORNER_CLEARANCE + EPS {
        centre
    } else {
        return false;
    };
    let f = Face {
        node_id: &node.id,
        rect,
        side,
    };
    if !face_is_own(&f, k, edges) {
        return false;
    }
    let mut outward = vec![route[0].with(axis, target), route[1].with(axis, target)];
    outward.extend_from_slice(&route[2..]);
    let moved_outward = simplify(dedupe(&outward, EPS));
    let mut current = route;
    let mut moved = moved_outward;
    if !at_start {
        current.reverse();
        moved.reverse();
    }
    if !clear_of_nodes(&edges[k], &moved, obstacles)
        || !clear_of_other_edges(k, &current, &moved, edges)
    {
        return false;
    }
    edges[k].points = Some(moved);
    true
}

/// `alignTerminalLegsToPorts`.
pub(crate) fn align_terminal_legs_to_ports(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) -> bool {
    let obstacles = obstacles_of(nodes, map);
    let mut changed = false;
    for k in 0..edges.len() {
        if edges[k].is_layout_only {
            continue;
        }
        for at_start in [true, false] {
            if align_terminal(k, at_start, edges, nodes, map, &obstacles) {
                changed = true;
            }
        }
    }
    changed
}
