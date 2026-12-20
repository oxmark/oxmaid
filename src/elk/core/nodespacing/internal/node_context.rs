//! `NodeContext`: everything the node size calculation knows about a node,
//! including its cell system.

use std::cmp::Ordering;

use super::node_label_location::NodeLabelLocation;
use super::port_context::PortContext;
use crate::elk::core::nodespacing::cellsystem::cell::{CellId, CellSystem};
use crate::elk::core::nodespacing::cellsystem::strip_container_cell::Strip;
use crate::elk::core::nodespacing::cellsystem::ContainerArea;
use crate::elk::core::nodespacing::l_graph_adapters::LNodeAdapter;
use crate::elk::layered::graph::Arena;
use crate::elk::layered::options::{
    EnumSet, NodeLabelPlacement, PortAlignment, PortConstraints, PortLabelPlacement, PortSide,
    SizeConstraint, SizeOptions,
};
use crate::elk::layered::props::{
    InsideSelfLoopsActivate, NodeLabelsPadding, NodeLabelsPlacement, NodeSizeConstraints,
    NodeSizeOptions, PortAlignmentDefault, PortAlignmentEast, PortAlignmentNorth,
    PortAlignmentSouth, PortAlignmentWest, PortConstraintsProp, PortLabelsPlacement,
    PortLabelsTreatAsGroup, Prop, Props, SpacingLabelLabel, SpacingLabelNode,
    SpacingLabelPortHorizontal, SpacingLabelPortVertical, SpacingPortPort, SpacingPortsSurrounding,
    TopdownLayout,
};
use crate::elk::math::{KVector, Spacing};

/// `IndividualSpacings.getIndividualOrInherited(node, property)`.
///
/// The node's individual spacing (`org.eclipse.elk.spacing.individual`) when it
/// sets this one, else the parent graph's value or the default.
pub(crate) fn get_individual_or_inherited<P: Prop>(a: &Arena, node: &LNodeAdapter) -> P::T {
    if let Some(Some(own)) = a[node.element]
        .props
        .get_ref::<crate::elk::layered::props::SpacingIndividual>()
    {
        if let Some(v) = own.0.get_ref::<P>() {
            return v.clone();
        }
    }
    node.graph_property::<P>(a).unwrap_or_else(P::default)
}

/// `getIndividualOrInherited` for a property with a `Cloneable` default:
/// Java's `getProperty` then stores the default in the holder.
pub(crate) fn get_individual_or_inherited_cloneable<P: Prop>(
    a: &mut Arena,
    node: &LNodeAdapter,
) -> P::T {
    match node.graph {
        Some(g) => get_cloneable::<P>(&mut a[g].props),
        None => P::default(),
    }
}

/// `MapPropertyHolder.getProperty` for a property whose default is
/// `Cloneable` (sets, vectors, spacings): a missing value is stored.
pub(crate) fn get_cloneable<P: Prop>(props: &mut Props) -> P::T {
    props.get_mut::<P>().clone()
}

/// `PortLabelPlacement.isValid(placement)`.
pub(crate) fn port_label_placement_is_valid(placement: EnumSet<PortLabelPlacement>) -> bool {
    let inside_outside = EnumSet::of(&[PortLabelPlacement::Inside, PortLabelPlacement::Outside]);
    if EnumSet::<PortLabelPlacement>::from_bits(inside_outside.bits() & placement.bits()).len() > 1
    {
        return false;
    }
    let position = EnumSet::of(&[
        PortLabelPlacement::AlwaysSameSide,
        PortLabelPlacement::AlwaysOtherSameSide,
        PortLabelPlacement::SpaceEfficient,
    ]);
    EnumSet::<PortLabelPlacement>::from_bits(position.bits() & placement.bits()).len() <= 1
}

/// `PortLabelPlacement.isFixed(placement)`.
pub(crate) fn port_label_placement_is_fixed(placement: EnumSet<PortLabelPlacement>) -> bool {
    !placement.contains(PortLabelPlacement::Inside)
        && !placement.contains(PortLabelPlacement::Outside)
}

