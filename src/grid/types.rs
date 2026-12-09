//! `grid/types.ts`: the grid layout's plain data.

use std::collections::HashMap;
use std::fmt;

/// `ROOT_CONTAINER_ID`: the root participates in the same container
/// algorithms as groups but has no backing node.
pub(crate) const ROOT_CONTAINER_ID: &str = "__grid_root__";
/// `GRID_LABEL_PREFIX`: label helpers belong to edges.
pub(crate) const GRID_LABEL_PREFIX: &str = "edge-label-";

/// `GridHorizontalAlign`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum HAlign {
    Left,
    #[default]
    Center,
    Right,
}

impl HAlign {
    pub(crate) fn parse(s: &str) -> Option<HAlign> {
        Some(match s {
            "left" => HAlign::Left,
            "center" => HAlign::Center,
            "right" => HAlign::Right,
            _ => return None,
        })
    }
}

/// `GridVerticalAlign`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum VAlign {
    Top,
    #[default]
    Center,
    Bottom,
}

impl VAlign {
    pub(crate) fn parse(s: &str) -> Option<VAlign> {
        Some(match s {
            "top" => VAlign::Top,
            "center" => VAlign::Center,
            "bottom" => VAlign::Bottom,
            _ => return None,
        })
    }
}

/// A grid coordinate as authored: a safe integer, or something that is
/// not one (rejected with `GRID_INVALID_COORDINATE` when it is used).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Coord {
    Int(i64),
    /// The value is not a safe integer: what Mermaid's message reports
    /// (`received ... (type)`).
    Invalid {
        received: String,
        ty: &'static str,
    },
}

impl Coord {
    /// Reads an authored value (`isValidGridCoordinate`).
    pub(crate) fn from_value(v: &crate::config::Value) -> Coord {
        use crate::config::Value;
        match v {
            Value::Num(n) if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0 => {
                Coord::Int(*n as i64)
            }
            Value::Num(n) => Coord::Invalid {
                received: crate::dom::js_num(*n),
                ty: "number",
            },
            Value::Str(s) => Coord::Invalid {
                received: json_string(s),
                ty: "string",
            },
            Value::Bool(b) => Coord::Invalid {
                received: b.to_string(),
                ty: "boolean",
            },
            Value::Null => Coord::Invalid {
                received: "null".into(),
                ty: "null",
            },
            Value::List(_) => Coord::Invalid {
                received: "[array]".into(),
                ty: "object",
            },
            Value::Map(_) => Coord::Invalid {
                received: "[object]".into(),
                ty: "object",
            },
        }
    }
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `GridPlacement` fields, as own properties: inline node metadata, or one
/// occurrence of a placement map entry (`ownPlacementFrom`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridItemMeta {
    pub row: Option<Coord>,
    pub column: Option<Coord>,
    pub horizontal_align: Option<HAlign>,
    pub vertical_align: Option<VAlign>,
}

impl GridItemMeta {
    /// `ownPlacementFrom(value)`: the placement fields of a metadata object.
    pub(crate) fn from_value(v: &crate::config::Value) -> GridItemMeta {
        let mut meta = GridItemMeta::default();
        if let crate::config::Value::Map(m) = v {
            meta.row = m.get("row").map(Coord::from_value);
            meta.column = m.get("column").map(Coord::from_value);
            meta.horizontal_align = m
                .get("horizontalAlign")
                .and_then(|v| v.as_str())
                .and_then(HAlign::parse);
            meta.vertical_align = m
                .get("verticalAlign")
                .and_then(|v| v.as_str())
                .and_then(VAlign::parse);
        }
        meta
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == GridItemMeta::default()
    }
}

/// An axis-aligned rectangle given by its edges (`groupTitleRect`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Ltrb {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}

/// `GridCurve`.
pub(crate) const GRID_CURVES: [&str; 13] = [
    "basis",
    "bumpX",
    "bumpY",
    "cardinal",
    "catmullRom",
    "linear",
    "monotoneX",
    "monotoneY",
    "natural",
    "step",
    "stepAfter",
    "stepBefore",
    "rounded",
];

