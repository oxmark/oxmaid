//! `BKNodePlacer`: node placement after Brandes and Köpf, extended to
//! cope with ports, node sizes and margins.
//!
//! Type 1 conflicts are marked first; then, for each of the four directions
//! (or only the fixed one), blocks are built (`BKAligner`) and placed
//! (`BKCompactor`). Finally either the balanced (median) layout or the
//! smallest feasible one is applied.

use std::collections::HashSet;

use super::bk::bk_aligned_layout::{id, jmax, jmin, BKAlignedLayout, HDirection, VDirection};
use super::bk::bk_aligner::BKAligner;
use super::bk::bk_compactor::BKCompactor;
use super::bk::neighborhood_information::NeighborhoodInformation;
use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId};
use crate::elk::layered::options::{FixedAlignment, NodeType};
use crate::elk::layered::props::{NodePlacementBkFixedAlignment, NodePlacementFavorStraightEdges};

/// The minimum number of layers we need to have conflicts.
const MIN_LAYERS_FOR_CONFLICTS: usize = 3;

/// `BKNodePlacer`.
struct BKNodePlacer {
    l_graph: GraphId,
    /// Edges involved in type 1 conflicts.
    marked_edges: HashSet<EdgeId>,
    /// Precalculated information on nodes' neighborhoods.
    ni: NeighborhoodInformation,
}

/// `BKNodePlacer.process`.
pub(crate) fn process(a: &mut Arena, layered_graph: GraphId) {
    // Precalculate some information that we require during the following processes.
    let ni = NeighborhoodInformation::build_for(a, layered_graph);
    let mut placer = BKNodePlacer {
        l_graph: layered_graph,
        marked_edges: HashSet::new(),
        ni,
    };
    let a_ro: &Arena = a;

    // a balanced layout is desired if
    //  a) no specific alignment is set and straight edges are not desired
    //  b) a balanced alignment is enforced
    let align = a_ro[layered_graph]
        .props
        .get::<NodePlacementBkFixedAlignment>();
    let favor_straight_edges = a_ro[layered_graph]
        .props
        .get::<NodePlacementFavorStraightEdges>();
    let produce_balanced_layout = (align == FixedAlignment::None && !favor_straight_edges)
        || align == FixedAlignment::Balanced;

    // Mark type 1 conflicts (the same for all directions).
    placer.mark_conflicts(a_ro, layered_graph);

    let node_count = placer.ni.node_count;
    let new_layout = |v, h| BKAlignedLayout::new(layered_graph, node_count, Some(v), Some(h));
    let mut layouts: Vec<BKAlignedLayout> = match align {
        FixedAlignment::LeftDown => vec![new_layout(VDirection::Down, HDirection::Left)],
        FixedAlignment::LeftUp => vec![new_layout(VDirection::Up, HDirection::Left)],
        FixedAlignment::RightDown => vec![new_layout(VDirection::Down, HDirection::Right)],
        FixedAlignment::RightUp => vec![new_layout(VDirection::Up, HDirection::Right)],
        _ => vec![
            new_layout(VDirection::Down, HDirection::Right),
            new_layout(VDirection::Up, HDirection::Right),
            new_layout(VDirection::Down, HDirection::Left),
            new_layout(VDirection::Up, HDirection::Left),
        ],
    };

    let aligner = BKAligner::new(layered_graph, &placer.ni);
    for bal in &mut layouts {
        // Determine the nodes' memberships in blocks.
        aligner.vertical_alignment(a_ro, bal, &placer.marked_edges);
        // Align connected ports within a block and compute the block sizes.
        aligner.inside_block_shift(a_ro, bal);
    }

    let mut compacter = BKCompactor::new(a_ro, layered_graph, &placer.ni);
    for bal in &mut layouts {
        // Determine the y coordinates of the blocks.
        compacter.horizontal_compaction(a_ro, bal);
    }

    // Choose a layout: the balanced one if requested and feasible, otherwise
    // the smallest feasible one (the first of equally small ones).
    let mut balanced: Option<BKAlignedLayout> = None;
    if produce_balanced_layout {
        let b = placer.create_balanced_layout(a_ro, &layouts, node_count);
        if check_order_constraint(a_ro, layered_graph, &b) {
            balanced = Some(b);
        }
    }
    let chosen_layout: &BKAlignedLayout = match &balanced {
        Some(b) => b,
        None => {
            let mut chosen: Option<&BKAlignedLayout> = None;
            for bal in &layouts {
                if check_order_constraint(a_ro, layered_graph, bal)
                    && match chosen {
                        None => true,
                        Some(c) => c.layout_size(a_ro) > bal.layout_size(a_ro),
                    }
                {
                    chosen = Some(bal);
                }
            }
            // If no layout is correct, the first one is chosen by default.
            chosen.unwrap_or(&layouts[0])
        }
    };

    // Apply calculated positions to nodes.
    let ys: Vec<(NodeId, f64)> = a_ro
        .layered_nodes(layered_graph)
        .into_iter()
        .map(|n| {
            let i = id(a_ro, n);
            (n, chosen_layout.yv(i) + chosen_layout.inner_shift[i])
        })
        .collect();
    for (n, y) in ys {
        a[n].pos.y = y;
    }
}

