//! Ports `packages/core/src/layout/units.ts` (Mermaid 13.0.0): the unit
//! profile's length constants. The px profile lays SVG output out, the cell
//! profiles text output, in character cells.

use crate::v13::core::svg::escape::{js_max, js_round};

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
    /// The least spacing a config value converts to ([`UnitProfile::from_px`]).
    pub min_spacing: (f64, f64, f64),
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
    min_spacing: (0.0, 0.0, 0.0),
    diagram_padding: 8.0,
};

/// The cell profiles' engine constants (`CELL_ENGINE`).
const CELL_ENGINE: LayoutMetrics = LayoutMetrics {
    port_pitch: 2.0,
    min_pitch: 1.0,
    port_sep: 2.0,
    track_margin: 2.0,
    track_pitch: 1.0,
    track_spread: 2.0,
    level_margin: 3.0,
    level_pitch: 1.0,
    level_lead: 1.0,
    level_clear: 1.0,
    level_touch: 0.5,
    snap: 2.0,
    bend_snap: 3.0,
    lean_clear: 5.0,
    fan: 3.0,
    r#loop: 3.0,
    loop_gap: 1.0,
    loop_label: 3.0,
    corner: 1.0,
    turn_breakpoint: 80.0,
    end_label_along: 0.0,
    end_label_across: 1.0,
};

/// `CELL_COMPACT`: a box is its label and a cell each side inside the border.
const CELL_COMPACT: BuilderMetrics = BuilderMetrics {
    node_pad: (1.0, 0.0),
    group_pad: 1.0,
    // The title sits on the group's top border.
    title_pad: 0.0,
    label_patch: (2.0, 0.0),
    head_room: 1.0,
    wrap_width: 25.0,
    edge_wrap: 25.0,
    spacing: (2.0, 4.0, 1.0),
    min_spacing: (2.0, 3.0, 1.0),
    diagram_padding: 0.0,
};

/// `CELL_ROOMY`.
const CELL_ROOMY: BuilderMetrics = BuilderMetrics {
    node_pad: (1.0, 1.0),
    spacing: (5.0, 5.0, 1.0),
    ..CELL_COMPACT
};

/// `UnitProfile`: the lengths of an output's layouts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UnitProfile {
    /// Character cells (text output), or px.
    pub cells: bool,
    /// px per unit along x and y.
    pub px_per_unit: (f64, f64),
    pub builder: BuilderMetrics,
    pub engine: LayoutMetrics,
    /// `LayoutGraph::grid`.
    pub grid: Option<f64>,
}

/// `pxProfile`.
pub(crate) static PX_PROFILE: UnitProfile = UnitProfile {
    cells: false,
    px_per_unit: (1.0, 1.0),
    builder: PX_BUILDER,
    engine: PX_ENGINE,
    grid: None,
};

static CELL_PROFILES: [UnitProfile; 2] = [cells(CELL_COMPACT), cells(CELL_ROOMY)];

const fn cells(builder: BuilderMetrics) -> UnitProfile {
    UnitProfile {
        cells: true,
        px_per_unit: (8.0, 16.0),
        builder,
        engine: CELL_ENGINE,
        grid: Some(1.0),
    }
}

/// `cellProfile`: the cell profile of a padding preset.
pub(crate) fn cell_profile(roomy: bool) -> &'static UnitProfile {
    &CELL_PROFILES[usize::from(roomy)]
}

impl UnitProfile {
    fn from_px(px: f64, scale: f64, min: f64) -> f64 {
        js_max(
            min,
            if scale == 1.0 {
                px
            } else {
                js_round(px / scale)
            },
        )
    }

    /// `fromPx(profile, px, 'x', min)`: a px config value in the profile's units, whole in
    /// cells, and at least `min`.
    pub(crate) fn x_from_px(&self, px: f64, min: f64) -> f64 {
        Self::from_px(px, self.px_per_unit.0, min)
    }

    /// `fromPx(profile, px, 'y', min)`.
    pub(crate) fn y_from_px(&self, px: f64, min: f64) -> f64 {
        Self::from_px(px, self.px_per_unit.1, min)
    }
}
