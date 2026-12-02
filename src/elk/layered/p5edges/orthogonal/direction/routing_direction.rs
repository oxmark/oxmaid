//! `RoutingDirection`.

/// The direction edges are routed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoutingDirection {
    /// West to east routing direction.
    WestToEast,
    /// North to south routing direction.
    NorthToSouth,
    /// South to north routing direction.
    SouthToNorth,
}
