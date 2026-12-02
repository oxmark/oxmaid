//! `HyperedgeCrossingsCounter`: approximates the crossings between two layers
//! when ports have several edges (hyperedges).

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::elk::layered::graph::{Arena, EdgeId, NodeId, PortId};
use crate::elk::layered::options::PortSide;

/// `Hyperedge`.
#[derive(Clone, Debug, Default)]
struct Hyperedge {
    edges: Vec<EdgeId>,
    ports: Vec<PortId>,
    upper_left: i32,
    lower_left: i32,
    upper_right: i32,
    lower_right: i32,
}

/// `HyperedgeCorner.Type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CornerType {
    Upper,
    Lower,
}

/// `HyperedgeCorner`.
#[derive(Clone, Copy, Debug)]
struct HyperedgeCorner {
    /// Index of the hyperedge; stands in for its identity hash code.
    hyperedge: usize,
    position: i32,
    opposite_position: i32,
    ty: CornerType,
}

impl HyperedgeCorner {
    fn compare_to(&self, other: &HyperedgeCorner) -> Ordering {
        self.position
            .cmp(&other.position)
            .then(self.opposite_position.cmp(&other.opposite_position))
            .then_with(|| {
                if self.hyperedge != other.hyperedge {
                    self.hyperedge.cmp(&other.hyperedge)
                } else {
                    match (self.ty, other.ty) {
                        (CornerType::Upper, CornerType::Lower) => Ordering::Less,
                        (CornerType::Lower, CornerType::Upper) => Ordering::Greater,
                        _ => Ordering::Equal,
                    }
                }
            })
    }
}

