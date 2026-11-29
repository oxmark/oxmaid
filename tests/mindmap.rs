use oxmaid::mindmap::Shape;
use oxmaid::{detect, parse, render, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};

#[test]
fn resolves_parentage_from_uneven_indentation() {
    let input = "%% comment\nmindmap\n  root[Main topic]\n      topic(First)\n          leaf\n    topic[Second]\n\t\t\t  child\n";
    assert_eq!(detect(input).unwrap(), DiagramKind::Mindmap);
    let Diagram::Mindmap(map) = parse(input).unwrap() else {
        panic!("expected a Mindmap");
    };
    assert_eq!(map.nodes[0].children, [1, 3]);
    assert_eq!(map.nodes[1].children, [2]);
    assert_eq!(map.nodes[3].children, [4]);
    assert_eq!(map.nodes[2].depth, 2);
    assert_eq!(map.nodes[2].level, 8);
    assert_eq!(map.nodes[3].id, "topic");
    assert_eq!(map.nodes[3].label, "Second");
}

#[test]
fn draws_all_shapes_and_preserves_node_decorations() {
    let input = r#"mindmap
  root((Mind map))
    box["Square [with brackets]"] %% comment
      :::older
      :::highlight selected
      ::icon(fa fa-book)
    round(Rounded)
    sky)Cloud(
    star))Bang((
    hex{{Hexagon}}
    Default
"#;
    let Diagram::Mindmap(map) = parse(input).unwrap() else {
        panic!("expected a Mindmap");
    };
    assert_eq!(
        map.nodes.iter().map(|n| n.shape).collect::<Vec<_>>(),
        [
            Shape::Circle,
            Shape::Square,
            Shape::Rounded,
            Shape::Cloud,
            Shape::Bang,
            Shape::Hexagon,
            Shape::Default
        ]
    );
    assert_eq!(map.nodes[1].label, "Square [with brackets]");
    assert_eq!(map.nodes[1].class.as_deref(), Some("highlight selected"));
    assert_eq!(map.nodes[1].icon.as_deref(), Some("fa fa-book"));
    let svg = render(input).unwrap();
    assert_eq!(svg.matches("class=\"edge section-edge-").count(), 6);
    assert!(svg.contains("<circle"));
    assert!(svg.contains("<polygon"));
    assert!(svg.contains(" 0 0,1 "));
    assert!(svg.contains(" 0 0,0 "));
    assert!(svg.contains("node-line-"));
    assert!(svg.contains("section-0 highlight selected"));
    assert!(svg.contains("<i class=\"fa fa-book\""));
}

#[test]
fn colors_by_structural_depth_and_draws_svg_labels() {
    let input = r#"---
title: Map & guides
config:
  look: neo
  theme: base
  htmlLabels: false
  mindmap:
    colorBy: depth
    useMaxWidth: false
  themeVariables:
    cScale1: '#abc123'
    cScale2: '#05f'
---
mindmap
  root
        A
         A1["`**Bold** and *italic*`"]
   B
     B1
"#;
    let options = RenderOptions {
        id_prefix: "mind".into(),
        ..RenderOptions::default()
    };
    let svg = render_with(input, &options).unwrap();
    assert_eq!(svg.matches("mindmap-node section-0").count(), 2);
    assert_eq!(svg.matches("mindmap-node section-1").count(), 2);
    assert_eq!(svg.matches("fill=\"#abc123\"").count(), 2);
    assert_eq!(svg.matches("fill=\"#05f\"").count(), 2);
    assert!(svg.contains("edge-depth-7"));
    assert!(svg.contains("<title id=\"mind-title\">Map &amp; guides</title>"));
    assert!(svg.contains("font-weight=\"bold\">Bold</tspan>"));
    assert!(svg.contains("font-style=\"italic\"> italic</tspan>"));
    assert!(!svg.contains("<foreignObject"));
    assert!(!svg.contains("width=\"100%\""));
}

#[test]
fn tidy_tree_places_first_level_on_both_sides_of_the_root() {
    let input =
        "%%{init: {layout: 'tidy-tree'}}%%\nmindmap\n  r[Root]\n   A\n    A1\n   B\n    B1\n";
    let svg = render(input).unwrap();
    let x = |i| {
        let node = format!("id=\"oxmaid-node_{i}\"");
        svg.split_once(&node)
            .unwrap()
            .1
            .split_once("translate(")
            .unwrap()
            .1
            .split_once(',')
            .unwrap()
            .0
            .parse::<f64>()
            .unwrap()
    };
    assert!(x(2) < x(1) && x(1) < x(0));
    assert!(x(0) < x(3) && x(3) < x(4));
    assert!(svg.contains("data-from=\"1\" data-to=\"2\""));
    assert!(svg.contains("data-from=\"3\" data-to=\"4\""));
}

#[test]
fn handles_header_variants_syntax_errors_and_xml_escaping() {
    assert!(matches!(parse("mindmap Root"), Ok(Diagram::Mindmap(_))));
    let Diagram::Mindmap(map) = parse("mindmap世界").unwrap() else {
        panic!("expected a Mindmap");
    };
    assert_eq!(map.nodes[0].label, "世界");
    let Diagram::Mindmap(empty) = parse("mindmap\n").unwrap() else {
        panic!("expected an empty Mindmap");
    };
    assert!(empty.nodes.is_empty());
    assert!(matches!(
        parse("mindmap%% note\n root"),
        Ok(Diagram::Mindmap(_))
    ));
    for (source, line) in [
        ("mindmap\n    Root\n    Other", 3),
        ("mindmap\n  :::orphan\n  Root", 2),
        ("mindmap\n  Root[", 2),
        ("mindmap\n  Root[]\n", 2),
        ("mindmap\n  Root\n    mindmap[Reserved]", 3),
        ("mindmap\n  Root\n    leaf[Label]:::inline", 3),
    ] {
        let err = parse(source).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax);
        assert_eq!(err.line(), line, "{source}");
    }
    let svg = render(
        r#"mindmap
  root["A <img id=surprise> & B"]
    :::foo" onload="ignored
    ::icon(fa" onclick="ignored)
"#,
    )
    .unwrap();
    assert!(svg.contains("&lt;img"));
    assert!(!svg.contains("<img"));
    assert!(!svg.contains(" onload=\""));
    assert!(!svg.contains(" onclick=\""));
}
