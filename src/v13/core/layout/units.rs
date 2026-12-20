//! Ports `packages/core/src/layout/units.ts` (Mermaid 13.0.0): the unit
//! profile's length constants. Only the px profile is ported: the cell
//! profile lays out in character cells for the ASCII backend, which oxmaid
//! does not render.

/// The layout engine's length constants (`LayoutMetrics`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LayoutMetrics {
    /// Room between two edge ends on one side of a node.
    pub port_pitch: f64,
    /// The least room between two edge ends that keeps their arrowheads apart.
    pub min_pitch: f64,
    /// Room between edge ends spread along one side of a compound (group) node.
    pub port_sep: f64,
    /// Room kept clear between a rank and the nearest track.
    pub track_margin: f64,
    /// Room between two tracks when a gap has to grow to hold them.
    pub track_pitch: f64,
    /// The most room between two tracks when the gap has room to spare.
    pub track_spread: f64,
    /// How far the levels of a gap keep from its ranks.
    pub level_margin: f64,
    /// Room between two levels.
    pub level_pitch: f64,
    /// Room a plain curve is taken to keep straight at each end of its gap.
    pub level_lead: f64,
    /// Closest two curves may pass when one runs far across.
    pub level_clear: f64,
    /// Closest two curves may pass otherwise.
    pub level_touch: f64,
    /// Furthest a node moves to bring one more of its edges into line.
    pub snap: f64,
    /// Furthest a bend with no node in line moves to bring an edge into line.
    pub bend_snap: f64,
    /// Room a leaning edge end keeps from the ends of its side's span.
    pub lean_clear: f64,
    /// Crossings within this distance of a shared node are not counted.
    pub fan: f64,
    /// How far a self-loop reaches out from its node.
    pub r#loop: f64,
    /// Room between a self-loop and its label.
    pub loop_gap: f64,
    /// Room between a compound node's side and the label of its self-loop.
    pub loop_label: f64,
    /// The part of a side that edge ends keep clear of at each corner.
    pub corner: f64,
    /// A drawing that runs across turns to run down only under this budget.
    pub turn_breakpoint: f64,
    /// Room between a node's side and an edge-end label, along the edge (D102).
    pub end_label_along: f64,
    /// Room between an edge's line and an edge-end label beside it (D102).
    pub end_label_across: f64,
}

/// The px profile's engine constants (`pxProfile.engine`).
pub(crate) const PX_ENGINE: LayoutMetrics = LayoutMetrics {
    port_pitch: 16.0,
    min_pitch: 8.0,
    port_sep: 20.0,
    track_margin: 18.0,
    track_pitch: 10.0,
    track_spread: 14.0,
    level_margin: 28.0,
    level_pitch: 12.0,
    level_lead: 12.0,
    level_clear: 8.0,
    level_touch: 4.0,
    snap: 12.0,
    bend_snap: 24.0,
    lean_clear: 40.0,
    fan: 24.0,
    r#loop: 26.0,
    loop_gap: 6.0,
    loop_label: 28.0,
    corner: 12.0,
    turn_breakpoint: 640.0,
    end_label_along: 4.0,
    end_label_across: 6.0,
};

impl Default for LayoutMetrics {
    fn default() -> Self {
        PX_ENGINE
    }
}

/// The lengths a diagram's graph builder reads (`BuilderMetrics` of the px
/// profile, `pxProfile.builder`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BuilderMetrics {
    /// Room between a node's label and its border (x, y).
    pub node_pad: (f64, f64),
    pub group_pad: f64,
    pub title_pad: f64,
    /// Room added around an edge label for its patch (x, y).
    pub label_patch: (f64, f64),
    pub head_room: f64,
    pub wrap_width: f64,
    pub edge_wrap: f64,
    /// Default spacing (node, rank, edge).
    pub spacing: (f64, f64, f64),
    pub diagram_padding: f64,
}

/// `pxProfile.builder`.
pub(crate) const PX_BUILDER: BuilderMetrics = BuilderMetrics {
    node_pad: (16.0, 12.0),
    group_pad: 20.0,
    title_pad: 16.0,
    label_patch: (16.0, 8.0),
    head_room: 7.0,
    wrap_width: 200.0,
    edge_wrap: 200.0,
    spacing: (50.0, 50.0, 20.0),
    diagram_padding: 8.0,
};
