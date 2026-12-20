//! `postProcessing.ts`: the passes over the routed edges, in Mermaid's order.

use super::direction::aligned::{
    align_terminal_legs_to_ports, straighten_aligned_cross_lane_edges,
};
use super::direction::detour::simplify_detoured_edges;
use super::direction::edge_end_crop::{
    crop_edge_ends_to_shapes, prepare_cropped, restore_labelled_detours, revert_unsafe_crops,
};
use super::direction::endpoint_clip::{
    clip_edge_endpoints_to_node_boundaries, prepare_edge_endpoints_for_renderer,
};
use super::direction::geometry::{orthogonalize, simplify};
use super::direction::label_anchoring::{anchor_labels_to_polyline, NodeMap};
use super::direction::lr_transform::{apply_bt_direction_transform, apply_lr_direction_transform};
use super::direction::materialized::channels::reassign_crossing_external_rail_channels;
use super::direction::materialized::crossings::resolve_rendered_orthogonal_crossings;
use super::direction::materialized::rails::{
    collapse_redundant_rectangular_doglegs, lift_obstacle_hugging_same_side_rails,
    lift_rails_off_foreign_edge_labels, shortcut_redundant_orthogonal_jogs,
};
use super::direction::materialized::tail_swap::swap_destination_terminal_tails_to_reduce_crossings;
use super::direction::materialized::terminal_lanes::separate_shared_rendered_terminal_lanes;
use super::direction::materialized::title_bands::{
    lift_top_lane_title_bands_above_rails, shift_left_lane_title_bands_left_of_rails,
};
use super::direction::shared_track::nudge_shared_interior_subpaths;
use super::direction::sibling::{port_swap_to_l_shape, straighten_collinear_sibling_detours};
use super::direction::spikes::collapse_route_spikes;
use super::direction::terminal_stub::collapse_short_terminal_stub;
use super::Data;
use crate::v13::core::layout::types::Dir;

/// `anchorLabelsToPolyline` then `prepareEdgeEndpointsForRenderer`.
fn refresh(data: &mut Data, map: &NodeMap) {
    anchor_labels_to_polyline(&data.edges, &mut data.nodes, map);
    prepare_edge_endpoints_for_renderer(&mut data.edges, &data.nodes, map);
}

/// `postProcessSwimlaneLayout`, calling `hook` after each pass.
pub(crate) fn post_process_swimlane_layout(
    data: &mut Data,
    direction: Dir,
    hook: &mut dyn FnMut(&str, &Data),
) {
    let has_content = data.nodes.iter().any(|n| !n.is_group);
    if matches!(direction, Dir::LR | Dir::RL)
        && has_content
        && !apply_lr_direction_transform(data, direction)
    {
        return;
    }
    if direction == Dir::BT && has_content && !apply_bt_direction_transform(data) {
        return;
    }
    for e in data.edges.iter_mut() {
        if e.is_layout_only {
            continue;
        }
        if let Some(p) = &e.points {
            if p.len() >= 2 {
                e.points = Some(simplify(orthogonalize(p)));
            }
        }
    }
    hook("post.simplify", data);
    simplify_detoured_edges(&mut data.edges, &data.nodes);
    straighten_collinear_sibling_detours(&mut data.edges, &data.nodes);
    port_swap_to_l_shape(&mut data.edges, &data.nodes);
    hook("post.detours", data);
    let map = NodeMap::new(&data.nodes);
    anchor_labels_to_polyline(&data.edges, &mut data.nodes, &map);
    clip_edge_endpoints_to_node_boundaries(&mut data.edges, &data.nodes, &map);
    collapse_short_terminal_stub(&mut data.edges, &mut data.nodes, &map);
    hook("post.clip", data);
    nudge_shared_interior_subpaths(&mut data.edges, &data.nodes, &map);
    hook("post.nudge", data);
    separate_shared_rendered_terminal_lanes(&mut data.edges, &data.nodes, &map);
    hook("post.separate", data);
    collapse_redundant_rectangular_doglegs(&mut data.edges, &data.nodes, &map);
    hook("post.doglegs", data);
    lift_obstacle_hugging_same_side_rails(&mut data.edges, &data.nodes, &map);
    hook("post.hugging", data);
    swap_destination_terminal_tails_to_reduce_crossings(&mut data.edges, &data.nodes, &map);
    hook("post.tails", data);
    for round in ["1", "2"] {
        if round == "2" {
            nudge_shared_interior_subpaths(&mut data.edges, &data.nodes, &map);
        }
        resolve_rendered_orthogonal_crossings(&mut data.edges, &data.nodes, &map);
        hook(&format!("post.f{round}.crossings"), data);
        separate_shared_rendered_terminal_lanes(&mut data.edges, &data.nodes, &map);
        reassign_crossing_external_rail_channels(&mut data.edges, &data.nodes, &map);
        hook(&format!("post.f{round}.channels"), data);
        shortcut_redundant_orthogonal_jogs(&mut data.edges, &data.nodes, &map);
        hook(&format!("post.f{round}.jogs"), data);
        refresh(data, &map);
        lift_obstacle_hugging_same_side_rails(&mut data.edges, &data.nodes, &map);
        lift_rails_off_foreign_edge_labels(&mut data.edges, &data.nodes, &map);
        refresh(data, &map);
        hook(&format!("post.f{round}.done"), data);
    }
    // `alignTerminalLegsAndRefresh`.
    let straightened = straighten_aligned_cross_lane_edges(&mut data.edges, &data.nodes, &map);
    if align_terminal_legs_to_ports(&mut data.edges, &data.nodes, &map) || straightened {
        refresh(data, &map);
    }
    if collapse_route_spikes(&mut data.edges) {
        refresh(data, &map);
    }
    hook("post.aligned", data);
    for _ in 0..2 {
        lift_top_lane_title_bands_above_rails(&data.edges, &mut data.nodes, &map, direction);
        shift_left_lane_title_bands_left_of_rails(&data.edges, &mut data.nodes, &map, direction);
    }
    let originals = crop_edge_ends_to_shapes(&mut data.edges, &data.nodes, &map);
    if !originals.is_empty() {
        prepare_cropped(&mut data.edges, &originals, &data.nodes, &map);
        revert_unsafe_crops(&mut data.edges, &originals, &data.nodes, &map);
        anchor_labels_to_polyline(&data.edges, &mut data.nodes, &map);
        restore_labelled_detours(&mut data.edges, &originals, &data.nodes, &map);
    }
}
