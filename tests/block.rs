#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::block::Direction;
use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

fn block(input: &str) -> oxmaid::block::Block {
    let Diagram::Block(diagram) = parse(input).unwrap() else {
        panic!("expected block diagram");
    };
    diagram
}

#[test]
fn parses_nested_grids_spans_shapes_and_connections() {
    let input = r#"block-beta
columns 3
  block:section:2
    columns 2
    one["One"] two(("Two"))
  end
  space:2
  arrow<["Next"]>(right, up)
  one -- "links" --> arrow
  classDef accent fill:#abc,stroke:#123
  class one,arrow accent
"#;
    assert_eq!(detect(input).unwrap(), DiagramKind::Block);
    let diagram = block(input);
    let root = &diagram.nodes[diagram.root];
    assert_eq!(root.columns, Some(3.0));
    let section = diagram.block("section").unwrap();
    assert_eq!(section.kind, "composite");
    assert_eq!(section.columns, Some(2.0));
    assert_eq!(section.width_in_columns, Some(2.0));
    let children: Vec<&str> = section
        .children
        .iter()
        .map(|&i| diagram.nodes[i].id.as_str())
        .collect();
    assert_eq!(children, ["one", "two"]);
    assert_eq!(diagram.block("two").unwrap().kind, "circle");
    // `space:2` becomes two space blocks between the composite and the arrow.
    let kinds: Vec<&str> = root
        .children
        .iter()
        .map(|&i| diagram.nodes[i].kind.as_str())
        .collect();
    assert_eq!(kinds, ["composite", "space", "space", "block_arrow"]);
    assert_eq!(
        diagram.block("arrow").unwrap().arrow_directions(),
        [Direction::Right, Direction::Up]
    );
    assert_eq!(diagram.edges[0].id, "1-one-arrow");
    assert_eq!(diagram.edges[0].label.as_deref(), Some("links"));
    assert_eq!(diagram.block("one").unwrap().classes, ["accent"]);

    let svg = render(input).unwrap();
    assert!(svg.contains(r#"<g class="node accent flowchart-label" id="oxmaid-one""#));
    assert!(svg.contains(r#"<span class="edgeLabel"><p>links</p></span>"#));
    assert!(svg.contains(r#"class="label" data-id="1-one-arrow""#));
    assert!(svg.contains(r#".accent&gt;*{fill:rgb(170, 187, 204)!important;"#));
}

#[test]
fn edges_use_mermaids_markers_and_text_is_escaped() {
    let input = r#"block
columns 1
  a["A & B"]
  c["C"]
  a <--x c
  style a fill:#f00,color:orange
"#;
    let svg = render(input).unwrap();
    assert!(svg.contains("<p>A &amp; B</p>"));
    assert!(svg.contains(r#"style="fill:#f00 !important""#));
    assert!(svg.contains(r#"<g class="label" style="color:orange !important""#));
    assert!(svg.contains(r#"marker-start="url(#oxmaid_block-pointStart)""#));
    assert!(svg.contains(r#"marker-end="url(#oxmaid_block-crossEnd)""#));
}

#[test]
fn labels_cannot_inject_markup() {
    let svg = render("block\na[\"<script>alert(1)</script><b>x</b>\"]").unwrap();
    assert!(!svg.contains("<script"));
    assert!(!svg.contains("<b>"));
    let svg =
        render("block\nclassDef c fill:red;}</style><script>x</script>\nclass a c\na").unwrap();
    assert!(!svg.contains("<script"));
}

#[test]
fn invalid_blocks_report_positions() {
    for (input, line) in [("block\nA[\"oops\"", 2), ("block\nend", 2)] {
        let error = parse(input).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, line));
    }
}

#[test]
fn viewport_covers_blocks_edges_and_labels() {
    let view_box = |svg: &str| {
        let raw = svg
            .split_once(r#"viewBox=""#)
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        raw.split_whitespace()
            .map(|n| n.parse::<f64>().unwrap())
            .collect::<Vec<_>>()
    };
    // Two 40px-high blocks side by side, plus a 5px margin.
    let svg = render("block-beta\n  a\n  b\n  a --- b").unwrap();
    assert_eq!(view_box(&svg), [-5.0, -25.0, 99.8125, 50.0]);
    let label = render("block\nA\nspace\nA -- \"apa\" --> E").unwrap();
    let bounds = view_box(&label);
    assert!(bounds[2] > 140.0, "{bounds:?}");
    // A self-loop still renders.
    assert!(render("block\na[\"A\"]\na --> a").is_ok());
}

#[test]
fn distinct_block_prefixes_keep_svg_ids_distinct() {
    let mut seen = std::collections::HashSet::new();
    for name in [
        "ops.team",
        "ops_team",
        "ops team",
        "_oxmaid_6f7073207465616d",
    ] {
        let options = oxmaid::RenderOptions {
            id_prefix: name.into(),
            ..oxmaid::RenderOptions::mermaid12()
        };
        let svg = oxmaid::render_with("block\na[\"A\"] b[\"B\"]\na --> b", &options).unwrap();
        let marker = svg
            .split_once(r#"marker-end="url(#"#)
            .unwrap()
            .1
            .split_once(')')
            .unwrap()
            .0;
        assert!(svg.contains(&format!(r#"<marker id="{marker}""#)));
        assert!(
            seen.insert(marker.to_owned()),
            "duplicate arrow marker for {name}"
        );
    }
}