/// `GridLayoutConfigNormalized`.
#[derive(Clone, Debug)]
pub(crate) struct GridConfig {
    pub placements: HashMap<String, Vec<GridItemMeta>>,
    pub columns: f64,
    pub row_gap: f64,
    pub column_gap: f64,
    pub cell_gap: f64,
    pub container_padding: f64,
    pub title_gap: f64,
    pub horizontal_align: HAlign,
    pub vertical_align: VAlign,
    pub curve: &'static str,
    pub edge_corner_radius: f64,
}

/// `GRID_DEFAULTS.containerPadding`.
pub(crate) const DEFAULT_CONTAINER_PADDING: f64 = 20.0;
/// `DEFAULT_EDGE_CORNER_RADIUS`.
pub(crate) const DEFAULT_EDGE_CORNER_RADIUS: f64 = 5.0;

/// A container: a group's node index, or the root (`nodes.len()`).
pub(crate) type Cid = usize;

/// `GridItemLayoutMeta`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridItemLayoutMeta {
    pub container: Cid,
    pub row: i64,
    pub column: i64,
    pub cell_left: f64,
    pub cell_top: f64,
    pub cell_width: f64,
    pub cell_height: f64,
    pub left_corridor_x: f64,
    pub right_corridor_x: f64,
    pub top_corridor_y: f64,
    pub bottom_corridor_y: f64,
}

/// `GridContainerLayoutMeta`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridContainerLayoutMeta {
    pub id: Cid,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub content_left: f64,
    pub content_top: f64,
    pub content_right: f64,
    pub content_bottom: f64,
    pub vertical_corridors: Vec<f64>,
    pub horizontal_corridors: Vec<f64>,
}

/// `GridForest`, by node index.
#[derive(Clone, Debug, Default)]
pub(crate) struct GridForest {
    pub node_by_id: HashMap<String, usize>,
    /// `groupById`, in insertion order.
    pub groups: Vec<usize>,
    /// `childrenByParent`, by container (the root is `nodes.len()`).
    pub children: Vec<Vec<usize>>,
    /// Children-first ordering of the groups.
    pub post_order_groups: Vec<usize>,
    /// `helperNodeIds`, by node.
    pub helper: Vec<bool>,
}

impl GridForest {
    /// The root container.
    pub(crate) fn root(&self) -> Cid {
        self.helper.len()
    }
}

/// `GridErrorCode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GridErrorCode {
    InvalidCoordinate,
    CellAlignmentConflict,
    InvalidContainment,
    MissingMeasurement,
    MissingEndpoint,
    RouteNotFound,
}

impl GridErrorCode {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            GridErrorCode::InvalidCoordinate => "GRID_INVALID_COORDINATE",
            GridErrorCode::CellAlignmentConflict => "GRID_CELL_ALIGNMENT_CONFLICT",
            GridErrorCode::InvalidContainment => "GRID_INVALID_CONTAINMENT",
            GridErrorCode::MissingMeasurement => "GRID_MISSING_MEASUREMENT",
            GridErrorCode::MissingEndpoint => "GRID_MISSING_ENDPOINT",
            GridErrorCode::RouteNotFound => "GRID_ROUTE_NOT_FOUND",
        }
    }
}

/// A grid layout failure (`gridError`): Mermaid throws it out of the
/// render.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GridError {
    /// `error.message`: `CODE: text`.
    pub message: String,
}

impl GridError {
    pub(crate) fn new(code: GridErrorCode, message: impl fmt::Display) -> GridError {
        GridError {
            message: format!("{}: {message}", code.as_str()),
        }
    }
}

impl fmt::Display for GridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// `isFinitePositiveNumber`.
pub(crate) fn is_finite_positive(v: Option<f64>) -> bool {
    v.is_some_and(|v| v.is_finite() && v > 0.0)
}
