//! Agent flows (`agentflow`, `agentflow-beta`).
//!
//! Ports `@mermaid-js/diagram-agentflow`: `src/plugin.ts` here, the parser (`src/parser/*.ts`)
//! in [`parser`] and [`model`] over the shared flow family parser
//! ([`crate::v13::shared::parser::flow`]), the layout (`src/layout/*.ts`) in [`layout`] and the
//! render (`src/render/*.ts`) in [`render`]. Text output (`src/ascii.ts`) is in [`ascii`](mod@ascii).

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod model;
mod parser;
mod render;

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::config::{ConfigExt, Plugin};
use crate::v13::core::pipeline::Limits;
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::theme::DiagramTable;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use model::AgentflowModel;
pub(crate) use render::render;

/// The agentflow theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::AGENTFLOW_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::AGENTFLOW_SECTION,
    defaults: Some(generated::agentflow_config_defaults),
    layout: generated::AGENTFLOW_LAYOUT,
};

/// `agentflow.parse`: the source with the config keys the parser honours
/// (`flowchart.inheritDir`, `maxTextSize`).
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    config: &Map,
    limits: &Limits,
) -> Result<AgentflowModel> {
    let inherit_dir = config.flag("flowchart.inheritDir") == Some(true);
    let max_text_size = match config.get("maxTextSize") {
        Some(Value::Num(n)) => *n,
        _ => 50_000.0,
    };
    parser::parse(src, pre, limits, inherit_dir, max_text_size)
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let nested = format!(
            "agentflow TD\n{}a\n{}",
            "flow s\n".repeat(150),
            "end\n".repeat(150)
        );
        let chain = format!("agentflow LR\n{}z", "a-->".repeat(3000));
        let fan = format!(
            "agentflow TD\n{}",
            (0..6000).map(|i| format!("a-->n{i}\n")).collect::<String>()
        );
        let blanks = format!("agentflow TD\n  a{}b", " ".repeat(45_000));
        let dashes = format!("agentflow TD\n  a -- {}", "- ".repeat(20_000));
        let brackets = format!("agentflow TD\na{}", "[(".repeat(10_000));
        let quotes = format!("agentflow TD\n{}", "a[\"x\nb@{ shape: \"\n".repeat(2_000));
        let sources = [
            nested.as_str(),
            chain.as_str(),
            fan.as_str(),
            blanks.as_str(),
            dashes.as_str(),
            brackets.as_str(),
            quotes.as_str(),
            "agentflow",
            "agentflow-beta",
            "agentflow %% x",
            "agentflow TB\nend",
            "agentflow TB\nflow a\nflow b\nend",
            "agentflow TB\nglobal\nA\nend\nflow a[t]@{ view: collapsed }\nA-->B\nend\nA-->a",
            "agentflow TB\nflow a\nflow b\na\nend\nend\nflow b\na\nend\nb@{ view: collapsed }\na@{ view: collapsed }",
            "agentflow TB\nconnector connectors\nconnectors-->x\nconnector x[t]@{ shape: tool }",
            "agentflow TB\nA@{ shape: Tool }\n",
            "agentflow TB\nA@{\n  shape: tool,\n  label: x,\n}\nB@{ shape: 5 }",
            "agentflow TB\nA -- x --> B\nA -.- C\nA --x D\nA -- y -.- E",
            "agentflow TB\nA[a %% b]\nB(-c %% d-)\nC[/e %% f/]\n%% g\nA-->B %% h",
            "agentflow TB\nclassDef a fill:#f00;\nclass A a\nstyle A fill:#0f0;\nlinkStyle 0,99 stroke:red\nA-->B",
            "agentflow TB\nA-->B\nlinkStyle default interpolate nope\nclick A href \"javascript:x\" _blank",
            "---\ntitle: T\nconfig:\n  agentflow:\n    wrappingWidth: -1\n    diagramPadding: 1e9\n---\nagentflow LR\nflow f[\"`**t**`\"]\nA\nend",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
