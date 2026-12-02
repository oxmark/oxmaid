//! `org.eclipse.elk.alg.common.nodespacing.cellsystem`: a simple cell layout
//! system used to compute node sizes and label positions.
//!
//! Java's cell class hierarchy (`Cell`, `AtomicCell`, `LabelCell`,
//! `ContainerCell`, `GridContainerCell`, `StripContainerCell`) becomes one
//! [`Cell`](cell::Cell) type with a kind, kept in a [`CellSystem`](cell::CellSystem)
//! arena and addressed by [`CellId`](cell::CellId).

pub(crate) mod atomic_cell;
pub(crate) mod cell;
pub(crate) mod container_cell;
pub(crate) mod grid_container_cell;
pub(crate) mod label_cell;
pub(crate) mod strip_container_cell;

/// `ContainerArea`: the three areas of a container, in ordinal order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContainerArea {
    Begin,
    Center,
    End,
}

impl ContainerArea {
    /// `ContainerArea.values()`.
    pub const VALUES: [ContainerArea; 3] = [
        ContainerArea::Begin,
        ContainerArea::Center,
        ContainerArea::End,
    ];
}

/// `HorizontalLabelAlignment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HorizontalLabelAlignment {
    Left,
    Center,
    Right,
}

/// `VerticalLabelAlignment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VerticalLabelAlignment {
    Top,
    Center,
    Bottom,
}
