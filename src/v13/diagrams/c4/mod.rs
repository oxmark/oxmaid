//! C4 diagrams (the classic syntax: `C4Context`, `C4Container`, `C4Component`, `C4Dynamic`,
//! `C4Deployment`).
//!
//! Ports `@mermaid-js/diagram-c4`: `src/model.ts` and `src/plugin.ts` here; the parser
//! (`src/parser/*.ts`) in [`parser`]; the layout (`src/config.ts`, `src/label-text.ts`,
//! `src/layout/*.ts`) in [`layout`], [`grid`], [`shapes`], [`route`], [`channels`], [`labels`]
//! and [`pairs`]; the render (`src/render/*.ts`) in [`render`]; the text output
//! (`src/ascii/*.ts`) in [`ascii`](mod@ascii); c4-beta (`src/beta/*.ts`, the `c4-beta` header)
//! in [`beta`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
pub(crate) mod beta;
mod channels;
mod grid;
mod labels;
mod layout;
mod pairs;
mod parser;
mod render;
mod route;
mod shapes;

use crate::v13::core::config::Plugin;
use crate::v13::core::pipeline::Limits;
use crate::v13::core::preprocess::Preprocessed;
use crate::v13::core::theme::DiagramTable;
use crate::Result;

pub(crate) use ascii::ascii;
pub(crate) use render::render;

/// The C4 theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::C4_THEME;

/// The config side of the plugin. The element palette (`<kind>_bg_color`, …) has no defaults
/// in the generated table, as `C4_PLUGIN_CONFIG_DEFAULTS` leaves it out (D909).
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::C4_SECTION,
    defaults: Some(generated::c4_config_defaults),
    layout: generated::C4_LAYOUT,
};

/// A fill order (`C4Direction`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dir {
    TB,
    BT,
    RL,
    LR,
}

/// The twenty element kinds, each base kind then its external twin (`C4_ELEMENT_KINDS`).
pub(crate) const ELEMENT_KINDS: [&str; 20] = [
    "person",
    "external_person",
    "system",
    "external_system",
    "system_db",
    "external_system_db",
    "system_queue",
    "external_system_queue",
    "container",
    "external_container",
    "container_db",
    "external_container_db",
    "container_queue",
    "external_container_queue",
    "component",
    "external_component",
    "component_db",
    "external_component_db",
    "component_queue",
    "external_component_queue",
];

/// `isExternal`.
pub(crate) fn is_external(kind: &str) -> bool {
    kind.starts_with("external_")
}

/// `kindParts`: an element kind's family and its store (`db`, `queue`), when it has one.
pub(crate) fn kind_parts(kind: &str) -> (&str, Option<&str>) {
    let base = kind.strip_prefix("external_").unwrap_or(kind);
    match base.split_once('_') {
        Some((family, store)) => (family, Some(store)),
        None => (base, None),
    }
}

/// The fields an element or a boundary has (`C4ElementFields`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Fields {
    pub label: String,
    pub descr: Option<String>,
    pub techn: Option<String>,
    pub ty: Option<String>,
    pub sprite: Option<String>,
    pub tags: Option<String>,
    pub link: Option<String>,
    pub bg_color: Option<String>,
    pub font_color: Option<String>,
    pub border_color: Option<String>,
    pub shadowing: Option<String>,
    pub shape: Option<String>,
    pub legend_text: Option<String>,
    pub legend_sprite: Option<String>,
    pub extra: Vec<(String, String)>,
    /// The fields written as a quoted markdown string.
    pub markdown: Vec<String>,
}

/// `C4Element`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Element {
    pub ast: String,
    pub alias: String,
    pub kind: &'static str,
    /// Index into `C4Model.boundaries`; -1 at the top level.
    pub parent: isize,
    pub f: Fields,
}

/// `C4Boundary`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Boundary {
    pub ast: String,
    pub alias: String,
    pub node_kind: Option<&'static str>,
    pub parent: isize,
    pub direction: Option<Dir>,
    pub f: Fields,
}

/// `C4Relation`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Relation {
    pub ast: String,
    pub kind: String,
    pub from: String,
    pub to: String,
    pub label: String,
    pub techn: Option<String>,
    pub descr: Option<String>,
    pub sprite: Option<String>,
    pub tags: Option<String>,
    pub link: Option<String>,
    pub text_color: Option<String>,
    pub line_color: Option<String>,
    pub offset_x: Option<f64>,
    pub offset_y: Option<f64>,
    pub extra: Vec<(String, String)>,
    pub markdown: Vec<String>,
}

/// `C4Model`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct C4Model {
    pub elements: Vec<Element>,
    pub boundaries: Vec<Boundary>,
    pub relations: Vec<Relation>,
    pub shape_in_row: Option<f64>,
    pub boundary_in_row: Option<f64>,
    pub direction: Option<Dir>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    /// The header is `C4Dynamic`: relations are numbered.
    pub dynamic: bool,
}

/// Parses a classic C4 diagram (`parseC4`).
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<C4Model> {
    parser::parse(src, pre, limits)
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let options = RenderOptions::mermaid13();
        let long = "x".repeat(5000);
        let deep = "Boundary(b, \"B\") {\n".repeat(200);
        let many = "Rel(a, b, \"x\")\n".repeat(300);
        let loops = "Rel(a, a, \"x\")\nRel(a, a, \"y\")\n".repeat(40);
        let sources = [
            "C4Context".to_string(),
            "C4Context\n".to_string(),
            "C4Context\nPerson(".to_string(),
            "C4Context\nPerson(a, \"A\"".to_string(),
            "C4Context\nPerson(a, \"A\")\nRel(a, b)".to_string(),
            "C4Context\nBoundary(b, \"B\") {".to_string(),
            "C4Context\n}".to_string(),
            "C4Context\nPerson($alias=\"\")".to_string(),
            format!("C4Context\nPerson(a, \"{long}\")"),
            format!("C4Context\n{deep}"),
            format!("C4Context\nPerson(a, \"A\")\nSystem(b, \"B\")\n{many}"),
            format!("C4Context\nPerson(a, \"A\")\n{loops}"),
            "C4Dynamic\nUpdateLayoutConfig($c4ShapeInRow=\"0\", $c4BoundaryInRow=\"-1\")\nPerson(a, \"A\")".to_string(),
            "C4Context\nUpdateRelStyle(a, b, $offsetX=\"1e309\")\nPerson(a,\"A\")\nPerson(b,\"B\")\nRel(a,b,\"x\")".to_string(),
            "C4Context\nBoundary(b, \"B\") {\nBoundary(b, \"C\") {\nPerson(a, \"A\")\n}\n}\nRel(a, b, \"r\")".to_string(),
            "C4Context\ndirection LR\nPerson(a,\"A\")\nPerson(b,\"B\")\nSystem(c,\"C\")\nRel(a,c,\"x\")\nRel(c,b,\"y\")".to_string(),
            "C4Deployment\nDeployment_Node(n, \"N\") {\nNode_L(m, \"M\") {\nContainerDb(d, \"D\")\n}\n}".to_string(),
            "C4Context\nPerson(a, \"\u{0}\u{1}\u{ffff}\")".to_string(),
            "C4Context\nPerson(a, \"`**md**`\")".to_string(),
        ];
        for src in sources {
            let _ = crate::render_with(&src, &options);
        }
    }
}
