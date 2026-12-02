//! `LayerConstraintPreprocessor`: hides FIRST_SEPARATE and LAST_SEPARATE nodes
//! and their edges from layering; `LayerConstraintPostprocessor` restores them.

use crate::elk::layered::graph::{Arena, EdgeId, GraphId, NodeId};
use crate::elk::layered::options::{java_enum, JavaEnum, LayerConstraint, NodeType};
use crate::elk::layered::props::*;

java_enum!(
    /// `LayerConstraintPreprocessor.HiddenNodeConnections`.
    HiddenNodeConnections { None = "NONE", FirstSeparate = "FIRST_SEPARATE", LastSeparate = "LAST_SEPARATE", Both = "BOTH" }
);

impl HiddenNodeConnections {
    fn combine(self, lc: LayerConstraint) -> HiddenNodeConnections {
        let first = lc == LayerConstraint::FirstSeparate;
        match self {
            HiddenNodeConnections::None => {
                if first {
                    HiddenNodeConnections::FirstSeparate
                } else {
                    HiddenNodeConnections::LastSeparate
                }
            }
            HiddenNodeConnections::FirstSeparate => {
                if first {
                    HiddenNodeConnections::FirstSeparate
                } else {
                    HiddenNodeConnections::Both
                }
            }
            HiddenNodeConnections::LastSeparate => {
                if first {
                    HiddenNodeConnections::Both
                } else {
                    HiddenNodeConnections::LastSeparate
                }
            }
            HiddenNodeConnections::Both => HiddenNodeConnections::Both,
        }
    }
}

#[cfg(test)]
impl crate::elk::layered::state::JsonValue for HiddenNodeConnections {
    fn from_json(
        j: &crate::elk::json::Json,
        _: &crate::elk::layered::state::LoadCx,
    ) -> Result<Self, String> {
        let s = j.as_str().ok_or("expected an enum constant")?;
        Self::from_name(s).ok_or_else(|| format!("unknown HiddenNodeConnections {s}"))
    }
    fn to_json(&self, _: &crate::elk::layered::state::DumpCx) -> crate::elk::json::Json {
        crate::elk::json::Json::Str(self.name().to_string())
    }
}

properties! {
    /// `LayerConstraintPreprocessor.HIDDEN_NODE_CONNECTIONS`.
    HiddenNodeConnectionsProp: HiddenNodeConnections = HiddenNodeConnections::None, "separateLayerConnections";
}

/// `LayerConstraintPreprocessor.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    let mut hidden_nodes = Vec::new();
    let mut i = 0;
    while i < a[g].layerless.len() {
        let node = a[g].layerless[i];
        if is_relevant_node(a, node) {
            hide(a, node);
            hidden_nodes.push(node);
            a[g].layerless.remove(i);
        } else {
            i += 1;
        }
    }
    if !hidden_nodes.is_empty() {
        a[g].props.set::<HiddenNodes>(Some(hidden_nodes));
    }
}

fn is_relevant_node(a: &Arena, node: NodeId) -> bool {
    matches!(
        a[node].props.get::<LayeringLayerConstraint>(),
        LayerConstraint::FirstSeparate | LayerConstraint::LastSeparate
    )
}

fn hide(a: &mut Arena, node: NodeId) {
    ensure_no_inacceptable_edges(a, node);
    for edge in a.connected_edges(node) {
        hide_edge(a, node, edge);
    }
}

fn hide_edge(a: &mut Arena, node: NodeId, edge: EdgeId) {
    let is_outgoing = a.source_node(edge) == node;
    let opposite_port = if is_outgoing {
        a.target(edge)
    } else {
        a.source(edge)
    };
    if is_outgoing {
        a.set_target(edge, None);
    } else {
        a.set_source(edge, None);
    }
    a[edge]
        .props
        .set::<OriginalOppositePort>(Some(opposite_port));
    let opposite = a.port_node(opposite_port);
    update_opposite_node_layer_constraints(a, node, opposite);
}

fn update_opposite_node_layer_constraints(a: &mut Arena, hidden: NodeId, opposite: NodeId) {
    if a[opposite].props.has::<LayeringLayerConstraint>() {
        return;
    }
    let connections = a[opposite]
        .props
        .get::<HiddenNodeConnectionsProp>()
        .combine(a[hidden].props.get::<LayeringLayerConstraint>());
    a[opposite]
        .props
        .set::<HiddenNodeConnectionsProp>(connections);

    if !a.connected_edges(opposite).is_empty() {
        return;
    }
    match connections {
        HiddenNodeConnections::FirstSeparate => a[opposite]
            .props
            .set::<LayeringLayerConstraint>(LayerConstraint::First),
        HiddenNodeConnections::LastSeparate => a[opposite]
            .props
            .set::<LayeringLayerConstraint>(LayerConstraint::Last),
        _ => {}
    }
}

fn ensure_no_inacceptable_edges(a: &Arena, node: NodeId) {
    let lc = a[node].props.get::<LayeringLayerConstraint>();
    if lc == LayerConstraint::FirstSeparate {
        for e in a.incoming_edges(node) {
            assert!(
                is_acceptable_incident_edge(a, e),
                "FIRST_SEPARATE nodes must not have incoming edges."
            );
        }
    } else if lc == LayerConstraint::LastSeparate {
        for e in a.outgoing_edges(node) {
            assert!(
                is_acceptable_incident_edge(a, e),
                "LAST_SEPARATE nodes must not have outgoing edges."
            );
        }
    }
}

fn is_acceptable_incident_edge(a: &Arena, e: EdgeId) -> bool {
    a[a.source_node(e)].ty == NodeType::ExternalPort
        && a[a.target_node(e)].ty == NodeType::ExternalPort
}
