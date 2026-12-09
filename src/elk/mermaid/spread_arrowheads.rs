//! `spreadArrowheads.ts` (Mermaid 12.4): the nodes whose implicit ports ELK
//! would pack so tightly that the arrowheads on one side overlap.

use std::collections::{HashMap, HashSet};

use super::find_common_ancestor::TreeData;
use super::render::{dir2_elk_direction, ElkEdgeJson};
use super::{Edge, Node};

/// How far a marker reaches across its edge, in px: `MARKER_EXTENT`, by
/// arrow type, then plain or margin (neo) variant, then start or end.
fn marker_extent(arrow_type: &str, is_start: bool, margin: bool) -> f64 {
    let (plain, neo) = match arrow_type {
        "arrow_point" => ((8.0, 8.0), (14.0, 12.8)),
        "arrow_circle" => ((11.0, 11.0), (14.0, 14.0)),
        "arrow_cross" => ((11.0, 11.0), (12.0, 12.0)),
        // `UNMEASURED_MARKER_EXTENT`: relation and cardinality markers.
        _ => return 8.0,
    };
    let (start, end) = if margin { neo } else { plain };
    if is_start {
        start
    } else {
        end
    }
}

/// ELK keeps its implicit ports this far inside `portsSurrounding`.
const PORT_INSET: f64 = 2.0;

/// Fewer arrowheads than this on a side are left to ELK.
const FEWEST_ARROWHEADS_TO_SPREAD: u32 = 3;

/// `elkPortGap`: the distance ELK leaves between `ports` implicit ports on a
/// side `side` long, with the default port alignment.
fn elk_port_gap(side: f64, ports: u32, corner_margin: f64) -> f64 {
    (side - 2.0 * (corner_margin - PORT_INSET).max(0.0)) / f64::from(ports + 1)
}

/// What ends on one side of a node.
#[derive(Default)]
struct Side {
    ports: u32,
    arrowheads: u32,
    /// The widest marker among the arrowheads.
    extent: f64,
}

fn carries_arrowhead(arrow_type: Option<&str>) -> Option<&str> {
    arrow_type.filter(|t| !t.is_empty() && *t != "none")
}

fn add_end<'a>(
    sides: &mut HashMap<&'a str, Side>,
    node_id: Option<&'a str>,
    arrow_type: Option<&str>,
    margin: bool,
    is_start: bool,
) {
    let Some(id) = node_id else { return };
    let side = sides.entry(id).or_default();
    side.ports += 1;
    if let Some(t) = carries_arrowhead(arrow_type) {
        side.arrowheads += 1;
        side.extent = side.extent.max(marker_extent(t, is_start, margin));
    }
}

fn overlaps(side: Option<&Side>, length: f64, corner_margin: f64) -> bool {
    side.is_some_and(|s| {
        s.arrowheads >= FEWEST_ARROWHEADS_TO_SPREAD
            && elk_port_gap(length, s.ports, corner_margin) < s.extent
    })
}

/// `directionAround`: the direction of the nearest ancestor with a direction
/// of its own, else the diagram's.
fn direction_around(
    id: &str,
    node_by_id: &HashMap<&str, &Node>,
    tree: &TreeData,
    diagram: &'static str,
) -> &'static str {
    let mut cur = tree.parent_by_id.get(id);
    while let Some(p) = cur {
        if let Some(dir) = node_by_id.get(p.as_str()).and_then(|n| n.dir.as_deref()) {
            return dir2_elk_direction(Some(dir));
        }
        cur = tree.parent_by_id.get(p);
    }
    diagram
}

/// `spreadCrowdedArrowheads` / `nodesToSpreadPorts`: the ids of the nodes
/// whose ports ELK should spread across the side (CENTER alignment).
pub(crate) fn nodes_to_spread_ports(
    nodes: &[Node],
    data_edges: &[Edge],
    elk_edges: &[ElkEdgeJson],
    direction: Option<&str>,
    tree: &TreeData,
    corner_margin: f64,
) -> HashSet<String> {
    let mut entering: HashMap<&str, Side> = HashMap::new();
    let mut leaving: HashMap<&str, Side> = HashMap::new();
    for e in elk_edges {
        if e.start == e.end {
            continue;
        }
        let d = &data_edges[e.layout_index];
        let (end_side, start_side) = if e.layout_reversed {
            (&mut leaving, &mut entering)
        } else {
            (&mut entering, &mut leaving)
        };
        let margin = d.margin_markers;
        add_end(
            end_side,
            e.end.as_deref(),
            d.arrow_type_end.as_deref(),
            margin,
            false,
        );
        add_end(
            start_side,
            e.start.as_deref(),
            d.arrow_type_start.as_deref(),
            margin,
            true,
        );
    }
    let node_by_id: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let diagram = dir2_elk_direction(direction);
    nodes
        .iter()
        .filter(|n| {
            let dir = direction_around(&n.id, &node_by_id, tree, diagram);
            let length = if matches!(dir, "RIGHT" | "LEFT") {
                n.height
            } else {
                n.width
            };
            !n.is_group
                && length.is_some_and(|l| {
                    overlaps(entering.get(n.id.as_str()), l, corner_margin)
                        || overlaps(leaving.get(n.id.as_str()), l, corner_margin)
                })
        })
        .map(|n| n.id.clone())
        .collect()
}
