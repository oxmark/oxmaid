use oxmaid::c4::{BoundaryKind, ElementKind, Kind, RelationshipKind, Shape};
use oxmaid::{detect, parse, render, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};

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
    let svg = Diagram::C4(chart).to_svg(&RenderOptions::default());
    assert!(svg.contains(r#"class="c4-boundary c4-deployment-node" data-boundary="cloud""#));
    assert!(svg.contains(r#"data-shape="cylinder""#));
    assert!(svg.contains(r#"data-shape="h-cyl""#));
    assert!(svg.contains("Current, historical data"));
    assert!(svg.contains(r#"marker-start="url(#oxmaid-arrowend)""#));
    assert!(svg.contains(r#"marker-end="url(#oxmaid-arrowhead)""#));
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
    let svg = Diagram::C4(chart).to_svg(&RenderOptions::default());
    assert!(svg.contains(r#"width="832""#));
    assert!(svg.contains(r#"translate(258, 212)"#));
    assert!(svg.contains(r#"translate(258, 388)"#));
    assert!(svg.contains(r##"fill="#AA3344" stroke="#55AA22""##));
    assert!(svg.contains(r#"id="oxmaid-d" data-shape="cylinder""#));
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
    let svg = Diagram::C4(chart).to_svg(&RenderOptions::default());
    assert!(svg.contains(">1: Request</tspan>"));
    assert!(svg.contains(">2: Response</tspan>"));
    assert!(svg.contains(">[HTTPS]</tspan>"));
    assert!(svg.contains(r#"stroke="blue""#));
    assert!(svg.contains(r#"fill="red""#));
    assert_eq!(svg.matches("marker-end=").count(), 1);
    assert_eq!(svg.matches("marker-start=").count(), 1);
    assert!(svg.contains(r#"data-shape="h-cyl""#));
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
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-describedby="chart-desc-c4&quot;safe""#));
    assert!(svg.contains("Things &amp; relationships"));
    assert!(svg.contains("A &amp; &lt;svg onload=alert(1)&gt;"));
    assert!(!svg.contains("javascript:"));
    assert!(!svg.contains("example.invalid"));
    assert!(render("C4Context\ntitle Standalone title")
        .unwrap()
        .contains(">Standalone title</text>"));
}
