//! `LayerSizeAndGraphHeightCalculator`: computes the layer sizes and the
//! graph's height.

use crate::elk::core::nodespacing::internal::node_context::get_cloneable;
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::NodeType;
use crate::elk::layered::props::SpacingPortsSurrounding;

/// `LayerSizeAndGraphHeightCalculator.process`.
pub(crate) fn process(a: &mut Arena, g: GraphId) {
    // Remember the lowest and the highest y coordinates
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    let mut found_nodes = false;
    for layer in a[g].layers.clone() {
        // Retrieve and reset layer size
        a[layer].size.x = 0.0;
        a[layer].size.y = 0.0;

        if a[layer].nodes.is_empty() {
            continue;
        }

        found_nodes = true;

        // Calculate the layer's width
        let mut width: f64 = 0.0;
        for &node in &a[layer].nodes {
            let n = &a[node];
            width = width.max(n.size.x + n.margin.left + n.margin.right);
        }
        a[layer].size.x = width;

        // Calculate the layer's height
        let first_node = a[layer].nodes[0];
        let mut top = a[first_node].pos.y - a[first_node].margin.top;
        if a[first_node].ty == NodeType::ExternalPort {
            top -= get_cloneable::<SpacingPortsSurrounding>(&mut a[g].props).top;
        }
        let last_node = *a[layer].nodes.last().unwrap();
        let mut bottom = a[last_node].pos.y + a[last_node].size.y + a[last_node].margin.bottom;
        if a[last_node].ty == NodeType::ExternalPort {
            bottom += get_cloneable::<SpacingPortsSurrounding>(&mut a[g].props).bottom;
        }
        a[layer].size.y = bottom - top;

        min_y = min_y.min(top);
        max_y = max_y.max(bottom);
    }

    if !found_nodes {
        min_y = 0.0;
        max_y = 0.0;
    }

    // Set the graph's height
    a[g].size.y = max_y - min_y;
    a[g].offset.y -= min_y;
}
