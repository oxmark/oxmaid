//! `NodeRelativePortDistributor`: port ranks relative to the node, so each
//! node consumes a rank of 1.

use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::options::{PortSide, PortType};

/// `NodeRelativePortDistributor.calculatePortRanks`.
pub(crate) fn calculate_port_ranks(
    a: &Arena,
    port_ranks: &mut [f64],
    node: NodeId,
    rank_sum: f64,
    ty: PortType,
) -> f64 {
    match ty {
        PortType::Input => {
            // Count the number of input ports, and additionally the north-side input ports
            let mut input_count = 0;
            let mut north_input_count = 0;
            for &port in &a[node].ports {
                if !a[port].incoming.is_empty() {
                    input_count += 1;
                    if a[port].side == PortSide::North {
                        north_input_count += 1;
                    }
                }
            }
            // Assign port ranks in the order north - west - south - east
            let incr = 1.0 / (input_count + 1) as f64;
            let mut north_pos = rank_sum + north_input_count as f64 * incr;
            let mut rest_pos = rank_sum + 1.0 - incr;
            for port in a.ports_of_type(node, PortType::Input) {
                if a[port].side == PortSide::North {
                    port_ranks[a[port].id as usize] = north_pos;
                    north_pos -= incr;
                } else {
                    port_ranks[a[port].id as usize] = rest_pos;
                    rest_pos -= incr;
                }
            }
        }
        PortType::Output => {
            // Count the number of output ports
            let mut output_count = 0;
            for &port in &a[node].ports {
                if !a[port].outgoing.is_empty() {
                    output_count += 1;
                }
            }
            // Iterate output ports in their natural order, that is north - east - south - west
            let incr = 1.0 / (output_count + 1) as f64;
            let mut pos = rank_sum + incr;
            for port in a.ports_of_type(node, PortType::Output) {
                port_ranks[a[port].id as usize] = pos;
                pos += incr;
            }
        }
        PortType::Undefined => panic!("Port type is undefined"),
    }
    // the consumed rank is always 1
    1.0
}
