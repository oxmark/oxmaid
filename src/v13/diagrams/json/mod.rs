//! JSON documents as boxes of rows (`json`, `json-beta`), new in Mermaid 13.
//!
//! Ports `@mermaid-js/diagram-json`: `src/plugin.ts` and `src/parser/detect.ts`
//! here, the lexer (`src/parser/lexer.ts`, `tokens.ts`) in [`lexer`], the parser
//! (`src/parser/{parser,statements,styles,path,text}.ts`) in [`parser`], the model
//! (`src/model.ts`) in [`model`], the layout (`src/layout/`) in [`layout`] and the renderer
//! (`src/render/render.ts`) in [`render`], the text output (`src/ascii.ts`) in
//! [`ascii`](mod@ascii). The `yaml` alias (`src/parser/yaml*.ts`, alias edges) is not ported.

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

use crate::v13::core::config::{Map, Plugin};
use crate::v13::core::preprocess::{diagram_start, is_space, Preprocessed};
use crate::v13::core::theme::DiagramTable;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use model::JsonModel;
pub(crate) use render::render;

/// The JSON theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::JSON_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::JSON_SECTION,
    defaults: Some(generated::json_config_defaults),
    layout: generated::JSON_LAYOUT,
};

/// `json.parse`.
pub(crate) fn parse(src: &str, pre: &Preprocessed) -> Result<JsonModel> {
    parser::parse(src, pre)
}

/// The links the layout draws between the boxes: one to each box but the first.
pub(crate) fn link_count(model: &JsonModel, config: &Map) -> usize {
    layout::box_count(model, config).saturating_sub(1)
}

/// `detectJson`: `/^\s*json(?:-beta)?(?![\w-])/` where the diagram starts.
pub(crate) fn is_json_header(src: &str, pre: &Preprocessed) -> bool {
    let at = diagram_start(src, pre).min(src.len());
    let rest = src[at..].trim_start_matches(is_space);
    let Some(rest) = rest.strip_prefix("json") else {
        return false;
    };
    let rest = rest.strip_prefix("-beta").unwrap_or(rest);
    !rest
        .bytes()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let deep = format!("json\n{}1{}", "[".repeat(300), "]".repeat(300));
        let deep_ok = format!("json\n{}1{}", "[".repeat(200), "]".repeat(200));
        let deep_obj = format!("json\n{}1{}", "{\"a\":".repeat(250), "}".repeat(250));
        let wide = format!(
            "json\n[{}1]",
            (0..3000)
                .map(|i| format!("{{\"k{i}\":{i}}},"))
                .collect::<String>()
        );
        let long = format!("json\n{{\"a\":\"{}\"}}", "word ".repeat(9000));
        let unclosed = format!("json\n{}", "{\"a\":".repeat(5000));
        let quotes = format!("json\n{}", "\"a\"".repeat(16_000));
        let words = format!("json\n{}", "a1-".repeat(16_000));
        let paths = format!("json\nstyle {} fill:#f00\n{{}}", "a.".repeat(10_000));
        let sources = [
            deep.as_str(),
            deep_ok.as_str(),
            deep_obj.as_str(),
            wide.as_str(),
            long.as_str(),
            unclosed.as_str(),
            paths.as_str(),
            quotes.as_str(),
            words.as_str(),
            "json",
            "json\n",
            "json\n\"\\ud800\\udc00\\ud800\"",
            "json\n{\"\\udfff\": \"\\u0000\\u007f\"}",
            "json\n[\"é\\",
            "json\n\"\\u12",
            "json\nx@{",
            "json\n\"a\"@{ view: collapsed }",
            "json\n[\"a\"]@{ view: collapsed }\n{\"a\":{\"b\":1}}",
            "json\nclass a,\"b,c\" x\n{}",
            "json\nstyle [\"a\\\"]\"] fill:#f00\n{}",
            "json\naccDescr {",
            "json\n%%{init: {}}%%\n{}",
            "json\n{ \"a\": 1 } %%",
            "json\n\u{0}",
            "json\n[1e999999, -0, 1E-400]",
            "json\nclassDef default font-size:900px\n{\"a\":{\"b\":1}}",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
