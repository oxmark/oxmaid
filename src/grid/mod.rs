//! Mermaid's `layout: grid` (Mermaid 12.4.1,
//! `rendering-util/layout-algorithms/grid/`): nodes go to the cells their
//! `row`/`column` metadata (or the `grid.placements` map) name, edges are
//! routed orthogonally between them, and edge labels become helper nodes
//! placed on their routes.
//!
//! The diagrams hand [`run_grid_layout_core`] the `LayoutData` of
//! [`crate::elk::mermaid`], with measured sizes, after
//! [`prepare_grid_layout`] turned the edge labels into helper nodes.

mod edge_labels;
mod geom;
mod groups;
mod hash;
mod label_spacing;
mod layout_core;
pub(crate) mod paint;
mod placement;
// Parts of the router's API serve only its own tests.
#[allow(dead_code)]
pub(crate) mod router;
mod types;

#[cfg(test)]
mod tests;

pub(crate) use layout_core::{layout_grid, GridLayoutResult};
pub(crate) use types::{GridError, GridItemMeta, Ltrb};

/// `runGridLayoutCore`: places the nodes and groups, routes the edges and
/// places the edge label helpers, in place. Routed edges get their points,
/// `curve` and `cornerRadius`; painting clips them to the node outlines
/// (`portClipping: 'outline-orthogonal'`) and skips `fixCorners` for
/// `linear` (`skipCornerFix`).
pub(crate) fn run_grid_layout_core(
    data: &mut crate::elk::mermaid::LayoutData,
) -> Result<GridLayoutResult, GridError> {
    let result = layout_grid(data)?;
    route(data, &result)?;
    edge_labels::position_grid_edge_labels(data)?;
    Ok(result)
}

/// `routeGridEdges(data, result)`: hands the router the placed layout and
/// stores each route with the configured curve and corner radius.
fn route(
    data: &mut crate::elk::mermaid::LayoutData,
    result: &GridLayoutResult,
) -> Result<(), GridError> {
    use router::{
        GridContainerLayoutMeta as RContainer, GridEdge, GridItemLayoutMeta as RItem,
        GridLabelSpanRequirement as RReq, GridNode, GridRouteInput, RouterRect,
    };
    let n = data.nodes.len();
    let container_id = |c: types::Cid| -> String {
        if c == n {
            types::ROOT_CONTAINER_ID.to_string()
        } else {
            data.nodes[c].id.clone()
        }
    };
    let nodes: Vec<GridNode> = data
        .nodes
        .iter()
        .map(|node| GridNode {
            id: node.id.clone(),
            x: node.x,
            y: node.y,
            width: node.width,
            height: node.height,
            is_group: node.is_group,
            parent_id: node.parent_id.clone(),
            group_title_rect: node.group_title_rect.map(|r| RouterRect {
                left: r.left,
                right: r.right,
                top: r.top,
                bottom: r.bottom,
            }),
            is_edge_label: node.is_edge_label,
        })
        .collect();
    let edges: Vec<GridEdge> = data
        .edges
        .iter()
        .map(|e| GridEdge {
            id: e.id.clone(),
            start: e.start.clone(),
            end: e.end.clone(),
        })
        .collect();
    let containers: Vec<RContainer> = result
        .container_order
        .iter()
        .filter_map(|&c| result.containers[c].as_ref())
        .map(|c| RContainer {
            id: container_id(c.id),
            left: c.left,
            top: c.top,
            width: c.width,
            height: c.height,
            content_left: c.content_left,
            content_top: c.content_top,
            content_right: c.content_right,
            content_bottom: c.content_bottom,
            vertical_corridors: c.vertical_corridors.clone(),
            horizontal_corridors: c.horizontal_corridors.clone(),
        })
        .collect();
    let items: Vec<RItem> = result
        .item_order
        .iter()
        .filter_map(|&i| Some((i, result.item_meta[i].as_ref()?)))
        .map(|(i, m)| RItem {
            id: data.nodes[i].id.clone(),
            container_id: container_id(m.container),
            row: m.row as f64,
            column: m.column as f64,
            cell_left: m.cell_left,
            cell_top: m.cell_top,
            cell_width: m.cell_width,
            cell_height: m.cell_height,
            left_corridor_x: m.left_corridor_x,
            right_corridor_x: m.right_corridor_x,
            top_corridor_y: m.top_corridor_y,
            bottom_corridor_y: m.bottom_corridor_y,
        })
        .collect();
    let self_loop_labels: Vec<(String, RReq)> = result
        .label_requirements
        .self_loops
        .iter()
        .map(|&(e, r)| {
            (
                data.edges[e].id.clone(),
                RReq {
                    along: r.along,
                    cross: r.cross,
                    start_inset: r.start_inset,
                    end_inset: r.end_inset,
                    required_along_span: r.required_along_span,
                },
            )
        })
        .collect();
    let routes = router::route_grid_edges(GridRouteInput {
        nodes: &nodes,
        edges: &edges,
        containers: &containers,
        items: &items,
        self_loop_labels: &self_loop_labels,
    })
    .map_err(|e| GridError {
        message: e.message().to_string(),
    })?;
    let curve = result.config.curve;
    for (edge, points) in data.edges.iter_mut().zip(routes) {
        edge.points = Some(
            points
                .into_iter()
                .map(|p| crate::elk::mermaid::P::new(p.x, p.y))
                .collect(),
        );
        edge.curve = Some(curve.to_string());
        edge.corner_radius = Some(result.config.edge_corner_radius);
    }
    Ok(())
}

