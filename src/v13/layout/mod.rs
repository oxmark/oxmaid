//! Ports of the layout plugins of Mermaid 13.0.0 (`packages/layout-<name>`): engines that a
//! diagram selects with `layout: <name>` beside core's own (`core/layout`), and the part of
//! `ctx.layout` (`mermaid-base/src/draw-context.ts`, `layoutCall`) that picks them.

pub(crate) mod grid;

use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::title_ladder::layout_titles;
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

/// `ctx.layout(graph)` when `config.layout` names a layout plugin this crate ports (`grid`):
/// the plugin's engine through `layoutTitles`. `None` for any other name, which the diagram
/// lays out with its own engine. An input the engine refuses (Mermaid 13 fails the render)
/// lays out nothing.
pub(crate) fn plugin_layout(config: &Map, graph: &LayoutGraph) -> Option<LayoutModel> {
    match layout_name(config, &[]) {
        "grid" => {
            let engine = |g: &LayoutGraph, w: &mut Vec<LayoutWarning>| grid::grid(g, config, w);
            Some(
                layout_titles(&engine, graph, &mut Vec::new()).unwrap_or_else(|_| LayoutModel {
                    direction: graph.direction,
                    ..LayoutModel::default()
                }),
            )
        }
        // Core's `swimlane` engine, a peer of `layered` any graph diagram may select (D535);
        // only flowchart draws its lanes.
        "swimlane" => Some(crate::v13::core::layout::swimlane::layout_call(
            graph, config,
        )),
        _ => None,
    }
}