/// `NodeLabelPlacement.isValid(placement)`.
pub(crate) fn node_label_placement_is_valid(placement: EnumSet<NodeLabelPlacement>) -> bool {
    use NodeLabelPlacement as P;
    let groups = [
        EnumSet::of(&[P::Inside, P::Outside]),
        EnumSet::of(&[P::HLeft, P::HCenter, P::HRight]),
        EnumSet::of(&[P::VTop, P::VCenter, P::VBottom]),
    ];
    groups
        .iter()
        .all(|g| EnumSet::<P>::from_bits(g.bits() & placement.bits()).len() <= 1)
}

/// `NodeContext`.
#[derive(Clone, Debug)]
pub(crate) struct NodeContext {
    pub node: LNodeAdapter,
    pub node_size: KVector,
    pub treat_as_compound_node: bool,
    pub size_constraints: EnumSet<SizeConstraint>,
    pub size_options: EnumSet<SizeOptions>,
    pub port_constraints: PortConstraints,
    pub port_labels_placement: EnumSet<PortLabelPlacement>,
    pub port_labels_treat_as_group: bool,
    pub node_label_placement: EnumSet<NodeLabelPlacement>,
    pub node_labels_padding: Spacing,
    pub node_label_spacing: f64,
    pub label_label_spacing: f64,
    pub label_cell_spacing: f64,
    pub port_port_spacing: f64,
    pub port_label_spacing_horizontal: f64,
    pub port_label_spacing_vertical: f64,
    pub surrounding_port_margins: Spacing,
    pub topdown_layout: bool,

    /// `portContexts`: a multimap sorted by side and then by
    /// [`compare_port_contexts`](Self::compare_port_contexts).
    pub port_contexts: Vec<PortContext>,

    /// The cells of the cell system.
    pub cells: CellSystem,
    pub node_container: CellId,
    pub node_container_middle_row: CellId,
    pub inside_node_label_container: Option<CellId>,
    /// By [`PortSide`] ordinal.
    pub inside_port_label_cells: [Option<CellId>; 5],
    /// By [`PortSide`] ordinal.
    pub outside_node_label_containers: [Option<CellId>; 5],
    /// By [`NodeLabelLocation`] ordinal.
    pub node_label_cells: [Option<CellId>; 22],
}

impl NodeContext {
    /// `new NodeContext(parentGraph, node)`.
    pub fn new(a: &mut Arena, node: LNodeAdapter) -> NodeContext {
        let node_size = a[node.element].size;

        let topdown_layout = a[node.element].props.get::<TopdownLayout>();
        let treat_as_compound_node =
            node.is_compound_node(a) || a[node.element].props.get::<InsideSelfLoopsActivate>();

        let props = &mut a[node.element].props;
        let size_constraints = get_cloneable::<NodeSizeConstraints>(props);
        let size_options = get_cloneable::<NodeSizeOptions>(props);
        let port_constraints = props.get::<PortConstraintsProp>();
        let port_labels_placement = get_cloneable::<PortLabelsPlacement>(props);
        if !port_label_placement_is_valid(port_labels_placement) {
            panic!("Invalid port label placement: {port_labels_placement:?}");
        }
        let port_labels_treat_as_group = props.get::<PortLabelsTreatAsGroup>();
        let node_label_placement = get_cloneable::<NodeLabelsPlacement>(props);
        if !node_label_placement_is_valid(node_label_placement) {
            panic!("Invalid node label placement: {node_label_placement:?}");
        }

        let node_labels_padding =
            get_individual_or_inherited_cloneable::<NodeLabelsPadding>(a, &node);
        let node_label_spacing = get_individual_or_inherited::<SpacingLabelNode>(a, &node);
        let label_label_spacing = get_individual_or_inherited::<SpacingLabelLabel>(a, &node);
        let port_port_spacing = get_individual_or_inherited::<SpacingPortPort>(a, &node);
        let port_label_spacing_horizontal =
            get_individual_or_inherited::<SpacingLabelPortHorizontal>(a, &node);
        let port_label_spacing_vertical =
            get_individual_or_inherited::<SpacingLabelPortVertical>(a, &node);
        let surrounding_port_margins =
            get_individual_or_inherited_cloneable::<SpacingPortsSurrounding>(a, &node);

        let label_cell_spacing = 2.0 * label_label_spacing;

        // Create main cells (the others will be created later)
        let symmetry = !size_options.contains(SizeOptions::Asymmetrical);
        let mut cells = CellSystem::default();
        let node_container = cells.new_strip_container_cell(Strip::Vertical, symmetry, 0.0);
        let node_container_middle_row =
            cells.new_strip_container_cell(Strip::Horizontal, symmetry, 0.0);
        cells.strip_set_cell(
            node_container,
            ContainerArea::Center,
            node_container_middle_row,
        );

        NodeContext {
            node,
            node_size,
            treat_as_compound_node,
            size_constraints,
            size_options,
            port_constraints,
            port_labels_placement,
            port_labels_treat_as_group,
            node_label_placement,
            node_labels_padding,
            node_label_spacing,
            label_label_spacing,
            label_cell_spacing,
            port_port_spacing,
            port_label_spacing_horizontal,
            port_label_spacing_vertical,
            surrounding_port_margins,
            topdown_layout,
            port_contexts: Vec::new(),
            cells,
            node_container,
            node_container_middle_row,
            inside_node_label_container: None,
            inside_port_label_cells: [None; 5],
            outside_node_label_containers: [None; 5],
            node_label_cells: [None; 22],
        }
    }

