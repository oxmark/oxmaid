//! `BoxLayoutProvider` (`org.eclipse.elk.box`): a layout algorithm that does
//! not take edges into account, but treats all nodes as isolated boxes and
//! packs them in rows.
//!
//! Options and their defaults come from `BoxLayouterOptions`.

use std::cmp::Ordering;
use std::collections::VecDeque;

use super::elk_util::{
    effective_min_size_constraint_for, resize_node, resize_node_by_constraints, translate,
    translate_aligned,
};
use crate::elk::graph::{ElkGraph, ElkIndex};
use crate::elk::layered::options::{java_enum, JavaEnum};
use crate::elk::layered::p3order::abstract_barycenter_port_distributor::java_max;
use crate::elk::layered::props::{properties, ExpandNodes, Interactive, NodeSizeMinimum};
use crate::elk::math::{KVector, Spacing};

java_enum!(
    /// `BoxLayoutProvider.PackingMode`.
    PackingMode {
        Simple = "SIMPLE",
        GroupDec = "GROUP_DEC",
        GroupMixed = "GROUP_MIXED",
        GroupInc = "GROUP_INC",
    }
);
super::java_enum_json!(PackingMode);

properties! {
    /// `CoreOptions.BOX_PACKING_MODE`.
    BoxPackingMode: PackingMode = PackingMode::Simple, "org.eclipse.elk.box.packingMode";
}

/// The `BoxLayouterOptions` that override a `CoreOptions` default.
pub(crate) mod box_layouter_options {
    use crate::elk::layered::props::properties;
    use crate::elk::math::Spacing;

    properties! {
        /// `BoxLayouterOptions.PADDING`.
        Padding: Spacing = Spacing::uniform(15.0), "org.eclipse.elk.padding";
        /// `BoxLayouterOptions.SPACING_NODE_NODE`.
        SpacingNodeNode: f64 = 15.0, "org.eclipse.elk.spacing.nodeNode";
        /// `BoxLayouterOptions.PRIORITY`.
        Priority: i32 = 0, "org.eclipse.elk.priority";
        /// `BoxLayouterOptions.ASPECT_RATIO` (`1.3f`).
        AspectRatio: f64 = 1.2999999523162842, "org.eclipse.elk.aspectRatio";
    }
}
use box_layouter_options as opts;

/// Default value for aspect ratio.
pub(crate) const DEF_ASPECT_RATIO: f64 = 1.3;

/// `layout(layoutNode, progressMonitor)`.
pub(crate) fn layout(g: &mut ElkGraph, layout_node: ElkIndex) {
    let props = &mut g.nodes[layout_node as usize].props;
    let obj_spacing = props.get::<opts::SpacingNodeNode>();
    let padding = *props.get_mut::<opts::Padding>();
    let expand_nodes = props.get::<ExpandNodes>();
    let interactive = props.get::<Interactive>();

    match props.get::<BoxPackingMode>() {
        PackingMode::Simple => place_boxes(
            g,
            layout_node,
            obj_spacing,
            padding,
            expand_nodes,
            interactive,
        ),
        // any of the groups
        _ => place_boxes_grouping(g, layout_node, obj_spacing, padding, expand_nodes),
    }
}

/// `Double.compare`.
fn double_compare(a: f64, b: f64) -> Ordering {
    a.total_cmp(&b)
}

// ----- Simple Mode -------------------------------------------------------

/// `placeBoxes(parentNode, objSpacing, padding, expandNodes, interactive)`:
/// sorts the children, places them and fits the parent size.
fn place_boxes(
    g: &mut ElkGraph,
    parent_node: ElkIndex,
    obj_spacing: f64,
    padding: Spacing,
    expand_nodes: bool,
    interactive: bool,
) {
    let sorted_boxes = sort(g, parent_node, interactive);

    // Work on a copy of the minimum size to avoid changing the property's value
    let min_size = effective_min_size_constraint_for(g, parent_node);

    let mut aspect_ratio = g.nodes[parent_node as usize]
        .props
        .get::<opts::AspectRatio>();
    if aspect_ratio <= 0.0 {
        aspect_ratio = DEF_ASPECT_RATIO;
    }

    // do place the boxes
    let parent_size = place_boxes_sorted(
        g,
        &sorted_boxes,
        obj_spacing,
        padding,
        min_size.x,
        min_size.y,
        expand_nodes,
        aspect_ratio,
    );

    // adjust parent size
    resize_node(g, parent_node, parent_size.x, parent_size.y, false, true);
}

