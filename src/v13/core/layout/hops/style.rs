//! Ports `packages/core/src/layout/hops/style.ts` (Mermaid 13.0.0, D537): which line hops a
//! render draws. The author's config layers are read from what `Site::resolve` recorded
//! (`AUTHORED_LINE_HOPS`).

use super::HopStyle;
use crate::v13::core::config::{Map, Value};

/// The config key under which `Site::resolve` records which `lineHops` keys the author set to
/// a value of `VALUES` (`false`, `true`, `arc`, `gap`): a list of section names, `""` for the
/// shared key. It is not a config key: no author text can set it (its name starts with a NUL).
pub(crate) const AUTHORED_LINE_HOPS: &str = "\u{0}authoredLineHops";

/// `VALUES.has(v)`.
pub(crate) fn is_hop_value(v: &Value) -> bool {
    match v {
        Value::Bool(_) => true,
        Value::Str(s) => s == "arc" || s == "gap",
        _ => false,
    }
}

/// The record `Site::resolve` keeps: `""` when the author's text sets the shared `lineHops`,
/// and each section whose own `lineHops` it sets, to one of `VALUES`.
pub(crate) fn authored_line_hops(text: &Map) -> Option<Value> {
    let mut set: Vec<Value> = Vec::new();
    for (k, v) in text.iter() {
        if k == "lineHops" {
            if is_hop_value(v) {
                set.push(Value::Str(String::new()));
            }
        } else if let Value::Obj(m) = v {
            if m.get("lineHops").is_some_and(is_hop_value) {
                set.push(Value::Str(k.to_string()));
            }
        }
    }
    (!set.is_empty()).then_some(Value::Arr(set))
}

fn authored(config: &Map, key: &str) -> bool {
    matches!(config.get(AUTHORED_LINE_HOPS), Some(Value::Arr(a))
        if a.iter().any(|v| matches!(v, Value::Str(s) if s == key)))
}

/// JavaScript truthiness of a config value that may be missing.
fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(Value::truthy)
}

/// `hopStyle`: a render's line-hop style, or `None`. `section` is the config section of the
/// engine that lays the render out, whose `lineHops` overrides the shared key.
pub(crate) fn hop_style(config: &Map, section: Option<&str>) -> Option<HopStyle> {
    let own = section.and_then(|s| match config.get(s) {
        Some(Value::Obj(m)) => m.get("lineHops"),
        _ => None,
    });
    let base = config.get("lineHops");
    // Neither value draws hops, so no author layer can pick one that does.
    if !truthy(own) && !truthy(base) {
        return None;
    }
    let shared = authored(config, "");
    if shared && matches!(base, Some(Value::Bool(false))) {
        return None;
    }
    let mut v = own.or(base);
    if section.is_some_and(|s| authored(config, s)) {
        v = own;
    } else if shared {
        v = base;
    }
    if !truthy(v) {
        return None;
    }
    Some(match v {
        Some(Value::Str(s)) if s == "gap" => HopStyle::Gap,
        _ => HopStyle::Arc,
    })
}

/// `lineHops`: the hop style of a render of the plugin `diagram`. A graph diagram's layout,
/// through the plugin's aliases, names the engine section (`elk` for `elk.stress`).
pub(crate) fn line_hops(config: &Map, diagram: &str) -> Option<HopStyle> {
    const GRAPH: &[&str] = &[
        "agentflow",
        "architecture",
        "mindmap",
        "state",
        "requirement",
        "usecase",
        "flowchart",
        "er",
        "class",
        "json",
    ];
    let section = GRAPH.contains(&diagram).then(|| {
        let name = match config.get("layout") {
            Some(Value::Str(s)) => s.as_str(),
            Some(Value::Num(_)) | Some(Value::Bool(_)) | Some(Value::Null) | None => "",
            _ => "",
        };
        let name = if diagram == "mindmap" && name == "cose-bilkent" {
            "tree"
        } else {
            name
        };
        name.split('.').next().unwrap_or(name)
    });
    hop_style(config, section)
}
