//! Ports `packages/layout-grid/src/curve.ts` (Mermaid 13.0.0): `grid.curve` and
//! `grid.edgeCornerRadius`, with v12's defaults (`rounded`, 5), set on every edge of the model,
//! so they beat an edge's own curve and the diagram type's.

use super::placements::json_string;
use crate::v13::core::config::Value;
use crate::v13::core::layout::types::{EdgeCurve, LayoutModel, LayoutWarning};

/// The d3 curve names of v12's `curve` enum with no step: drawn as S-curves.
const CURVED: &[&str] = &[
    "basis",
    "bumpX",
    "bumpY",
    "cardinal",
    "catmullRom",
    "monotoneX",
    "monotoneY",
    "natural",
];

/// `JSON.stringify` of a config value.
fn json(v: &Value, out: &mut String) {
    match v {
        Value::Str(s) => out.push_str(&json_string(s)),
        Value::Num(n) if n.is_finite() => out.push_str(&crate::v13::core::layout::js_number(*n)),
        Value::Num(_) | Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Arr(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json(item, out);
            }
            out.push(']');
        }
        Value::Obj(m) => {
            out.push('{');
            for (i, (k, item)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&json_string(k));
                out.push(':');
                json(item, out);
            }
            out.push('}');
        }
    }
}

/// How the warning shows the value: a string as it is, anything else as JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        v => {
            let mut out = String::new();
            json(v, &mut out);
            out
        }
    }
}

/// `gridCurve`: the curve `grid.curve` names, `rounded` when unset; any other value draws
/// `rounded` and warns `CURVE_UNKNOWN`.
fn grid_curve(value: Option<&Value>, warn: &mut Vec<LayoutWarning>) -> EdgeCurve {
    let Some(value) = value else {
        return EdgeCurve::Rounded;
    };
    if let Value::Str(s) = value {
        if CURVED.contains(&s.as_str()) {
            return EdgeCurve::Curved;
        }
        match s.as_str() {
            "linear" => return EdgeCurve::Linear,
            "rounded" => return EdgeCurve::Rounded,
            "step" => return EdgeCurve::Step,
            "stepBefore" => return EdgeCurve::StepBefore,
            "stepAfter" => return EdgeCurve::StepAfter,
            _ => {}
        }
    }
    warn.push(LayoutWarning {
        code: "CURVE_UNKNOWN",
        message: format!(
            "Unknown curve \"{}\" in grid.curve: edges are drawn with the default curve (curve: rounded)",
            shown(value)
        ),
    });
    EdgeCurve::Rounded
}

/// `drawWith`: sets the curve and the corner radius the `grid` section asks for on every edge.
pub(crate) fn draw_with(
    model: &mut LayoutModel,
    section: Option<&Value>,
    warn: &mut Vec<LayoutWarning>,
) {
    let s = match section {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    };
    let curve = grid_curve(s.and_then(|m| m.get("curve")), warn);
    let radius = match s.and_then(|m| m.get("edgeCornerRadius")) {
        Some(Value::Num(n)) if n.is_finite() && *n >= 0.0 => *n,
        _ => 5.0,
    };
    for edge in model.edges.values_mut() {
        edge.curve = Some(curve);
        edge.radius = Some(radius);
    }
}