/// `sort(parentNode, interactive)`: higher priority first, then by position
/// (interactive) and size.
fn sort(g: &ElkGraph, parent_node: ElkIndex, interactive: bool) -> Vec<ElkIndex> {
    let mut sorted_boxes = g.nodes[parent_node as usize].children.clone();
    sorted_boxes.sort_by(|&c1, &c2| {
        let (child1, child2) = (&g.nodes[c1 as usize], &g.nodes[c2 as usize]);
        let prio1 = child1.props.get::<opts::Priority>();
        let prio2 = child2.props.get::<opts::Priority>();
        if prio1 > prio2 {
            Ordering::Less
        } else if prio1 < prio2 {
            Ordering::Greater
        } else {
            // boxes have same priority - compare their position or size
            if interactive {
                let c = double_compare(child1.y, child2.y);
                if c != Ordering::Equal {
                    return c;
                }
                let c = double_compare(child1.x, child2.x);
                if c != Ordering::Equal {
                    return c;
                }
            }
            let size1 = child1.width * child1.height;
            let size2 = child2.width * child2.height;
            double_compare(size1, size2)
        }
    });
    sorted_boxes
}

/// `placeBoxes(sortedBoxes, minSpacing, padding, minTotalWidth,
/// minTotalHeight, expandNodes, aspectRatio)`: returns the parent size.
#[allow(clippy::too_many_arguments)]
fn place_boxes_sorted(
    g: &mut ElkGraph,
    sorted_boxes: &[ElkIndex],
    min_spacing: f64,
    padding: Spacing,
    min_total_width: f64,
    min_total_height: f64,
    expand_nodes: bool,
    aspect_ratio: f64,
) -> KVector {
    // determine the maximal row width by the maximal box width and the total area
    let mut max_row_width = 0.0;
    let mut total_area = 0.0;
    for &b in sorted_boxes {
        resize_node_by_constraints(g, b);
        let node = &g.nodes[b as usize];
        max_row_width = java_max(max_row_width, node.width);
        total_area += node.width * node.height;
    }

    // calculate std deviation: the greater the diversity of box sizes, the
    // more space will be 'wasted'
    let mean = total_area / sorted_boxes.len() as f64;
    let stddev = area_std_dev(g, sorted_boxes, mean);

    total_area += sorted_boxes.len() as f64 * 1.0 * stddev;
    // add top and bottom padding to total area
    total_area += total_area.sqrt() * (padding.bottom + padding.top);
    // add left and right padding
    total_area += total_area.sqrt() * padding.right;

    // calculate the required row width w to achieve the desired aspect ratio
    max_row_width = java_max(max_row_width, (total_area * aspect_ratio).sqrt()) + padding.left;

    // place nodes iteratively into rows
    let mut xpos = padding.left;
    let mut ypos = padding.top;
    let mut highest_box: f64 = 0.0;
    let mut broadest_row = padding.horizontal();
    let mut row_indices: Vec<usize> = vec![0];
    let mut row_heights: Vec<f64> = Vec::new();
    for (i, &b) in sorted_boxes.iter().enumerate() {
        let width = g.nodes[b as usize].width;
        let height = g.nodes[b as usize].height;
        if xpos + width > max_row_width {
            // place box into the next row
            if expand_nodes {
                row_heights.push(highest_box);
                row_indices.push(i);
            }
            xpos = padding.left;
            ypos += highest_box + min_spacing;
            highest_box = 0.0;
            broadest_row = java_max(broadest_row, padding.horizontal() + width);
        }
        g.nodes[b as usize].x = xpos;
        g.nodes[b as usize].y = ypos;
        broadest_row = java_max(broadest_row, xpos + width + padding.right);
        highest_box = java_max(highest_box, height);
        xpos += width + min_spacing;
    }
    broadest_row = java_max(broadest_row, min_total_width);
    let mut total_height = ypos + highest_box + padding.bottom;
    if total_height < min_total_height {
        highest_box += min_total_height - total_height;
        total_height = min_total_height;
    }

    // expand nodes if required
    if expand_nodes {
        xpos = padding.left;
        row_indices.push(sorted_boxes.len());
        let mut row_index_iter = row_indices.into_iter();
        let mut next_row_index = row_index_iter.next().expect("row index");
        row_heights.push(highest_box);
        let mut row_height_iter = row_heights.into_iter();
        let mut row_height = 0.0;
        for (i, &b) in sorted_boxes.iter().enumerate() {
            if i == next_row_index {
                xpos = padding.left;
                row_height = row_height_iter.next().expect("row height");
                next_row_index = row_index_iter.next().expect("row index");
            }
            let old_height = g.nodes[b as usize].height;
            g.nodes[b as usize].height = row_height;
            let new_height = row_height;
            if i + 1 == next_row_index {
                let new_width = broadest_row - xpos - padding.right;
                let old_width = g.nodes[b as usize].width;
                g.nodes[b as usize].width = new_width;
                // Content alignment
                translate_aligned(
                    g,
                    b,
                    KVector::new(new_width, new_height),
                    KVector::new(old_width, old_height),
                );
            }
            xpos += g.nodes[b as usize].width + min_spacing;
        }
    }

    // return parent size
    KVector::new(broadest_row, total_height)
}

