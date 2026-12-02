//! `LayerTotalPortDistributor`: port ranks counted over the whole layer, so
//! each node consumes as many ranks as it has ports of the given type.

use crate::elk::layered::graph::{Arena, NodeId};
use crate::elk::layered::options::{PortSide, PortType};

/// `LayerTotalPortDistributor.calculatePortRanks`.
pub(crate) fn calculate_port_ranks(
    a: &Arena,
    port_ranks: &mut [f64],
    node: NodeId,
    rank_sum: f64,
    ty: PortType,
) -> f64 {
    match ty {
        PortType::Input => {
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
            let mut north_pos = rank_sum + north_input_count as f64;
            let mut rest_pos = rank_sum + input_count as f64;
            for port in a.ports_of_type(node, PortType::Input) {
                if a[port].side == PortSide::North {
                    port_ranks[a[port].id as usize] = north_pos;
                    north_pos -= 1.0;
                } else {
                    port_ranks[a[port].id as usize] = rest_pos;
                    rest_pos -= 1.0;
                }
            }
            input_count as f64
        }
        PortType::Output => {
            let mut pos = 0;
            for port in a.ports_of_type(node, PortType::Output) {
                pos += 1;
                port_ranks[a[port].id as usize] = rank_sum + pos as f64;
            }
            pos as f64
        }
        PortType::Undefined => panic!("illegal port type"),
    }
}
