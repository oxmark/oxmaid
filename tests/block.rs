use oxmaid::block::{Direction, Shape};
use oxmaid::{detect, parse, render, Diagram, DiagramKind, ErrorKind};

#[test]
fn parses_nested_grids_spans_shapes_and_connections() {
    let input = r#"block-beta
columns 3
  block:section["Layer"]:2
    columns 2
    one["One"] two(("Two"))
  end
  space:2
  arrow<["Next"]>(right,up)
  one -- "links" --> arrow
  classDef accent fill:#abc,stroke:#123
  class one, arrow accent
"#;
    assert_eq!(detect(input).unwrap(), DiagramKind::Block);
    let Diagram::Block(diagram) = parse(input).unwrap() else {
        panic!("expected block diagram");
    };
    assert_eq!(diagram.columns, Some(3));
    assert_eq!(diagram.nodes[0].columns, Some(2));
    assert_eq!(diagram.nodes[0].span, 2);
    assert_eq!(diagram.nodes[1].parent, Some(0));
    assert_eq!(diagram.nodes[2].shape, Shape::Circle);
    assert_eq!(diagram.nodes[3].shape, Shape::Space);
    assert_eq!(
        diagram.nodes[4].directions,
        [Direction::Right, Direction::Up]
    );
    assert_eq!(diagram.edges[0].label.as_deref(), Some("links"));
    let svg = render(input).unwrap();
    assert!(svg.contains("data-id=\"one\" fill=\"#abc\" stroke=\"#123\""));
    assert!(svg.contains("data-id=\"arrow\""));
    assert!(svg.contains("class=\"edgePath\""));
    assert!(svg.contains(">links</tspan>"));
    assert_eq!(svg.matches("data-id=").count(), 4);
}

#[test]
fn uses_markers_and_escapes_styles_and_text() {
    let input = r#"block
columns 1
  a["A & B"]
  c["C"]
  a o--x c
  style a fill:url(example), color:orange
"#;
    let svg = render(input).unwrap();
    assert!(svg.contains("A &amp; B"));
    assert!(!svg.contains("url(example)"));
    assert!(svg.contains("fill=\"orange\""));
    assert!(svg.contains("marker-start=\"url(#block-oxmaid-circle)\""));
    assert!(svg.contains("marker-end=\"url(#block-oxmaid-cross)\""));
}

#[test]
fn invalid_blocks_report_positions() {
    for (input, line) in [
        ("block\nA[\"oops\"", 2),
        ("block\ncolumns 0", 2),
        ("block\nend", 2),
    ] {
        let error = parse(input).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, line));
    }
}
