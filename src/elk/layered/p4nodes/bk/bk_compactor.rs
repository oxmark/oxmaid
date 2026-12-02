//! `BKCompactor`: block placement and class compaction (see `BKNodePlacer`).

use std::collections::{HashMap, VecDeque};

use super::bk_aligned_layout::{id, jmax, jmin, BKAlignedLayout, HDirection, VDirection};
use super::neighborhood_information::NeighborhoodInformation;
use super::threshold_strategy::{ThresholdKind, ThresholdStrategy};
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::EdgeStraighteningStrategy;
use crate::elk::layered::p4nodes::spacings::Spacings;
use crate::elk::layered::props::{NodePlacementBkEdgeStraightening, SpacingNodeNode};

/// A node of the class graph.
struct ClassNode {
    class_shift: Option<f64>,
    node: NodeId,
    outgoing: Vec<ClassEdge>,
    indegree: i32,
}

/// An edge of the class graph: the required separation between two classes.
struct ClassEdge {
    separation: f64,
    target: usize,
}

/// `BKCompactor`.
pub(crate) struct BKCompactor<'n> {
    /// The graph to process.
    layered_graph: GraphId,
    /// The threshold strategy to be used.
    thresh_strategy: ThresholdStrategy,
    /// Information about a node's neighbors and index within its layer.
    ni: &'n NeighborhoodInformation,
    /// Spacings.
    spacings: Spacings,
    /// The class graph (insertion-ordered, as GWT's `HashMap`).
    class_nodes: Vec<ClassNode>,
    /// Sink node to its index in `class_nodes`.
    sink_nodes: HashMap<NodeId, usize>,
}

impl<'n> BKCompactor<'n> {
    pub fn new(a: &Arena, layered_graph: GraphId, ni: &'n NeighborhoodInformation) -> Self {
        let kind = if a[layered_graph]
            .props
            .get::<NodePlacementBkEdgeStraightening>()
            == EdgeStraighteningStrategy::ImproveStraightness
        {
            ThresholdKind::Simple
        } else {
            ThresholdKind::Null
        };
        BKCompactor {
            layered_graph,
            thresh_strategy: ThresholdStrategy::new(kind),
            ni,
            spacings: Spacings::new(),
            class_nodes: Vec::new(),
            sink_nodes: HashMap::new(),
        }
    }

    /// `horizontalCompaction(bal)`: computes the y coordinates of all blocks.
    pub fn horizontal_compaction(&mut self, a: &Arena, bal: &mut BKAlignedLayout) {
        let up = bal.vdir == Some(VDirection::Up);
        for &layer in &a[self.layered_graph].layers {
            for &node in &a[layer].nodes {
                let i = id(a, node);
                bal.sink[i] = node;
                bal.shift[i] = if up { f64::NEG_INFINITY } else { f64::INFINITY };
            }
        }
        // clear any previous sinks
        self.class_nodes.clear();
        self.sink_nodes.clear();

        let mut layers = a[self.layered_graph].layers.clone();
        if bal.hdir == Some(HDirection::Left) {
            layers.reverse();
        }

        // init threshold strategy
        self.thresh_strategy.init();
        // mark all blocks as unplaced
        bal.y.iter_mut().for_each(|y| *y = None);

        for &layer in &layers {
            let mut nodes = a[layer].nodes.clone();
            if up {
                nodes.reverse();
            }
            // Do an initial placement for all blocks
            for v in nodes {
                if bal.root[id(a, v)] == v {
                    self.place_block(a, v, bal);
                }
            }
        }

        // Try to compact classes by shifting them towards each other.
        self.place_classes(bal, a);

        // apply final coordinates
        for &layer in &layers {
            for &v in &a[layer].nodes {
                let vi = id(a, v);
                let root = bal.root[vi];
                bal.y[vi] = bal.y[id(a, root)];

                // If this is the root node of the block, check if the whole block can be shifted
                if v == root {
                    let sink_shift = bal.shift[id(a, bal.sink[vi])];
                    if (up && sink_shift > f64::NEG_INFINITY)
                        || (bal.vdir == Some(VDirection::Down) && sink_shift < f64::INFINITY)
                    {
                        bal.y[vi] = Some(bal.yv(vi) + sink_shift);
                    }
                }
            }
        }

        // all blocks were placed, shift latecomers
        self.thresh_strategy.post_process(a, bal, self.ni);
    }

