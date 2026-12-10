//! `grid/labelGeometry.ts` and `grid/labelSpacing.ts`: how much room an edge
//! label needs between two neighbouring tracks.

use std::collections::HashMap;

use super::placement::{GridCellStack, GridResolvedPlacement};
use super::types::*;
use crate::elk::mermaid::{Edge, LayoutData, Node};

pub(crate) const GRID_LABEL_CLEARANCE: f64 = 6.0;
pub(crate) const GRID_EDGE_END_MARKER_CLEARANCE: f64 = 12.0;
pub(crate) const GRID_LABEL_SPAN_MARGIN: f64 = 2.0;

/// `GridLabelSpanRequirement`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GridLabelSpanRequirement {
    pub along: f64,
    pub cross: f64,
    pub start_inset: f64,
    pub end_inset: f64,
    pub required_along_span: f64,
}

/// `gridLabelSpanRequirement`; `horizontal` is the `H` orientation.
pub(crate) fn grid_label_span_requirement(
    label: &Node,
    horizontal: bool,
) -> Option<GridLabelSpanRequirement> {
    if !is_finite_positive(label.width) || !is_finite_positive(label.height) {
        return None;
    }
    let (w, h) = (label.width.unwrap(), label.height.unwrap());
    let (along, cross) = if horizontal { (w, h) } else { (h, w) };
    let inset = GRID_LABEL_CLEARANCE.max(GRID_EDGE_END_MARKER_CLEARANCE);
    Some(GridLabelSpanRequirement {
        along,
        cross,
        start_inset: inset,
        end_inset: inset,
        required_along_span: along + inset + inset + GRID_LABEL_SPAN_MARGIN,
    })
}

/// `gridLabelRequiredSegmentLength`.
pub(crate) fn grid_label_required_segment_length(label: &Node, horizontal: bool) -> f64 {
    let along = if horizontal {
        label.width
    } else {
        label.height
    };
    if is_finite_positive(along) {
        along.unwrap() + GRID_LABEL_CLEARANCE * 2.0
    } else {
        0.0
    }
}

/// `GridLabelRequirements`: labelled edges (edge, label node) by
/// container, and the self-loop requirements by edge, in insertion order.
#[derive(Clone, Debug, Default)]
pub(crate) struct GridLabelRequirements {
    pub by_container: HashMap<Cid, Vec<(usize, usize)>>,
    pub self_loops: Vec<(usize, GridLabelSpanRequirement)>,
}

/// `buildGridLabelRequirements`.
pub(crate) fn build_grid_label_requirements(
    data: &LayoutData,
    forest: &GridForest,
) -> GridLabelRequirements {
    let mut out = GridLabelRequirements::default();
    let root = forest.root();
    let container_of = |n: &Node| -> Option<Cid> {
        match &n.parent_id {
            None => Some(root),
            Some(p) if p == ROOT_CONTAINER_ID => Some(root),
            Some(p) => forest.node_by_id.get(p).copied().or(Some(usize::MAX)),
        }
    };
    for (k, edge) in data.edges.iter().enumerate() {
        let (Some(start), Some(end), Some(label_id)) = (
            edge.start.as_deref().filter(|s| !s.is_empty()),
            edge.end.as_deref().filter(|s| !s.is_empty()),
            edge.label_node_id.as_deref().filter(|s| !s.is_empty()),
        ) else {
            continue;
        };
        let (Some(&label), Some(&source), Some(&target)) = (
            forest.node_by_id.get(label_id),
            forest.node_by_id.get(start),
            forest.node_by_id.get(end),
        ) else {
            continue;
        };
        if start == end {
            if let Some(req) = grid_label_span_requirement(&data.nodes[label], true) {
                match out
                    .self_loops
                    .iter_mut()
                    .find(|(e, _)| data.edges[*e].id == edge.id)
                {
                    Some(entry) => entry.1 = req,
                    None => out.self_loops.push((k, req)),
                }
            }
            continue;
        }
        let sc = container_of(&data.nodes[source]);
        let tc = container_of(&data.nodes[target]);
        if sc != tc {
            continue;
        }
        out.by_container
            .entry(sc.unwrap())
            .or_default()
            .push((k, label));
    }
    out
}