/// `HyperedgeCrossingsCounter.countCrossings`. `pp` is the shared port
/// position array, indexed by `LPort.id`.
pub(crate) fn count_crossings(
    a: &Arena,
    pp: &mut [i32],
    left_layer: &[NodeId],
    right_layer: &[NodeId],
) -> i32 {
    // Assign index values to the ports of the left layer
    let mut source_count = 0;
    for &node in left_layer {
        for &port in &a[node].ports {
            let mut port_edges = 0;
            for &e in &a[port].outgoing {
                if a[node].layer != a[a.target_node(e)].layer {
                    port_edges += 1;
                }
            }
            if port_edges > 0 {
                pp[a[port].id as usize] = source_count;
                source_count += 1;
            }
        }
    }

    // Assign index values to the ports of the right layer
    let mut target_count = 0;
    for &node in right_layer {
        let mut north_input_ports = 0;
        for &port in &a[node].ports {
            if a[port].side == PortSide::North {
                for &e in &a[port].incoming {
                    if a[node].layer != a[a.source_node(e)].layer {
                        north_input_ports += 1;
                        break;
                    }
                }
            } else {
                break;
            }
        }
        let mut other_input_ports = 0;
        for &port in a[node].ports.iter().rev() {
            let mut port_edges = 0;
            for &e in &a[port].incoming {
                if a[node].layer != a[a.source_node(e)].layer {
                    port_edges += 1;
                }
            }
            if port_edges > 0 {
                if a[port].side == PortSide::North {
                    pp[a[port].id as usize] = target_count;
                    target_count += 1;
                } else {
                    pp[a[port].id as usize] = target_count + north_input_ports + other_input_ports;
                    other_input_ports += 1;
                }
            }
        }
        target_count += other_input_ports;
    }

    // Gather hyperedges
    let mut hyperedges: Vec<Hyperedge> = Vec::new();
    let mut port2hyperedge: HashMap<PortId, usize> = HashMap::new();
    // LinkedHashSet of hyperedge indices
    let mut hyperedge_set: Vec<usize> = Vec::new();
    for &node in left_layer {
        for &source_port in &a[node].ports {
            for &edge in &a[source_port].outgoing {
                let target_port = a.target(edge);
                if a[node].layer != a[a.port_node(target_port)].layer {
                    let source_he = port2hyperedge.get(&source_port).copied();
                    let target_he = port2hyperedge.get(&target_port).copied();
                    match (source_he, target_he) {
                        (None, None) => {
                            let h = hyperedges.len();
                            hyperedges.push(Hyperedge::default());
                            hyperedge_set.push(h);
                            hyperedges[h].edges.push(edge);
                            hyperedges[h].ports.push(source_port);
                            port2hyperedge.insert(source_port, h);
                            hyperedges[h].ports.push(target_port);
                            port2hyperedge.insert(target_port, h);
                        }
                        (None, Some(t)) => {
                            hyperedges[t].edges.push(edge);
                            hyperedges[t].ports.push(source_port);
                            port2hyperedge.insert(source_port, t);
                        }
                        (Some(s), None) => {
                            hyperedges[s].edges.push(edge);
                            hyperedges[s].ports.push(target_port);
                            port2hyperedge.insert(target_port, s);
                        }
                        (Some(s), Some(t)) if s == t => {
                            hyperedges[s].edges.push(edge);
                        }
                        (Some(s), Some(t)) => {
                            hyperedges[s].edges.push(edge);
                            let t_ports = hyperedges[t].ports.clone();
                            for &p in &t_ports {
                                port2hyperedge.insert(p, s);
                            }
                            let t_edges = hyperedges[t].edges.clone();
                            hyperedges[s].edges.extend(t_edges);
                            hyperedges[s].ports.extend(t_ports);
                            hyperedge_set.retain(|&x| x != t);
                        }
                    }
                }
            }
        }
    }

    // Determine top and bottom positions for each hyperedge
    let mut hes: Vec<usize> = hyperedge_set;
    let left_ref = a[left_layer[0]].layer;
    let right_ref = a[right_layer[0]].layer;
    for &h in &hes {
        let he = &mut hyperedges[h];
        he.upper_left = source_count;
        he.upper_right = target_count;
        for &port in &he.ports {
            let pos = pp[a[port].id as usize];
            let layer = a[a.port_node(port)].layer;
            if layer == left_ref {
                if pos < he.upper_left {
                    he.upper_left = pos;
                }
                if pos > he.lower_left {
                    he.lower_left = pos;
                }
            } else if layer == right_ref {
                if pos < he.upper_right {
                    he.upper_right = pos;
                }
                if pos > he.lower_right {
                    he.lower_right = pos;
                }
            }
        }
    }

    // Determine the sequence of edge target positions sorted by source and target index
    hes.sort_by(|&x, &y| {
        let (hx, hy) = (&hyperedges[x], &hyperedges[y]);
        hx.upper_left
            .cmp(&hy.upper_left)
            .then(hx.upper_right.cmp(&hy.upper_right))
            .then(x.cmp(&y))
    });
    let mut south_sequence: Vec<i32> = vec![0; hes.len()];
    let mut compress_deltas: Vec<i32> = vec![0; target_count as usize + 1];
    for i in 0..hes.len() {
        south_sequence[i] = hyperedges[hes[i]].upper_right;
        compress_deltas[south_sequence[i] as usize] = 1;
    }
    let mut delta = 0;
    for d in compress_deltas.iter_mut() {
        if *d == 1 {
            *d = delta;
        } else {
            delta -= 1;
        }
    }
    let mut q = 0;
    for s in south_sequence.iter_mut() {
        *s += compress_deltas[*s as usize];
        q = q.max(*s + 1);
    }

    // Build the accumulator tree
    let mut first_index = 1;
    while first_index < q {
        first_index *= 2;
    }
    let tree_size = 2 * first_index - 1;
    first_index -= 1;
    let mut tree: Vec<i32> = vec![0; tree_size as usize];

    // Count the straight-line crossings of the topmost edges
    let mut crossings = 0;
    for &s in &south_sequence {
        let mut index = s + first_index;
        tree[index as usize] += 1;
        while index > 0 {
            if index % 2 > 0 {
                crossings += tree[index as usize + 1];
            }
            index = (index - 1) / 2;
            tree[index as usize] += 1;
        }
    }

    // Left and right corners
    for left in [true, false] {
        let mut corners: Vec<HyperedgeCorner> = Vec::with_capacity(hes.len() * 2);
        for &h in &hes {
            let he = &hyperedges[h];
            let (upper, lower) = if left {
                (he.upper_left, he.lower_left)
            } else {
                (he.upper_right, he.lower_right)
            };
            corners.push(HyperedgeCorner {
                hyperedge: h,
                position: upper,
                opposite_position: lower,
                ty: CornerType::Upper,
            });
            corners.push(HyperedgeCorner {
                hyperedge: h,
                position: lower,
                opposite_position: upper,
                ty: CornerType::Lower,
            });
        }
        corners.sort_by(|x, y| x.compare_to(y));
        let mut open = 0;
        for c in &corners {
            match c.ty {
                CornerType::Upper => open += 1,
                CornerType::Lower => {
                    open -= 1;
                    crossings += open;
                }
            }
        }
    }

    crossings
}
