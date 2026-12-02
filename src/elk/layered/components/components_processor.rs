//! `ComponentsProcessor`: splits a graph into its connected components and
//! combines the laid out components again.

use super::simple_row_graph_placer;
use crate::elk::layered::graph::{Arena, GraphId, NodeId};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::layered::transform::node_label_and_size_calculator::get_stored;
use crate::elk::layered::util;

/// The graph placer `split` chose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum GraphPlacer {
    #[default]
    SimpleRow,
    ComponentGroup,
    ComponentGroupModelOrder,
    ModelOrderRow,
}

/// `ComponentsProcessor`.
#[derive(Debug, Default)]
pub(crate) struct ComponentsProcessor {
    graph_placer: GraphPlacer,
    /// A component whose nodes the oracle replay of the tests already moved
    /// to their combined positions: `combine` leaves its coordinates alone.
    pub(crate) already_placed: Option<GraphId>,
}

impl ComponentsProcessor {
    /// `split(graph)`.
    pub(crate) fn split(&mut self, a: &mut Arena, graph: GraphId) -> Vec<GraphId> {
        let mut result;
        self.graph_placer = GraphPlacer::SimpleRow;
        let separate = a[graph].props.get::<SeparateConnectedComponents>();
        let ext_ports = get_stored::<GraphPropertiesProp>(&mut a[graph].props)
            .contains(GraphProperties::ExternalPorts);
        let ext_port_constraints = a[graph].props.get::<PortConstraintsProp>();
        let compatible_port_constraints = !ext_port_constraints.is_order_fixed();
        if separate && (compatible_port_constraints || !ext_ports) {
            for n in a[graph].layerless.clone() {
                a[n].id = 0;
            }
            result = Vec::new();
            for node in a[graph].layerless.clone() {
                if let Some((component, ext_port_sides)) = dfs(a, node) {
                    let new_graph = a.new_graph();
                    let props = a[graph].props.clone();
                    a[new_graph].props.copy_from(&props);
                    a[new_graph].props.set::<ExtPortConnections>(ext_port_sides);
                    a[new_graph].padding = a[graph].padding;
                    a[new_graph].props.remove::<NodeSizeMinimum>();
                    for n in component {
                        a[new_graph].layerless.push(n);
                        a[n].graph = Some(new_graph);
                    }
                    result.push(new_graph);
                }
            }
            if ext_ports {
                self.graph_placer = match a[graph].props.get::<ConsiderModelOrderComponents>() {
                    ComponentOrderingStrategy::GroupModelOrder => {
                        GraphPlacer::ComponentGroupModelOrder
                    }
                    ComponentOrderingStrategy::ModelOrder => GraphPlacer::ModelOrderRow,
                    _ => GraphPlacer::ComponentGroup,
                };
            }
        } else {
            result = vec![graph];
        }
        if a[graph].props.get::<ConsiderModelOrderComponents>() != ComponentOrderingStrategy::None {
            result.sort_by(|&g1, &g2| {
                let o1 = util::get_minimal_model_order(a, g1);
                let o2 = util::get_minimal_model_order(a, g2);
                o1.cmp(&o2)
            });
        }
        result
    }

    /// `combine(components, target)`.
    pub(crate) fn combine(&self, a: &mut Arena, components: &mut [GraphId], target: GraphId) {
        match self.graph_placer {
            GraphPlacer::SimpleRow => {
                simple_row_graph_placer::combine(a, components, target, self.already_placed)
            }
            other => panic!("unsupported graph placer {other:?}"),
        }
    }
}

/// `dfs(node, null)`: the component of `node` and the sides of its external
/// port dummies, unless `node` was visited before.
fn dfs(a: &mut Arena, node: NodeId) -> Option<(Vec<NodeId>, EnumSet<PortSide>)> {
    if a[node].id != 0 {
        return None;
    }
    let mut data = (Vec::new(), EnumSet::none());
    dfs_into(a, node, &mut data);
    Some(data)
}

/// `dfs(node, data)` with non-null data.
fn dfs_into(a: &mut Arena, node: NodeId, data: &mut (Vec<NodeId>, EnumSet<PortSide>)) {
    if a[node].id != 0 {
        return;
    }
    a[node].id = 1;
    data.0.push(node);
    if a[node].ty == NodeType::ExternalPort {
        data.1.insert(a[node].props.get::<ExtPortSide>());
    }
    for port1 in a[node].ports.clone() {
        for port2 in a.connected_ports(port1) {
            let n2 = a.port_node(port2);
            dfs_into(a, n2, data);
        }
    }
}