/// A routed edge as `insertEdge` draws it.
#[derive(Clone, Debug)]
pub(crate) struct GridEdgePaint {
    /// The route clipped to the node outlines (`data-points`).
    pub points: Vec<crate::elk::mermaid::P>,
    /// The path `d`.
    pub d: String,
}

/// The common grid renderer up to painting: turns the edge labels into
/// helper nodes sized by `label_size(edge index)` (the measure step), runs
/// [`run_grid_layout_core`], and draws each routed edge (by edge index).
pub(crate) fn lay_out(
    data: &mut crate::elk::mermaid::LayoutData,
    label_size: impl Fn(usize) -> Option<(f64, f64)>,
) -> Result<Vec<Option<GridEdgePaint>>, GridError> {
    edge_labels::prepare_grid_layout(data);
    let by_id: std::collections::HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let sizes: Vec<(usize, (f64, f64))> = data
        .edges
        .iter()
        .enumerate()
        .filter_map(|(k, e)| Some((*by_id.get(e.label_node_id.as_deref()?)?, label_size(k)?)))
        .collect();
    for (i, (w, h)) in sizes {
        let n = &mut data.nodes[i];
        // `getBBox()` measures in single precision.
        n.width = Some(f64::from(w as f32));
        n.height = Some(f64::from(h as f32));
        n.outline = crate::elk::mermaid::Outline::Rect;
    }
    run_grid_layout_core(data)?;
    Ok(paint_edges(data))
}

/// `insertEdge` for each routed edge: endpoints clipped to the outlines
/// (`portClipping`), then the path (`skipCornerFix` for `linear`).
pub(crate) fn paint_edges(data: &crate::elk::mermaid::LayoutData) -> Vec<Option<GridEdgePaint>> {
    let by_id: std::collections::HashMap<&str, usize> = data
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let end = |id: Option<&str>| {
        let n = &data.nodes[*by_id.get(id?)?];
        Some(paint::EndNode {
            bounds: crate::elk::mermaid::intersect::Bounds {
                x: n.x?,
                y: n.y?,
                width: n.width?,
                height: n.height?,
            },
            outline: &n.outline,
        })
    };
    data.edges
        .iter()
        .map(|e| {
            let route = e.points.as_ref().filter(|r| !r.is_empty())?;
            let points = paint::clip_orthogonal_endpoints(
                route,
                end(e.start.as_deref()),
                end(e.end.as_deref()),
            );
            let curve = e.curve.as_deref();
            let d = paint::edge_path(
                &points,
                curve,
                e.corner_radius,
                curve == Some("linear"),
                e.arrow_type_start.as_deref(),
                e.arrow_type_end.as_deref(),
            );
            Some(GridEdgePaint { points, d })
        })
        .collect()
}
