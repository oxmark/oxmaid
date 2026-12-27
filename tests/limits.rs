//! Mermaid's `maxTextSize` and `maxEdges` guards.
#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{ErrorKind, RenderOptions};

fn chain(edges: usize) -> String {
    let mut src = String::from("flowchart TD\n");
    for i in 0..edges {
        src.push_str(&format!("  n{i} --> n{}\n", i + 1));
    }
    src
}

#[test]
fn flowchart_with_max_edges_renders() {
    assert!(support::render(&chain(500)).is_ok());
}

#[test]
fn flowchart_over_max_edges_fails() {
    let err = support::render(&chain(501)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    assert!(err
        .message()
        .starts_with("Edge limit exceeded. 501 edges found"));
}

#[test]
fn max_edges_is_configurable() {
    let options = RenderOptions {
        max_edges: 600,
        ..RenderOptions::mermaid12()
    };
    assert!(oxmaid::render_with(&chain(501), &options).is_ok());
}

#[test]
fn class_relations_count_as_edges() {
    let mut src = String::from("classDiagram\n");
    for i in 0..501 {
        src.push_str(&format!("  C{i} --> C{}\n", i + 1));
    }
    let err = support::render(&src).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn node_groups_stop_at_the_limit() {
    // 3,000 × 3,000 links in 48 KB: they must not be built before the check.
    let group = |c: char| {
        let ids: Vec<String> = (0..3_000).map(|i| format!("{c}{i}")).collect();
        ids.join(" & ")
    };
    let link = format!("{} --> {}", group('a'), group('b'));
    for src in [
        format!("flowchart TD\n  {link}\n"),
        format!("agentflow-beta\n  {link}\n"),
    ] {
        let err = support::render(&src).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LimitExceeded);
        assert!(err.message().contains("9000000 edges found"), "{err}");
    }
    // Groups below the limit still link every pair.
    let diagram = oxmaid::parse_with(
        "flowchart TD\n a & b --> c & d\n",
        &RenderOptions::mermaid12(),
    )
    .unwrap();
    assert_eq!(diagram.edge_count(), 4);
}

#[test]
fn text_over_max_size_fails() {
    let src = format!("flowchart TD\n  A[{}] --> B\n", "x".repeat(50_000));
    let err = support::render(&src).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn comments_and_front_matter_do_not_count() {
    let comment = format!("%% {}\n", "c".repeat(60_000));
    let src = format!(
        "---\ntitle: {}\n---\nflowchart TD\n{comment}  A --> B\n",
        "t".repeat(60_000)
    );
    assert!(support::render(&src).is_ok());
}

#[test]
fn text_size_counts_utf16_units() {
    // 20,000 astral characters: 80,000 UTF-8 bytes, 40,000 UTF-16 units.
    let src = format!("flowchart TD\n  A[\"{}\"] --> B\n", "😀".repeat(20_000));
    assert!(support::render(&src).is_ok());
    let src = format!("flowchart TD\n  A[\"{}\"] --> B\n", "😀".repeat(25_001));
    assert_eq!(
        support::render(&src).unwrap_err().kind(),
        ErrorKind::LimitExceeded
    );
}

#[test]
fn parse_does_not_apply_limits() {
    let diagram = oxmaid::parse(&chain(501)).unwrap();
    assert_eq!(diagram.edge_count(), 501);
    assert!(diagram.check_limits(&RenderOptions::mermaid12()).is_err());
}

#[test]
fn parse_with_applies_limits() {
    let options = RenderOptions::mermaid12();
    assert!(oxmaid::parse_with(&chain(500), &options).is_ok());
    assert_eq!(
        oxmaid::parse_with(&chain(501), &options)
            .unwrap_err()
            .kind(),
        ErrorKind::LimitExceeded
    );
}
