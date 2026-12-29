#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::architecture::{AlignmentDirection, Direction, Icon};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

const SERVICES: &str = r#"architecture-beta title Layout
accTitle: Metadata
accDescr { Line one
  Line two }
group api(cloud)[API]
service db(database)[Database] in api
service disk1(disk)[Storage] in api
service disk2(disk)[Storage] in api
service server(server)[Server] in api
db:L -- R:server
disk1:T -- B:server
disk2:T -- B:db"#;

#[test]
fn parses_services_junctions_groups_and_directional_edges() {
    let src = r#"architecture-beta title Data plane
service cache(database)[Cache] in private-net
group parent(cloud)[Network]
group private-net['Private [network]'] in parent
service frontend "FE" ["Frontend \"gateway\""] in parent
junction router in private-net
frontend{group}:R <-[Request]-> L:router{group}
router:B--T:cache
accTitle: A   topology
accDescr { Two networks
  One route }"#;
    assert_eq!(detect(src).unwrap(), DiagramKind::Architecture);
    let Diagram::Architecture(chart) = parse(src).unwrap() else {
        panic!("expected Architecture diagram")
    };
    assert_eq!(chart.title.as_deref(), Some("Data plane"));
    assert_eq!(chart.acc_title.as_deref(), Some("A topology"));
    assert_eq!(chart.acc_descr.as_deref(), Some("Two networks\nOne route"));
    assert_eq!(chart.groups[1].parent.as_deref(), Some("parent"));
    assert_eq!(chart.groups[1].title.as_deref(), Some("Private [network]"));
    assert_eq!(chart.services[0].icon, Some(Icon::Named("database".into())));
    assert_eq!(chart.services[1].icon, Some(Icon::Text("FE".into())));
    assert_eq!(
        chart.services[1].title.as_deref(),
        Some("Frontend \"gateway\"")
    );
    assert_eq!(chart.junctions[0].parent.as_deref(), Some("private-net"));
    assert_eq!(chart.edges[0].title.as_deref(), Some("Request"));
    assert!(chart.edges[0].from.group && chart.edges[0].to.group);
    assert!(chart.edges[0].from.arrow && chart.edges[0].to.arrow);
    assert_eq!(chart.edges[0].from.direction, Direction::Right);
    assert_eq!(chart.edges[1].from.direction, Direction::Bottom);
    assert_eq!(chart.edges[1].to.direction, Direction::Top);
}

#[test]
fn draws_builtin_icons_and_group_outline_in_the_reference_layout() {
    let svg = render(SERVICES).unwrap();
    assert!(
        svg.contains("role=\"graphics-document document\" aria-roledescription=\"architecture\"")
    );
    assert!(svg.contains(">Metadata</title>"));
    assert!(svg.contains(">Line one\nLine two</desc>"));
    assert_eq!(svg.matches("class=\"architecture-service\"").count(), 4);
    assert_eq!(svg.matches("class=\"edge\"").count(), 3);
    assert_eq!(svg.matches("viewBox=\"0 0 80 80\"").count(), 5);
    assert!(svg.contains("id=\"oxmaid-group-api\""));
    assert!(svg.contains("stroke-dasharray:8;"));
    assert!(svg.contains(">API</tspan>"));
    assert!(svg.contains("fill: #087ebf;"));
    assert!(svg.contains("m20,57.86"));
    assert!(!svg.contains(">Layout</tspan>"));
    let (sx, sy) = position(&svg, "server");
    let (dx, dy) = position(&svg, "db");
    let (x1, y1) = position(&svg, "disk1");
    let (x2, y2) = position(&svg, "disk2");
    assert!(sx < dx && sy < y1);
    assert_eq!(sy, dy);
    assert_eq!(sx, x1);
    assert_eq!(dx, x2);
    assert_eq!(y1, y2);
}

#[test]
fn keeps_row_and_column_order_and_centers_shared_ports() {
    let src = "architecture-beta\nservice a[Alpha]\nservice b[Beta]\nservice c[Gamma]\nservice d[Delta]\na:B --> T:d\nb:B --> T:d\nc:B --> T:d\nalign row a b c\nalign column b d";
    let Diagram::Architecture(chart) = parse(src).unwrap() else {
        panic!("expected Architecture diagram")
    };
    assert_eq!(chart.alignments[0].direction, AlignmentDirection::Row);
    assert_eq!(chart.alignments[1].direction, AlignmentDirection::Column);
    let svg = render(src).unwrap();
    let (ax, ay) = position(&svg, "a");
    let (bx, by) = position(&svg, "b");
    let (cx, cy) = position(&svg, "c");
    let (dx, dy) = position(&svg, "d");
    assert!(ax < bx && bx < cx && by < dy);
    assert_eq!(ay, by);
    assert_eq!(by, cy);
    assert_eq!(bx, dx);
    assert_eq!(svg.matches("class=\"arrow\"").count(), 3);
}

#[test]
fn clips_group_boundary_edges_and_bends_between_perpendicular_ports() {
    let src = r#"architecture-beta
 group outer(cloud)[Web]
 group child(database)[Storage]
 service a(server)[API] in outer
 junction hub in child
 service b(disk)[Bucket] in child
 a{group}:R <-[Supports]-> L:hub{group}
 hub:B -- L:b"#;
    let svg = render(src).unwrap();
    let [start, midpoint, end] = route(&svg, "a_hub");
    assert!(start.0 < end.0);
    assert_eq!(start.1, midpoint.1);
    assert_eq!(midpoint.1, end.1);
    // `{group}` endpoints move out by the group padding plus 4.
    let (ax, _) = position(&svg, "a");
    assert!((start.0 - (ax + 80.0 + 44.0)).abs() < 1e-9);
    assert!(end.0 > group_edge(&svg, "child", false));
    // Mermaid bends perpendicular edges through a cytoscape segment point.
    let [start, _, end] = route(&svg, "hub_b");
    assert!(start.1 < end.1);
    assert_eq!(svg.matches("class=\"arrow\"").count(), 2);
    assert!(svg.contains("class=\"architecture-junction\""));
    assert!(svg.contains(">Supports</tspan>"));
}

