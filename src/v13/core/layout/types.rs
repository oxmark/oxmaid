//! Ports `packages/core/src/layout/types.ts` (Mermaid 13.0.0): the layout
//! contract for graph diagrams. Both sides are plain data: the diagram
//! measures every box before layout, the engine never measures, and the
//! renderer reads the same [`LayoutModel`].
//!
//! Optional TypeScript fields are `Option`s; a field the TS reads as
//! `x ?? default` keeps that default in the engine, not here.

use super::units::LayoutMetrics;

/// Flow direction: top to bottom, bottom to top, left to right, right to left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum Dir {
    #[default]
    TB,
    BT,
    LR,
    RL,
}

impl Dir {
    /// The direction as Mermaid writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            Dir::TB => "TB",
            Dir::BT => "BT",
            Dir::LR => "LR",
            Dir::RL => "RL",
        }
    }

    /// Parses `TB`, `BT`, `LR` or `RL`.
    pub fn parse(s: &str) -> Option<Dir> {
        Some(match s {
            "TB" => Dir::TB,
            "BT" => Dir::BT,
            "LR" => Dir::LR,
            "RL" => Dir::RL,
            _ => return None,
        })
    }

    /// Whether the flow runs across (`LR`, `RL`).
    pub fn runs_across(self) -> bool {
        matches!(self, Dir::LR | Dir::RL)
    }
}

/// A side of a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Left => "left",
        }
    }

    pub fn parse(s: &str) -> Option<Side> {
        Some(match s {
            "top" => Side::Top,
            "right" => Side::Right,
            "bottom" => Side::Bottom,
            "left" => Side::Left,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Point {
    pub x: f64,
    pub y: f64,
}

/// A point on an edge route. `h` says the route runs into the point
/// horizontally (`axis: 'h'`), otherwise vertically (`'v'`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RoutePoint {
    pub x: f64,
    pub y: f64,
    pub h: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Size {
    pub width: f64,
    pub height: f64,
}

/// `Box`: room on each side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sides4 {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// A value an author wrote and the grid engine checks (`unknown` in TS).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Loose {
    Num(f64),
    Str(String),
    Bool(bool),
    Null,
}

/// Where an author placed a node or group for the `grid` engine (D879).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutPlacement {
    pub row: Option<Loose>,
    pub column: Option<Loose>,
    pub horizontal_align: Option<Loose>,
    pub vertical_align: Option<Loose>,
    pub key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutNode {
    pub id: String,
    /// Measured size of the node's box.
    pub width: f64,
    pub height: f64,
    /// Id of the group this node sits in.
    pub parent: Option<String>,
    pub shape: Option<String>,
    /// How much of the side that edges meet may be shared out between edge
    /// ends. Defaults to the side's length less 2 × `corner`.
    pub span: Option<f64>,
    /// Where on the box, down from its top, `left`/`right` edge ends meet (D501).
    pub anchor_y: Option<f64>,
    /// Where the author pinned the node (D784): its centre.
    pub pin: Option<Point>,
    pub placement: Option<LayoutPlacement>,
    /// Where the item comes in its document among its siblings (D879).
    pub order: Option<f64>,
}

/// Room a marker drawn at an edge end takes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct EndMarker {
    pub length: f64,
    pub width: f64,
}

/// The ends that carry an arrowhead (`LayoutEdge.heads`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Heads {
    pub source: bool,
    pub target: bool,
}

/// The side a port uses: a side, or `'facing'`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PortSide {
    Side(Side),
    Facing,
}

/// Where an edge end meets its node, at a point on a side (D794).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EdgePort {
    /// From the box's top (on `left`/`right`) or its left (on `top`/`bottom`).
    pub offset: f64,
    pub side: PortSide,
}

/// A pair of optional per-end values (`{ source?: T; target?: T }`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ends<T> {
    pub source: Option<T>,
    pub target: Option<T>,
}

impl<T> Default for Ends<T> {
    fn default() -> Self {
        Ends {
            source: None,
            target: None,
        }
    }
}

