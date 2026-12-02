//! `SimpleRowGraphPlacer`: places components in rows.

use super::abstract_graph_placer::{move_graph, move_graphs, offset_graph};
use crate::elk::layered::graph::{Arena, GraphId};
use crate::elk::layered::options::*;
use crate::elk::layered::props::*;
use crate::elk::math::KVector;

/// `combine(components, target)`.
/// `placed` is a component whose coordinates are already final (oracle
/// replay in tests; `None` otherwise).
pub(crate) fn combine(
    a: &mut Arena,
    components: &mut [GraphId],
    target: GraphId,
    placed: Option<GraphId>,
) {
    if components.len() == 1 {
        let source = components[0];
        if source != target {
            a[target].layerless.clear();
            move_graph(a, target, source, 0.0, 0.0, placed == Some(source));
            let props = a[source].props.clone();
            a[target].props.copy_from(&props);
            a[target].padding = a[source].padding;
            a[target].size = a[source].size;
        }
        return;
    } else if components.is_empty() {
        a[target].layerless.clear();
        a[target].size = KVector::default();
        return;
    }
    sort_components(a, components, target);
    let first_component = components[0];
    a[target].layerless.clear();
    let props = a[first_component].props.clone();
    a[target].props.copy_from(&props);
    let mut max_row_width: f64 = 0.0;
    let mut total_area: f64 = 0.0;
    for &g in components.iter() {
        let size = a[g].size;
        max_row_width = max_row_width.max(size.x);
        total_area += size.x * size.y;
    }
    // The `(float)` cast is a no-op in GWT.
    max_row_width = max_row_width.max(total_area.sqrt() * a[target].props.get::<AspectRatio>());
    let component_spacing = a[target].props.get::<SpacingComponentComponent>();
    place_components(
        a,
        components,
        target,
        max_row_width,
        component_spacing,
        placed,
    );
    if a[first_component]
        .props
        .get::<CompactionConnectedComponents>()
    {
        panic!("unsupported: ComponentsCompactor (compaction.connectedComponents)");
    }
    move_graphs(a, target, components, 0.0, 0.0, placed);
}

/// `sortComponents(components, target)`.
pub(crate) fn sort_components(a: &mut Arena, components: &mut [GraphId], target: GraphId) {
    if a[target].props.get::<ConsiderModelOrderComponents>() == ComponentOrderingStrategy::None {
        for &g in components.iter() {
            let mut priority = 0i32;
            for &n in &a[g].layerless {
                priority = priority.wrapping_add(a[n].props.get::<Priority>());
            }
            a[g].id = priority;
        }
        components.sort_by(|&g1, &g2| {
            let prio = a[g2].id.wrapping_sub(a[g1].id);
            if prio == 0 {
                let size1 = a[g1].size.x * a[g1].size.y;
                let size2 = a[g2].size.x * a[g2].size.y;
                return size1.total_cmp(&size2);
            }
            prio.cmp(&0)
        });
    }
}

/// `placeComponents(components, target, maxRowWidth, componentSpacing)`.
pub(crate) fn place_components(
    a: &mut Arena,
    components: &[GraphId],
    target: GraphId,
    max_row_width: f64,
    component_spacing: f64,
    placed: Option<GraphId>,
) {
    let (mut xpos, mut ypos, mut highest_box, mut broadest_row) =
        (0.0f64, 0.0f64, 0.0f64, component_spacing);
    for &g in components {
        let size = a[g].size;
        if xpos + size.x > max_row_width {
            xpos = 0.0;
            ypos += highest_box + component_spacing;
            highest_box = 0.0;
        }
        let offset = a[g].offset;
        if placed != Some(g) {
            offset_graph(a, g, xpos + offset.x, ypos + offset.y);
        }
        a[g].offset = KVector::default();
        broadest_row = broadest_row.max(xpos + size.x);
        highest_box = highest_box.max(size.y);
        xpos += size.x + component_spacing;
    }
    a[target].size.x = broadest_row;
    a[target].size.y = ypos + highest_box;
}