/// `areaStdDev(boxes, mean)`.
fn area_std_dev(g: &ElkGraph, boxes: &[ElkIndex], mean: f64) -> f64 {
    let mut variance = 0.0;
    for &b in boxes {
        let node = &g.nodes[b as usize];
        variance += (node.width * node.height - mean).powi(2);
    }
    (variance / (boxes.len() as f64 - 1.0)).sqrt()
}

// ----- Grouping Modes ----------------------------------------------------

/// `placeBoxesGrouping(parentNode, objSpacing, padding, expandNodes)`.
fn place_boxes_grouping(
    g: &mut ElkGraph,
    parent_node: ElkIndex,
    obj_spacing: f64,
    padding: Spacing,
    expand_nodes: bool,
) {
    // Work on a copy of the minimum size to avoid changing the property's value
    let mut min_size = *g.nodes[parent_node as usize]
        .props
        .get_mut::<NodeSizeMinimum>();
    min_size.x = java_max(min_size.x - padding.left - padding.right, 0.0);
    min_size.y = java_max(min_size.y - padding.top - padding.bottom, 0.0);

    let mut aspect_ratio = g.nodes[parent_node as usize]
        .props
        .get::<opts::AspectRatio>();
    if aspect_ratio <= 0.0 {
        aspect_ratio = DEF_ASPECT_RATIO;
    }

    // wrap boxes in groups
    let mut gs = Groups::default();
    let mut groups = Vec::new();
    for node in g.nodes[parent_node as usize].children.clone() {
        groups.push(gs.new_node_group(g, node));
    }

    // pack according to the mode (sorting is done within every method)
    let mode = g.nodes[parent_node as usize].props.get::<BoxPackingMode>();
    // no border spacing for the grouped nodes!
    let to_be_placed = match mode {
        PackingMode::GroupInc => merge_and_place_inc(
            g,
            &mut gs,
            groups,
            obj_spacing,
            min_size.x,
            min_size.y,
            expand_nodes,
        ),
        PackingMode::GroupDec => merge_and_place_dec(
            g,
            &mut gs,
            groups,
            obj_spacing,
            min_size.x,
            min_size.y,
            expand_nodes,
        ),
        // GROUP_MIXED
        _ => merge_and_place_mixed(
            g,
            &mut gs,
            groups,
            obj_spacing,
            min_size.x,
            min_size.y,
            expand_nodes,
        ),
    };

    let final_group = gs.new_group_of(to_be_placed);
    // do final packing of the 'out-most' boxes
    let parent_size = place_inner_boxes(
        g,
        &mut gs,
        final_group,
        obj_spacing,
        padding,
        min_size.x,
        min_size.y,
        expand_nodes,
        aspect_ratio,
    );

    // adjust parent size
    resize_node(g, parent_node, parent_size.x, parent_size.y, false, true);
}

