//! `ReversedEdgeRestorer`: turns the edges reversed by cycle breaking back.

use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::props::*;
use crate::elk::layered::util::reverse_edge;

/// `ReversedEdgeRestorer.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    for node in a.layered_nodes(g) {
        for port in a[node].ports.clone() {
            for edge in a[port].outgoing.clone() {
                if a[edge].props.get::<Reversed>() {
                    reverse_edge(a, edge, false);
                }
            }
        }
    }
}
