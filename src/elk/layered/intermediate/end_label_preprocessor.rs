//! `EndLabelPreprocessor`: places head and tail labels next to the ports
//! they belong to, in label cells relative to their node, and enlarges the
//! node margins to make room for them.

use super::label_cell::{
    ElkRectangle, HorizontalLabelAlignment, LabelCell, VerticalLabelAlignment,
};
use super::rectangle_strip_overlap_remover::{
    OverlapRemovalDirection, RectangleStripOverlapRemover,
};
use crate::elk::layered::graph::{Arena, GraphId, LabelId, NodeId, PortId};
use crate::elk::layered::options::{EdgeLabelPlacement, LabelSide, PortSide};
use crate::elk::layered::props::{
    properties, DirectionProp, EdgeLabelsPlacement, EdgeThickness, EndLabelEdge, LabelSideProp,
    MaxEdgeThickness, Origin, OriginProp, PortDummy, SpacingEdgeLabel, SpacingLabelLabel,
};

properties! {
    /// `InternalProperties.END_LABELS`: the label cell of each port with end labels.
    EndLabels: Option<Vec<(PortId, LabelCell)>> = None, "endLabels";
}

/// `EndLabelPreprocessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let edge_label_spacing = a[g].props.get::<SpacingEdgeLabel>();
    let label_label_spacing = a[g].props.get::<SpacingLabelLabel>();
    let vertical = a[g].props.get::<DirectionProp>().is_vertical();
    for n in a.layered_nodes(g) {
        process_node(a, n, edge_label_spacing, label_label_spacing, vertical);
    }
}

fn process_node(a: &mut Arena, node: NodeId, els: f64, lls: f64, vertical: bool) {
    let ports = a[node].ports.clone();
    let mut cells: Vec<Option<LabelCell>> = Vec::with_capacity(ports.len());
    for (i, &p) in ports.iter().enumerate() {
        a[p].id = i as i32;
        let labels = gather_labels(a, p);
        cells.push(create_configured_label_cell(a, labels, lls, vertical));
    }
    place_labels(a, node, &mut cells, lls, els, vertical);
    let map: Vec<(PortId, LabelCell)> = ports
        .iter()
        .zip(cells.iter())
        .filter_map(|(&p, c)| c.clone().map(|c| (p, c)))
        .collect();
    if !map.is_empty() {
        a[node].props.set::<EndLabels>(Some(map));
        update_node_margins(a, node, &cells);
    }
}

fn create_configured_label_cell(
    a: &Arena,
    labels: Option<Vec<LabelId>>,
    lls: f64,
    vertical: bool,
) -> Option<LabelCell> {
    let labels = labels?;
    if labels.is_empty() {
        return None;
    }
    let mut cell = LabelCell::new(lls, !vertical);
    for l in labels {
        cell.add_label(a, l);
    }
    cell.cell_rectangle.height = cell.minimum_height();
    cell.cell_rectangle.width = cell.minimum_width();
    Some(cell)
}

/// `EndLabelPreprocessor.gatherLabels(port)`: the end labels of the edges at
/// `port` (and at the ports of its external port dummy), or `None` if no edge
/// is incident.
pub(crate) fn gather_labels(a: &mut Arena, port: PortId) -> Option<Vec<LabelId>> {
    let mut labels = Vec::new();
    let mut max_thickness = gather_labels_into(a, port, &mut labels);
    if let Some(dummy) = a[port].props.get::<PortDummy>() {
        for dp in a[dummy].ports.clone() {
            if a[dp].props.get::<OriginProp>() == Some(Origin::Port(port)) {
                max_thickness = max_thickness.max(gather_labels_into(a, dp, &mut labels));
            }
        }
    }
    if !labels.is_empty() {
        a[port].props.set::<MaxEdgeThickness>(max_thickness);
    }
    if max_thickness != -1.0 {
        Some(labels)
    } else {
        None
    }
}

fn gather_labels_into(a: &mut Arena, port: PortId, target: &mut Vec<LabelId>) -> f64 {
    let mut max_thickness: f64 = -1.0;
    for e in a.port_connected_edges(port) {
        max_thickness = max_thickness.max(a[e].props.get::<EdgeThickness>());
        let wanted = if a[e].source == Some(port) {
            EdgeLabelPlacement::Tail
        } else {
            EdgeLabelPlacement::Head
        };
        let labels: Vec<LabelId> = a[e]
            .labels
            .iter()
            .copied()
            .filter(|&l| a[l].props.get::<EdgeLabelsPlacement>() == wanted)
            .collect();
        for &l in &labels {
            if !a[l].props.has::<EndLabelEdge>() {
                a[l].props.set::<EndLabelEdge>(Some(e));
            }
        }
        target.extend(labels);
    }
    max_thickness
}

