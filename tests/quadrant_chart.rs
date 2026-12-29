#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

#[test]
fn renders_quadrants_axis_labels_and_points_at_mermaid_coordinates() {
    let input = "quadrantChart\ntitle Team matrix\nx-axis Low --> High\ny-axis Small --> Big\nquadrant-1 Plan\nPoint: [0.25, 0.75]";
    assert_eq!(detect(input).unwrap(), DiagramKind::Quadrant);
    let Diagram::Quadrant(chart) = parse(input).unwrap() else {
        panic!("expected quadrant chart");
    };
    assert_eq!(chart.x_axis, ["Low", "High"]);
    assert_eq!(chart.y_axis, ["Small", "Big"]);
    assert_eq!(chart.points[0].label, "Point");
    let svg = render(input).unwrap();
    assert!(svg.contains("viewBox=\"0 0 500 500\""));
    assert!(svg.contains("<rect x=\"263\" y=\"45\" width=\"232\" height=\"212\""));
    assert!(svg.contains("<circle cx=\"147\" cy=\"151\" r=\"5\""));
    assert!(svg.contains("translate(147, 479) rotate(0)\">Low</text>"));
    assert!(svg.contains("translate(5, 363) rotate(-90)\">Small</text>"));
    assert_eq!(svg.matches("<line ").count(), 6);
}

#[test]
fn applies_class_then_inline_styles_and_escapes_labels() {
    let input = r##"---
title: Matrix
config:
  quadrantChart:
    chartWidth: 620
    useMaxWidth: false
---
quadrantChart
accTitle: A & B
accDescr {
  Text & notes
}
classDef bubble radius: 12, color: #aabbcc, stroke-width: 3px
"A&B <tag>":::bubble: [0, 1] radius: 7, stroke-color: #fed
"##;
    let svg = render(input).unwrap();
    assert!(svg.contains("<title id=\"chart-title-oxmaid\">A &amp; B</title>"));
    assert!(svg.contains("<desc id=\"chart-desc-oxmaid\">Text &amp; notes</desc>"));
    assert!(svg.contains(
        "width=\"620\" xmlns=\"http://www.w3.org/2000/svg\" height=\"500\" viewBox=\"0 0 620 500\""
    ));
    assert!(svg.contains("r=\"7\" fill=\"#aabbcc\" stroke=\"#fed\" stroke-width=\"3px\""));
    assert!(svg.contains("A&amp;amp;B </text>"));
    assert!(!svg.contains("&lt;tag&gt;"));
}

#[test]
fn rejects_invalid_coordinates_and_styles() {
    for input in [
        "quadrantChart\nA: [1.5, 0]",
        "quadrantChart\nA: [0, -1]",
        "quadrantChart\nA: [0, 1, 0]",
        "quadrantChart\nA: [0, 1] stroke-width: 1em",
        "quadrantChart\nA: [0, 1] color: url(x)",
    ] {
        let error = parse(input).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, 2));
    }
}

#[test]
fn decodes_quadrant_point_entities() {
    let svg = render("quadrantChart\nA #amp; B: [0.2, 0.7]; \"C #35; D\": [0.4, 0.6]").unwrap();
    assert!(svg.contains(">A &amp; B</text>"));
    assert!(svg.contains(">C # D</text>"));
    assert!(!svg.contains("#amp;"));
    assert!(!svg.contains("#35;"));

    let input = "quadrantChart\nclassDef a color:#abc; A:::a: [0.2, 0.7]";
    assert!(render(input).unwrap().contains("fill=\"#abc\""));
}

#[test]
fn accepts_quadrant_description_brace_on_next_line() {
    let input = "quadrantChart\naccDescr\n\n%% metadata\n{\nQuarter one\n}\nA: [0.2, 0.3]";
    let svg = render(input).unwrap();
    assert!(svg.contains("<desc id=\"chart-desc-oxmaid\">Quarter one</desc>"));
    assert!(svg.contains(">A</text>"));
    assert!(parse("quadrantChart\naccDescr\nA: [0.2, 0.3]").is_err());
}
