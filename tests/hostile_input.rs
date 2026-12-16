//! Inputs that used to crash the process, panic or run for minutes.
//!
//! A server may render Markdown it does not trust, so each of these must
//! end quickly with either an SVG or an error.

use oxmaid::ErrorKind;

fn nested(open: impl Fn(usize) -> String, leaf: &str, close: &str, depth: usize) -> String {
    let mut src = String::new();
    for i in 0..depth {
        src.push_str(&open(i));
    }
    src.push_str(leaf);
    for _ in 0..depth {
        src.push_str(close);
    }
    src
}

#[test]
fn c4_boundary_without_alias_is_an_error() {
    // Used to recurse until the stack overflowed.
    for alias in ["", "global"] {
        let src = format!("C4Context\nBoundary({alias}, \"B\") {{\n  Person(p, \"P\")\n}}\n");
        let err = oxmaid::render(&src).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax, "{alias:?}");
    }
}

#[test]
fn elk_flowchart_with_a_node_named_root_renders() {
    // Used to panic in the ELK graph importer.
    let src = "---\nconfig:\n  layout: elk\n---\nflowchart LR\nroot --> d\n";
    assert!(oxmaid::render(src).is_ok());
}

#[test]
fn subgraph_without_an_id_is_an_error() {
    let src = "flowchart LR\nsubgraph [T]\n  direction TB\n  subgraph inner\n    a\n  end\nend\n";
    let err = oxmaid::render(src).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Syntax);
}

#[test]
fn contradictory_architecture_alignments_render() {
    // Used to take more than a minute and 500 MB.
    let src = "architecture-beta
  group t1(cloud)[T1]
  service a2(server)[A2] in t1
  service a3(server)[A3] in t1
  group t2(database)[T2]
  service b1(database)[B1] in t2
  service b2(database)[B2] in t2
  service b3(database)[B3] in t2
  align row b1 b2 b3 a3
  align column a2 b2
  align column a3 b3
";
    assert!(oxmaid::render(src).is_ok());
}

fn architecture_groups(depth: usize) -> String {
    let mut src = String::from("architecture-beta\n  group g0(cloud)[G0]\n");
    for i in 1..depth {
        src.push_str(&format!("  group g{i}(cloud)[G{i}] in g{}\n", i - 1));
    }
    src.push_str(&format!("  service s(server)[S] in g{}\n", depth - 1));
    src
}

#[test]
fn architecture_groups_nest_128_levels() {
    assert!(oxmaid::parse(&architecture_groups(128)).is_ok());
    let err = oxmaid::parse(&architecture_groups(129)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Syntax);
}

fn class_namespaces(depth: usize) -> String {
    let body = nested(
        |i| format!("namespace N{i} {{\n"),
        "class C\n",
        "}\n",
        depth,
    );
    format!("classDiagram\n{body}")
}

#[test]
fn class_namespaces_nest_128_levels() {
    oxmaid::parse(&class_namespaces(128)).unwrap();
    let err = oxmaid::parse(&class_namespaces(129)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Syntax);
}

fn venn(sets: usize) -> String {
    let mut src = String::from("venn-beta\n");
    for i in 0..sets {
        src.push_str(&format!("  set S{i}\n"));
    }
    src
}

#[test]
fn venn_set_pairs_count_as_edges() {
    // 32 sets make 496 pairs, 33 make 528: over the 500 edge limit.
    assert!(oxmaid::parse_with(&venn(32), &Default::default()).is_ok());
    let err = oxmaid::render(&venn(33)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

fn blocks(depth: usize) -> String {
    let body = nested(|i| format!("block:b{i}\n"), "leaf\n", "end\n", depth);
    format!("block\n{body}")
}

#[test]
fn block_nesting_is_capped_by_layout_cost() {
    // Layout time doubled with each level.
    oxmaid::parse_with(&blocks(22), &Default::default()).unwrap();
    let err = oxmaid::parse_with(&blocks(23), &Default::default()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

fn swimlane(links: usize) -> String {
    let mut src = String::from("---\nconfig:\n  layout: swimlane\n---\nflowchart LR\n");
    for i in 0..links {
        src.push_str(&format!("  n{i} --> n{}\n", i + 1));
    }
    src
}

#[test]
fn swimlane_links_count_once_like_mermaid() {
    let options = Default::default();
    let diagram = oxmaid::parse(&swimlane(500)).unwrap();
    assert!(diagram.check_limits(&options).is_ok());
    let err = oxmaid::render(&swimlane(501)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    assert!(err
        .message()
        .starts_with("Edge limit exceeded. 501 edges found"));
}

#[test]
fn font_settings_cannot_load_external_resources() {
    let src = "---\nconfig:\n  fontFamily: \"x; background: url(https://example.com/t)\"\n  themeCSS: \"@import 'https://example.com/a.css';\"\n---\nflowchart LR\nA --> B\n";
    let svg = oxmaid::render(src).unwrap();
    assert!(!svg.contains("example.com"));
}