/// `trackOrigins`.
fn track_origin(tracks: &[i64], sizes: &HashMap<i64, f64>, gap: f64, track: i64) -> Option<f64> {
    let mut cursor = 0.0;
    for &t in tracks {
        if t == track {
            return Some(cursor);
        }
        cursor += sizes.get(&t).copied().unwrap_or(0.0) + gap;
    }
    None
}

/// `crossAxisFits`.
fn cross_axis_fits(
    track: i64,
    cross: f64,
    tracks: &[i64],
    sizes: &HashMap<i64, f64>,
    gap: f64,
) -> bool {
    let (Some(origin), Some(&size)) = (track_origin(tracks, sizes, gap, track), sizes.get(&track))
    else {
        return false;
    };
    let center = origin + size / 2.0;
    let low = center - cross / 2.0;
    let high = center + cross / 2.0;
    let mut cursor = 0.0;
    for &other in tracks {
        let other_origin = cursor;
        let other_size = sizes.get(&other).copied().unwrap_or(0.0);
        cursor += other_size + gap;
        if other == track {
            continue;
        }
        let other_end = other_origin + other_size;
        if !(high <= other_origin || low >= other_end) {
            return false;
        }
    }
    true
}

/// `areConsecutive`.
fn are_consecutive(first: i64, second: i64, tracks: &[i64]) -> bool {
    let low = first.min(second);
    let high = first.max(second);
    match tracks.iter().position(|&t| t == low) {
        Some(i) => tracks.get(i + 1) == Some(&high),
        None => false,
    }
}

fn add_gap(gaps: &mut HashMap<i64, f64>, track: i64, required: f64) {
    let e = gaps.entry(track).or_insert(0.0);
    *e = e.max(required);
}

/// `GridContainerLabelGaps`.
#[derive(Default)]
pub(crate) struct GridContainerLabelGaps {
    pub row_gap_after: HashMap<i64, f64>,
    pub column_gap_after: HashMap<i64, f64>,
}

/// `deriveGridContainerLabelGaps`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn derive_grid_container_label_gaps(
    nodes: &[Node],
    edges: &[Edge],
    entries: &[(usize, usize)],
    placements: &[GridResolvedPlacement],
    _cells: &[GridCellStack],
    row_heights: &HashMap<i64, f64>,
    column_widths: &HashMap<i64, f64>,
    sorted_rows: &[i64],
    sorted_columns: &[i64],
    row_gap: f64,
    column_gap: f64,
) -> GridContainerLabelGaps {
    let mut out = GridContainerLabelGaps::default();
    if entries.is_empty() {
        return out;
    }
    let by_id = |id: Option<&str>| -> Option<&GridResolvedPlacement> {
        let id = id?;
        placements.iter().find(|p| nodes[p.item].id == id)
    };
    for &(e, label) in entries {
        let edge = &edges[e];
        let (Some(source), Some(target)) =
            (by_id(edge.start.as_deref()), by_id(edge.end.as_deref()))
        else {
            continue;
        };
        if source.row == target.row && are_consecutive(source.column, target.column, sorted_columns)
        {
            if let Some(req) = grid_label_span_requirement(&nodes[label], true) {
                if cross_axis_fits(source.row, req.cross, sorted_rows, row_heights, row_gap) {
                    add_gap(
                        &mut out.column_gap_after,
                        source.column.min(target.column),
                        req.required_along_span,
                    );
                }
            }
            continue;
        }
        if source.column == target.column && are_consecutive(source.row, target.row, sorted_rows) {
            if let Some(req) = grid_label_span_requirement(&nodes[label], false) {
                if cross_axis_fits(
                    source.column,
                    req.cross,
                    sorted_columns,
                    column_widths,
                    column_gap,
                ) {
                    add_gap(
                        &mut out.row_gap_after,
                        source.row.min(target.row),
                        req.required_along_span,
                    );
                }
            }
        }
    }
    out
}
