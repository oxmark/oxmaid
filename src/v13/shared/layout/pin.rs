//! Author pins and grid placements on layout nodes: `packages/shared/src/layout/pin.ts`,
//! `placement.ts` and `placement-key.ts` (D784, D791, D879). Pin warnings
//! (`PIN_INVALID`, `PIN_UNKNOWN_NODE`) are not reported: `ctx.warn` is not ported.

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::types::{LayoutGraph, LayoutNode, LayoutPlacement, Loose, Point};

/// `PinValues`: a pin as written, in diagram px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PinValues {
    pub x: f64,
    pub y: f64,
}

/// `PIN_IS_CORNER`: `x` and `y` name the node's top-left corner.
pub(crate) const PIN_IS_CORNER: bool = true;

/// `pinFor`: the pinned centre of a node `width` × `height` pinned at `values`.
pub(crate) fn pin_for(values: PinValues, width: f64, height: f64, corner: bool) -> Point {
    if corner {
        Point {
            x: values.x + width / 2.0,
            y: values.y + height / 2.0,
        }
    } else {
        Point {
            x: values.x,
            y: values.y,
        }
    }
}

/// `copyPlacement`: the grid placement keys of `data` (a node's `@{ … }`) onto `placement`, as
/// written. A list or an object is kept as null, which the grid engine refuses as it refuses
/// the value.
pub(crate) fn copy_placement(placement: &mut Option<LayoutPlacement>, data: Option<&Map>) {
    let Some(data) = data else { return };
    let loose = |v: &Value| match v {
        Value::Num(n) => Loose::Num(*n),
        Value::Str(s) => Loose::Str(s.clone()),
        Value::Bool(b) => Loose::Bool(*b),
        _ => Loose::Null,
    };
    for key in ["row", "column", "horizontalAlign", "verticalAlign"] {
        let Some(v) = data.get(key) else { continue };
        let p = placement.get_or_insert_with(LayoutPlacement::default);
        let slot = match key {
            "row" => &mut p.row,
            "column" => &mut p.column,
            "horizontalAlign" => &mut p.horizontal_align,
            _ => &mut p.vertical_align,
        };
        *slot = Some(loose(v));
    }
}

/// `layoutNode`: a node of the graph with its `parent`, edge `span`, author `pin` and grid
/// placement `metadata`.
#[allow(clippy::too_many_arguments)] // The TypeScript's parameters, in its order.
pub(crate) fn layout_node(
    id: &str,
    w: f64,
    h: f64,
    shape: &str,
    parent: Option<&str>,
    span: Option<f64>,
    pin: Option<PinValues>,
    metadata: Option<&Map>,
) -> LayoutNode {
    let mut node = LayoutNode {
        id: id.to_string(),
        width: w,
        height: h,
        shape: Some(shape.to_string()),
        parent: parent.map(str::to_string),
        span,
        ..Default::default()
    };
    node.pin = pin.map(|p| pin_for(p, w, h, PIN_IS_CORNER));
    copy_placement(&mut node.placement, metadata);
    node
}

/// `integer`: D2's range for `top` and `left`.
fn integer(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Num(n)) if n.fract() == 0.0 && n.abs() <= 1e9 => Some(*n),
        _ => None,
    }
}

/// `readPin`: `Ok(None)` when neither `x` nor `y` is written, `Ok(Some(pin))` for two integers,
/// `Err(problem)` otherwise.
pub(crate) fn read_pin(data: Option<&Value>) -> Result<Option<PinValues>, &'static str> {
    let get = |k: &str| match data {
        Some(Value::Obj(m)) => m.get(k),
        _ => None,
    };
    let (x, y) = (get("x"), get("y"));
    if x.is_none() && y.is_none() {
        return Ok(None);
    }
    match (integer(x), integer(y)) {
        (Some(x), Some(y)) => Ok(Some(PinValues { x, y })),
        _ => Err("x and y must both be integers from -1e9 to 1e9"),
    }
}

/// `withConfigPins`: the pins of `config.tala.pins` set on the nodes that have none. `ids_of`
/// gives the layout ids an author's id may be.
pub(crate) fn with_config_pins(
    graph: &mut LayoutGraph,
    config: &Map,
    ids_of: impl Fn(&str) -> Vec<String>,
) {
    let pins = match config.get("tala") {
        Some(Value::Obj(t)) => t.get("pins"),
        _ => None,
    };
    let Some(pins) = pins else { return };
    if graph.grid.is_some() {
        return;
    }
    let Value::Obj(pins) = pins else { return };
    let mut set: Vec<(usize, Point)> = Vec::new();
    for (id, entry) in pins.iter() {
        let node = ids_of(id)
            .iter()
            .find_map(|i| graph.nodes.iter().position(|n| n.id == *i));
        let Some(n) = node else { continue };
        let Ok(Some(values)) = read_pin(Some(entry)) else {
            continue;
        };
        let node = &graph.nodes[n];
        if node.pin.is_none() && !set.iter().any(|(k, _)| *k == n) {
            set.push((n, pin_for(values, node.width, node.height, PIN_IS_CORNER)));
        }
    }
    for (n, p) in set {
        graph.nodes[n].pin = Some(p);
    }
}

/// `withPlacementKeys`: `placement.key` set on every node and group whose authored id `key_of`
/// gives and differs from its layout id, when `config.layout` is `grid`.
pub(crate) fn with_placement_keys(
    graph: &mut LayoutGraph,
    config: &Map,
    key_of: impl Fn(&str) -> Option<String>,
) {
    if config.get("layout").and_then(Value::as_str) != Some("grid") {
        return;
    }
    let key = |id: &str, placement: &mut Option<LayoutPlacement>| {
        if let Some(k) = key_of(id).filter(|k| k != id) {
            placement.get_or_insert_with(LayoutPlacement::default).key = Some(k);
        }
    };
    for n in &mut graph.nodes {
        key(&n.id, &mut n.placement);
    }
    for g in &mut graph.groups {
        key(&g.id, &mut g.placement);
    }
}