/// `placeInnerBoxes(group, minSpacing, padding, minTotalWidth,
/// minTotalHeight, expandNodes, aspectRatio)`: returns the bounding box.
#[allow(clippy::too_many_arguments)]
fn place_inner_boxes(
    g: &mut ElkGraph,
    gs: &mut Groups,
    group: GroupId,
    min_spacing: f64,
    padding: Spacing,
    min_total_width: f64,
    min_total_height: f64,
    expand_nodes: bool,
    aspect_ratio: f64,
) -> KVector {
    // determine the maximal row width by the maximal box width and the total area
    let mut max_row_width = 0.0;
    let mut total_area = 0.0;
    let boxes = gs[group].groups.clone();
    for &b in &boxes {
        if let Some(node) = gs[b].node {
            resize_node_by_constraints(g, node);
        }
        max_row_width = java_max(max_row_width, gs.get_width(g, b));
        total_area += gs.get_width(g, b) * gs.get_height(g, b);
    }

    // calculate std deviation
    let mean = total_area / boxes.len() as f64;
    let stddev = area_std_dev2(g, gs, &boxes, mean);

    let sd_influence = 1.0;
    total_area += boxes.len() as f64 * sd_influence * stddev;

    // calculate the required row width w to achieve the desired aspect ratio
    max_row_width = java_max(max_row_width, (total_area * aspect_ratio).sqrt()) + padding.left;

    // place nodes iteratively into rows
    let mut xpos = padding.left;
    let mut ypos = padding.top;
    let mut highest_box: f64 = 0.0;
    let mut broadest_row = padding.horizontal();
    let mut row_indices: Vec<usize> = vec![0];
    let mut row_heights: Vec<f64> = Vec::new();
    let mut last: Option<GroupId> = None;
    let mut bottoms: Vec<GroupId> = Vec::new();
    for (i, &b) in boxes.iter().enumerate() {
        let width = gs.get_width(g, b);
        let height = gs.get_height(g, b);
        if xpos + width > max_row_width {
            // place box into the next row
            if expand_nodes {
                row_heights.push(highest_box);
                row_indices.push(i);
                let last = last.expect("a box before the new row");
                gs[group].right.push(last);
                bottoms.clear();
            }
            xpos = padding.left;
            ypos += highest_box + min_spacing;
            highest_box = 0.0;
            broadest_row = java_max(broadest_row, padding.horizontal() + width);
        }
        bottoms.push(b);
        gs.translate(g, b, xpos, ypos);
        broadest_row = java_max(broadest_row, xpos + width + padding.right);
        highest_box = java_max(highest_box, height);
        xpos += width + min_spacing;
        last = Some(b);
    }
    gs[group].bottom.extend(bottoms.iter().copied());
    let last_bottom = *bottoms.last().expect("a box");
    gs[group].right.push(last_bottom);
    broadest_row = java_max(broadest_row, min_total_width);
    let mut total_height = ypos + highest_box + padding.bottom;
    if total_height < min_total_height {
        highest_box += min_total_height - total_height;
        total_height = min_total_height;
    }

    // expand nodes if required
    if expand_nodes {
        xpos = padding.left;
        row_indices.push(boxes.len());
        let mut row_index_iter = row_indices.into_iter();
        let mut next_row_index = row_index_iter.next().expect("row index");
        row_heights.push(highest_box);
        let mut row_height_iter = row_heights.into_iter();
        let mut row_height = 0.0;
        for (i, &b) in boxes.iter().enumerate() {
            if i == next_row_index {
                xpos = padding.left;
                row_height = row_height_iter.next().expect("row height");
                next_row_index = row_index_iter.next().expect("row index");
            }
            gs.set_height(g, b, row_height);
            if i + 1 == next_row_index {
                let new_width = broadest_row - xpos - padding.right;
                let old_width = gs.get_width(g, b);
                gs.set_width(g, b, new_width);
                gs.translate_inner_nodes(g, b, (new_width - old_width) / 2.0, 0.0);
            }
            xpos += gs.get_width(g, b) + min_spacing;
        }
    }

    // return parent size
    KVector::new(broadest_row, total_height)
}

/// `areaStdDev2(boxes, mean)`.
fn area_std_dev2(g: &ElkGraph, gs: &Groups, boxes: &[GroupId], mean: f64) -> f64 {
    let mut variance = 0.0;
    for &b in boxes {
        variance += (gs.area(g, b) - mean).powi(2);
    }
    (variance / (boxes.len() as f64 - 1.0)).sqrt()
}

// Now the packing modes

