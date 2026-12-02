//! `SelfHyperLoop`: the self loops of a node connected through shared ports.

use super::self_hyper_loop_labels::SelfHyperLoopLabels;
use super::self_loop_type::SelfLoopType;
use crate::elk::layered::options::{EnumSet, PortSide};

/// `SelfHyperLoop`. Ports and edges are indices into the holder's arenas.
#[derive(Clone, Debug, Default)]
pub(crate) struct SelfHyperLoop {
    pub sl_ports: Vec<usize>,
    /// A `HashSet` in Java, iterated in insertion order as in GWT.
    pub sl_edges: Vec<usize>,
    pub sl_labels: Option<SelfHyperLoopLabels>,
    pub self_loop_type: Option<SelfLoopType>,
    /// `ListMultimap<PortSide, SelfLoopPort>`, keys in insertion order.
    pub sl_ports_by_side: Option<Vec<(PortSide, Vec<usize>)>>,
    pub leftmost_port: Option<usize>,
    pub rightmost_port: Option<usize>,
    pub occupied_port_sides: EnumSet<PortSide>,
    pub routing_slot: [i32; 5],
}

impl SelfHyperLoop {
    /// The key set of `slPortsBySide`.
    pub fn sides(&self) -> EnumSet<PortSide> {
        let mut s = EnumSet::none();
        for (side, _) in self.sl_ports_by_side.as_ref().expect("ports by side") {
            s.insert(*side);
        }
        s
    }

    /// `getSLPortsBySide(side)`.
    pub fn sl_ports_on_side(&self, side: PortSide) -> Vec<usize> {
        self.sl_ports_by_side
            .as_ref()
            .expect("ports by side")
            .iter()
            .find(|(s, _)| *s == side)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    /// `getRoutingSlot(side)`.
    pub fn routing_slot(&self, side: PortSide) -> i32 {
        self.routing_slot[side as usize]
    }
}