impl<T> Ends<T> {
    pub fn is_empty(&self) -> bool {
        self.source.is_none() && self.target.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutEdge {
    pub id: String,
    /// Node or group id.
    pub source: String,
    /// Node or group id.
    pub target: String,
    /// Least number of ranks the edge spans.
    pub min_len: f64,
    pub label: Option<Size>,
    pub start_label: Option<Size>,
    pub end_label: Option<Size>,
    pub start_marker: Option<EndMarker>,
    pub end_marker: Option<EndMarker>,
    /// Without it, only the target has a head.
    pub heads: Option<Heads>,
    /// Sides each end uses (`compass`, `honour_sides`).
    pub sides: Option<Ends<Side>>,
    /// Ports (D794): `layered` reads them.
    pub ports: Option<Ends<EdgePort>>,
    /// Ends that meet the border of the node's group (`compass`).
    pub border: Option<Ends<bool>>,
}

/// Where a group's title sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitlePosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl TitlePosition {
    pub fn as_str(self) -> &'static str {
        match self {
            TitlePosition::TopLeft => "top-left",
            TitlePosition::TopCenter => "top-center",
            TitlePosition::TopRight => "top-right",
            TitlePosition::BottomLeft => "bottom-left",
            TitlePosition::BottomCenter => "bottom-center",
            TitlePosition::BottomRight => "bottom-right",
        }
    }

    pub fn parse(s: &str) -> Option<TitlePosition> {
        Some(match s {
            "top-left" => TitlePosition::TopLeft,
            "top-center" => TitlePosition::TopCenter,
            "top-right" => TitlePosition::TopRight,
            "bottom-left" => TitlePosition::BottomLeft,
            "bottom-center" => TitlePosition::BottomCenter,
            "bottom-right" => TitlePosition::BottomRight,
            _ => return None,
        })
    }

    /// `startsWith('b')`: the title sits in the bottom padding.
    pub fn low(self) -> bool {
        matches!(
            self,
            TitlePosition::BottomLeft | TitlePosition::BottomCenter | TitlePosition::BottomRight
        )
    }

    /// -1 at the left, 1 at the right, 0 centred.
    pub fn align(self) -> i32 {
        match self {
            TitlePosition::TopLeft | TitlePosition::BottomLeft => -1,
            TitlePosition::TopRight | TitlePosition::BottomRight => 1,
            _ => 0,
        }
    }
}

/// The last place an `auto` title may try (`LayoutGroup.titleLadder`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitleLadder {
    TopRight,
    BottomCenter,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutGroup {
    pub id: String,
    /// Id of the enclosing group.
    pub parent: Option<String>,
    pub direction: Option<Dir>,
    /// Room between the group's border and its content; the title sits in
    /// `padding.top` (or `padding.bottom` once `with_title_room` has swapped
    /// them for a bottom title).
    pub padding: Sides4,
    pub title: Option<Size>,
    /// Room above a title at the top (D936); `layout_titles` folds it in.
    pub title_room: Option<f64>,
    pub title_position: Option<TitlePosition>,
    /// Set instead of `title_position` for `auto` (D899); only
    /// `layout_titles` reads it.
    pub title_ladder: Option<TitleLadder>,
    pub algorithm: Option<String>,
    pub placement: Option<LayoutPlacement>,
    pub order: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LayoutSpacing {
    /// Between nodes in one rank.
    pub node: f64,
    /// Between ranks.
    pub rank: f64,
    /// Between edges that run side by side.
    pub edge: f64,
}

/// How edges are routed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EdgeRouting {
    #[default]
    Curved,
    Stepped,
    Straight,
}

impl EdgeRouting {
    pub fn parse(s: &str) -> Option<EdgeRouting> {
        Some(match s {
            "curved" => EdgeRouting::Curved,
            "stepped" => EdgeRouting::Stepped,
            "straight" => EdgeRouting::Straight,
            _ => return None,
        })
    }
}