/// `mergeAndPlaceDec`: starts with large nodes and collects smaller nodes
/// afterwards until the large node's half size is reached, then groups the
/// small nodes.
#[allow(clippy::too_many_arguments)]
fn merge_and_place_dec(
    g: &mut ElkGraph,
    gs: &mut Groups,
    mut groups: Vec<GroupId>,
    obj_spacing: f64,
    min_width: f64,
    min_height: f64,
    expand_nodes: bool,
) -> Vec<GroupId> {
    // sort in decreasing area
    groups.sort_by(|&g1, &g2| double_compare(gs.area(g, g1), gs.area(g, g2)).reverse());

    let mut box_queue: VecDeque<GroupId> = groups.iter().copied().collect();
    let mut to_be_placed = Vec::new();
    let mut maybe_group: Vec<GroupId> = Vec::new();

    // current 'large' node and the combined area of 'smaller' nodes
    let mut box_to_beat: Option<GroupId> = None;
    let mut collected_area = 0.0;

    while let Some(b) = box_queue.pop_front() {
        if box_to_beat.map_or(true, |btb| gs.area(g, btb) / 2.0 < gs.area(g, b)) {
            box_to_beat = Some(b);
            to_be_placed.push(b);
        } else {
            collected_area += gs.area(g, b);
            maybe_group.push(b);

            let btb = box_to_beat.expect("box to beat");
            if maybe_group.len() > 1
                && (collected_area > gs.area(g, btb) / 2.0 || box_queue.is_empty())
            {
                // combine
                let inner_group = gs.new_group_of(maybe_group.clone());
                let inner_aspect_ratio = gs.get_width(g, btb) / gs.get_height(g, btb);
                let group_size = place_inner_boxes(
                    g,
                    gs,
                    inner_group,
                    obj_spacing,
                    Spacing::default(),
                    min_width,
                    min_height,
                    expand_nodes,
                    inner_aspect_ratio,
                );
                gs[inner_group].size = group_size;

                box_to_beat = Some(inner_group);
                to_be_placed.push(inner_group);

                collected_area = 0.0;
                maybe_group.clear();
            }
        }
    }

    // add remaining boxes
    to_be_placed.extend(maybe_group);
    to_be_placed
}

/// `mergeAndPlaceMixed`: uses a priority queue; once a large node is
/// encountered, checks if there's a number of small nodes that can be
/// combined to come close to the larger node's size.
#[allow(clippy::too_many_arguments)]
fn merge_and_place_mixed(
    g: &mut ElkGraph,
    gs: &mut Groups,
    groups: Vec<GroupId>,
    obj_spacing: f64,
    min_width: f64,
    min_height: f64,
    expand_nodes: bool,
) -> Vec<GroupId> {
    let mut cum_area_array = vec![0.0; groups.len()];

    let mut pq = PriorityQueue::default();
    for &b in &groups {
        pq.offer(g, gs, b);
    }

    let mut index = 0;
    let mut to_be_placed: Vec<GroupId> = Vec::new();

    while let Some(b) = pq.peek() {
        // we need at least two boxes in the 'toBePlaced' list that can be merged
        if index > 1 && gs.area(g, b) / 2.0 > cum_area_array[0] {
            let mut an_index = 0;
            // find the largest index
            while an_index < to_be_placed.len() - 1
                && gs.area(g, b) / 2.0 > cum_area_array[an_index]
            {
                an_index += 1;
            }

            // place the selected groups
            let select = to_be_placed[0..an_index + 1].to_vec();
            let inner_group = gs.new_group_of(select);
            let inner_aspect_ratio = gs.get_width(g, b) / gs.get_height(g, b);

            let group_size = place_inner_boxes(
                g,
                gs,
                inner_group,
                obj_spacing,
                Spacing::default(),
                min_width,
                min_height,
                expand_nodes,
                inner_aspect_ratio,
            );
            gs[inner_group].size = group_size;

            // now start over
            pq.offer(g, gs, inner_group);
            for &r in &to_be_placed[an_index + 1..] {
                pq.offer(g, gs, r);
            }
            to_be_placed.clear();
            index = 0;
            cum_area_array.iter_mut().for_each(|x| *x = 0.0);
        } else {
            // ok, now remove the group from the queue
            pq.poll(g, gs);
            if index > 0 {
                cum_area_array[index] = cum_area_array[index - 1];
            }
            cum_area_array[index] += gs.area(g, b);
            index += 1;
            to_be_placed.push(b);
        }
    }

    to_be_placed
}

