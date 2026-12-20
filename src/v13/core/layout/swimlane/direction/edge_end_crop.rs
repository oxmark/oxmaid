//! `direction/edgeEndCrop.ts`: ends a route where it first touches a box-drawn end node.

use super::super::{hypot, jmax, jmin, pt, Edge, Node, Pt, Rect};
use super::endpoint_clip::{prepare_edge, CORNER_CLEARANCE};
use super::geometry::{
    collect_node_rect_entries, rect_of_node, same_point, same_x, same_y, segment_overlaps_rect,
};
use super::label_anchoring::NodeMap;
use super::terminal_geometry::EPS;

const BOX_SHAPES: [&str; 30] = [
    "rect",
    "squareRect",
    "proc",
    "process",
    "rectangle",
    "fr-rect",
    "subroutine",
    "subprocess",
    "subproc",
    "framed-rectangle",
    "lin-rect",
    "lined-rectangle",
    "lined-process",
    "lin-proc",
    "shaded-process",
    "tag-rect",
    "tagged-rectangle",
    "tag-proc",
    "tagged-process",
    "div-rect",
    "div-proc",
    "divided-rectangle",
    "divided-process",
    "win-pane",
    "window-pane",
    "internal-storage",
    "note",
    "square",
    "datastore",
    "data-store",
];
const SQUARE_EPS: f64 = 1e-6;
const MIN_CONTACT_LENGTH: f64 = 1.0;

fn draws_its_box(n: &Node) -> bool {
    n.shape.as_deref().is_none_or(|s| BOX_SHAPES.contains(&s))
}

fn clip_axis(
    start: f64,
    delta: f64,
    (low, high): (f64, f64),
    (from, to): (f64, f64),
) -> Option<(f64, f64)> {
    if delta.abs() <= SQUARE_EPS {
        return (start > low && start < high).then_some((from, to));
    }
    let a = (low - start) / delta;
    let b = (high - start) / delta;
    let t0 = jmax(from, jmin(a, b));
    let t1 = jmin(to, jmax(a, b));
    (t0 <= t1).then_some((t0, t1))
}

fn first_contact(a: Pt, b: Pt, r: &Rect) -> Option<Pt> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let along_x = clip_axis(a.x, dx, (r.left, r.right), (0.0, 1.0))?;
    let inside = clip_axis(a.y, dy, (r.top, r.bottom), along_x)?;
    if (inside.1 - inside.0) * hypot(dx, dy) < MIN_CONTACT_LENGTH {
        return None;
    }
    Some(pt(a.x + inside.0 * dx, a.y + inside.0 * dy))
}

/// `cropAtBox`: `None` when nothing is cropped.
fn crop_at_box(points: &[Pt], r: &Rect, at_start: bool) -> Option<Vec<Pt>> {
    let n = points.len();
    let pairs: Box<dyn Iterator<Item = usize>> = if at_start {
        Box::new((1..n).rev())
    } else {
        Box::new(0..n.saturating_sub(1))
    };
    for i in pairs {
        let (from, to) = if at_start {
            (points[i], points[i - 1])
        } else {
            (points[i], points[i + 1])
        };
        if same_x(from, to, SQUARE_EPS) || same_y(from, to, SQUARE_EPS) {
            if let Some(c) = first_contact(from, to, r) {
                return Some(if at_start {
                    let mut out = vec![c];
                    out.extend_from_slice(&points[i..]);
                    out
                } else {
                    let mut out = points[..=i].to_vec();
                    out.push(c);
                    out
                });
            }
        }
    }
    None
}

fn has_length(points: &[Pt]) -> bool {
    (1..points.len()).any(|i| !same_point(points[i], points[i - 1], SQUARE_EPS))
}

