//! `NodeLabelLocation`: where a node label goes, derived from its
//! `NodeLabelPlacement`.

use crate::elk::core::nodespacing::cellsystem::{
    ContainerArea, HorizontalLabelAlignment, VerticalLabelAlignment,
};
use crate::elk::layered::options::{EnumSet, NodeLabelPlacement, PortSide};

/// `NodeLabelLocation`, in ordinal order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NodeLabelLocation {
    OutTL,
    OutTC,
    OutTR,
    OutBL,
    OutBC,
    OutBR,
    OutLT,
    OutLC,
    OutLB,
    OutRT,
    OutRC,
    OutRB,
    InTL,
    InTC,
    InTR,
    InCL,
    InCC,
    InCR,
    InBL,
    InBC,
    InBR,
    Undefined,
}

use NodeLabelLocation as L;
use NodeLabelPlacement as P;

impl NodeLabelLocation {
    /// `NodeLabelLocation.values()`.
    pub const VALUES: [NodeLabelLocation; 22] = [
        L::OutTL,
        L::OutTC,
        L::OutTR,
        L::OutBL,
        L::OutBC,
        L::OutBR,
        L::OutLT,
        L::OutLC,
        L::OutLB,
        L::OutRT,
        L::OutRC,
        L::OutRB,
        L::InTL,
        L::InTC,
        L::InTR,
        L::InCL,
        L::InCC,
        L::InCR,
        L::InBL,
        L::InBC,
        L::InBR,
        L::Undefined,
    ];

    /// The placements assigned to this location.
    fn assigned_placements(self) -> Vec<EnumSet<NodeLabelPlacement>> {
        match self {
            L::OutTL => vec![EnumSet::of(&[P::Outside, P::VTop, P::HLeft])],
            L::OutTC => vec![
                EnumSet::of(&[P::Outside, P::VTop, P::HCenter]),
                EnumSet::of(&[P::Outside, P::VTop, P::HCenter, P::HPriority]),
            ],
            L::OutTR => vec![EnumSet::of(&[P::Outside, P::VTop, P::HRight])],
            L::OutBL => vec![EnumSet::of(&[P::Outside, P::VBottom, P::HLeft])],
            L::OutBC => vec![
                EnumSet::of(&[P::Outside, P::VBottom, P::HCenter]),
                EnumSet::of(&[P::Outside, P::VBottom, P::HCenter, P::HPriority]),
            ],
            L::OutBR => vec![EnumSet::of(&[P::Outside, P::VBottom, P::HRight])],
            L::OutLT => vec![EnumSet::of(&[P::Outside, P::HLeft, P::VTop, P::HPriority])],
            L::OutLC => vec![
                EnumSet::of(&[P::Outside, P::HLeft, P::VCenter]),
                EnumSet::of(&[P::Outside, P::HLeft, P::VCenter, P::HPriority]),
            ],
            L::OutLB => vec![EnumSet::of(&[
                P::Outside,
                P::HLeft,
                P::VBottom,
                P::HPriority,
            ])],
            L::OutRT => vec![EnumSet::of(&[P::Outside, P::HRight, P::VTop, P::HPriority])],
            L::OutRC => vec![
                EnumSet::of(&[P::Outside, P::HRight, P::VCenter]),
                EnumSet::of(&[P::Outside, P::HRight, P::VCenter, P::HPriority]),
            ],
            L::OutRB => vec![EnumSet::of(&[
                P::Outside,
                P::HRight,
                P::VBottom,
                P::HPriority,
            ])],
            L::InTL => vec![
                EnumSet::of(&[P::Inside, P::VTop, P::HLeft]),
                EnumSet::of(&[P::Inside, P::VTop, P::HLeft, P::HPriority]),
            ],
            L::InTC => vec![
                EnumSet::of(&[P::Inside, P::VTop, P::HCenter]),
                EnumSet::of(&[P::Inside, P::VTop, P::HCenter, P::HPriority]),
            ],
            L::InTR => vec![
                EnumSet::of(&[P::Inside, P::VTop, P::HRight]),
                EnumSet::of(&[P::Inside, P::VTop, P::HRight, P::HPriority]),
            ],
            L::InCL => vec![
                EnumSet::of(&[P::Inside, P::VCenter, P::HLeft]),
                EnumSet::of(&[P::Inside, P::VCenter, P::HLeft, P::HPriority]),
            ],
            L::InCC => vec![
                EnumSet::of(&[P::Inside, P::VCenter, P::HCenter]),
                EnumSet::of(&[P::Inside, P::VCenter, P::HCenter, P::HPriority]),
            ],
            L::InCR => vec![
                EnumSet::of(&[P::Inside, P::VCenter, P::HRight]),
                EnumSet::of(&[P::Inside, P::VCenter, P::HRight, P::HPriority]),
            ],
            L::InBL => vec![
                EnumSet::of(&[P::Inside, P::VBottom, P::HLeft]),
                EnumSet::of(&[P::Inside, P::VBottom, P::HLeft, P::HPriority]),
            ],
            L::InBC => vec![
                EnumSet::of(&[P::Inside, P::VBottom, P::HCenter]),
                EnumSet::of(&[P::Inside, P::VBottom, P::HCenter, P::HPriority]),
            ],
            L::InBR => vec![
                EnumSet::of(&[P::Inside, P::VBottom, P::HRight]),
                EnumSet::of(&[P::Inside, P::VBottom, P::HRight, P::HPriority]),
            ],
            L::Undefined => Vec::new(),
        }
    }

