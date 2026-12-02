//! `BKAlignedLayout`: all information about a layout in one of the four
//! direction combinations.
//!
//! Arrays are indexed by `LNode.id` (assigned by `NeighborhoodInformation`).

use super::neighborhood_information::NeighborhoodInformation;
use crate::elk::layered::graph::{Arena, GraphId, NodeId, PortId};
use crate::elk::layered::p4nodes::spacings::Spacings;

/// Vertical direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VDirection {
    /// Iteration direction top-down.
    Down,
    /// Iteration direction bottom-up.
    Up,
}

/// Horizontal direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HDirection {
    /// Iterating from right to left.
    Right,
    /// Iterating from left to right.
    Left,
}

/// A placeholder for Java's `null` node entries.
const NO_NODE: NodeId = NodeId(u32::MAX);

/// `BKAlignedLayout`.
pub(crate) struct BKAlignedLayout {
    /// The root node of each node in a block.
    pub root: Vec<NodeId>,
    /// The size of a block.
    pub block_size: Vec<f64>,
    /// The next node in a block, or the first if the current node is the last, forming a ring.
    pub align: Vec<NodeId>,
    /// The value by which a node must be shifted to stay straight inside a block.
    pub inner_shift: Vec<f64>,
    /// The root node of a class, mapped from block root nodes to class root nodes.
    pub sink: Vec<NodeId>,
    /// The value by which a block must be shifted for a more compact placement.
    pub shift: Vec<f64>,
    /// The y-coordinate of every node (`None`: not placed yet).
    pub y: Vec<Option<f64>>,
    /// The vertical direction (`None` for the balanced layout).
    pub vdir: Option<VDirection>,
    /// The horizontal direction (`None` for the balanced layout).
    pub hdir: Option<HDirection>,
    /// Flags blocks (by root) that are part of a straightened edge.
    pub su: Vec<bool>,
    /// Flags blocks (by root) that are solely made up of dummy nodes.
    pub od: Vec<bool>,
    /// The graph to process.
    pub layered_graph: GraphId,
    /// Spacing values.
    pub spacings: Spacings,
}

/// `Math.min` on doubles (NaN and signed zeros like Java).
pub(crate) fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if a == 0.0 && b == 0.0 && b.is_sign_negative() {
        b
    } else if a <= b {
        a
    } else {
        b
    }
}

/// `Math.max` on doubles (NaN and signed zeros like Java).
pub(crate) fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if a == 0.0 && b == 0.0 && a.is_sign_negative() {
        b
    } else if a >= b {
        a
    } else {
        b
    }
}

/// `n.id` as an index.
#[inline]
pub(crate) fn id(a: &Arena, n: NodeId) -> usize {
    a[n].id as usize
}

impl BKAlignedLayout {
    /// `new BKAlignedLayout(layeredGraph, nodeCount, vdir, hdir)`.
    pub fn new(
        layered_graph: GraphId,
        node_count: usize,
        vdir: Option<VDirection>,
        hdir: Option<HDirection>,
    ) -> Self {
        BKAlignedLayout {
            root: vec![NO_NODE; node_count],
            block_size: vec![0.0; node_count],
            align: vec![NO_NODE; node_count],
            inner_shift: vec![0.0; node_count],
            sink: vec![NO_NODE; node_count],
            shift: vec![0.0; node_count],
            y: vec![None; node_count],
            vdir,
            hdir,
            su: vec![false; node_count],
            od: vec![true; node_count],
            layered_graph,
            spacings: Spacings::new(),
        }
    }

    /// `y[i]`, unboxed.
    #[inline]
    pub fn yv(&self, i: usize) -> f64 {
        self.y[i].expect("unplaced block")
    }

    /// The root of `n`'s block.
    #[inline]
    pub fn root_of(&self, a: &Arena, n: NodeId) -> NodeId {
        self.root[id(a, n)]
    }

    /// `layoutSize()`.
    pub fn layout_size(&self, a: &Arena) -> f64 {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;
        for &layer in &a[self.layered_graph].layers {
            for &n in &a[layer].nodes {
                let y_min = self.yv(id(a, n));
                let y_max = y_min + self.block_size[id(a, self.root[id(a, n)])];
                min = jmin(min, y_min);
                max = jmax(max, y_max);
            }
        }
        max - min
    }