    /// `applyNodeSize()`.
    pub fn apply_node_size(&self, a: &mut Arena) {
        a[self.node.element].size = self.node_size;
    }

    /// `getPortAlignment(portSide)`.
    pub fn get_port_alignment(&self, a: &Arena, port_side: PortSide) -> PortAlignment {
        let props = &a[self.node.element].props;
        let alignment = match port_side {
            PortSide::North => props.get::<PortAlignmentNorth>(),
            PortSide::South => props.get::<PortAlignmentSouth>(),
            PortSide::East => props.get::<PortAlignmentEast>(),
            PortSide::West => props.get::<PortAlignmentWest>(),
            PortSide::Undefined => None,
        };
        // CoreOptions.PORT_ALIGNMENT_DEFAULT: its default is DISTRIBUTED, not
        // the LayeredOptions default (JUSTIFIED)
        alignment.unwrap_or_else(|| {
            props
                .get_ref::<PortAlignmentDefault>()
                .copied()
                .unwrap_or(PortAlignment::Distributed)
        })
    }

    /// `portContexts.put(side, context)`, keeping the multimap's order.
    pub fn put_port_context(&mut self, port_context: PortContext) {
        let pos = self
            .port_contexts
            .iter()
            .position(|pc| Self::compare_port_contexts(pc, &port_context) == Ordering::Greater)
            .unwrap_or(self.port_contexts.len());
        self.port_contexts.insert(pos, port_context);
    }

    /// `portContexts.get(side)`: indices into `port_contexts`, in order.
    pub fn port_contexts_on(&self, side: PortSide) -> Vec<usize> {
        (0..self.port_contexts.len())
            .filter(|&i| self.port_contexts[i].side == side)
            .collect()
    }

    /// The inside port label cell of `side`.
    pub fn inside_port_label_cell(&self, side: PortSide) -> CellId {
        self.inside_port_label_cells[side as usize].expect("inside port label cell")
    }

    /// The outside node label container of `side`.
    pub fn outside_node_label_container(&self, side: PortSide) -> CellId {
        self.outside_node_label_containers[side as usize].expect("outside node label container")
    }

    /// The inside node label container.
    pub fn inside_node_label_container(&self) -> CellId {
        self.inside_node_label_container
            .expect("inside node label container")
    }

    /// `nodeLabelCells.get(location)`.
    pub fn node_label_cell(&self, location: NodeLabelLocation) -> Option<CellId> {
        self.node_label_cells[location as usize]
    }

    /// `comparePortSides`.
    pub fn compare_port_sides(port_side1: PortSide, port_side2: PortSide) -> Ordering {
        (port_side1 as i32).cmp(&(port_side2 as i32))
    }

    /// `comparePortContexts`: by side, then clockwise by volatile id.
    pub fn compare_port_contexts(pc1: &PortContext, pc2: &PortContext) -> Ordering {
        let port_side_comparison = Self::compare_port_sides(pc1.side, pc2.side);
        if port_side_comparison != Ordering::Equal {
            return port_side_comparison;
        }
        match pc1.side {
            PortSide::North | PortSide::East => pc1.volatile_id.cmp(&pc2.volatile_id),
            PortSide::South | PortSide::West => pc2.volatile_id.cmp(&pc1.volatile_id),
            PortSide::Undefined => Ordering::Equal,
        }
    }
}