    /// `NodeLabelLocation.fromNodeLabelPlacement(placement)`.
    pub fn from_node_label_placement(
        label_placement: EnumSet<NodeLabelPlacement>,
    ) -> NodeLabelLocation {
        for location in Self::VALUES {
            if location.assigned_placements().contains(&label_placement) {
                return location;
            }
        }
        L::Undefined
    }

    /// `getHorizontalAlignment()`.
    pub fn horizontal_alignment(self) -> Option<HorizontalLabelAlignment> {
        match self {
            L::OutTL => Some(HorizontalLabelAlignment::Left),
            L::OutTC => Some(HorizontalLabelAlignment::Center),
            L::OutTR => Some(HorizontalLabelAlignment::Right),
            L::OutBL => Some(HorizontalLabelAlignment::Left),
            L::OutBC => Some(HorizontalLabelAlignment::Center),
            L::OutBR => Some(HorizontalLabelAlignment::Right),
            L::OutLT => Some(HorizontalLabelAlignment::Right),
            L::OutLC => Some(HorizontalLabelAlignment::Right),
            L::OutLB => Some(HorizontalLabelAlignment::Right),
            L::OutRT => Some(HorizontalLabelAlignment::Left),
            L::OutRC => Some(HorizontalLabelAlignment::Left),
            L::OutRB => Some(HorizontalLabelAlignment::Left),
            L::InTL => Some(HorizontalLabelAlignment::Left),
            L::InTC => Some(HorizontalLabelAlignment::Center),
            L::InTR => Some(HorizontalLabelAlignment::Right),
            L::InCL => Some(HorizontalLabelAlignment::Left),
            L::InCC => Some(HorizontalLabelAlignment::Center),
            L::InCR => Some(HorizontalLabelAlignment::Right),
            L::InBL => Some(HorizontalLabelAlignment::Left),
            L::InBC => Some(HorizontalLabelAlignment::Center),
            L::InBR => Some(HorizontalLabelAlignment::Right),
            L::Undefined => None,
        }
    }

