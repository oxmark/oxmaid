//! Ports `packages/core/src/layout/compass/metrics.ts` of Mermaid 13.0.0:
//! every length the `compass` engine uses.

const ICON_SIZE: f64 = 80.0;
const PADDING: f64 = 40.0;

/// v12's `architecture.iconSize`: an empty group's cell is this wide.
pub(crate) const ICON: f64 = ICON_SIZE;
/// Gap between cells: `max(40, round(0.75 × iconSize))`.
pub(crate) const GAP: f64 = if PADDING > 60.0 { PADDING } else { 60.0 };
/// An empty group's cell is this tall.
pub(crate) const EMPTY_HEIGHT: f64 = ICON_SIZE / 2.0;
/// How far a route runs straight out of a port before it may turn.
pub(crate) const STUB: f64 = 12.0;
/// Room an edge label adds to the gap it sits in.
pub(crate) const LABEL_GAP_X: f64 = 28.0;
pub(crate) const LABEL_GAP_Y: f64 = 24.0;
/// Room an edge label keeps either side.
pub(crate) const LABEL_PAD: f64 = 8.0;
/// Room between an edge label nudged off a node and the node.
pub(crate) const LABEL_CLEAR: f64 = 4.0;
pub(crate) const TITLE_GAP: f64 = 12.0;
pub(crate) const TITLE_TOP: f64 = 6.0;
pub(crate) const TITLE_LEFT: f64 = 10.0;
pub(crate) const TITLE_CLEAR: f64 = 6.0;
pub(crate) const TITLE_RIGHT: f64 = 4.0;
pub(crate) const TITLE_ROOM: f64 = 20.0;
pub(crate) const LOOP_PART: f64 = 8.0;
pub(crate) const ROUTE_MARGIN: f64 = 4.0;
pub(crate) const END_LABEL_GAP: f64 = 4.0;