/// `mergeAndPlaceInc`: in increasing node area order, picks nodes until the
/// next node's half size is larger than the current cumulated area.
#[allow(clippy::too_many_arguments)]
fn merge_and_place_inc(
    g: &mut ElkGraph,
    gs: &mut Groups,
    mut groups: Vec<GroupId>,
    obj_spacing: f64,
    min_width: f64,
    min_height: f64,
    expand_nodes: bool,
) -> Vec<GroupId> {
    // sort increasingly
    groups.sort_by(|&g1, &g2| double_compare(gs.area(g, g1), gs.area(g, g2)));

    let mut to_be_placed: Vec<GroupId> = Vec::new();
    let mut common_area = 0.0;

    for &grp in &groups {
        if !to_be_placed.is_empty() && gs.area(g, grp) > common_area * 2.0 {
            // merge the current set of groups into a common group
            let merged = gs.new_group_of(to_be_placed.clone());
            let inner_aspect_ratio = gs.get_width(g, grp) / gs.get_height(g, grp);

            // place the nodes in the group
            let group_size = place_inner_boxes(
                g,
                gs,
                merged,
                obj_spacing,
                Spacing::default(),
                min_width,
                min_height,
                expand_nodes,
                inner_aspect_ratio,
            );
            gs[merged].size = group_size;

            // reset
            to_be_placed.clear();

            // add the merged group and the current group to the active list
            to_be_placed.push(merged);
            to_be_placed.push(grp);
            common_area = gs.area(g, merged) + gs.area(g, grp);
        } else {
            // add the group to the active set
            to_be_placed.push(grp);
            common_area += gs.area(g, grp);
        }
    }

    to_be_placed
}

// ----- Group -------------------------------------------------------------

/// The index of a [`Group`].
type GroupId = usize;

/// `BoxLayoutProvider.Group`: wraps a single node, or holds a collection of
/// groups. Delegates position and size changes to the innermost groups.
#[derive(Debug, Default)]
struct Group {
    /// The node represented by this group, if any.
    node: Option<ElkIndex>,
    /// The wrapped groups, if `node` is `None`.
    groups: Vec<GroupId>,
    /// The bounding rectangle of a group of groups.
    size: KVector,
    /// The bottom-most groups (used with `EXPAND_NODES`).
    bottom: Vec<GroupId>,
    /// The right-most groups (used with `EXPAND_NODES`).
    right: Vec<GroupId>,
}

#[derive(Debug, Default)]
struct Groups(Vec<Group>);

impl std::ops::Index<GroupId> for Groups {
    type Output = Group;
    fn index(&self, i: GroupId) -> &Group {
        &self.0[i]
    }
}
impl std::ops::IndexMut<GroupId> for Groups {
    fn index_mut(&mut self, i: GroupId) -> &mut Group {
        &mut self.0[i]
    }
}

impl Groups {
    /// `new Group(node)`: also moves the node to the origin.
    fn new_node_group(&mut self, g: &mut ElkGraph, node: ElkIndex) -> GroupId {
        g.nodes[node as usize].x = 0.0;
        g.nodes[node as usize].y = 0.0;
        self.0.push(Group {
            node: Some(node),
            ..Group::default()
        });
        self.0.len() - 1
    }

    /// `new Group(groups)`.
    fn new_group_of(&mut self, groups: Vec<GroupId>) -> GroupId {
        self.0.push(Group {
            groups,
            ..Group::default()
        });
        self.0.len() - 1
    }

    fn area(&self, g: &ElkGraph, gr: GroupId) -> f64 {
        self.get_width(g, gr) * self.get_height(g, gr)
    }

    fn get_width(&self, g: &ElkGraph, gr: GroupId) -> f64 {
        match self[gr].node {
            Some(n) => g.nodes[n as usize].width,
            None => self[gr].size.x,
        }
    }

    fn get_height(&self, g: &ElkGraph, gr: GroupId) -> f64 {
        match self[gr].node {
            Some(n) => g.nodes[n as usize].height,
            None => self[gr].size.y,
        }
    }

