//! Ports `packages/layout-grid/src/placements.ts` (Mermaid 13.0.0): the engine's reading of an
//! author's placements (D879). Diagrams copy inline values onto `LayoutNode.placement` and
//! `LayoutGroup.placement` unchecked; this checks them, adds the `grid.placements` map and
//! reports what it ignores.

use std::collections::HashMap;

use super::settings::{HAlign, VAlign};
use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::js_number;
use crate::v13::core::layout::types::{
    LayoutError, LayoutGraph, LayoutPlacement, LayoutWarning, Loose,
};

/// `GridPlacement`: a placement after `resolvePlacements`, checked, with the map's entry merged
/// in. `row` and `column` are safe integers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GridPlacement {
    pub row: Option<f64>,
    pub column: Option<f64>,
    pub horizontal_align: Option<HAlign>,
    pub vertical_align: Option<VAlign>,
}

impl GridPlacement {
    fn is_empty(&self) -> bool {
        self.row.is_none()
            && self.column.is_none()
            && self.horizontal_align.is_none()
            && self.vertical_align.is_none()
    }

    /// `{ ...self, ...over }`: `over`'s fields where it has them.
    fn under(self, over: GridPlacement) -> GridPlacement {
        GridPlacement {
            row: over.row.or(self.row),
            column: over.column.or(self.column),
            horizontal_align: over.horizontal_align.or(self.horizontal_align),
            vertical_align: over.vertical_align.or(self.vertical_align),
        }
    }
}

/// The resolved placement of each node and group, by index.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placements {
    pub nodes: Vec<Option<GridPlacement>>,
    pub groups: Vec<Option<GridPlacement>>,
}

/// A value as `checked` reads it: an inline value or a map entry's.
#[derive(Clone, Copy)]
enum Raw<'a> {
    Num(f64),
    Str(&'a str),
    Bool(bool),
    Null,
    Arr,
    Obj,
}

