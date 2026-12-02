//! `SelfLoopType`.

use crate::elk::layered::options::{EnumSet, JavaEnum, PortSide};

crate::elk::layered::options::java_enum!(
    /// `SelfLoopType`: how many sides a self hyper loop's ports occupy.
    SelfLoopType {
        OneSide = "ONE_SIDE",
        TwoSidesCorner = "TWO_SIDES_CORNER",
        TwoSidesOpposing = "TWO_SIDES_OPPOSING",
        ThreeSides = "THREE_SIDES",
        FourSides = "FOUR_SIDES",
    }
);

impl SelfLoopType {
    /// `fromPortSides(portSides)`.
    pub fn from_port_sides(sides: EnumSet<PortSide>) -> Option<SelfLoopType> {
        assert!(
            !sides.contains(PortSide::Undefined),
            "Port sides must not contain UNDEFINED"
        );
        match sides.len() {
            1 => Some(SelfLoopType::OneSide),
            2 => {
                let ew = sides.contains(PortSide::East) && sides.contains(PortSide::West);
                let ns = sides.contains(PortSide::North) && sides.contains(PortSide::South);
                Some(if ew || ns {
                    SelfLoopType::TwoSidesOpposing
                } else {
                    SelfLoopType::TwoSidesCorner
                })
            }
            3 => Some(SelfLoopType::ThreeSides),
            4 => Some(SelfLoopType::FourSides),
            _ => None,
        }
    }
}