fn place_labels(
    a: &mut Arena,
    node: NodeId,
    cells: &mut [Option<LabelCell>],
    lls: f64,
    els: f64,
    vertical: bool,
) {
    for p in a[node].ports.clone() {
        if let Some(cell) = cells[a[p].id as usize].as_mut() {
            place_port_labels(a, p, cell, els);
        }
    }
    if vertical {
        remove_label_overlaps(a, node, cells, PortSide::East, 2.0 * lls, els);
        remove_label_overlaps(a, node, cells, PortSide::West, 2.0 * lls, els);
    } else {
        remove_label_overlaps(a, node, cells, PortSide::North, 2.0 * lls, els);
        remove_label_overlaps(a, node, cells, PortSide::South, 2.0 * lls, els);
    }
}

fn label_side(a: &Arena, cell: &LabelCell) -> LabelSide {
    a[cell.labels[0]].props.get::<LabelSideProp>()
}

fn place_port_labels(a: &Arena, port: PortId, cell: &mut LabelCell, els: f64) {
    let node = a.port_node(port);
    let node_size = a[node].size;
    let margin = a[node].margin;
    let anchor = a[port].pos + a[port].anchor;
    let thickness = a[port].props.get::<MaxEdgeThickness>();
    let above = label_side(a, cell) == LabelSide::Above;
    let r = &mut cell.cell_rectangle;
    match a[port].side {
        PortSide::North | PortSide::South => {
            if a[port].side == PortSide::North {
                cell.vertical_alignment = VerticalLabelAlignment::Bottom;
                r.y = -margin.top - els - r.height;
            } else {
                cell.vertical_alignment = VerticalLabelAlignment::Top;
                r.y = node_size.y + margin.bottom + els;
            }
            if above {
                cell.horizontal_alignment = HorizontalLabelAlignment::Right;
                r.x = anchor.x - thickness - els - r.width;
            } else {
                cell.horizontal_alignment = HorizontalLabelAlignment::Left;
                r.x = anchor.x + thickness + els;
            }
        }
        PortSide::East | PortSide::West => {
            if a[port].side == PortSide::East {
                cell.horizontal_alignment = HorizontalLabelAlignment::Left;
                r.x = node_size.x + margin.right + els;
            } else {
                cell.horizontal_alignment = HorizontalLabelAlignment::Right;
                r.x = -margin.left - els - r.width;
            }
            if above {
                cell.vertical_alignment = VerticalLabelAlignment::Bottom;
                r.y = anchor.y - thickness - els - r.height;
            } else {
                cell.vertical_alignment = VerticalLabelAlignment::Top;
                r.y = anchor.y + thickness + els;
            }
        }
        PortSide::Undefined => {}
    }
}

fn remove_label_overlaps(
    a: &Arena,
    node: NodeId,
    cells: &mut [Option<LabelCell>],
    side: PortSide,
    gap: f64,
    els: f64,
) {
    let dir = match side {
        PortSide::North => OverlapRemovalDirection::Up,
        PortSide::South => OverlapRemovalDirection::Down,
        PortSide::East => OverlapRemovalDirection::Right,
        _ => OverlapRemovalDirection::Left,
    };
    let size = a[node].size;
    let m = a[node].margin;
    let start = match side {
        PortSide::North => -m.top - els,
        PortSide::South => size.y + m.bottom + els,
        PortSide::East => size.x + m.right + els,
        PortSide::West => -m.left - els,
        PortSide::Undefined => 0.0,
    };
    let mut remover = RectangleStripOverlapRemover::create_for_direction(dir)
        .with_gap(gap, gap)
        .with_start_coordinate(start);
    let mut indices = Vec::new();
    for p in a.ports_on_side(node, side) {
        let i = a[p].id as usize;
        if let Some(c) = &cells[i] {
            remover.add_rectangle(c.cell_rectangle);
            indices.push(i);
        }
    }
    let (_, rects) = remover.remove_overlaps();
    for (i, r) in indices.into_iter().zip(rects) {
        cells[i].as_mut().unwrap().cell_rectangle = r;
    }
}

fn update_node_margins(a: &mut Arena, node: NodeId, cells: &[Option<LabelCell>]) {
    let size = a[node].size;
    let m = a[node].margin;
    let mut rect = ElkRectangle::new(
        -m.left,
        -m.top,
        m.left + size.x + m.right,
        m.top + size.y + m.bottom,
    );
    for c in cells.iter().flatten() {
        rect.union(&c.cell_rectangle);
    }
    let m = &mut a[node].margin;
    m.left = -rect.x;
    m.top = -rect.y;
    m.right = rect.width - m.left - size.x;
    m.bottom = rect.height - m.top - size.y;
}