/// `cropEdgeEndsToShapes`: the cropped edges with their routes before.
pub(crate) fn crop_edge_ends_to_shapes(
    edges: &mut [Edge],
    nodes: &[Node],
    map: &NodeMap,
) -> Vec<(usize, Vec<Pt>)> {
    let mut originals = Vec::new();
    for (k, e) in edges.iter_mut().enumerate() {
        if e.is_layout_only {
            continue;
        }
        let Some(points) = &e.points else { continue };
        let src = map.by_id.get(e.start.as_str()).copied();
        let dst = map.by_id.get(e.end.as_str()).copied();
        if src == dst
            || src.is_some_and(|i| nodes[i].is_group)
            || dst.is_some_and(|i| nodes[i].is_group)
        {
            continue;
        }
        let box_of = |i: Option<usize>| {
            i.map(|i| &nodes[i])
                .filter(|n| draws_its_box(n))
                .and_then(rect_of_node)
        };
        let mut cropped: Option<Vec<Pt>> = None;
        if let Some(r) = box_of(dst) {
            cropped = crop_at_box(points, &r, false);
        }
        if let Some(r) = box_of(src) {
            let base = cropped.as_deref().unwrap_or(points);
            if let Some(c) = crop_at_box(base, &r, true) {
                cropped = Some(c);
            }
        }
        if let Some(c) = cropped {
            if has_length(&c) {
                originals.push((
                    k,
                    std::mem::replace(e.points.as_mut().expect("checked above"), c),
                ));
            }
        }
    }
    originals
}

fn against_corner(p: Pt, r: &Rect) -> bool {
    let clear = CORNER_CLEARANCE - EPS;
    jmin((p.x - r.left).abs(), (p.x - r.right).abs()) < clear
        && jmin((p.y - r.top).abs(), (p.y - r.bottom).abs()) < clear
}

fn runs_through(points: &[Pt], r: &Rect) -> bool {
    (1..points.len()).any(|i| segment_overlaps_rect(points[i - 1], points[i], r, 0.0))
}

/// The re-prepared ends of the cropped edges (`prepareEdgeEndpointsForRenderer` on them).
pub(crate) fn prepare_cropped(
    edges: &mut [Edge],
    originals: &[(usize, Vec<Pt>)],
    nodes: &[Node],
    map: &NodeMap,
) {
    for (k, _) in originals {
        prepare_edge(&mut edges[*k], nodes, map);
    }
}

/// `revertUnsafeCrops`.
pub(crate) fn revert_unsafe_crops(
    edges: &mut [Edge],
    originals: &[(usize, Vec<Pt>)],
    nodes: &[Node],
    map: &NodeMap,
) {
    let (mut boxes, labels) = collect_node_rect_entries(&map.values(nodes));
    boxes.extend(labels);
    let rect_of = |id: &str| map.get(nodes, id).and_then(rect_of_node);
    for (k, old) in originals {
        let e = &edges[*k];
        let now = e.pts();
        let against = |id: &str, p: Option<&Pt>| match (rect_of(id), p) {
            (Some(r), Some(p)) => against_corner(*p, &r),
            _ => false,
        };
        let revert = against(&e.start, now.first())
            || against(&e.end, now.last())
            || boxes.iter().any(|b| {
                e.label_node_id.as_deref() != Some(b.id.as_str())
                    && runs_through(now, &b.rect)
                    && !runs_through(old, &b.rect)
            });
        if revert {
            edges[*k].points = Some(old.clone());
        }
    }
}

/// `restoreLabelledDetours`.
pub(crate) fn restore_labelled_detours(
    edges: &mut [Edge],
    originals: &[(usize, Vec<Pt>)],
    nodes: &[Node],
    map: &NodeMap,
) {
    for (k, old) in originals {
        let e = &edges[*k];
        let Some(label) = e.label_node_id.as_deref().filter(|l| !l.is_empty()) else {
            continue;
        };
        let Some(b) = map.get(nodes, label).and_then(rect_of_node) else {
            continue;
        };
        if !runs_through(e.pts(), &b) && runs_through(old, &b) {
            edges[*k].points = Some(old.clone());
        }
    }
}