    /// `placeBlock(root, bal)`.
    fn place_block(&mut self, a: &Arena, root: NodeId, bal: &mut BKAlignedLayout) {
        let ri = id(a, root);
        // Skip if the block was already placed
        if bal.y[ri].is_some() {
            return;
        }

        let up = bal.vdir == Some(VDirection::Up);
        let down = bal.vdir == Some(VDirection::Down);

        // Initial placement
        let mut is_initial_assignment = true;
        bal.y[ri] = Some(0.0);

        let mut current_node = root;
        let mut thresh = if down {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        loop {
            let ci = id(a, current_node);
            let current_index_in_layer = self.ni.node_index[ci];
            let layer = a[current_node].layer.expect("node layer");
            let current_layer_size = a[layer].nodes.len();

            if (down && current_index_in_layer > 0)
                || (up && current_index_in_layer + 1 < current_layer_size)
            {
                // Get the node above / below the current node and the root of its block
                let neighbor = if up {
                    a[layer].nodes[current_index_in_layer + 1]
                } else {
                    a[layer].nodes[current_index_in_layer - 1]
                };
                let nbi = id(a, neighbor);
                let neighbor_root = bal.root[nbi];
                let nri = id(a, neighbor_root);

                // Ensure the neighbor was already placed
                self.place_block(a, neighbor_root, bal);

                // calculate threshold value for additional straight edges
                thresh =
                    self.thresh_strategy
                        .calculate_threshold(a, bal, thresh, root, current_node);

                if bal.sink[ri] == root {
                    bal.sink[ri] = bal.sink[nri];
                }

                // Check if the blocks of the two nodes are members of the same class
                if bal.sink[ri] == bal.sink[nri] {
                    let spacing = self
                        .spacings
                        .get_vertical_spacing(a, current_node, neighbor);

                    if up {
                        let current_block_position = bal.yv(ri);
                        let new_position = bal.yv(nri) + bal.inner_shift[nbi]
                            - a[neighbor].margin.top
                            - spacing
                            - a[current_node].margin.bottom
                            - a[current_node].size.y
                            - bal.inner_shift[ci];
                        if is_initial_assignment {
                            is_initial_assignment = false;
                            bal.y[ri] = Some(jmin(new_position, thresh));
                        } else {
                            bal.y[ri] =
                                Some(jmin(current_block_position, jmin(new_position, thresh)));
                        }
                    } else {
                        let current_block_position = bal.yv(ri);
                        let new_position = bal.yv(nri)
                            + bal.inner_shift[nbi]
                            + a[neighbor].size.y
                            + a[neighbor].margin.bottom
                            + spacing
                            + a[current_node].margin.top
                            - bal.inner_shift[ci];
                        if is_initial_assignment {
                            is_initial_assignment = false;
                            bal.y[ri] = Some(jmax(new_position, thresh));
                        } else {
                            bal.y[ri] =
                                Some(jmax(current_block_position, jmax(new_position, thresh)));
                        }
                    }
                } else {
                    // CLASSES: compute how the two classes can be compacted later
                    let spacing = a[self.layered_graph].props.get::<SpacingNodeNode>();

                    let sink_node = self.get_or_create_class_node(bal.sink[ri]);
                    let neighbor_sink = self.get_or_create_class_node(bal.sink[nri]);

                    let required_space = if up {
                        bal.yv(ri)
                            + bal.inner_shift[ci]
                            + a[current_node].size.y
                            + a[current_node].margin.bottom
                            + spacing
                            - (bal.yv(nri) + bal.inner_shift[nbi] - a[neighbor].margin.top)
                    } else {
                        bal.yv(ri) + bal.inner_shift[ci]
                            - a[current_node].margin.top
                            - bal.yv(nri)
                            - bal.inner_shift[nbi]
                            - a[neighbor].size.y
                            - a[neighbor].margin.bottom
                            - spacing
                    };
                    // add an edge to the class graph
                    self.add_edge(sink_node, neighbor_sink, required_space);
                }
            } else {
                thresh =
                    self.thresh_strategy
                        .calculate_threshold(a, bal, thresh, root, current_node);
            }

            // Get the next node in the block
            current_node = bal.align[ci];
            if current_node == root {
                break;
            }
        }

        self.thresh_strategy.finish_block(root);
    }

    /// `placeClasses(bal)`.
    fn place_classes(&mut self, bal: &mut BKAlignedLayout, a: &Arena) {
        // collect sinks of the class graph
        let mut sinks: VecDeque<usize> = VecDeque::new();
        for (i, n) in self.class_nodes.iter().enumerate() {
            if n.indegree == 0 {
                sinks.push_back(i);
            }
        }

        // propagate shifts in a longest path layering fashion
        while let Some(n) = sinks.pop_front() {
            // position the root of the class node tree
            let n_shift = *self.class_nodes[n].class_shift.get_or_insert(0.0);
            for k in 0..self.class_nodes[n].outgoing.len() {
                let (target, separation) = {
                    let e = &self.class_nodes[n].outgoing[k];
                    (e.target, e.separation)
                };
                let t = &mut self.class_nodes[target];
                t.class_shift = Some(match t.class_shift {
                    None => n_shift + separation,
                    Some(s) if bal.vdir == Some(VDirection::Down) => jmin(s, n_shift + separation),
                    Some(s) => jmax(s, n_shift + separation),
                });
                t.indegree -= 1;
                if t.indegree == 0 {
                    sinks.push_back(target);
                }
            }
        }

        // remember final shifts for all classes
        for n in &self.class_nodes {
            bal.shift[id(a, n.node)] = n.class_shift.expect("class shift");
        }
    }

    fn get_or_create_class_node(&mut self, sink_node: NodeId) -> usize {
        if let Some(&i) = self.sink_nodes.get(&sink_node) {
            return i;
        }
        self.class_nodes.push(ClassNode {
            class_shift: None,
            node: sink_node,
            outgoing: Vec::new(),
            indegree: 0,
        });
        let i = self.class_nodes.len() - 1;
        self.sink_nodes.insert(sink_node, i);
        i
    }

    /// `ClassNode.addEdge(target, separation)`.
    fn add_edge(&mut self, source: usize, target: usize, separation: f64) {
        self.class_nodes[target].indegree += 1;
        self.class_nodes[source]
            .outgoing
            .push(ClassEdge { separation, target });
    }
}