    /// `calculateDelta(src, tgt)`.
    pub fn calculate_delta(&self, a: &Arena, src: PortId, tgt: PortId) -> f64 {
        let sn = id(a, a.port_node(src));
        let tn = id(a, a.port_node(tgt));
        let src_pos = self.yv(sn) + self.inner_shift[sn] + a[src].pos.y + a[src].anchor.y;
        let tgt_pos = self.yv(tn) + self.inner_shift[tn] + a[tgt].pos.y + a[tgt].anchor.y;
        tgt_pos - src_pos
    }

    /// `shiftBlock(rootNode, delta)`.
    pub fn shift_block(&mut self, a: &Arena, root_node: NodeId, delta: f64) {
        let mut current = root_node;
        loop {
            let i = id(a, current);
            let new_pos = self.yv(i) + delta;
            self.y[i] = Some(new_pos);
            current = self.align[i];
            if current == root_node {
                break;
            }
        }
    }

    /// `checkSpaceAbove(blockRoot, delta, ni)`.
    pub fn check_space_above(
        &self,
        a: &Arena,
        block_root: NodeId,
        delta: f64,
        ni: &NeighborhoodInformation,
    ) -> f64 {
        let mut available_space = delta;
        let root_node = block_root;
        let mut current = root_node;
        loop {
            current = self.align[id(a, current)];
            let min_y_current = self.get_min_y(a, current);
            if let Some(neighbor) = self.get_upper_neighbor(a, current, ni) {
                let max_y_neighbor = self.get_max_y(a, neighbor);
                available_space = jmin(
                    available_space,
                    min_y_current
                        - (max_y_neighbor
                            + self.spacings.get_vertical_spacing(a, current, neighbor)),
                );
            }
            if root_node == current {
                break;
            }
        }
        available_space
    }

    /// `checkSpaceBelow(blockRoot, delta, ni)`.
    pub fn check_space_below(
        &self,
        a: &Arena,
        block_root: NodeId,
        delta: f64,
        ni: &NeighborhoodInformation,
    ) -> f64 {
        let mut available_space = delta;
        let root_node = block_root;
        let mut current = root_node;
        loop {
            current = self.align[id(a, current)];
            let max_y_current = self.get_max_y(a, current);
            if let Some(neighbor) = self.get_lower_neighbor(a, current, ni) {
                let min_y_neighbor = self.get_min_y(a, neighbor);
                available_space = jmin(
                    available_space,
                    min_y_neighbor
                        - (max_y_current
                            + self.spacings.get_vertical_spacing(a, current, neighbor)),
                );
            }
            if root_node == current {
                break;
            }
        }
        available_space
    }

    /// `getMinY(n)`: `y + innerShift - margin.top`.
    pub fn get_min_y(&self, a: &Arena, n: NodeId) -> f64 {
        let root_node = self.root[id(a, n)];
        self.yv(id(a, root_node)) + self.inner_shift[id(a, n)] - a[n].margin.top
    }

    /// `getMaxY(n)`: `y + innerShift + size + margin.bottom`.
    pub fn get_max_y(&self, a: &Arena, n: NodeId) -> f64 {
        let root_node = self.root[id(a, n)];
        self.yv(id(a, root_node)) + self.inner_shift[id(a, n)] + a[n].size.y + a[n].margin.bottom
    }

    /// `getLowerNeighbor(n, ni)`: the next node in `n`'s layer.
    fn get_lower_neighbor(
        &self,
        a: &Arena,
        n: NodeId,
        ni: &NeighborhoodInformation,
    ) -> Option<NodeId> {
        let l = a[n].layer.expect("node layer");
        let layer_index = ni.node_index[id(a, n)];
        if layer_index + 1 < a[l].nodes.len() {
            return Some(a[l].nodes[layer_index + 1]);
        }
        None
    }

    /// `getUpperNeighbor(n, ni)`: the previous node in `n`'s layer.
    fn get_upper_neighbor(
        &self,
        a: &Arena,
        n: NodeId,
        ni: &NeighborhoodInformation,
    ) -> Option<NodeId> {
        let l = a[n].layer.expect("node layer");
        let layer_index = ni.node_index[id(a, n)];
        if layer_index > 0 {
            return Some(a[l].nodes[layer_index - 1]);
        }
        None
    }
}
