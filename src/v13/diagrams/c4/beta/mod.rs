//! c4-beta (`beta/*.ts`): C4 with nested bodies, tags and styles. It is laid out by core's
//! `layered` engine and drawn by the painters of the classic syntax.
//!
//! `beta/{lexer,tokens}.ts` are in [`lexer`]; `beta/{parser,build}.ts` in [`parser`];
//! `beta/{prepare,headers,legend,scene}.ts` in [`scene`]; `beta/{paint,style-keys,colour}.ts` in
//! [`paint`]. Text output (`beta/cells.ts`) lays the same scene out in cells, for the drawing of
//! the classic syntax. Warnings are not reported.

mod lexer;
mod paint;
mod parser;
mod scene;

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::layout::types::Dir;
use crate::v13::core::pipeline::{Limits, RenderContext};
use crate::v13::core::preprocess::{diagram_start, Preprocessed};
use crate::Result;

/// `C4BetaElementKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Person,
    SoftwareSystem,
    Container,
    Component,
    Group,
    DeploymentNode,
    InfrastructureNode,
}

impl Kind {
    fn of(word: &str) -> Option<Kind> {
        Some(match word {
            "person" => Kind::Person,
            "softwareSystem" => Kind::SoftwareSystem,
            "container" => Kind::Container,
            "component" => Kind::Component,
            "group" => Kind::Group,
            "deploymentNode" => Kind::DeploymentNode,
            "infrastructureNode" => Kind::InfrastructureNode,
            _ => return None,
        })
    }

    /// The word that names it in the source, which a `style` may target.
    fn word(self) -> &'static str {
        match self {
            Kind::Person => "person",
            Kind::SoftwareSystem => "softwareSystem",
            Kind::Container => "container",
            Kind::Component => "component",
            Kind::Group => "group",
            Kind::DeploymentNode => "deploymentNode",
            Kind::InfrastructureNode => "infrastructureNode",
        }
    }

    /// `kindName`: its type line's name.
    fn name(self) -> &'static str {
        match self {
            Kind::Person => "Person",
            Kind::SoftwareSystem => "Software System",
            Kind::Container => "Container",
            Kind::Component => "Component",
            Kind::Group => "Group",
            Kind::DeploymentNode => "Deployment Node",
            Kind::InfrastructureNode => "Infrastructure Node",
        }
    }

    /// `legacyKind`: the classic kind whose font and class an element takes.
    fn legacy(self, external: bool) -> &'static str {
        match (self, external) {
            (Kind::Person, false) => "person",
            (Kind::Person, true) => "external_person",
            (Kind::SoftwareSystem, false) => "system",
            (Kind::SoftwareSystem, true) => "external_system",
            (Kind::Component, false) => "component",
            (Kind::Component, true) => "external_component",
            (_, false) => "container",
            (_, true) => "external_container",
        }
    }
}

/// `C4BetaElement`; an unset text is empty.
#[derive(Debug, Clone, PartialEq)]
struct Element {
    id: String,
    kind: Kind,
    name: String,
    description: String,
    technology: String,
    instances: Option<String>,
    markdown: Vec<String>,
    tags: Vec<String>,
    /// The index of the element whose body holds this one.
    parent: Option<usize>,
    boundary: bool,
    ast: String,
}

impl Element {
    /// The tag that marks an element as outside the system.
    fn external(&self) -> bool {
        self.tags.iter().any(|t| t == "external")
    }
}

/// `C4BetaRelation`.
#[derive(Debug, Clone, PartialEq)]
struct Relation {
    from: String,
    to: String,
    /// Whether each end carries an arrowhead.
    start: bool,
    end: bool,
    description: String,
    technology: String,
    step: Option<f64>,
    markdown: Vec<String>,
    tags: Vec<String>,
    ast: String,
}

/// `C4BetaStyle`.
#[derive(Debug, Clone, PartialEq)]
struct Style {
    target: String,
    entries: Vec<(String, String)>,
}

/// `C4BetaModel`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Model {
    dynamic: bool,
    direction: Dir,
    legend: bool,
    title: Option<String>,
    acc_title: String,
    acc_descr: String,
    /// In source order, a parent before its children.
    elements: Vec<Element>,
    relations: Vec<Relation>,
    styles: Vec<Style>,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            dynamic: false,
            direction: Dir::TB,
            legend: true,
            title: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            elements: Vec::new(),
            relations: Vec::new(),
            styles: Vec::new(),
        }
    }
}

/// `detectC4Beta`: `c4-beta` where the diagram starts, no word character or hyphen after it.
pub(crate) fn is_header(src: &str, pre: &Preprocessed) -> bool {
    src.get(diagram_start(src, pre)..)
        .and_then(|s| s.strip_prefix("c4-beta"))
        .is_some_and(|r| {
            !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
}

/// Parses a c4-beta diagram (`parseC4Beta`): the model, or the first error.
pub(crate) fn parse(src: &str, pre: &Preprocessed, limits: &Limits) -> Result<Model> {
    parser::parse(src, pre, limits)
}

/// The `c4beta` section of the resolved config.
fn section(config: &Map) -> Option<&Map> {
    match config.get("c4beta") {
        Some(Value::Obj(m)) => Some(m),
        _ => None,
    }
}

/// Renders a c4-beta diagram (`layoutC4Beta` and `renderC4Beta`).
pub(crate) fn render(model: &Model, ctx: &RenderContext<'_>) -> String {
    let scene = scene::layout(model, ctx);
    let paints = paint::paints(model, &scene, ctx);
    let max_width = !matches!(
        section(ctx.config).and_then(|c| c.get("useMaxWidth")),
        Some(Value::Bool(false))
    );
    super::render::draw_scene(
        "c4beta",
        max_width,
        &scene.model,
        &scene.layout,
        &paints,
        ctx,
    )
}

/// Draws a c4-beta diagram as text; it has no legend, whose swatches key colours.
pub(crate) fn ascii(model: &Model, ctx: &RenderContext<'_>) -> Result<String> {
    let scene = scene::layout(model, ctx);
    super::ascii::draw(&scene.model, &scene.layout, ctx)
}

#[cfg(test)]
mod tests {
    use crate::{render_with, RenderOptions};

    fn render(src: &str) -> crate::Result<String> {
        // Text output takes the same source, or fails with a limit.
        let _ = crate::render_text(src);
        render_with(src, &RenderOptions::default())
    }

    #[test]
    fn hostile_c4_beta_never_panics() {
        let base = "c4-beta dynamic\ngroup g \"G\" \"`d`\" \"t\" instances \"2\" :::x {\n  person a \"A\\n\" 'é'\n}\n1: a <--> g : \"l\" \"t\" :::x\nstyle x fill:rgb(1,2,3), line:dashed\nlegend on\ntitle T\naccDescr { b }\n";
        for end in (0..base.len()).filter(|&i| base.is_char_boundary(i)) {
            let _ = render(&base[..end]);
            let _ = render(&format!("{}{}", &base[..end], "\u{2028}\\\"{"));
            let _ = render(&format!("c4-beta\n{}", &base[end..]));
        }
        let deep: String = (0..3000).map(|i| format!("group g{i} \"\" {{\n")).collect();
        assert!(render(&format!("c4-beta\n{deep}")).is_err());
    }

    #[test]
    fn a_relation_needs_both_ends() {
        let err = render("c4-beta\nperson a \"A\"\na --> b").unwrap_err();
        assert_eq!((err.line(), err.column()), (3, 7));
        assert!(err.message().contains("`b`"), "{err}");
    }
}
