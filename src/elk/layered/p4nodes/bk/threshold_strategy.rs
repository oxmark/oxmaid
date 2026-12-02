//! `ThresholdStrategy`: thresholds that let the compaction keep additional
//! edges straight, and the post-processing of postponed blocks.

use std::collections::{HashSet, VecDeque};

use super::bk_aligned_layout::{id, BKAlignedLayout, HDirection, VDirection};
use super::neighborhood_information::NeighborhoodInformation;
use crate::elk::layered::graph::{Arena, EdgeId, NodeId};

const THRESHOLD: f64 = f64::MAX;

/// The concrete strategy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ThresholdKind {
    /// `NullThresholdStrategy`: thresholds without effect.
    Null,
    /// `SimpleThresholdStrategy`.
    Simple,
}

/// `Postprocessable`: a unit to be post-processed.
#[derive(Clone, Copy, Debug)]
struct Postprocessable {
    /// The node whose block can potentially be moved.
    free: NodeId,
    /// Whether `free` is the root node of its block.
    is_root: bool,
    /// Whether `free` has edges.
    has_edges: bool,
    /// The edge that was selected to be straightened.
    edge: Option<EdgeId>,
}

impl Postprocessable {
    fn new(free: NodeId, is_root: bool) -> Self {
        Postprocessable {
            free,
            is_root,
            has_edges: false,
            edge: None,
        }
    }
}

/// `ThresholdStrategy`.
pub(crate) struct ThresholdStrategy {
    kind: ThresholdKind,
    /// Blocks (by root) that have been completely placed.
    block_finished: HashSet<NodeId>,
    /// Blocks postponed during compaction.
    post_processables_queue: VecDeque<Postprocessable>,
    /// Postponed nodes, treated in reversed order.
    post_processables_stack: Vec<Postprocessable>,
}

impl ThresholdStrategy {
    pub fn new(kind: ThresholdKind) -> Self {
        ThresholdStrategy {
            kind,
            block_finished: HashSet::new(),
            post_processables_queue: VecDeque::new(),
            post_processables_stack: Vec::new(),
        }
    }

    /// `init(bal, ni)`: resets the internal state.
    pub fn init(&mut self) {
        self.block_finished.clear();
        self.post_processables_queue.clear();
        self.post_processables_stack.clear();
    }

    /// `finishBlock(n)`.
    pub fn finish_block(&mut self, n: NodeId) {
        self.block_finished.insert(n);
    }

    /// `calculateThreshold(oldThresh, blockRoot, currentNode)`.
    pub fn calculate_threshold(
        &mut self,
        a: &Arena,
        bal: &mut BKAlignedLayout,
        old_thresh: f64,
        block_root: NodeId,
        current_node: NodeId,
    ) -> f64 {
        match self.kind {
            ThresholdKind::Null => {
                if bal.vdir == Some(VDirection::Up) {
                    f64::INFINITY
                } else {
                    f64::NEG_INFINITY
                }
            }
            ThresholdKind::Simple => {
                let is_root = block_root == current_node;
                let is_last = bal.align[id(a, current_node)] == block_root;
                if !(is_root || is_last) {
                    return old_thresh;
                }
                // (both directions are handled alike)
                let mut t = old_thresh;
                if is_root {
                    t = self.get_bound(a, bal, block_root, true);
                }
                if t.is_infinite() && is_last {
                    t = self.get_bound(a, bal, current_node, false);
                }
                t
            }
        }
    }

    /// `postProcess()`.
    pub fn post_process(
        &mut self,
        a: &Arena,
        bal: &mut BKAlignedLayout,
        ni: &NeighborhoodInformation,
    ) {
        if self.kind == ThresholdKind::Null {
            return;
        }
        // try original iteration order
        while let Some(mut pp) = self.post_processables_queue.pop_front() {
            self.pick_edge(a, bal, &mut pp);
            let Some(edge) = pp.edge else {
                continue;
            };
            // ignore in-layer edges
            let only_dummies = bal.od[id(a, bal.root[id(a, pp.free)])];
            if !only_dummies && a.is_in_layer_edge(edge) {
                continue;
            }
            // try to straighten the edge ...
            let moved = Self::process(a, bal, ni, &pp);
            // if it wasn't possible try again later in the opposite iteration direction
            if !moved {
                self.post_processables_stack.push(pp);
            }
        }
        // reversed iteration order
        while let Some(pp) = self.post_processables_stack.pop() {
            Self::process(a, bal, ni, &pp);
        }
    }

