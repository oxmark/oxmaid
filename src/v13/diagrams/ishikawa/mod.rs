//! Ishikawa (fishbone) diagrams.
//!
//! Ports `@mermaid-js/diagram-ishikawa`: `src/model.ts`, `src/plugin.ts`, `src/config.ts` and
//! `src/labels.ts` here, the parser (`src/parser/*.ts`) in [`parser`], the layout
//! (`src/layout/{layout,geometry,metrics,side}.ts`) in [`layout`], the render
//! (`src/render/render.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::Plugin;

pub(crate) use ascii::ascii;
pub(crate) use parser::{is_ishikawa_header, parse};
pub(crate) use render::render;

/// The config side of the plugin (no theme table: ishikawa reads only shared variables).
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::ISHIKAWA_SECTION,
    defaults: Some(generated::ishikawa_config_defaults),
    layout: generated::ISHIKAWA_LAYOUT,
};

/// A cause, in the model's arena.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Cause {
    pub(crate) text: String,
    /// The causes under it, as arena indices, in source order.
    pub(crate) causes: Vec<usize>,
}

/// `IshikawaModel`. The causes live in an arena so that no walk recurses.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct IshikawaModel {
    /// The effect's text; `None` for an empty body.
    pub(crate) effect: Option<String>,
    /// The top-level causes, as arena indices.
    pub(crate) causes: Vec<usize>,
    pub(crate) arena: Vec<Cause>,
    /// The front-matter title, when given.
    pub(crate) title: Option<String>,
}

impl IshikawaModel {
    /// `causeCount`: the causes under `causes`, at any depth.
    pub(crate) fn cause_count(&self, causes: &[usize]) -> usize {
        let mut n = 0;
        let mut stack: Vec<usize> = causes.to_vec();
        while let Some(i) = stack.pop() {
            n += 1;
            stack.extend_from_slice(&self.arena[i].causes);
        }
        n
    }
}

/// `sideOf`: even indices above the spine.
pub(crate) fn is_upper(index: usize) -> bool {
    index % 2 == 0
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let mut deep = String::from("ishikawa-beta\n  E\n");
        for i in 0..3000 {
            deep.push_str(&" ".repeat(i + 2));
            deep.push_str("c\n");
        }
        let mut wide = String::from("ishikawa-beta\n  E\n");
        for _ in 0..12_000 {
            wide.push_str("  c\n");
        }
        let sources = [
            deep.as_str(),
            wide.as_str(),
            "ishikawa-beta",
            "ishikawa-beta\n",
            "ishikawa-beta\n  P\n\n  A",
            "ishikawa-beta\n  #;#a;#99999999999;&#0;\n  \u{2028}\n",
            "ishikawa-beta %% c\u{2028}P\n  A",
            "ishikawa-beta\n  P\n  style a:#f00;;\n  classDef x:#1;",
            "%%{init: {\"ishikawa\": {\"diagramPadding\": -5}}}%%\nishikawa\n  P\n    A",
            "ishikawa\r\n\r\n\t\u{a0}P\r  A\r",
        ];
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