impl<'a> Raw<'a> {
    fn of_loose(v: &'a Loose) -> Raw<'a> {
        match v {
            Loose::Num(n) => Raw::Num(*n),
            Loose::Str(s) => Raw::Str(s),
            Loose::Bool(b) => Raw::Bool(*b),
            Loose::Null => Raw::Null,
        }
    }

    fn of_value(v: &'a Value) -> Raw<'a> {
        match v {
            Value::Num(n) => Raw::Num(*n),
            Value::Str(s) => Raw::Str(s),
            Value::Bool(b) => Raw::Bool(*b),
            Value::Null => Raw::Null,
            Value::Arr(_) => Raw::Arr,
            Value::Obj(_) => Raw::Obj,
        }
    }

    fn as_str(self) -> Option<&'a str> {
        match self {
            Raw::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// `Number.isSafeInteger`.
pub(crate) fn is_safe_integer(v: f64) -> bool {
    v.is_finite() && v.trunc() == v && v.abs() <= 9_007_199_254_740_991.0
}

/// `JSON.stringify` of a string.
pub(crate) fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `invalid`: `GRID_INVALID_COORDINATE`, v12's message. A `NaN` (a `null` the config check
/// turned into one) shows as `null`.
fn invalid(id: &str, field: &str, given: Raw<'_>) -> LayoutError {
    let given = match given {
        Raw::Num(n) if n.is_nan() => Raw::Null,
        g => g,
    };
    let (shown, kind) = match given {
        Raw::Str(s) => (json_string(s), "string"),
        Raw::Num(n) => (js_number(n), "number"),
        Raw::Bool(b) => (b.to_string(), "boolean"),
        Raw::Null => ("null".to_string(), "null"),
        Raw::Arr => ("[array]".to_string(), "object"),
        Raw::Obj => ("[object]".to_string(), "object"),
    };
    LayoutError::new(format!(
        "Invalid {field} for placement \"{id}\": expected a safe integer; received {shown} ({kind})."
    ))
}

/// `checked` of the fields `get` reads.
fn checked_with<'a>(
    id: &str,
    get: impl Fn(&str) -> Option<Raw<'a>>,
) -> Result<GridPlacement, LayoutError> {
    let mut p = GridPlacement::default();
    for (field, slot) in [("row", &mut p.row), ("column", &mut p.column)] {
        let Some(value) = get(field) else { continue };
        match value {
            Raw::Num(n) if is_safe_integer(n) => *slot = Some(n),
            v => return Err(invalid(id, field, v)),
        }
    }
    p.horizontal_align = get("horizontalAlign")
        .and_then(Raw::as_str)
        .and_then(HAlign::of);
    p.vertical_align = get("verticalAlign")
        .and_then(Raw::as_str)
        .and_then(VAlign::of);
    Ok(p)
}

/// `checked(id, own)` of an inline placement.
fn checked_inline(id: &str, own: Option<&LayoutPlacement>) -> Result<GridPlacement, LayoutError> {
    let Some(own) = own else {
        return Ok(GridPlacement::default());
    };
    checked_with(id, |field| {
        match field {
            "row" => own.row.as_ref(),
            "column" => own.column.as_ref(),
            "horizontalAlign" => own.horizontal_align.as_ref(),
            _ => own.vertical_align.as_ref(),
        }
        .map(Raw::of_loose)
    })
}

/// `checked(id, entry)` of a map entry: `Object(entry)`, so only an object has fields.
fn checked_entry(id: &str, entry: &Value) -> Result<GridPlacement, LayoutError> {
    match entry {
        Value::Obj(m) => checked_with(id, |field| m.get(field).map(Raw::of_value)),
        _ => Ok(GridPlacement::default()),
    }
}

/// `placementMap`: `grid.placements` as occurrence lists by key, every entry checked; keys that
/// start with `__` dropped.
fn placement_map(
    placements: Option<&Value>,
) -> Result<Vec<(&str, Vec<GridPlacement>)>, LayoutError> {
    let mut out = Vec::new();
    let Some(Value::Obj(map)) = placements else {
        return Ok(out);
    };
    for (key, value) in js_entries(map) {
        if key.starts_with("__") {
            continue;
        }
        let list = match value {
            Value::Arr(items) => items
                .iter()
                .enumerate()
                .map(|(i, e)| checked_entry(&format!("{key}[{i}]"), e))
                .collect::<Result<Vec<_>, _>>()?,
            v => vec![checked_entry(key, v)?],
        };
        out.push((key, list));
    }
    Ok(out)
}

/// Whether `key` is an array index (`Object.entries` lists those first, ascending).
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    (n < u64::from(u32::MAX) && key.bytes().all(|b| b.is_ascii_digit())).then_some(n as u32)
}

/// `Object.entries(map)`: integer keys ascending, then the others in insertion order.
fn js_entries(map: &Map) -> Vec<(&str, &Value)> {
    let mut ints: Vec<(u32, &str, &Value)> = Vec::new();
    let mut rest: Vec<(&str, &Value)> = Vec::new();
    for (k, v) in map.iter() {
        match array_index(k) {
            Some(n) => ints.push((n, k, v)),
            None => rest.push((k, v)),
        }
    }
    ints.sort_by_key(|e| e.0);
    ints.into_iter()
        .map(|(_, k, v)| (k, v))
        .chain(rest)
        .collect()
}

/// `resolvePlacements`: each node's and group's placement, its inline values over its
/// `grid.placements` entry, key by key, checked. `grid` is `ctx.config.grid`. Warns
/// `GRID_PLACEMENT_UNKNOWN_ID` and `GRID_PLACEMENT_EXTRA`.
pub(crate) fn resolve_placements(
    graph: &LayoutGraph,
    grid: Option<&Value>,
    warn: &mut Vec<LayoutWarning>,
) -> Result<Placements, LayoutError> {
    let section = match grid {
        Some(Value::Obj(m)) => m.get("placements"),
        _ => None,
    };
    let map = placement_map(section)?;
    let index: HashMap<&str, usize> = map.iter().enumerate().map(|(i, (k, _))| (*k, i)).collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let mut place =
        |id: &str, own: Option<&LayoutPlacement>| -> Result<Option<GridPlacement>, LayoutError> {
            let key: &str = own.and_then(|o| o.key.as_deref()).unwrap_or(id);
            // `seen` is keyed by the map's keys only: other keys need no count.
            let from_map = match index.get(key) {
                Some(&i) => {
                    let k = seen.entry(map[i].0).or_insert(0);
                    let entry = map[i].1.get(*k).copied();
                    *k += 1;
                    entry
                }
                None => None,
            };
            let p = from_map.unwrap_or_default().under(checked_inline(id, own)?);
            Ok((!p.is_empty()).then_some(p))
        };
    let mut out = Placements {
        nodes: Vec::with_capacity(graph.nodes.len()),
        groups: Vec::with_capacity(graph.groups.len()),
    };
    for n in &graph.nodes {
        out.nodes.push(place(&n.id, n.placement.as_ref())?);
    }
    for g in &graph.groups {
        out.groups.push(place(&g.id, g.placement.as_ref())?);
    }
    for (key, list) in &map {
        let n = seen.get(key).copied().unwrap_or(0);
        if n == 0 {
            warn.push(LayoutWarning {
                code: "GRID_PLACEMENT_UNKNOWN_ID",
                message: format!(
                    "grid.placements names \"{key}\", which is no node or group of this diagram; ignored."
                ),
            });
        } else if list.len() > n {
            warn.push(LayoutWarning {
                code: "GRID_PLACEMENT_EXTRA",
                message: format!(
                    "grid.placements has {} entries for \"{key}\", which occurs {n} time(s); the last {} are ignored.",
                    list.len(),
                    list.len() - n
                ),
            });
        }
    }
    Ok(out)
}