/// `align` hints (architecture's `align row|column`), read by `compass`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Align {
    /// `true` for `row`, `false` for `column`.
    pub row: bool,
    pub members: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutGraph {
    pub direction: Dir,
    pub nodes: Vec<LayoutNode>,
    pub edges: Vec<LayoutEdge>,
    pub groups: Vec<LayoutGroup>,
    pub spacing: LayoutSpacing,
    /// Margin around the whole drawing. Defaults to 0.
    pub diagram_padding: Option<f64>,
    /// Defaults to curved.
    pub routing: Option<EdgeRouting>,
    /// Room the arrowhead takes at an edge's head.
    pub head_room: Option<f64>,
    /// Opt-in width budget (R-LAYOUT-5).
    pub available_width: Option<f64>,
    pub turned_spacing: Option<LayoutSpacing>,
    /// Defaults to the px profile's.
    pub metrics: Option<LayoutMetrics>,
    /// Grid quantum (character cells). Not supported: the port rejects it.
    pub grid: Option<f64>,
    pub align: Vec<Align>,
    pub two_sided: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LayoutModelNode {
    /// Centre of the node's box.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How an edge's line is drawn through its route points (`EdgeCurve`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EdgeCurve {
    Curved,
    Linear,
    Step,
    StepBefore,
    StepAfter,
    Rounded,
}

impl EdgeCurve {
    /// The TypeScript spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            EdgeCurve::Curved => "curved",
            EdgeCurve::Linear => "linear",
            EdgeCurve::Step => "step",
            EdgeCurve::StepBefore => "stepBefore",
            EdgeCurve::StepAfter => "stepAfter",
            EdgeCurve::Rounded => "rounded",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LayoutModelEdge {
    pub points: Vec<RoutePoint>,
    pub label: Option<Point>,
    pub start_label: Option<Point>,
    pub end_label: Option<Point>,
    pub ports: (Side, Side),
    pub curve: Option<EdgeCurve>,
    pub radius: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct LayoutModelGroup {
    /// Centre of the group's box.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Centre of the title.
    pub title: Point,
}

/// A JS `Map` from id to value: insertion order, with a lookup by id.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IdMap<T> {
    entries: Vec<(String, T)>,
    index: std::collections::HashMap<String, usize>,
}

impl<T> Default for IdMap<T> {
    fn default() -> Self {
        IdMap {
            entries: Vec::new(),
            index: std::collections::HashMap::new(),
        }
    }
}

impl<T> IdMap<T> {
    pub fn with_capacity(n: usize) -> Self {
        IdMap {
            entries: Vec::with_capacity(n),
            index: std::collections::HashMap::with_capacity(n),
        }
    }

    /// `map.set(id, value)`: replaces in place, or appends.
    pub fn set(&mut self, id: &str, value: T) {
        if let Some(&i) = self.index.get(id) {
            self.entries[i].1 = value;
        } else {
            self.index.insert(id.to_string(), self.entries.len());
            self.entries.push((id.to_string(), value));
        }
    }

    pub fn get(&self, id: &str) -> Option<&T> {
        self.index.get(id).map(|&i| &self.entries[i].1)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut T> {
        self.index.get(id).map(|&i| &mut self.entries[i].1)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// In insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|(_, v)| v)
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.entries.iter_mut().map(|(_, v)| v)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LayoutModel {
    pub width: f64,
    pub height: f64,
    pub nodes: IdMap<LayoutModelNode>,
    pub edges: IdMap<LayoutModelEdge>,
    pub groups: IdMap<LayoutModelGroup>,
    /// May differ from the input when `available_width` turned the drawing.
    pub direction: Dir,
}

/// A warning an engine reports (`ctx.warn`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutWarning {
    pub code: &'static str,
    pub message: String,
}

/// An input the engine rejects (the TS throws an `Error` or `RangeError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LayoutError {
    pub message: String,
}

impl LayoutError {
    pub fn new(message: impl Into<String>) -> Self {
        LayoutError {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