#[test]
fn honors_size_theme_and_uses_safe_fallbacks_for_unknown_icons() {
    let src = r#"---
config:
  theme: dark
  architecture:
    iconSize: 50
    padding: 20
    useMaxWidth: false
    idealEdgeLengthMultiplier: 2
  themeVariables:
    archEdgeColor: '#91d'
    archGroupBorderColor: 'url(test)'
---
architecture-beta
accTitle: A & B
group __proto__[Works]
service a(vendor:missing)[Unknown icon] in __proto__
service b '<script> & X' [Literal <tag>]
a:R --> L:b"#;
    let opts = RenderOptions {
        id_prefix: "example\" <id>".into(),
        ..RenderOptions::mermaid12()
    };
    let svg = render_with(src, &opts).unwrap();
    assert!(svg.contains("id=\"example&quot; &lt;id&gt;\""));
    assert!(svg.contains(">A &amp; B</title>"));
    assert!(svg.contains("width=\"50\" height=\"50\" viewBox=\"0 0 80 80\""));
    assert!(svg.contains(">?</tspan>"));
    assert!(svg.contains("class=\"node-icon-text\""));
    // `sanitizeText` drops the script element of the icon text.
    assert!(!svg.contains("<script"));
    assert!(svg.contains("&lt;tag&gt;") && svg.contains("Literal"));
    assert!(render(src).unwrap().contains("stroke:#91d;"));
    assert!(!svg.contains("width=\"100%\""));
    assert_eq!(render_with(src, &opts).unwrap(), svg);
}

#[test]
fn rejects_invalid_architecture_statements_and_references() {
    let source = [
        "service a in missing",
        "group child in parent\ngroup parent",
        "group g\nservice g",
        "service a\njunction a",
        "service a\nservice b\na:X -- R:b",
        "service a\nservice b\na:R -broken- L:b",
        "group g\nservice a\ng:R -- L:a",
        "group g\nservice a in g\nservice b in g\na{group}:R -- L:b",
        "service a\nalign row a a",
        "service a\nalign column a",
        "service a\nalign column a missing",
        "service a []",
        "service L(internet)",
    ];
    for body in source {
        let err = parse(&format!("architecture-beta\n{body}")).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax, "{body}");
        assert!(err.line() >= 2);
    }
}

fn position(svg: &str, id: &str) -> (f64, f64) {
    let after = svg
        .split_once(&format!("id=\"oxmaid-service-{id}\""))
        .unwrap()
        .1;
    let coords = after
        .split_once("transform=\"translate(")
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0;
    pair(coords)
}

fn route(svg: &str, ids: &str) -> [(f64, f64); 3] {
    let before = svg
        .split_once(&format!("id=\"oxmaid-L_{ids}_0\""))
        .unwrap()
        .0;
    let path = before
        .rsplit_once("<path d=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let mut points = path
        .split(['M', 'L'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(pair);
    std::array::from_fn(|_| points.next().unwrap())
}

fn pair(s: &str) -> (f64, f64) {
    let (a, b) = s.split_once(',').unwrap();
    (a.trim().parse().unwrap(), b.trim().parse().unwrap())
}

fn group_edge(svg: &str, id: &str, right: bool) -> f64 {
    let after = svg
        .split_once(&format!("id=\"oxmaid-group-{id}\""))
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .0;
    let attr = |name| -> f64 {
        after
            .split_once(name)
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .parse()
            .unwrap()
    };
    attr("x=\"") + if right { attr("width=\"") } else { 0.0 }
}

#[test]
fn zero_padding_contains_architecture_arrowheads() {
    for side in ["L", "R", "T", "B"] {
        let source = format!(
            "---\nconfig:\n  architecture:\n    padding: 0\n---\narchitecture-beta\nservice a(server)\nservice b(server)\na:{side}<-->{side}:b"
        );
        let svg = render(&source).unwrap();
        let viewbox = svg
            .split_once("viewBox=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        let viewbox: Vec<f64> = viewbox
            .split_whitespace()
            .map(|part| part.parse().unwrap())
            .collect();
        let mut arrows = 0;
        for polygon in svg.split("<polygon ").skip(1) {
            let tag = polygon.split_once('>').unwrap().0;
            if !tag.contains("class=\"arrow\"") {
                continue;
            }
            arrows += 1;
            let pair = |text: &str| {
                let (x, y) = text.split_once(',').unwrap();
                (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
            };
            let points = tag
                .split_once("points=\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            let offset = tag
                .split_once("translate(")
                .unwrap()
                .1
                .split(')')
                .next()
                .unwrap();
            let (dx, dy) = pair(offset);
            for (x, y) in points.split_whitespace().map(pair) {
                let (x, y) = (dx + x, dy + y);
                assert!(
                    x >= viewbox[0] - 1e-9 && x <= viewbox[0] + viewbox[2] + 1e-9,
                    "{tag} outside {viewbox:?}"
                );
                assert!(
                    y >= viewbox[1] - 1e-9 && y <= viewbox[1] + viewbox[3] + 1e-9,
                    "{tag} outside {viewbox:?}"
                );
            }
        }
        assert_eq!(arrows, 2);
    }
}
