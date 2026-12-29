//! Venn diagrams.
//!
//! Ports `@mermaid-js/diagram-venn`: `src/model.ts`, `src/config.ts`, `src/sizes.ts`,
//! `src/plugin.ts` and `src/theme/{table,slots}.ts` here, the lexer and parser
//! (`src/parser/*.ts`) in [`parser`], the solver (`src/solver/*.ts`, venn.js 2.0.0) in
//! [`solver`], the layout (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in
//! [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;
mod solver;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The venn theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::VENN_THEME;

/// The config side of the plugin (`vennPluginDefaults` leaves `padding` out).
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::VENN_SECTION,
    defaults: Some(generated::venn_config_defaults),
    layout: generated::VENN_LAYOUT,
};

/// `VENN_SLOTS`.
pub(crate) const VENN_SLOTS: usize = 8;

/// `VennSubset`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VennSubset {
    pub ast: String,
    pub sets: Vec<String>,
    pub size: f64,
    /// The source gives no size: `size` is the default for that many sets.
    pub default_size: bool,
    pub label: Option<String>,
    pub markdown: bool,
}

/// `VennTextNode`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VennTextNode {
    pub ast: String,
    pub sets: Vec<String>,
    pub id: String,
    pub label: Option<String>,
    pub markdown: bool,
}

/// `VennStyle`: the targets sorted, the properties in written order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VennStyle {
    pub targets: Vec<String>,
    pub properties: Vec<(String, String)>,
}

/// `VennModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VennModel {
    pub subsets: Vec<VennSubset>,
    pub text_nodes: Vec<VennTextNode>,
    pub styles: Vec<VennStyle>,
    pub title: Option<String>,
    pub title_markdown: bool,
}

/// `setIdOf`.
pub(crate) fn set_id_of(sets: &[String]) -> Option<&str> {
    match sets {
        [one] => Some(one),
        _ => None,
    }
}

/// `laidOutSize`.
pub(crate) fn laid_out_size(size: f64) -> f64 {
    if size < 0.0 || !(size * size).is_finite() {
        0.0
    } else {
        size
    }
}

/// JavaScript's default sort (UTF-16 code units).
pub(crate) fn js_sort(v: &mut [String]) {
    v.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
}

/// `pairwiseRule(entries).added()`: the pairs that every union of three or more sets implies,
/// not written.
pub(crate) fn added_pairs(entries: &[Vec<String>]) -> Vec<[String; 2]> {
    let mut existing: std::collections::HashSet<Vec<String>> = entries.iter().cloned().collect();
    let mut out = Vec::new();
    for sets in entries {
        if sets.len() < 3 {
            continue;
        }
        let mut members = sets.clone();
        js_sort(&mut members);
        for i in 0..members.len() - 1 {
            for j in i + 1..members.len() {
                let pair = vec![members[i].clone(), members[j].clone()];
                if existing.contains(&pair) {
                    continue;
                }
                existing.insert(pair.clone());
                out.push([members[i].clone(), members[j].clone()]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let opts = RenderOptions::mermaid13();
        for src in [
            "venn-beta",
            "venn\n",
            "venn-beta\nset A\nset B\nunion A,B\nunion A,C\n",
            "venn-beta\nset A:0\nset B:-1\nunion A,B:1e400\n",
            "venn-beta\nset A[\"`**a**`\"]\n  text t1[\"x\"]\n  text 12\nstyle A fill: #f00, color: rgb(1,2,3)\n",
            "venn-beta\nset A\nset B\nset C\nset D\nset E\nunion A,B,C,D,E\ntext A,B t\n",
            "venn-beta\nset \"Ä b\"\nset ;\n",
            "venn-beta\nset A[\nset B[\"x\n",
            "venn-beta\ntitle \"`x`\"\nset A\n",
            "---\nconfig:\n  venn:\n    width: 0\n    height: -5\n    padding: 1e9\n    useDebugLayout: true\n---\nvenn-beta\nset A\n  text a\nset B\nunion A,B\n  text ab\n",
            "venn-beta\nset A:1e-300\nset B:1e300\nunion A,B:5\n",
        ] {
            let _ = crate::render_with(src, &opts);
        }
    }
}
