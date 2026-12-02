//! `BKAligner`: block building and inner shifting (see `BKNodePlacer`).

use std::collections::HashSet;

use super::bk_aligned_layout::{id, jmax, BKAlignedLayout, HDirection, VDirection};
use super::neighborhood_information::NeighborhoodInformation;
use crate::elk::layered::graph::{Arena, EdgeId, GraphId};
use crate::elk::layered::options::NodeType;
use crate::elk::layered::p4nodes::bk_node_placer::{get_blocks, get_edge};

/// `BKAligner`.
pub(crate) struct BKAligner<'n> {
    /// The graph to process.
    layered_graph: GraphId,
    /// Information about a node's neighbors and index within its layer.
    ni: &'n NeighborhoodInformation,
}

impl<'n> BKAligner<'n> {
    pub fn new(layered_graph: GraphId, ni: &'n NeighborhoodInformation) -> Self {
        BKAligner { layered_graph, ni }
    }

    /// `verticalAlignment(bal, markedEdges)`: groups nodes into blocks,
    /// resolving type 1 conflicts in favor of long edges.
    pub fn vertical_alignment(
        &self,
        a: &Arena,
        bal: &mut BKAlignedLayout,
        marked_edges: &HashSet<EdgeId>,
    ) {
        let ni = self.ni;
        // Initialize root and align maps
        for &layer in &a[self.layered_graph].layers {
            for &v in &a[layer].nodes {
                let i = id(a, v);
                bal.root[i] = v;
                bal.align[i] = v;
                bal.inner_shift[i] = 0.0;
            }
        }

        let mut layers = a[self.layered_graph].layers.clone();
        // If the horizontal direction is LEFT, the layers are traversed from right to left
        if bal.hdir == Some(HDirection::Left) {
            layers.reverse();
        }

        for layer in layers {
            // r denotes the position in layer order where the last block was found
            let mut r: i64 = -1;
            let mut nodes = a[layer].nodes.clone();
            if bal.vdir == Some(VDirection::Up) {
                r = i32::MAX as i64;
                nodes.reverse();
            }

            for v_i_k in nodes {
                let vi = id(a, v_i_k);
                let neighbors = if bal.hdir == Some(HDirection::Left) {
                    &ni.right_neighbors[vi]
                } else {
                    &ni.left_neighbors[vi]
                };

                if !neighbors.is_empty() {
                    // When a node has many upper neighbors, consider only the (two) nodes in the middle.
                    let d = neighbors.len() as f64;
                    let low = ((d + 1.0) / 2.0).floor() as i64 - 1;
                    let high = ((d + 1.0) / 2.0).ceil() as i64 - 1;

                    let ms: Vec<i64> = if bal.vdir == Some(VDirection::Up) {
                        (low..=high).rev().collect()
                    } else {
                        (low..=high).collect()
                    };
                    for m in ms {
                        if bal.align[vi] == v_i_k {
                            let (u_m, edge) = neighbors[m as usize];
                            let u_m_index = ni.node_index[id(a, u_m)] as i64;
                            let free = if bal.vdir == Some(VDirection::Up) {
                                r > u_m_index
                            } else {
                                r < u_m_index
                            };
                            if !marked_edges.contains(&edge) && free {
                                let ui = id(a, u_m);
                                bal.align[ui] = v_i_k;
                                bal.root[vi] = bal.root[ui];
                                bal.align[vi] = bal.root[vi];
                                let ri = id(a, bal.root[vi]);
                                bal.od[ri] &= a[v_i_k].ty == NodeType::LongEdge;
                                r = u_m_index;
                            }
                        }
                    }
                }
            }
        }
    }

    /// `insideBlockShift(bal)`: moves nodes inside a block so that the edges
    /// inside it are straight, and computes the block sizes.
    pub fn inside_block_shift(&self, a: &Arena, bal: &mut BKAlignedLayout) {
        let blocks = get_blocks(a, bal);
        for (root, _) in blocks {
            let ri = id(a, root);
            // Reserve space for the root node
            let mut space_above = a[root].margin.top;
            let mut space_below = a[root].size.y + a[root].margin.bottom;
            bal.inner_shift[ri] = 0.0;

            // Iterate over all other nodes of the block
            let mut current = root;
            loop {
                let next = bal.align[id(a, current)];
                if next == root {
                    break;
                }
                // Find the edge between the current and the next node
                let edge = get_edge(a, current, next).expect("edge inside block");
                let (src, tgt) = (a.source(edge), a.target(edge));

                let port_pos_diff = if bal.hdir == Some(HDirection::Left) {
                    a[tgt].pos.y + a[tgt].anchor.y - a[src].pos.y - a[src].anchor.y
                } else {
                    a[src].pos.y + a[src].anchor.y - a[tgt].pos.y - a[tgt].anchor.y
                };

                let next_inner_shift = bal.inner_shift[id(a, current)] + port_pos_diff;
                bal.inner_shift[id(a, next)] = next_inner_shift;

                space_above = jmax(space_above, a[next].margin.top - next_inner_shift);
                space_below = jmax(
                    space_below,
                    next_inner_shift + a[next].size.y + a[next].margin.bottom,
                );

                current = next;
            }

            // Adjust each node's inner shift by the space required above the root
            current = root;
            loop {
                let ci = id(a, current);
                bal.inner_shift[ci] += space_above;
                current = bal.align[ci];
                if current == root {
                    break;
                }
            }

            bal.block_size[ri] = space_above + space_below;
        }
    }
}
