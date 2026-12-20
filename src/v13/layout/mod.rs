//! Ports of the layout plugins of Mermaid 13.0.0 (`packages/layout-<name>`): engines that a
//! diagram selects with `layout: <name>` beside core's own (`core/layout`), and the part of
//! `ctx.layout` (`mermaid-base/src/draw-context.ts`, `layoutCall`) that picks them.
//!
//! - [`elk`]: `@mermaid-js/layout-elk`, the `elk` and `elk.<algorithm>` layouts over the
//!   crate's elkjs port (`crate::elk`).
//! - [`tidy_tree`]: `@mermaid-js/layout-tidy-tree`, the `tidy-tree` layout.

pub(crate) mod elk;
pub(crate) mod tidy_tree;

use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::title_ladder::{layout_titles, Engine};
use crate::v13::core::layout::types::{LayoutGraph, LayoutModel, LayoutWarning};

/// `layoutName(config, plugin)`: `config.layout` (`layered` when unset) through the plugin's
/// aliases (`plugin.layoutEngine.aliases`).
pub(crate) fn layout_name<'a>(config: &'a Map, aliases: &[(&str, &'a str)]) -> &'a str {
    let name = match config.get("layout") {
        Some(Value::Str(s)) => s.as_str(),
        _ => "layered",
    };
    aliases
        .iter()
        .find(|(from, _)| *from == name)
        .map_or(name, |(_, to)| to)
}

/// `ctx.layout(graph)` when `config.layout` names a layout plugin this crate ports (the nine
/// ELK names, `tidy-tree`): the plugin's engine through `layoutTitles`. `None` for any other
/// name (an unknown `elk.<x>` among them: `LAYOUT_UNKNOWN`), which the diagram lays out with
/// its own engine. An input the engine refuses (Mermaid 13 fails the render) lays out nothing.
pub(crate) fn plugin_layout(config: &Map, graph: &LayoutGraph) -> Option<LayoutModel> {
    let name = layout_name(config, &[]);
    if let Some(algorithm) = elk::ElkAlgorithm::of_layout(name) {
        let section = elk::options::ElkConfig::of(config);
        let engine = |g: &LayoutGraph, w: &mut Vec<LayoutWarning>| {
            elk::elk_engine(g, algorithm, &section, w)
        };
        return Some(titled(&engine, graph));
    }
    if name == "tidy-tree" && tidy_tree::PORTED {
        let orientation = match config.get("tidyTree") {
            Some(Value::Obj(m)) => m.get("orientation"),
            _ => None,
        };
        let engine =
            |g: &LayoutGraph, w: &mut Vec<LayoutWarning>| tidy_tree::tidy_tree(g, orientation, w);
        return Some(titled(&engine, graph));
    }
    None
}

/// `layoutTitles(engine, graph)`, or an empty model where the engine refuses the graph.
fn titled(engine: Engine<'_>, graph: &LayoutGraph) -> LayoutModel {
    layout_titles(engine, graph, &mut Vec::new()).unwrap_or_else(|_| LayoutModel {
        direction: graph.direction,
        ..LayoutModel::default()
    })
}