    /// `getVerticalAlignment()`.
    pub fn vertical_alignment(self) -> Option<VerticalLabelAlignment> {
        match self {
            L::OutTL => Some(VerticalLabelAlignment::Bottom),
            L::OutTC => Some(VerticalLabelAlignment::Bottom),
            L::OutTR => Some(VerticalLabelAlignment::Bottom),
            L::OutBL => Some(VerticalLabelAlignment::Top),
            L::OutBC => Some(VerticalLabelAlignment::Top),
            L::OutBR => Some(VerticalLabelAlignment::Top),
            L::OutLT => Some(VerticalLabelAlignment::Top),
            L::OutLC => Some(VerticalLabelAlignment::Center),
            L::OutLB => Some(VerticalLabelAlignment::Bottom),
            L::OutRT => Some(VerticalLabelAlignment::Top),
            L::OutRC => Some(VerticalLabelAlignment::Center),
            L::OutRB => Some(VerticalLabelAlignment::Bottom),
            L::InTL => Some(VerticalLabelAlignment::Top),
            L::InTC => Some(VerticalLabelAlignment::Top),
            L::InTR => Some(VerticalLabelAlignment::Top),
            L::InCL => Some(VerticalLabelAlignment::Center),
            L::InCC => Some(VerticalLabelAlignment::Center),
            L::InCR => Some(VerticalLabelAlignment::Center),
            L::InBL => Some(VerticalLabelAlignment::Bottom),
            L::InBC => Some(VerticalLabelAlignment::Bottom),
            L::InBR => Some(VerticalLabelAlignment::Bottom),
            L::Undefined => None,
        }
    }

    /// `getContainerRow()`.
    pub fn container_row(self) -> Option<ContainerArea> {
        match self {
            L::OutTL => Some(ContainerArea::Begin),
            L::OutTC => Some(ContainerArea::Begin),
            L::OutTR => Some(ContainerArea::Begin),
            L::OutBL => Some(ContainerArea::End),
            L::OutBC => Some(ContainerArea::End),
            L::OutBR => Some(ContainerArea::End),
            L::OutLT => Some(ContainerArea::Begin),
            L::OutLC => Some(ContainerArea::Center),
            L::OutLB => Some(ContainerArea::End),
            L::OutRT => Some(ContainerArea::Begin),
            L::OutRC => Some(ContainerArea::Center),
            L::OutRB => Some(ContainerArea::End),
            L::InTL => Some(ContainerArea::Begin),
            L::InTC => Some(ContainerArea::Begin),
            L::InTR => Some(ContainerArea::Begin),
            L::InCL => Some(ContainerArea::Center),
            L::InCC => Some(ContainerArea::Center),
            L::InCR => Some(ContainerArea::Center),
            L::InBL => Some(ContainerArea::End),
            L::InBC => Some(ContainerArea::End),
            L::InBR => Some(ContainerArea::End),
            L::Undefined => None,
        }
    }

    /// `getContainerColumn()`.
    pub fn container_column(self) -> Option<ContainerArea> {
        match self {
            L::OutTL => Some(ContainerArea::Begin),
            L::OutTC => Some(ContainerArea::Center),
            L::OutTR => Some(ContainerArea::End),
            L::OutBL => Some(ContainerArea::Begin),
            L::OutBC => Some(ContainerArea::Center),
            L::OutBR => Some(ContainerArea::End),
            L::OutLT => Some(ContainerArea::Begin),
            L::OutLC => Some(ContainerArea::Begin),
            L::OutLB => Some(ContainerArea::Begin),
            L::OutRT => Some(ContainerArea::End),
            L::OutRC => Some(ContainerArea::End),
            L::OutRB => Some(ContainerArea::End),
            L::InTL => Some(ContainerArea::Begin),
            L::InTC => Some(ContainerArea::Center),
            L::InTR => Some(ContainerArea::End),
            L::InCL => Some(ContainerArea::Begin),
            L::InCC => Some(ContainerArea::Center),
            L::InCR => Some(ContainerArea::End),
            L::InBL => Some(ContainerArea::Begin),
            L::InBC => Some(ContainerArea::Center),
            L::InBR => Some(ContainerArea::End),
            L::Undefined => None,
        }
    }

    /// `isInsideLocation()`.
    pub fn is_inside_location(self) -> bool {
        matches!(
            self,
            L::InTL | L::InTC | L::InTR | L::InCL | L::InCC | L::InCR | L::InBL | L::InBC | L::InBR
        )
    }

    /// `getOutsideSide()`.
    pub fn get_outside_side(self) -> PortSide {
        match self {
            L::OutTL | L::OutTC | L::OutTR => PortSide::North,
            L::OutBL | L::OutBC | L::OutBR => PortSide::South,
            L::OutLT | L::OutLC | L::OutLB => PortSide::West,
            L::OutRT | L::OutRC | L::OutRB => PortSide::East,
            _ => PortSide::Undefined,
        }
    }
}
