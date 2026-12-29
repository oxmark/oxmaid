//! Class diagrams.
//!
//! Ports `@mermaid-js/diagram-class`: `src/plugin.ts`, `src/config-defaults.ts`,
//! `src/theme/table.ts` and the model types of `src/parser/model.ts` here; the parser
//! (`src/parser/{parser,base,tables}.ts`, the builder of `model.ts`) in [`parser`], members
//! (`src/parser/member.ts`) in [`member`], the layout (`src/layout/{prepare,box}.ts`) in
//! [`layout`], the render (`src/render/{render,markers}.ts`, `src/styles.ts`) in [`render`].

mod ascii;
#[rustfmt::skip]
#[allow(clippy::all)]
mod generated;
mod layout;
mod member;
mod parser;
mod render;

use crate::v13::core::config::Plugin;
use crate::v13::core::layout::types::Dir;
use crate::v13::core::theme::DiagramTable;

pub(crate) use ascii::ascii;
pub(crate) use parser::parse;
pub(crate) use render::render;

/// The class theme table (`theme/table.ts`).
pub(crate) static THEME: &DiagramTable = &generated::CLASS_THEME;

/// The config side of the plugin (`configDefaults`: the section's defaults less `padding`).
pub(crate) const PLUGIN: Plugin = Plugin {
    section: generated::CLASS_SECTION,
    defaults: Some(generated::class_config_defaults),
    layout: generated::CLASS_LAYOUT,
};

/// `RelationType`: the marker drawn at an end of a relationship.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RelationType {
    None,
    Aggregation,
    Extension,
    Composition,
    Dependency,
    Lollipop,
}

impl RelationType {
    fn name(self) -> &'static str {
        match self {
            RelationType::None => "none",
            RelationType::Aggregation => "aggregation",
            RelationType::Extension => "extension",
            RelationType::Composition => "composition",
            RelationType::Dependency => "dependency",
            RelationType::Lollipop => "lollipop",
        }
    }
}

/// `MemberParts` with its AST id (`ClassMember`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassMember {
    pub(crate) method: bool,
    /// `''`, `#`, `+`, `~` or `-`.
    pub(crate) visibility: &'static str,
    pub(crate) name: String,
    pub(crate) parameters: String,
    pub(crate) return_type: String,
    /// `''`, `$` or `*`.
    pub(crate) classifier: &'static str,
    pub(crate) ast: String,
}

/// `ClassNode`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ClassNode {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) label: String,
    pub(crate) markdown: bool,
    pub(crate) generic: String,
    pub(crate) classes: Vec<String>,
    pub(crate) styles: Vec<String>,
    pub(crate) annotations: Vec<String>,
    pub(crate) attributes: Vec<ClassMember>,
    pub(crate) methods: Vec<ClassMember>,
    pub(crate) parent: Option<String>,
    pub(crate) link: Option<String>,
    pub(crate) link_target: Option<String>,
    pub(crate) tooltip: Option<String>,
}

/// `RelationEnd`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RelationEnd {
    pub(crate) id: String,
    pub(crate) kind: RelationType,
    pub(crate) multiplicity: Option<String>,
}

/// `ClassRelation`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassRelation {
    pub(crate) ast: String,
    pub(crate) start: RelationEnd,
    pub(crate) end: RelationEnd,
    pub(crate) dotted: bool,
    pub(crate) label: Option<String>,
}

/// `ClassNamespace`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassNamespace {
    pub(crate) id: String,
    pub(crate) ast: Option<String>,
    pub(crate) label: String,
    pub(crate) markdown: bool,
    pub(crate) parent: Option<String>,
    pub(crate) explicit: bool,
    pub(crate) classes: Vec<String>,
    pub(crate) notes: Vec<String>,
    pub(crate) children: Vec<String>,
}

/// `ClassNote`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassNote {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) text: String,
    pub(crate) markdown: bool,
    /// `note for <class>`: the name as written.
    pub(crate) class: Option<String>,
    pub(crate) parent: Option<String>,
}

/// `ClassInterface`: the interface end of a lollipop relationship.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassInterface {
    pub(crate) id: String,
    pub(crate) ast: String,
    pub(crate) label: String,
    pub(crate) class_id: String,
}

/// `ClassStyleClass`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClassStyleClass {
    pub(crate) id: String,
    pub(crate) styles: Vec<String>,
}

/// `ClassModel`.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ClassModel {
    pub(crate) direction: Dir,
    pub(crate) title: Option<String>,
    pub(crate) acc_title: String,
    pub(crate) acc_descr: String,
    pub(crate) classes: Vec<ClassNode>,
    pub(crate) relations: Vec<ClassRelation>,
    pub(crate) namespaces: Vec<ClassNamespace>,
    pub(crate) notes: Vec<ClassNote>,
    pub(crate) interfaces: Vec<ClassInterface>,
    pub(crate) style_classes: Vec<ClassStyleClass>,
}

/// `splitClassName`: `A~T~` → `A` and `T` (a `~` at index 0 does not split).
pub(crate) fn split_class_name(raw: &str) -> (&str, &str) {
    match raw.find('~') {
        Some(at) if at > 0 => {
            let mut parts = raw.split('~');
            let id = parts.next().unwrap_or("");
            let ty = parts.next().unwrap_or("");
            (id, ty)
        }
        _ => (raw, ""),
    }
}

/// The AST escaper (`esc` of `parser-kit/ast.ts`, `idEscaper()`): `%`, `>`, `@` and `#` as
/// `%XX`.
pub(crate) fn esc_id(name: &str) -> std::borrow::Cow<'_, str> {
    if !name.contains(['%', '>', '@', '#']) {
        return name.into();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '>' => out.push_str("%3E"),
            '@' => out.push_str("%40"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use crate::RenderOptions;

    #[test]
    fn hostile_sources_never_panic() {
        let deep = format!(
            "classDiagram\n{}class A\n{}",
            "namespace N {\n".repeat(300),
            "}\n".repeat(300)
        );
        let many = format!("classDiagram\n{}", "A --> B\n".repeat(6000));
        let members = format!("classDiagram\nclass A {{\n{}}}", "+int x\n".repeat(3000));
        let generics = format!("classDiagram\nclass A~{}~", "B~".repeat(2000));
        let sources = [
            "classDiagram",
            "classDiagram\n",
            "classDiagram\nclass",
            "classDiagram\nclass A {",
            "classDiagram\nclass A {\n+foo(",
            "classDiagram\nA <|-- ",
            "classDiagram\nA \"1\" --> \"*\"",
            "classDiagram\nnote for",
            "classDiagram\nnote for A \"x",
            "classDiagram\nnamespace N {",
            "classDiagram\n}",
            "classDiagram\nclass A~T~\nA : +f(List~int~ x) Map~K,V~",
            "classDiagram\nA ()-- B\nA --() C",
            "classDiagram\nclassDef x fill:#f00\nclass A:::x\nstyle A fill:red;",
            "classDiagram\nclick A href \"javascript:alert(1)\" \"t\"\nclick A call f()",
            "classDiagram\nclass `A` {\n<<interface>>\n}\nA : #amp; #59; #nope;",
            "classDiagram\n%%{init: {}}%%\nA --> B %% c",
            "classDiagram\ndirection",
            "classDiagram\nclass A[\"label\"]\nclass B[",
            "\u{feff}classDiagram\n\u{2028}class A",
            &deep,
            &many,
            &members,
            &generics,
        ];
        let options = RenderOptions::mermaid13();
        for src in sources {
            let _ = crate::render_with(src, &options);
        }
    }
}
