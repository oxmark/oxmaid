#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

#[test]
fn resolves_causes_relative_to_the_first_cause_indent() {
    let source="Ishikawa-BETA%% example\n        Slow build\n  Tools\n    Compiler\n      Settings\n  Process\n    Cache\n";
    assert_eq!(detect(source).unwrap(), DiagramKind::Ishikawa);
    let Diagram::Ishikawa(chart) = parse(source).unwrap() else {
        panic!("expected fishbone diagram");
    };
    assert_eq!(chart.nodes[0].text, "Slow build");
    assert_eq!(
        chart
            .nodes
            .iter()
            .map(|node| node.parent)
            .collect::<Vec<_>>(),
        [None, Some(0), Some(1), Some(2), Some(0), Some(4)]
    );
}

#[test]
fn renders_the_head_main_branches_sub_branches_and_escaped_text() {
    let svg =
        render("ishikawa\nA & B\n  Cause one\n    First child\n      Deeper child\n  Cause two")
            .unwrap();
    assert!(svg.contains("class=\"ishikawa-head\""));
    assert!(svg.contains("class=\"ishikawa-spine\""));
    assert!(svg.contains(">A &amp; B</tspan>"));
    assert!(svg.contains(">Deeper child</tspan>"));
    assert_eq!(svg.matches("class=\"ishikawa-branch\"").count(), 2);
    assert_eq!(svg.matches("class=\"ishikawa-sub-branch\"").count(), 2);
    assert_eq!(svg.matches("marker-start=").count(), 4);
    assert!(!svg.contains("NaN"));
}

#[test]
fn renders_an_effect_without_causes_and_rejects_empty_sources() {
    let svg=render("---\nconfig:\n  look: handDrawn\n  ishikawa:\n    useMaxWidth: true\n---\nishikawa-beta Outcome").unwrap();
    assert!(svg.contains("width=\"100%\""));
    // Mermaid draws the hand-drawn look with rough.js: no arrow marker, a
    // hachure-filled head and the spine as a stroked group.
    assert!(!svg.contains("<marker"));
    assert!(svg.contains("<g class=\"ishikawa-head\"><path d="));
    assert!(svg.contains("<g class=\"ishikawa-spine\"><path d="));
    assert!(!svg.contains("class=\"ishikawa-branch\""));
    assert_eq!(
        parse("ishikawa-beta").unwrap_err().kind(),
        ErrorKind::Syntax
    );
}
