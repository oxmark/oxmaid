//! Ports of the layout plugins of Mermaid 13.0.0 (`packages/layout-<name>`): engines that a
//! diagram selects with `layout: <name>` beside core's own (`core/layout`), and the part of
//! `ctx.layout` (`mermaid-base/src/draw-context.ts`, `layoutCall`) that picks them.
//!
//! - [`elk`]: `@mermaid-js/layout-elk`, the `elk` and `elk.<algorithm>` layouts over the
//!   crate's elkjs port (`crate::elk`).
//! - [`grid`]: `@mermaid-js/layout-grid`, the `grid` layout.
//! - [`tidy_tree`]: `@mermaid-js/layout-tidy-tree`, the `tidy-tree` layout.
//!
//! Core's `swimlane` engine is a peer of `layered` that any graph diagram may select (D535), so
//! [`plugin_layout`] runs it too.

pub(crate) mod elk;
pub(crate) mod grid;
pub(crate) mod tidy_tree;

use crate::v13::core::config::{Map, Value};
use crate::v13::core::layout::layered::layered;
use crate::v13::core::layout::title_ladder::{layout_titles, Engine};
use crate::v13::core::layout::types::{LayoutGraph, LayoutModel, LayoutWarning};
use crate::v13::core::pipeline::RenderContext;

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

/// Whether `config.layout` names an engine whose time grows much faster than the edges (ELK,
/// `swimlane`, `compass`): [`crate::v13::parse`] then accepts fewer of them.
pub(crate) fn is_costly(config: &Map) -> bool {
    let name = layout_name(config, &[]);
    matches!(name, "swimlane" | "compass") || elk::ElkAlgorithm::of_layout(name).is_some()
}

/// `ctx.layout(graph)` when `config.layout` names a layout plugin this crate ports (the nine
/// ELK names, `grid`, `tidy-tree`) or core's `swimlane` or `compass`: the engine through
/// `layoutTitles`. `None` for any other name (an unknown `elk.<x>` among them:
/// `LAYOUT_UNKNOWN`), which the diagram lays out with its own engine. An input the engine refuses
/// (Mermaid 13 fails the render) lays out nothing.
///
/// Text output has one engine, core's `layered`, whatever the config names.
pub(crate) fn plugin_layout(ctx: &RenderContext<'_>, graph: &LayoutGraph) -> Option<LayoutModel> {
    if ctx.units.cells {
        return Some(text_layout(ctx, graph));
    }
    let config = ctx.config;
    let name = layout_name(config, &[]);
    if let Some(algorithm) = elk::ElkAlgorithm::of_layout(name) {
        let section = elk::options::ElkConfig::of(config);
        let engine = |g: &LayoutGraph, w: &mut Vec<LayoutWarning>| {
            elk::elk_engine(g, algorithm, &section, w)
        };
        return Some(titled(&engine, graph));
    }
    match name {
        "grid" => {
            let engine = |g: &LayoutGraph, w: &mut Vec<LayoutWarning>| grid::grid(g, config, w);
            return Some(titled(&engine, graph));
        }
        // Only flowchart draws the lanes.
        "swimlane" => {
            return Some(crate::v13::core::layout::swimlane::layout_call(
                graph, config,
            ))
        }
        "compass" => {
            let engine = |g: &LayoutGraph, _: &mut Vec<LayoutWarning>| {
                crate::v13::core::layout::compass::compass(g)
            };
            return Some(titled(&engine, graph));
        }
        _ => {}
    }
    if name == "tidy-tree" {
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

/// `ctx.layout(graph)` of text output: `layered` on the grid, fitted to `ascii.maxWidth`.
pub(crate) fn text_layout(ctx: &RenderContext<'_>, graph: &LayoutGraph) -> LayoutModel {
    let engine = |g: &LayoutGraph, _: &mut Vec<LayoutWarning>| layered(g);
    match ctx.available_width() {
        Some(width) if graph.available_width.is_none() => titled(
            &engine,
            &LayoutGraph {
                available_width: Some(width),
                ..graph.clone()
            },
        ),
        _ => titled(&engine, graph),
    }
}

/// `layoutTitles(engine, graph)`, or an empty model where the engine refuses the graph.
fn titled(engine: Engine<'_>, graph: &LayoutGraph) -> LayoutModel {
    layout_titles(engine, graph, &mut Vec::new()).unwrap_or_else(|_| LayoutModel {
        direction: graph.direction,
        ..LayoutModel::default()
    })
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources laid out by the plugins neither panic nor hang: each renders or is
    /// rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let layouts = [
            "elk",
            "elk.layered",
            "elk.stress",
            "elk.force",
            "elk.mrtree",
            "elk.sporeOverlap",
            "elk.box",
            "elk.rectpacking",
            "elk.radial",
            "elk.nope",
            "tidy-tree",
        ];
        let configs = [
            "",
            "  elk:\n    nodePlacementStrategy: GREEDY\n    cycleBreakingStrategy: INTERACTIVE\n    mergeEdges: true\n",
            "  elk:\n    preset: modelOrder\n    layeringStrategy: LONGEST_PATH\n    considerModelOrder: 7\n",
            "  elk:\n    keepEntryNodeOnTop: true\n    forceNodeModelOrder: true\n    layeringLayerBound: -1\n",
            "  tidyTree:\n    orientation: bogus\n",
            "  tidyTree:\n    orientation: RL\n  flowchart:\n    padding: -5\n",
        ];
        let chain = format!("graph LR\n{}z", "a-->".repeat(300));
        let fan = format!(
            "graph TD\n{}",
            (0..400).map(|i| format!("a-->n{i}\n")).collect::<String>()
        );
        let nested = format!(
            "flowchart TD\n{}a-->b\n{}",
            "subgraph s\n".repeat(40),
            "end\n".repeat(40)
        );
        let bodies = [
            chain.as_str(),
            fan.as_str(),
            nested.as_str(),
            "graph TD\nA-->A\nA-->B\nB-->A\nB-->B",
            "graph TD\nsubgraph A\nB\nend\nB-->A\nA-->A\nA-->B",
            "graph LR\nsubgraph a\nsubgraph b\nend\nend\nsubgraph c\nend\nx-->a\nb-->c",
            "graph TD\nA-- long label here -->B\nA-->|x|C\nC-.->|y|A",
            "graph TD\nA@{ shape: circle }\nsubgraph s@{ algorithm: elk.box }\nB\nC\nend\nA-->B",
            "stateDiagram-v2\n[*]-->A\nA-->[*]\nstate A {\n[*]-->B\nB-->[*]\n}\nA-->A",
            "erDiagram\nA ||--o{ B : x\nB }|--|{ A : y\nA ||--|| A : self",
            "requirementDiagram\nrequirement r {\nid: 1\n}\nelement e {\ntype: x\n}\ne - satisfies -> r\nr - contains -> r",
            "classDiagram\nA <|-- B\nB *-- A\nnamespace N {\nclass C\n}",
            "mindmap\nroot\n  a\n    b\n  c\n    d\n      e",
            "mindmap",
            "graph TD",
        ];
        for layout in layouts {
            for config in configs {
                for body in bodies {
                    let src = format!("---\nconfig:\n  layout: {layout}\n{config}---\n{body}");
                    let _ = crate::render_with(&src, &options);
                }
            }
        }
    }
}
