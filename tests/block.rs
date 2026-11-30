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

#[test]
fn block_viewport_contains_painted_edges_and_labels() {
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
    let label = render(
        r#"block
a["A"] b["B"]
a -- "A long relationship label that exceeds the entire width of this grid" --> b"#,
    )
    .unwrap();
    let bounds = view_box(&label);
    assert!(bounds[0] < -40.0 && bounds[2] > 180.0, "{bounds:?}");
    assert!(
        label
            .split_once(r#"class="edgeLabel""#)
            .unwrap()
            .1
            .matches("<tspan ")
            .count()
            > 1
    );

    let loop_svg = render("block\na[\"A\"]\na --> a").unwrap();
    let bounds = view_box(&loop_svg);
    assert!(bounds[0] + bounds[2] > 54.5, "{bounds:?}");

    let styled =
        render("block\nA[\"Alpha\"]\nclassDef large font-size:32px\nclass A large").unwrap();
    let bounds = view_box(&styled);
    assert!(bounds[2] > 90.0 && bounds[3] > 65.0, "{bounds:?}");
    assert!(styled.contains(r#"font-size="32""#));
}

#[test]
fn named_composites_reserve_a_title_band() {
    let input = r#"block
block:outer["Top<br>Title"]
    block:inner
        leaf["Inside"]
    end
end
style outer font-size:24px"#;
    let svg = render(input).unwrap();
    let piece = |id| {
        let attr = format!(r#"data-id="{id}""#);
        svg.split_once(&attr)
            .unwrap()
            .1
            .split_once("</g>")
            .unwrap()
            .0
    };
    let positions = |piece: &str| {
        piece
            .split(" y=\"")
            .skip(1)
            .map(|attr| attr.split_once('"').unwrap().0.parse::<f64>().unwrap())
            .collect::<Vec<_>>()
    };
    let outer = positions(piece("outer"));
    let inner = positions(piece("inner"));
    let leaf = positions(piece("leaf"));
    assert_eq!(outer.len(), 3);
    assert_eq!(inner.len(), 1, "unlabeled composite reserves no title");
    assert!(outer[2] + 12.0 < inner[0], "{outer:?} / {inner:?}");
    assert!(inner[0] < leaf[0], "{inner:?} / {leaf:?}");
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
            ..Default::default()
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