impl BKNodePlacer {
    /// `markConflicts`: marks type 1 conflicts (non-inner segments crossing
    /// inner segments of long edges).
    fn mark_conflicts(&mut self, a: &Arena, layered_graph: GraphId) {
        let layers = &a[layered_graph].layers;
        let number_of_layers = layers.len();
        if number_of_layers < MIN_LAYERS_FOR_CONFLICTS {
            return;
        }

        let layer_size: Vec<usize> = layers.iter().map(|&l| a[l].nodes.len()).collect();

        for i in 1..number_of_layers - 1 {
            // Java iterates the layer list from index 2 here (sic): the
            // "current layer" is layer i + 1.
            let current_layer = layers[i + 1];
            let nodes = &a[current_layer].nodes;

            let mut k_0: usize = 0;
            let mut l: usize = 0;

            for l_1 in 0..layer_size[i + 1] {
                let v_l_i = nodes[l_1];
                if l_1 == layer_size[i + 1] - 1
                    || self.incident_to_inner_segment(a, v_l_i, i + 1, i)
                {
                    let mut k_1 = layer_size[i] as i64 - 1;
                    if self.incident_to_inner_segment(a, v_l_i, i + 1, i) {
                        let first = self.ni.left_neighbors[id(a, v_l_i)][0].0;
                        k_1 = self.ni.node_index[id(a, first)] as i64;
                    }

                    while l <= l_1 {
                        let v_l = nodes[l];
                        if !self.incident_to_inner_segment(a, v_l, i + 1, i) {
                            for &(upper, edge) in &self.ni.left_neighbors[id(a, v_l)] {
                                let k = self.ni.node_index[id(a, upper)] as i64;
                                if k < k_0 as i64 || k > k_1 {
                                    self.marked_edges.insert(edge);
                                }
                            }
                        }
                        l += 1;
                    }
                    k_0 = k_1 as usize;
                }
            }
        }
    }

