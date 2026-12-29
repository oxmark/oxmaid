//! Folding: the data of an `id@{ view: collapsed }` statement, which state diagrams use to fold a
//! `mermaid` block and JSON diagrams to fold a subtree (`shared/src/parser/fold.ts`).

use crate::v13::core::config::Value;

/// `foldView`: `collapsed` (true) or `expanded` (false), or `None`.
pub(crate) fn fold_view(data: &str) -> Option<bool> {
    if !data.starts_with("@{") || !data.ends_with('}') {
        return None;
    }
    let text = &data[1..];
    let value = crate::v13::core::preprocess::yaml::parse_yaml(text, 0, text.len(), "").ok()?;
    let Value::Obj(map) = value else {
        return None;
    };
    if map.len() != 1 {
        return None;
    }
    match map.get("view") {
        Some(Value::Str(s)) if s == "collapsed" => Some(true),
        Some(Value::Str(s)) if s == "expanded" => Some(false),
        _ => None,
    }
}