    /// `setWidth(w)`: for groups of groups, widens the right-most groups.
    fn set_width(&mut self, g: &mut ElkGraph, gr: GroupId, w: f64) {
        match self[gr].node {
            Some(n) => g.nodes[n as usize].width = w,
            None => {
                // increase width of the rightmost nodes
                let delta = w - self.get_width(g, gr);
                for r in self[gr].right.clone() {
                    let width = self.get_width(g, r);
                    self.set_width(g, r, width + delta);
                }
            }
        }
    }

    /// `setHeight(h)`: for groups of groups, heightens the bottom-most groups.
    fn set_height(&mut self, g: &mut ElkGraph, gr: GroupId, h: f64) {
        match self[gr].node {
            Some(n) => g.nodes[n as usize].height = h,
            None => {
                // increase bottom most groups
                let delta = h - self.get_height(g, gr);
                for b in self[gr].bottom.clone() {
                    let height = self.get_height(g, b);
                    self.set_height(g, b, height + delta);
                }
            }
        }
    }

    /// `translate(x, y)`: moves the wrapped nodes.
    fn translate(&self, g: &mut ElkGraph, gr: GroupId, x: f64, y: f64) {
        match self[gr].node {
            Some(n) => {
                g.nodes[n as usize].x += x;
                g.nodes[n as usize].y += y;
            }
            None => {
                for &c in &self[gr].groups {
                    self.translate(g, c, x, y);
                }
            }
        }
    }

    /// `translateInnerNodes(x, y)`: moves the content of the wrapped nodes.
    fn translate_inner_nodes(&self, g: &mut ElkGraph, gr: GroupId, x: f64, y: f64) {
        match self[gr].node {
            Some(n) => translate(g, n, x, y),
            None => {
                for &c in &self[gr].groups {
                    self.translate_inner_nodes(g, c, x, y);
                }
            }
        }
    }
}

/// `java.util.PriorityQueue` ordered by group area, as GWT emulates it (a
/// binary heap; elkjs uses GWT's implementation).
#[derive(Default)]
struct PriorityQueue {
    heap: Vec<GroupId>,
}

impl PriorityQueue {
    fn cmp(g: &ElkGraph, gs: &Groups, a: GroupId, b: GroupId) -> Ordering {
        double_compare(gs.area(g, a), gs.area(g, b))
    }

    /// `offer(e)`.
    fn offer(&mut self, g: &ElkGraph, gs: &Groups, e: GroupId) {
        let mut node = self.heap.len();
        self.heap.push(e);
        while node > 0 {
            let child_node = node;
            node = (node - 1) / 2;
            if Self::cmp(g, gs, self.heap[node], e) != Ordering::Greater {
                // parent is smaller, so we have a valid heap
                self.heap[child_node] = e;
                return;
            }
            // exchange with parent and try again
            self.heap[child_node] = self.heap[node];
        }
        self.heap[node] = e;
    }

    /// `peek()`.
    fn peek(&self) -> Option<GroupId> {
        self.heap.first().copied()
    }

    /// `poll()`.
    fn poll(&mut self, g: &ElkGraph, gs: &Groups) -> Option<GroupId> {
        if self.heap.is_empty() {
            return None;
        }
        let value = self.heap[0];
        let last_value = self.heap.pop().expect("non-empty heap");
        if !self.heap.is_empty() {
            self.heap[0] = last_value;
            self.merge_heaps(g, gs, 0);
        }
        Some(value)
    }

    /// `mergeHeaps(node)`: sifts the value at `node` down.
    fn merge_heaps(&mut self, g: &ElkGraph, gs: &Groups, mut node: usize) {
        let heap_size = self.heap.len();
        let value = self.heap[node];
        while 2 * node + 1 < heap_size {
            let left_child = 2 * node + 1;
            let right_child = left_child + 1;
            let mut smallest_child = left_child;
            if right_child < heap_size
                && Self::cmp(g, gs, self.heap[right_child], self.heap[left_child]) == Ordering::Less
            {
                smallest_child = right_child;
            }
            if Self::cmp(g, gs, value, self.heap[smallest_child]) == Ordering::Less {
                self.heap[node] = value;
                return;
            }
            self.heap[node] = self.heap[smallest_child];
            node = smallest_child;
        }
        self.heap[node] = value;
    }
}