    /// `getOther(edge, n)`.
    fn get_other(a: &Arena, edge: EdgeId, n: NodeId) -> NodeId {
        if a.source_node(edge) == n {
            a.target_node(edge)
        } else if a.target_node(edge) == n {
            a.source_node(edge)
        } else {
            panic!("Node is neither source nor target of edge")
        }
    }

    /// `SimpleThresholdStrategy.pickEdge(pp)`.
    fn pick_edge(&self, a: &Arena, bal: &BKAlignedLayout, pp: &mut Postprocessable) {
        let left = bal.hdir == Some(HDirection::Left);
        let right = bal.hdir == Some(HDirection::Right);
        let edges = if pp.is_root {
            if right {
                a.incoming_edges(pp.free)
            } else {
                a.outgoing_edges(pp.free)
            }
        } else if left {
            a.incoming_edges(pp.free)
        } else {
            a.outgoing_edges(pp.free)
        };

        let mut has_edges = false;
        for e in edges {
            let free_root = id(a, bal.root[id(a, pp.free)]);
            // ignore in-layer edges unless the block is solely connected by in-layer edges
            let only_dummies = bal.od[free_root];
            if !only_dummies && a.is_in_layer_edge(e) {
                continue;
            }
            // the block of 'pp.free' is already part of a straightened edge
            if bal.su[free_root] {
                continue;
            }
            has_edges = true;
            // if the other node does not have a position yet, ignore this edge
            if self
                .block_finished
                .contains(&bal.root[id(a, Self::get_other(a, e, pp.free))])
            {
                pp.has_edges = true;
                pp.edge = Some(e);
                return;
            }
        }
        // no edge picked
        pp.has_edges = has_edges;
        pp.edge = None;
    }

    /// `SimpleThresholdStrategy.getBound(blockNode, isRoot)`.
    fn get_bound(
        &mut self,
        a: &Arena,
        bal: &mut BKAlignedLayout,
        block_node: NodeId,
        is_root: bool,
    ) -> f64 {
        let invalid = if bal.vdir == Some(VDirection::Up) {
            f64::INFINITY
        } else {
            f64::NEG_INFINITY
        };

        let mut pick = Postprocessable::new(block_node, is_root);
        self.pick_edge(a, bal, &mut pick);

        match pick.edge {
            // if edges exist but we couldn't find a good one
            None if pick.has_edges => {
                self.post_processables_queue.push_back(pick);
                invalid
            }
            None => invalid,
            Some(edge) => {
                let left = a.source(edge);
                let right = a.target(edge);
                let (root_port, other_port) = if is_root {
                    // the root (first) node of a block
                    if bal.hdir == Some(HDirection::Right) {
                        (right, left)
                    } else {
                        (left, right)
                    }
                } else {
                    // the last node of a block
                    if bal.hdir == Some(HDirection::Left) {
                        (right, left)
                    } else {
                        (left, right)
                    }
                };
                let other_node = a.port_node(other_port);
                let root_node = a.port_node(root_port);
                let other_root = bal.root[id(a, other_node)];
                let threshold = bal.yv(id(a, other_root))
                    + bal.inner_shift[id(a, other_node)]
                    + a[other_port].pos.y
                    + a[other_port].anchor.y
                    // root node
                    - bal.inner_shift[id(a, root_node)]
                    - a[root_port].pos.y
                    - a[root_port].anchor.y;

                // we are not allowed to move this block anymore
                let lr = id(a, bal.root[id(a, a.port_node(left))]);
                bal.su[lr] = true;
                let rr = id(a, bal.root[id(a, a.port_node(right))]);
                bal.su[rr] = true;

                threshold
            }
        }
    }

    /// `SimpleThresholdStrategy.process(pp)`.
    fn process(
        a: &Arena,
        bal: &mut BKAlignedLayout,
        ni: &NeighborhoodInformation,
        pp: &Postprocessable,
    ) -> bool {
        let edge = pp.edge.expect("edge");
        let (fix, block) = if a.source_node(edge) == pp.free {
            (a.target(edge), a.source(edge))
        } else {
            (a.source(edge), a.target(edge))
        };

        // t has to be the root node of a different block
        let delta = bal.calculate_delta(a, fix, block);
        let block_node = a.port_node(block);

        if delta > 0.0 && delta < THRESHOLD {
            // target y larger than source y --> shift upwards?
            let available_space = bal.check_space_above(a, block_node, delta, ni);
            bal.shift_block(a, block_node, -available_space);
            available_space > 0.0
        } else if delta < 0.0 && -delta < THRESHOLD {
            // possibly shifted some blocks too far upward, check if we can shift down again
            let available_space = bal.check_space_below(a, block_node, -delta, ni);
            bal.shift_block(a, block_node, available_space);
            available_space > 0.0
        } else {
            false
        }
    }
}
