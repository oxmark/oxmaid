//! `SelfLoopPort`: a port with self loops.

use crate::elk::layered::graph::{Arena, PortId};

/// `SelfLoopPort`. Edges are indices into the holder's edge arena.
#[derive(Clone, Debug)]
pub(crate) struct SelfLoopPort {
    pub l_port: PortId,
    pub had_only_self_loops: bool,
    pub incoming_sl_edges: Vec<usize>,
    pub outgoing_sl_edges: Vec<usize>,
    pub is_hidden: bool,
}

impl SelfLoopPort {
    /// `new SelfLoopPort(lPort)`.
    pub fn new(a: &Arena, l_port: PortId) -> Self {
        let had_only_self_loops = a
            .port_connected_edges(l_port)
            .iter()
            .all(|&e| a.is_self_loop(e));
        SelfLoopPort {
            l_port,
            had_only_self_loops,
            incoming_sl_edges: Vec::new(),
            outgoing_sl_edges: Vec::new(),
            is_hidden: false,
        }
    }

    /// `getSLNetFlow()`.
    pub fn sl_net_flow(&self) -> i32 {
        self.incoming_sl_edges.len() as i32 - self.outgoing_sl_edges.len() as i32
    }
}
