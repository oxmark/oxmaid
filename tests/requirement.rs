#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::flowchart::Direction;
use oxmaid::requirement::{RelationshipType, RequirementType, Risk, Verification};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn parses_requirement_and_element_fields_and_first_occurrences() {
    let source = r#"requirementDiagram%% comment
direction LR
functionalRequirement "User entry" {
    id: 2.1
    text: "A property with a : colon"
    text: ignored
    risk: HIGH
    verifyMethod: Inspection
}
element Controller {
    type: simulation
    docRef: folder/controller
}
"User entry" <- satisfies - Controller"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::Requirement);
    let Diagram::Requirement(model) = parse(source).unwrap() else {
        panic!("expected requirements");
    };
    assert_eq!(model.direction, Direction::LeftRight);
    let req = &model.requirements[0];
    assert_eq!(req.name, "User entry");
    assert_eq!(req.kind, RequirementType::Functional);
    assert_eq!(req.id.as_deref(), Some("2.1"));
    assert_eq!(req.text.as_deref(), Some("A property with a : colon"));
    assert_eq!(req.risk, Some(Risk::High));
    assert_eq!(req.verification, Some(Verification::Inspection));
    assert_eq!(
        model.elements[0].doc_ref.as_deref(),
        Some("folder/controller")
    );
    assert_eq!(model.relationships[0].source, "Controller");
    assert_eq!(model.relationships[0].target, "User entry");
    assert_eq!(model.relationships[0].kind, RelationshipType::Satisfies);
}

#[test]
fn renders_all_relationship_labels_and_markers() {
    let source = r#"requirementDiagram
requirement R {
}
interfaceRequirement S {
}
R - contains -> S
R - copies -> S
R - derives -> S
R - satisfies -> S
R - verifies -> S
R - refines -> S
R - traces -> S
R - contains -> R"#;
    let svg = render(source).unwrap();
    for name in [
        "contains",
        "copies",
        "derives",
        "satisfies",
        "verifies",
        "refines",
        "traces",
    ] {
        assert!(svg.contains(&format!("&lt;&lt;{name}&gt;&gt;")), "{name}");
    }
    assert_eq!(svg.matches("relationshipLine\"").count(), 8);
    assert_eq!(
        svg.matches("marker-start=\"url(#oxmaid_requirement-requirement_containsStart)\"")
            .count(),
        2
    );
    assert_eq!(
        svg.matches("marker-end=\"url(#oxmaid_requirement-requirement_arrowEnd)\"")
            .count(),
        6
    );
    assert_eq!(
        svg.matches("fill:none;stroke-dasharray: 10,7;;;fill:none;stroke-dasharray: 10,7\"")
            .count(),
        6
    );
    assert_eq!(svg.matches("&lt;&lt;contains&gt;&gt;").count(), 2);
}

#[test]
fn applies_styles_in_source_order() {
    let source = r##"requirementDiagram
designConstraint Control:::pale {
}
physicalRequirement Mount {
}
classDef pale fill:pink, color:navy
class Mount pale
style Control fill:#ddeeff, stroke:blue
Mount:::accent
classDef accent color:red"##;
    let Diagram::Requirement(model) = parse(source).unwrap() else {
        panic!("expected requirements");
    };
    assert_eq!(model.requirements[0].style.classes, ["default", "pale"]);
    assert_eq!(
        model.requirements[1].style.classes,
        ["default", "pale", "accent"]
    );
    assert_eq!(
        model.requirements[0].style.declarations,
        ["fill:pink", "color:navy", "fill:#ddeeff", "stroke:blue"]
    );
    let svg = render(source).unwrap();
    assert!(svg.contains("fill:#ddeeff !important;stroke:blue !important"));
    assert!(svg.contains("color:red !important"));
    assert!(svg.contains("&lt;&lt;Design Constraint&gt;&gt;"));
    assert!(svg.contains("&lt;&lt;Physical Requirement&gt;&gt;"));
}

#[test]
fn applies_title_accessibility_and_svg_labels() {
    let source = r#"---
title: Design & review
config:
  htmlLabels: false
  layout: dagre
  look: classic
  theme: default
  state:
    useMaxWidth: false
---
requirementDiagram
accTitle: A & B
accDescr {
  First line
  Second line
}
performanceRequirement "Entry & exit" {
    text: "An **important** _note_ <br> after a break"
}
element Unit {
}
Unit - satisfies -> "Entry & exit""#;
    let svg = render_with(
        source,
        &RenderOptions {
            id_prefix: "sys\"ml".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"id="sys&quot;ml-Entry &amp; exit""#));
    assert!(svg.contains(r#"aria-labelledby="chart-title-sys&quot;ml""#));
    assert!(svg.contains(r#"<title id="chart-title-sys&quot;ml">A &amp; B</title>"#));
    assert!(svg.contains("First line\nSecond line</desc>"));
    assert!(svg.contains(">Design &amp; review</text>"));
    assert!(svg.contains(r#"font-weight="bold"> important</tspan>"#));
    assert!(svg.contains(
        r#"<tspan font-style="italic" class="text-inner-tspan" font-weight="normal"> note</tspan>"#
    ));
    assert!(!svg.contains("<foreignObject"));
    assert!(!svg.contains(r#"width="100%""#));
}

#[test]
fn filters_unsafe_style_and_html_values() {
    let svg = render(
        r#"requirementDiagram
requirement Safe {
    text: "<script>alert(1)</script><img src=x onerror=bad> Text"
}
style Safe fill:url(https://example.test/image.svg), stroke:red"#,
    )
    .unwrap();
    assert!(svg.contains(r#"stroke="red""#));
    assert!(svg.contains("Text"));
    assert!(!svg.contains("<script"));
    assert!(!svg.contains("<img"));
    assert!(!svg.contains("onerror"));
    assert!(!svg.contains("https://example.test"));
}

#[test]
fn rejects_invalid_requirement_syntax() {
    for (source, line, message) in [
        (
            "requirementDiagram\nrequirement R {}",
            2,
            "expected a newline",
        ),
        (
            "requirementDiagram\nrequirement R {\npriority: High\n}",
            3,
            "unknown requirement field",
        ),
        (
            "requirementDiagram\nrequirement R {\nrisk: urgent\n}",
            3,
            "risk must be",
        ),
        (
            "requirementDiagram\nrequirement R {\nverifyMethod: simulation\n}",
            3,
            "verification method",
        ),
        (
            "requirementDiagram\nA - invents -> B",
            2,
            "unknown requirement relationship",
        ),
        ("requirementDiagram\nA - verifies - B", 2, "single arrow"),
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax);
        assert_eq!(error.line(), line);
        assert!(error.message().contains(message), "{error}");
    }
}
