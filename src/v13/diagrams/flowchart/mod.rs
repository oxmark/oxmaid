//! Flowcharts (`graph`, `flowchart`, `flowchart-elk`, `swimlane-beta`).
//!
//! Ports `@mermaid-js/diagram-flowchart`: `src/plugin.ts` and `src/labels.ts` here, the parser
//! (`src/parser/*.ts`) in [`parser`] over the shared flow family parser
//! ([`crate::v13::shared::parser::flow`]), the render (`src/render/*.ts`) in [`nesting`],
//! [`shapes`], [`prepare`], [`render`], [`step`] and [`assets`].

mod assets;
pub(crate) mod document;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod lanes;
mod nesting;
mod parser;
mod prepare;
mod render;
mod shapes;
mod step;

use crate::v13::core::config::value::Map;
use crate::v13::core::config::{ConfigExt, Plugin};
use crate::v13::core::pipeline::Limits;
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::theme::DiagramTable;
use crate::Result;

pub(crate) use parser::FlowModel;

/// Whether the header is a bare `swimlane` (`detectFlowchart`'s `SWIMLANE`).
pub(crate) fn is_swimlane_header(src: &str, pre: &Preprocessed) -> bool {
    parser::is_swimlane(src, crate::v13::core::preprocess::diagram_start(src, pre))
}
pub(crate) use render::render;

/// The resolved config of a `swimlane` type (`swimlane-beta`, or the bare `swimlane` header):
/// its own section over flowchart's, and the `swimlane` layout by default
/// (`mermaid-base/src/registry.ts`, D534). `None` for any other flowchart header.
pub(crate) fn site_config(src: &str, pre: &Preprocessed) -> Option<Map> {
    is_swimlane_header(src, pre).then(|| {
        crate::v13::core::config::Site::chained(&PLUGIN, "swimlane", "swimlane").resolve(pre)
    })
}

/// The flowchart theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::FLOWCHART_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::FLOWCHART_SECTION,
    defaults: Some(generated::flowchart_config_defaults),
    layout: generated::FLOWCHART_LAYOUT,
};

/// `flowchart.parse`: the source with the config keys the parser honours
/// (`flowchart.inheritDir`).
pub(crate) fn parse(
    src: &str,
    pre: &Preprocessed,
    config: &Map,
    limits: &Limits,
) -> Result<FlowModel> {
    let inherit_dir = config.flag("flowchart.inheritDir") == Some(true);
    parser::parse(src, pre, limits, inherit_dir)
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let nested = format!(
            "flowchart TD\n{}a\n{}",
            "subgraph s\n".repeat(150),
            "end\n".repeat(150)
        );
        let chain = format!("graph LR\n{}z", "a-->".repeat(3000));
        let fan = format!(
            "graph TD\n{}",
            (0..6000).map(|i| format!("a-->n{i}\n")).collect::<String>()
        );
        let blanks = format!("graph TD\n  a{}b", " ".repeat(45_000));
        let brackets = format!("graph TD\na{}", "[(".repeat(10_000));
        let quotes = format!("graph TD\n{}", "a[\"x\nb@{ shape: \"\n".repeat(2_000));
        let sources = [
            nested.as_str(),
            chain.as_str(),
            fan.as_str(),
            blanks.as_str(),
            brackets.as_str(),
            quotes.as_str(),
            "graph",
            "flowchart",
            "flowchart-elk TD",
            "swimlane-beta\nsubgraph a\nx\nend",
            "swimlane",
            "graph TD\nA-->",
            "graph TD\n-->B",
            "graph TD\nA---|`**x**`|B\nA-.->B\nA==>B\nA~~~B\nA<-->B\nAo--oB\nAx--xB",
            "graph TD\nA@{ shape: }\nB@{ shape: cloud, label: \"\" }\nC@{ icon: \"fa:x\", form: circle }",
            "graph TD\nA@{ img: \"javascript:alert(1)\", w: -1, h: 1e400 }",
            "graph TD\nsubgraph A\nB\nend\nA@{ view: collapsed }\nB-->A\nA-->A",
            "graph TD\nsubgraph A\nsubgraph B\nA\nend\nend\nsubgraph B\nA\nend",
            "graph TD\nclassDef a fill:#f00,stroke:url(x);\nclass A,B a\nstyle A fill:\nlinkStyle 0,99 stroke:red",
            "graph TD\nA-->B\nlinkStyle default interpolate nope\nclick A href \"javascript:x\" _blank\nclick B call f(\"x)",
            "graph TD\ne1@A-->B\ne1@{ animate: true, step: 9007199254740993 }\ne1@{ step: 2 }",
            "%%{init: {\"flowchart\": {\"stepNumbers\": true, \"padding\": \"x\", \"wrappingWidth\": -5}}}%%\ngraph TD\ne@A-->B\ne@{ step: 3 }",
            "graph TD\nA[\"#quot;#35;&#0;#99999999999;\"]\nB(\"é\\u{2028}\")-->|\u{fffe}|A",
            "graph TD\nA:::x:::y-->B:::\nA & B --> C & D",
            "graph TD\nA[\"`a\n- b\n**c` \"]",
            "graph TD\n  A -- text --> B -- text2 --> C\n  A -- ---> B",
            "---\ntitle: \"`**t**`\"\nconfig:\n  flowchart:\n    subGraphTitleMargin: 7\n---\ngraph TD\nsubgraph s [x]\nend",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
