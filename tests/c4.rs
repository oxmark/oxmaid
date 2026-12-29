#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::c4::{BoundaryKind, ElementKind, Kind, RelationshipKind, Shape};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn c4_recognizes_each_header() {
    for (header, expected) in [
        ("C4Context", Kind::Context),
        ("C4Container", Kind::Container),
        ("C4Component", Kind::Component),
        ("C4Dynamic", Kind::Dynamic),
        ("C4Deployment", Kind::Deployment),
    ] {
        let source = format!("{header}\nSystem(app, \"App\")");
        assert_eq!(detect(&source).unwrap(), DiagramKind::C4);
        let Diagram::C4(chart) = parse(&source).unwrap() else {
            panic!("expected a C4 diagram");
        };
        assert_eq!(chart.kind, expected);
        assert_eq!(chart.elements[0].label, "App");
    }
}

#[test]
fn c4_keeps_nested_deployment_nodes_and_typed_elements() {
    let input = r#"C4Deployment
title Production
accDescr {
A production diagram
  with one data store.
}
Deployment_Node(cloud, "Cloud", "AWS") {
    Node_L(machine, "Machine", "Linux") {
        ContainerDb_Ext(store, "Data", "PostgreSQL", $descr="Current, historical data", $tags="storage", $link="https://example.test")
    }
}
ComponentQueue(events, "Events", "AMQP")
BiRel(events, cloud, "Connects")
"#;
    let Diagram::C4(chart) = parse(input).unwrap() else {
        panic!("expected a C4 diagram");
    };
    assert_eq!(chart.title.as_deref(), Some("Production"));
    assert_eq!(
        chart.acc_descr.as_deref(),
        Some("A production diagram\nwith one data store.")
    );
    assert_eq!(chart.boundaries[1].boundary.as_deref(), Some("cloud"));
    assert_eq!(chart.boundaries[1].kind, BoundaryKind::DeploymentLeft);
    assert_eq!(chart.elements[0].kind, ElementKind::Container);
    assert_eq!(chart.elements[0].shape, Shape::Database);
    assert!(chart.elements[0].external);
    assert_eq!(chart.elements[0].boundary.as_deref(), Some("machine"));
    assert_eq!(chart.elements[0].attributes["techn"], "PostgreSQL");
    assert_eq!(
        chart.elements[0].attributes["descr"],
        "Current, historical data"
    );
    assert_eq!(chart.elements[0].attributes["link"], "https://example.test");
    assert_eq!(chart.elements[1].shape, Shape::Queue);
    assert_eq!(chart.relationships[0].kind, RelationshipKind::Both);
    let svg = Diagram::C4(chart).to_svg(&RenderOptions::mermaid12());
    // Mermaid 12.3's output: deployment nodes draw solid boundaries, a
    // queue is a horizontal cylinder and a database a vertical one.
    assert!(svg.contains(r##"<rect x="150" y="315" fill="none" stroke="#444444" width="416" height="370.50733184814453" rx="2.5" ry="2.5" stroke-width="1"></rect>"##));
    assert!(svg.contains(
        r#"<g class="node c4-shape c4-component_queue" id="oxmaid-events"><path d="M0,0"#
    ));
    assert!(svg.contains(r#"<g class="node c4-shape c4-external_container_db c4-external" id="oxmaid-store"><path d="M0,15.835777126099707 a108,15.835777126099707 0,0,0 216,0"#));
    assert!(svg.contains(r#"<tspan class="text-inner-tspan"> historical</tspan>"#));
    assert!(svg.contains(r##"<line x1="273.5221660424186" y1="209" x2="304.2673598276808" y2="315" stroke-width="1" stroke="#444444" marker-end="url(#oxmaid-arrowhead)" marker-start="url(#oxmaid-arrowend)" style="fill: none;"></line>"##));
}

#[test]
fn c4_applies_grid_settings_and_explicit_shape_overrides() {
    let input = r##"---
config:
  c4:
    useMaxWidth: false
---
C4Context
title Grid
System(a, "A")
System(b, "B")
System(c, "C")
System(d, "D")
UpdateLayoutConfig($c4ShapeInRow="2", $c4BoundaryInRow="1")
UpdateElementStyle(a, $bgColor="#AA3344", $borderColor="#55AA22")
UpdateElementStyle(d, $shape="database")
"##;
    let Diagram::C4(chart) = parse(input).unwrap() else {
        panic!("expected a C4 diagram");
    };
    assert_eq!(chart.layout.shapes_in_row, Some(2));
    assert_eq!(chart.layout.boundaries_in_row, Some(1));
    let svg = Diagram::C4(chart).to_svg(&RenderOptions::mermaid12());
    assert!(svg
        .contains(r#"width="832" xmlns="http://www.w3.org/2000/svg" height="548.5073318481445""#));
    assert!(svg.contains(r#"<g transform="translate(258, 203)">"#));
    assert!(svg.contains(r#"<g transform="translate(258, 375)">"#));
    assert!(svg.contains(r##"style="fill:#AA3344 !important;stroke:#55AA22 !important;rx:12px !important;ry:12px !important""##));
    assert!(svg.contains(r#"id="oxmaid-d"><path d="M0,15.835777126099707"#));
}

#[test]
fn c4_renders_dynamic_numbering_back_arrows_and_style_offsets() {
    let diagram = r#"C4Dynamic
Person(person, "User")
System(app, "Service", $sprite="queue")
RelIndex(50, person, app, "Request", "HTTPS")
Rel_Back(app, person, "Response")
UpdateRelStyle(person, app, $textColor="red", $lineColor="blue", $offsetX="14", $offsetY="-20")
"#;
    let Diagram::C4(chart) = parse(diagram).unwrap() else {
        panic!("expected a C4 diagram");
    };
    assert_eq!(chart.relationships[0].index.as_deref(), Some("50"));
    assert_eq!(chart.relationships[1].kind, RelationshipKind::Back);
    let svg = Diagram::C4(chart).to_svg(&RenderOptions::mermaid12());
    assert!(svg.contains(">1: Request</tspan>"));
    assert!(svg.contains(">2: Response</tspan>"));
    assert!(svg.contains(">[HTTPS]</tspan>"));
    assert!(svg.contains(r#"stroke="blue""#));
    assert!(svg.contains(r#"fill="red""#));
    assert_eq!(svg.matches("marker-end=").count(), 1);
    assert_eq!(svg.matches("marker-start=").count(), 1);
    assert!(svg.contains(
        r#"<g class="node c4-shape c4-system" id="oxmaid-app"><path d="M0,0
    a6.287425149700599,21 0,0,1 0,-42"#
    ));
}

#[test]
fn c4_rejects_malformed_macros_and_escapes_svg_text() {
    for source in [
        "C4Context",
        "C4Context\nUnknown(a, \"A\")",
        "C4Context\nSystem(a, A)",
        "C4Context\nSystem(a, \"A\", $descr=\"\")",
        "C4Context\nSystem(a, \"A\"",
        "C4Context\nBoundary(b, \"B\") {\n}",
    ] {
        let err = parse(source).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax, "{source}");
        assert!(err.column() > 0);
    }
    let svg = render_with(
        r#"C4Context
accDescr: Things & relationships
System(a, "A & <svg onload=alert(1)>", $link="javascript:alert(1)")
UpdateElementStyle(a, $bgColor="url(https://example.invalid)")
"#,
        &RenderOptions {
            id_prefix: "c4\"safe".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-describedby="chart-desc-c4&quot;safe""#));
    assert!(svg.contains("Things &amp; relationships"));
    assert!(svg.contains(r#"<tspan class="text-inner-tspan"> &amp;</tspan>"#));
    assert!(!svg.contains("onload"));
    assert!(!svg.contains("javascript:"));
    assert!(!svg.contains("example.invalid"));
    assert!(render("C4Context\ntitle Standalone title")
        .unwrap()
        .contains(">Standalone title</text>"));
}
