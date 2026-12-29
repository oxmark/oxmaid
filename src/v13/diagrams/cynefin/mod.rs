//! Cynefin framework diagrams.
//!
//! Ports `@mermaid-js/diagram-cynefin`: `src/model.ts`, `src/plugin.ts`, `src/domains.ts` and
//! `src/theme/table.ts` here, the parser (`src/parser/*.ts`) in [`parser`], the layout
//! (`src/layout/*.ts`) in [`layout`], the render (`src/render/*.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The cynefin theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::CYNEFIN_THEME;

/// The config side of the plugin.
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::CYNEFIN_SECTION,
    defaults: Some(generated::cynefin_config_defaults),
    layout: generated::CYNEFIN_LAYOUT,
};

/// `CYNEFIN_DOMAIN_NAMES`, in v12's `DOMAIN_NAME` order.
pub(crate) const DOMAIN_NAMES: [&str; 5] =
    ["complex", "complicated", "clear", "chaotic", "confusion"];

/// A domain, as its index in [`DOMAIN_NAMES`].
pub(crate) type Domain = usize;
pub(crate) const COMPLEX: Domain = 0;
pub(crate) const COMPLICATED: Domain = 1;
pub(crate) const CLEAR: Domain = 2;
pub(crate) const CHAOTIC: Domain = 3;
pub(crate) const CONFUSION: Domain = 4;

/// `domainTitle`: the name with its first letter in upper case.
pub(crate) fn domain_title(d: Domain) -> &'static str {
    ["Complex", "Complicated", "Clear", "Chaotic", "Confusion"][d]
}

/// `DOMAIN_META`: (model, practice).
pub(crate) fn domain_meta(d: Domain) -> (&'static str, &'static str) {
    [
        ("Probe → Sense → Respond", "Emergent Practices"),
        ("Sense → Analyse → Respond", "Good Practices"),
        ("Sense → Categorise → Respond", "Best Practices"),
        ("Act → Sense → Respond", "Novel Practices"),
        ("", "Disorder"),
    ][d]
}

/// `CynefinItem`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CynefinItem {
    pub label: String,
    pub markdown: bool,
    pub ast: String,
}

/// `CynefinDomain`: the last block of a name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CynefinDomain {
    pub name: Domain,
    pub ast: String,
    pub items: Vec<CynefinItem>,
}

/// `CynefinTransition` (self-loops are left out).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CynefinTransition {
    pub from: Domain,
    pub to: Domain,
    pub label: Option<String>,
    pub markdown: bool,
    pub ast: String,
}

/// `CynefinModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CynefinModel {
    pub domains: Vec<CynefinDomain>,
    pub transitions: Vec<CynefinTransition>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    /// Hostile sources neither panic nor hang: each renders or is rejected.
    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        for src in [
            "cynefin",
            "cynefin-beta:",
            "cynefin-beta\ncomplexity",
            "cynefin-beta\ncomplex \"a\" \"a\"\ncomplex\n\"b\"\nconfusion \"1\" \"2\" \"3\" \"4\" \"5\"",
            "cynefin-beta\ncomplex --> complex : \"x\"\nclear --> chaotic : \"\"",
            "cynefin-beta\ncomplex --> clear : \"`**a**`\"\ncomplex --> clear",
            "cynefin-beta\ncomplex --> \n",
            "cynefin-beta\n\"orphan\"",
            "cynefin-beta\ntitle\naccDescr {\nunclosed",
            "---\nconfig:\n  cynefin:\n    width: -1\n    padding: 1e308\n    seed: 0.5\n    boundaryAmplitude: 900\n---\ncynefin\ncomplex \"😀\"",
        ] {
            let _ = crate::render_with(src, &options);
        }
    }
}
