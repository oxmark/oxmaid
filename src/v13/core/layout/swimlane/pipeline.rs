//! The phases end to end: `pipeline.ts` (`sugiyamaLayout`), `layoutCore.ts`
//! (`runSwimlaneLayoutCore`) and `turnedRouting.ts` (`routeForDirection`).

use crate::grid::hash::HashSet;

use super::coordinates::assign_coordinates;
use super::direction::lr_transform::flow_axis_stretch;
use super::graph::{build_top_lane_order, remove_cycles, resolve_top_lane_order, Graph};
use super::helpers::{side_lane_gap, top_lane_gap, write_back_to_layout_data};
use super::lane_fit::{fit_lanes_to_routes, fit_lanes_to_titles, is_placed};
use super::layering::{assign_layers, make_proper_layering};
use super::nested_titles::place_nested_titles;
use super::ordering::{optimize_top_lane_order, order_layers, with_empty_lanes_beside_declared};
use super::post::post_process_swimlane_layout;
use super::reattach::reattach_terminals;
use super::router::route_edges_orthogonal;
use super::self_loops::route_self_loops;
use super::Data;
use crate::v13::core::layout::types::Dir;

/// `runSwimlaneLayoutCore`.
pub(crate) fn run_swimlane_layout_core(data: &mut Data) {
    run_core(data, &mut |_, _| {});
}

/// [`run_swimlane_layout_core`], calling `hook` with the data after each stage.
pub(crate) fn run_core(data: &mut Data, hook: &mut dyn FnMut(&str, &Data)) {
    let g = Graph::view(data);
    let node_gap = data.node_spacing;
    let layer_gap = data.rank_spacing;
    let ignore = data.tuning.ignore_cross_lane_edges.unwrap_or(true);
    let optimize = data.tuning.optimize_ranks_by_crossings.unwrap_or(true);
    let automatic = data.tuning.automatic_lane_ordering.unwrap_or(false);
    let direction = data.direction;
    let lane_gap = if matches!(direction, Dir::TB | Dir::BT) {
        top_lane_gap(&data.nodes, node_gap)
    } else {
        side_lane_gap(&data.nodes, node_gap)
    };
    // sugiyamaLayout
    let g0 = g.normalize();
    let lane_order = automatic.then(|| optimize_top_lane_order(&g0, data));
    let acyclic = remove_cycles(&g0);
    let layering = assign_layers(
        &acyclic,
        data,
        data.fixed_ranks.as_ref(),
        ignore,
        optimize,
        direction,
    );
    let (proper, with_dummies) = make_proper_layering(layering, &acyclic);
    let ordered = order_layers(&proper.layers, &with_dummies, data, lane_order.as_deref());
    let coords = assign_coordinates(
        &ordered,
        &with_dummies,
        data,
        layer_gap,
        node_gap,
        lane_gap,
        direction,
        lane_order.as_deref(),
    );
    write_back_to_layout_data(data, &g, &ordered, &coords, node_gap, layer_gap);
    let empty: HashSet<String> = data
        .nodes
        .iter()
        .filter(|n| n.is_group && !is_placed(n))
        .map(|n| n.id.clone())
        .collect();
    let drawn = resolve_top_lane_order(data, lane_order.as_deref());
    let declared = build_top_lane_order(data);
    data.lane_order = Some(with_empty_lanes_beside_declared(&drawn, &declared, &empty));
    hook("placed", data);
    for e in data.edges.iter_mut() {
        e.points = None;
    }
    route_for_direction(data, direction);
    hook("routed", data);
    post_process_swimlane_layout(data, direction, hook);
    hook("post", data);
    reattach_terminals(data);
    hook("reattach", data);
    fit_lanes_to_routes(data);
    route_self_loops(data);
    hook("loops", data);
    fit_lanes_to_routes(data);
    fit_lanes_to_titles(data);
    place_nested_titles(data);
    hook("titles", data);
}

/// `routeForDirection`: sideways flows route as top-to-bottom on turned boxes, stretched
/// along the flow, and are turned back.
fn route_for_direction(data: &mut Data, direction: Dir) {
    if !matches!(direction, Dir::LR | Dir::RL) {
        route_edges_orthogonal(data, direction);
        return;
    }
    let stretch = flow_axis_stretch(data.nodes.iter().filter(|n| !n.is_group));
    let saved: Vec<(Option<f64>, Option<f64>, Option<f64>)> = data
        .nodes
        .iter()
        .map(|n| (n.y, n.width, n.height))
        .collect();
    for n in data.nodes.iter_mut() {
        if let Some(y) = n.y.as_mut() {
            *y *= stretch;
        }
        if n.width.is_none() || n.height.is_none() {
            continue;
        }
        std::mem::swap(&mut n.width, &mut n.height);
    }
    route_edges_orthogonal(data, Dir::TB);
    // The router drops layout-only edges but keeps the nodes, so the saved values line up.
    for (n, (y, w, h)) in data.nodes.iter_mut().zip(saved) {
        n.y = y;
        n.width = w;
        n.height = h;
    }
    for e in data.edges.iter_mut() {
        for p in e.points.iter_mut().flatten() {
            p.y /= stretch;
        }
    }
}
