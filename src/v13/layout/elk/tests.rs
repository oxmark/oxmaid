//! Replays the `elkEngine` calls recorded from Mermaid 13.0.0
//! (`tools/conformance/v13-layout/record-plugins.sh`), bit for bit.

use super::options::ElkConfig;
use super::{elk_engine, ElkAlgorithm};
use crate::elk::json::Json;
use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::replay::{graph_of, model_text, replay};

/// A config value from its JSON spelling.
pub(crate) fn value_of(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Num(n) => Value::Num(*n),
        Json::Str(s) => Value::Str(s.clone()),
        Json::Arr(a) => Value::Arr(a.iter().map(value_of).collect()),
        Json::Obj(o) => Value::Obj(Map::from_vec(
            o.iter().map(|(k, v)| (k.clone(), value_of(v))).collect(),
        )),
    }
}

#[test]
fn elk_replays_bit_exact() {
    replay("elk", |j| {
        let graph = graph_of(j.get("graph").expect("graph"));
        let algorithm = j
            .opt("algorithm")
            .and_then(Json::as_str)
            .and_then(ElkAlgorithm::parse)
            .expect("algorithm");
        let elk = match j.opt("elk").map(value_of) {
            Some(Value::Obj(m)) => ElkConfig::from_section(&m),
            _ => ElkConfig::default(),
        };
        super::FELL_BACK.with(|f| f.set(false));
        let text = model_text(elk_engine(&graph, algorithm, &elk, &mut Vec::new()));
        if super::FELL_BACK.with(std::cell::Cell::get) {
            return format!("FALLBACK\n{text}");
        }
        text
    });
}
