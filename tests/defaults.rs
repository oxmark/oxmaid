//! What `render` draws when nothing is configured: Mermaid 13, in its default
//! theme, whose shapes are those of the Neo look.

use oxmaid::{Diagram, DiagramKind, ErrorKind, MermaidVersion, RenderOptions};

const TYPES: &[&str] = &[
    "flowchart LR\nA --> B",
    "sequenceDiagram\nA->>B: hello",
    "classDiagram\nA <|-- B",
    "stateDiagram-v2\n[*] --> A",
    "erDiagram\nA ||--o{ B : has",
    "gantt\ndateFormat YYYY-MM-DD\nsection S\nT :a, 2026-01-01, 3d",
    "pie\n\"a\": 1",
    "mindmap\n  root\n    a",
    "timeline\n2026 : v13",
    "gitGraph\ncommit",
    "journey\nsection S\nWork: 5: Me",
    "quadrantChart\nA: [0.2, 0.7]",
    "kanban\n  todo\n    a",
    "json\n{\"a\": 1}",
];

#[test]
fn diagrams_render_like_mermaid_13() {
    assert_eq!(MermaidVersion::default(), MermaidVersion::V13);
    for src in TYPES {
        let svg = oxmaid::render(src).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert!(svg.contains("data-mermaid-version=\"13.0.0\""), "{src}");
        let configured = |config: &str| {
            oxmaid::render(&format!("---\nconfig:\n  {config}\n---\n{src}")).unwrap()
        };
        assert_eq!(svg, configured("theme: default"), "{src}");
        // Mermaid 13 ignores `look`: the theme decides.
        assert_eq!(svg, configured("look: classic"), "{src}");
    }
}

/// The hard drop shadow of the Neo look, which Mermaid 12's look lacks.
#[test]
fn the_default_theme_has_the_neo_look() {
    let src = "flowchart LR\nA --> B";
    assert!(oxmaid::render(src).unwrap().contains("drop-shadow"));
    let classic = format!("---\nconfig:\n  theme: classic\n---\n{src}");
    assert!(!oxmaid::render(&classic).unwrap().contains("drop-shadow"));
}

#[test]
fn zenuml_still_renders() {
    let src = "zenuml\nA->B: hello";
    let diagram = oxmaid::parse_with(src, &RenderOptions::default()).unwrap();
    assert!(matches!(diagram, Diagram::ZenUml(_)));
    assert_eq!(diagram.kind(), DiagramKind::ZenUml);
    assert!(oxmaid::render(src).unwrap().starts_with("<svg"));
    let err = oxmaid::render(&format!("{src}{}", "x".repeat(50_000))).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

fn chain(edges: usize, layout: &str) -> String {
    let mut src = format!("---\nconfig:\n  layout: {layout}\n---\nflowchart LR\n");
    for i in 0..edges {
        src.push_str(&format!("  n{i} --> n{}\n", i + 1));
    }
    src
}

/// ELK and the swimlane router took minutes on Mermaid 13's 5,000 edges.
#[test]
fn costly_layouts_accept_500_edges() {
    let options = RenderOptions::default();
    let rejects = |src: &str| {
        let err = oxmaid::parse_with(src, &options).map(|_| ()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    };
    let links = |n: usize| format!("flowchart LR\n{}", "a-->b\n".repeat(n));
    assert!(oxmaid::parse_with(&links(5_000), &options).is_ok());
    rejects(&links(5_001));
    for layout in ["elk", "elk.stress", "swimlane"] {
        assert!(oxmaid::parse_with(&chain(500, layout), &options).is_ok());
        rejects(&chain(501, layout));
        // Trees whose links Mermaid does not count.
        let leaves = "  a\n".repeat(501);
        let items = vec![r#"{"a":1}"#; 501].join(",");
        for tree in [
            format!("mindmap\n root\n{leaves}"),
            format!("json\n[{items}]"),
        ] {
            assert!(oxmaid::parse_with(&tree, &options).is_ok());
            rejects(&format!("---\nconfig:\n  layout: {layout}\n---\n{tree}"));
        }
        // The layout does not matter where it is not used.
        let sequence = format!(
            "---\nconfig:\n  layout: {layout}\n---\nsequenceDiagram\n{}",
            "A->>B: m\n".repeat(501)
        );
        assert!(oxmaid::parse_with(&sequence, &options).is_ok());
    }
    // A higher limit raises that one too.
    let raised = RenderOptions {
        max_edges: 10_000,
        ..RenderOptions::default()
    };
    assert!(oxmaid::parse_with(&chain(1_000, "elk"), &raised).is_ok());
}

#[test]
fn the_default_accepts_32_venn_sets() {
    let venn = |sets: usize| {
        let sets: String = (0..sets).map(|i| format!("  set S{i}\n")).collect();
        format!("venn-beta\n{sets}")
    };
    let options = RenderOptions::default();
    assert!(oxmaid::parse_with(&venn(32), &options).is_ok());
    let err = oxmaid::parse_with(&venn(33), &options).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[cfg(feature = "mermaid12")]
#[test]
fn mermaid_12_is_an_option() {
    let options = RenderOptions::mermaid12();
    let svg = oxmaid::render_with("pie\n\"a\": 1", &options).unwrap();
    assert!(!svg.contains("data-mermaid-version"));
    let err = oxmaid::render_with("json\n{}", &options).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::UnknownDiagram);
}
