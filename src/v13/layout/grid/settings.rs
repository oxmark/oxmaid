//! Ports `packages/layout-grid/src/settings.ts` (Mermaid 13.0.0): the `grid` config section as
//! the engine reads it, with v12's defaults for what is missing or not of its kind.

use crate::v13::core::config::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VAlign {
    Top,
    Center,
    Bottom,
}

impl HAlign {
    /// `HORIZONTAL.includes(v)`.
    pub(crate) fn of(v: &str) -> Option<HAlign> {
        Some(match v {
            "left" => HAlign::Left,
            "center" => HAlign::Center,
            "right" => HAlign::Right,
            _ => return None,
        })
    }

    /// `FACTOR` of `frame.ts`.
    pub(crate) fn factor(self) -> f64 {
        match self {
            HAlign::Left => 0.0,
            HAlign::Center => 0.5,
            HAlign::Right => 1.0,
        }
    }
}

impl VAlign {
    /// `VERTICAL.includes(v)`.
    pub(crate) fn of(v: &str) -> Option<VAlign> {
        Some(match v {
            "top" => VAlign::Top,
            "center" => VAlign::Center,
            "bottom" => VAlign::Bottom,
            _ => return None,
        })
    }

    pub(crate) fn factor(self) -> f64 {
        match self {
            VAlign::Top => 0.0,
            VAlign::Center => 0.5,
            VAlign::Bottom => 1.0,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            VAlign::Top => "top",
            VAlign::Center => "center",
            VAlign::Bottom => "bottom",
        }
    }
}

/// `GridSettings`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GridSettings {
    /// Automatic placement's width in columns; 0 picks `ceil(sqrt(n))`.
    pub columns: f64,
    pub row_gap: f64,
    pub column_gap: f64,
    /// Between items stacked in one cell.
    pub cell_gap: f64,
    /// The least padding inside a group.
    pub container_padding: f64,
    /// Between a group's title and its content.
    pub title_gap: f64,
    pub horizontal_align: HAlign,
    pub vertical_align: VAlign,
}

/// `GRID_DEFAULTS`, v12's.
pub(crate) const GRID_DEFAULTS: GridSettings = GridSettings {
    columns: 0.0,
    row_gap: 50.0,
    column_gap: 50.0,
    cell_gap: 20.0,
    container_padding: 20.0,
    title_gap: 8.0,
    horizontal_align: HAlign::Center,
    vertical_align: VAlign::Center,
};

/// `length`: a finite number of at least 0.
fn length(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => Some(*n),
        _ => None,
    }
}

/// `gridSettings(section)`: `ctx.config.grid` with v12's defaults.
pub(crate) fn grid_settings(section: Option<&Value>) -> GridSettings {
    let s = match section {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    let get = |k: &str| s.and_then(|m| m.get(k));
    let d = GRID_DEFAULTS;
    let str_of = |k: &str| match get(k) {
        Some(Value::Str(v)) => Some(v.as_str()),
        _ => None,
    };
    GridSettings {
        columns: length(get("columns")).map_or(d.columns, f64::trunc),
        row_gap: length(get("rowGap")).unwrap_or(d.row_gap),
        column_gap: length(get("columnGap")).unwrap_or(d.column_gap),
        cell_gap: length(get("cellGap")).unwrap_or(d.cell_gap),
        container_padding: length(get("containerPadding")).unwrap_or(d.container_padding),
        title_gap: length(get("titleGap")).unwrap_or(d.title_gap),
        horizontal_align: str_of("horizontalAlign")
            .and_then(HAlign::of)
            .unwrap_or(d.horizontal_align),
        vertical_align: str_of("verticalAlign")
            .and_then(VAlign::of)
            .unwrap_or(d.vertical_align),
    }
}