    /// `createBalancedLayout`: the median of the layouts.
    fn create_balanced_layout(
        &self,
        a: &Arena,
        layouts: &[BKAlignedLayout],
        node_count: usize,
    ) -> BKAlignedLayout {
        let no_of_layouts = layouts.len();
        let mut balanced = BKAlignedLayout::new(self.l_graph, node_count, None, None);
        let mut width = vec![0.0; no_of_layouts];
        let mut min = vec![i32::MAX as f64; no_of_layouts];
        let mut max = vec![i32::MIN as f64; no_of_layouts];
        let mut min_width_layout = 0;

        let nodes = a.layered_nodes(self.l_graph);
        for i in 0..no_of_layouts {
            let bal = &layouts[i];
            width[i] = bal.layout_size(a);
            if width[min_width_layout] > width[i] {
                min_width_layout = i;
            }
            for &n in &nodes {
                let ni = id(a, n);
                let node_pos_y = bal.yv(ni) + bal.inner_shift[ni];
                min[i] = jmin(min[i], node_pos_y);
                max[i] = jmax(max[i], node_pos_y + a[n].size.y);
            }
        }

        // Find the shift between the smallest and the layouts
        let mut shift = vec![0.0; no_of_layouts];
        for i in 0..no_of_layouts {
            if layouts[i].vdir == Some(VDirection::Down) {
                shift[i] = min[min_width_layout] - min[i];
            } else {
                shift[i] = max[min_width_layout] - max[i];
            }
        }

        // Calculated y-coordinates for a balanced placement
        let mut calculated_ys = vec![0.0; no_of_layouts];
        for &n in &nodes {
            let ni = id(a, n);
            for i in 0..no_of_layouts {
                calculated_ys[i] = layouts[i].yv(ni) + layouts[i].inner_shift[ni] + shift[i];
            }
            // Arrays.sort(double[]): numerical order, -0.0 before 0.0
            calculated_ys.sort_by(f64::total_cmp);
            balanced.y[ni] = Some((calculated_ys[1] + calculated_ys[2]) / 2.0);
            // the inner shift is included in the balanced y coordinate
            balanced.inner_shift[ni] = 0.0;
        }

        balanced
    }

    /// `incidentToInnerSegment`: whether `node` is part of a long edge
    /// between the layers `layer1` (the node's) and `layer2`.
    fn incident_to_inner_segment(
        &self,
        a: &Arena,
        node: NodeId,
        layer1: usize,
        layer2: usize,
    ) -> bool {
        if a[node].ty == NodeType::LongEdge {
            for edge in a.incoming_edges(node) {
                let src = a.source_node(edge);
                if a[src].ty == NodeType::LongEdge
                    && self.ni.layer_index[a[a[src].layer.expect("layer")].id as usize] == layer2
                    && self.ni.layer_index[a[a[node].layer.expect("layer")].id as usize] == layer1
                {
                    return true;
                }
            }
        }
        false
    }
}

/// `getEdge(source, target)`: an edge between the two nodes.
pub(crate) fn get_edge(a: &Arena, source: NodeId, target: NodeId) -> Option<EdgeId> {
    a.connected_edges(source)
        .into_iter()
        .find(|&e| a.target_node(e) == target || a.source_node(e) == target)
}

/// `getBlocks(bal)`: the blocks by root, in order of first appearance.
pub(crate) fn get_blocks(a: &Arena, bal: &BKAlignedLayout) -> Vec<(NodeId, Vec<NodeId>)> {
    let mut blocks: Vec<(NodeId, Vec<NodeId>)> = Vec::new();
    let mut index: std::collections::HashMap<NodeId, usize> = std::collections::HashMap::new();
    for n in a.layered_nodes(bal.layered_graph) {
        let root = bal.root[id(a, n)];
        let i = *index.entry(root).or_insert_with(|| {
            blocks.push((root, Vec::new()));
            blocks.len() - 1
        });
        blocks[i].1.push(n);
    }
    blocks
}

/// `checkOrderConstraint`: whether all nodes keep their order in their
/// layers and do not overlap.
fn check_order_constraint(a: &Arena, layered_graph: GraphId, bal: &BKAlignedLayout) -> bool {
    let mut feasible = true;
    for &layer in &a[layered_graph].layers {
        let mut pos = f64::NEG_INFINITY;
        for &node in &a[layer].nodes {
            let i = id(a, node);
            let top = bal.yv(i) + bal.inner_shift[i] - a[node].margin.top;
            let bottom = bal.yv(i) + bal.inner_shift[i] + a[node].size.y + a[node].margin.bottom;
            if top > pos && bottom > pos {
                pos = bal.yv(i) + bal.inner_shift[i] + a[node].size.y + a[node].margin.bottom;
            } else {
                feasible = false;
                break;
            }
        }
        if !feasible {
            break;
        }
    }
    feasible
}
