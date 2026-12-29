#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::flowchart::Direction;
use oxmaid::state::{NoteSide, StateKind};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

const REGIONS: &str = r#"---
title: Region example
---
stateDiagram-v2
 [*]--> Main
 state "Power" as Main {
   direction LR
   [*]--> Off
   Off --> On: Switch
   --
   [*]--> Save
   state Inner {
      direction BT
      [*]--> A
      A --> [*]
   }
   Save --> Inner
 }
 Main --> [*]"#;

#[test]
fn parses_both_headers_and_mermaid_state_descriptions() {
    for name in ["stateDiagram", "stateDiagram-v2"] {
        assert_eq!(detect(name).unwrap(), DiagramKind::State);
        let src = format!("{name}\n direction LR\n state \"Readable name\" as Foo: another detail\n Foo: last detail\n [*] --> Foo: request: id\n Foo --> [*]");
        let Diagram::State(state) = parse(&src).unwrap() else {
            panic!("expected State diagram")
        };
        assert_eq!(state.direction, Direction::LeftRight);
        assert_eq!(
            state.node("Foo").unwrap().descriptions,
            ["Readable name", " another detail", "last detail"]
        );
        assert_eq!(state.node("root_start").unwrap().kind, StateKind::Start);
        assert_eq!(state.node("root_end").unwrap().kind, StateKind::End);
        assert_eq!(state.transitions[0].label, "request: id");
        assert_eq!(state.nodes[state.transitions[0].to].id, "Foo");
    }
}

#[test]
fn models_composite_direction_and_concurrent_scopes() {
    let Diagram::State(chart) = parse(REGIONS).unwrap() else {
        panic!("expected State diagram")
    };
    let main = chart.nodes.iter().position(|n| n.id == "Main").unwrap();
    let inner = chart.node("Inner").unwrap();
    assert_eq!(inner.kind, StateKind::Composite);
    assert_eq!(inner.direction, Direction::BottomTop);
    let regions: Vec<_> = chart
        .nodes
        .iter()
        .filter(|n| n.kind == StateKind::Concurrent)
        .collect();
    assert_eq!(regions.len(), 2);
    assert!(regions.iter().all(|n| n.parent == Some(main)));
    assert_eq!(regions[0].direction, Direction::LeftRight);
    assert_eq!(regions[1].direction, Direction::TopBottom);
    assert_eq!(chart.node("Main").unwrap().label(), "Power");
    assert_eq!(
        chart
            .nodes
            .iter()
            .filter(|n| n.kind == StateKind::Start)
            .count(),
        4
    );
    assert_eq!(
        chart
            .nodes
            .iter()
            .filter(|n| n.kind == StateKind::End)
            .count(),
        2
    );
    assert_eq!(chart.transitions.len(), 8);
    let svg = render(REGIONS).unwrap();
    // Each composite takes a color slot and its regions share it.
    assert_eq!(svg.matches("data-color-id=\"color-0\">").count(), 3);
    assert_eq!(svg.matches("data-color-id=\"color-1\">").count(), 1);
    assert_eq!(svg.matches("<rect class=\"divider\"").count(), 2);
    assert!(svg.contains("<p>Power</p>"));
    assert!(svg.contains(r#"class="statediagramTitleText">Region example</text>"#));
    assert!(svg.contains("<p>Switch</p>"));
}

#[test]
fn renders_labeled_states_start_and_end_and_special_shapes() {
    let src = r#"stateDiagram
 state Fork <<fork>>
 state Choice <<choice>>
 state Join [[join]]
 [*] --> Fork
 Fork --> A
 Fork --> Choice
 Choice --> B: yes
 A --> Join
 B --> Join
 Join --> [*]
 B: First description
 B: Second description"#;
    let svg = render(src).unwrap();
    for content in [
        "<circle class=\"state-start\"",
        "<g class=\"outer-path\"",
        "<rect class=\"outer title-state\"",
        "<line class=\"divider\"",
        "<p>First description</p>",
        "<p>Second description</p>",
        "<p>yes</p>",
    ] {
        assert!(svg.contains(content), "{content}");
    }
    // Fork, join and choice are drawn as rough.js fill + stroke paths.
    assert_eq!(
        svg.matches(r#"stroke-width="1.3" fill="none" stroke-dasharray="0 0""#)
            .count(),
        3
    );
    assert_eq!(svg.matches("data-edge=\"true\"").count(), 7);
    assert_eq!(svg.matches("marker-end=\"").count(), 7);
}

#[test]
fn attaches_inline_and_multiline_notes() {
    let src = r#"stateDiagram-v2
 note left of A: attached note
 A --> B
 note right of B
   First note line
   Second line
 end note
 note "floating text" as Floating"#;
    let Diagram::State(chart) = parse(src).unwrap() else {
        panic!("expected State diagram")
    };
    assert_eq!(chart.node("A").unwrap().notes[0].side, NoteSide::Left);
    assert_eq!(chart.node("B").unwrap().notes[0].side, NoteSide::Right);
    assert!(chart.node("Floating").is_none());
    let svg = render(src).unwrap();
    assert_eq!(svg.matches("transition note-edge\"").count(), 2);
    assert!(svg.contains("<p>attached note</p>"));
    // Like Mermaid's markdown labels: one paragraph, lines split by `<br>`.
    assert!(svg.contains("<p>First note line<br>Second line</p>"));
}

#[test]
fn applies_state_styles_and_bounds_css() {
    let src = r#"stateDiagram
 classDef hot fill:#f90,stroke:#333,color:white,font-weight:bold
 class A, B hot
 style B fill:rgb(1,2,3),stroke-width:3px
 style D fill:url(test)
 [*] --> A:::hot
 A --> B
 B --> D
 click B href "https://example.com/?a=1&b=2""#;
    let svg = render(src).unwrap();
    for content in [
        "#oxmaid .hot&gt;*{fill:rgb(255, 153, 0)!important;",
        "#oxmaid .hot tspan{fill:white!important;}",
        r#"style="fill:#f90 !important;stroke:#333 !important""#,
        r#"style="fill:rgb(1,2,3) !important;stroke:#333 !important;stroke-width:3px !important""#,
        r#"<span style="color:white !important;font-weight:bold !important" class="nodeLabel"#,
        r#"<a xlink:href="https://example.com/?a=1&amp;b=2">"#,
    ] {
        assert!(svg.contains(content), "{content}");
    }
    assert!(!svg.contains("url(test)"));
}

#[test]
fn reports_malformed_state_statements_and_escapes_svg() {
    for source in [
        "stateDiagram\n --> B",
        "stateDiagram\n A --> B --> C",
        "stateDiagram\n state Bad {\n A",
        "stateDiagram\n note left of A\n body",
        "stateDiagram\n state Multiple Words {\n }",
        "stateDiagram\n direction sideways",
        "stateDiagram\n --",
    ] {
        assert_eq!(
            parse(source).unwrap_err().kind(),
            ErrorKind::Syntax,
            "{source}"
        );
    }
    let options = RenderOptions {
        id_prefix: "state\" <id>".into(),
        ..RenderOptions::mermaid12()
    };
    let source = r#"stateDiagram-v2
 accTitle: A & B
 accDescr { Visible
   external text }
 state "A #lt;tag#gt;" as A
 click A href "javascript:alert(1)""#;
    let svg = render_with(source, &options).unwrap();
    assert!(svg.contains("chart-title-state&quot; &lt;id&gt;"));
    assert!(svg.contains(">A &amp; B</title>"));
    assert!(svg.contains(">Visible\nexternal text</desc>"));
    assert!(svg.contains("A &lt;tag&gt;"));
    assert!(!svg.contains("javascript:"));
    assert!(svg.contains(r#"<a xlink:href="about:blank">"#));
}

#[test]
fn parses_composite_opening_braces_on_the_following_line() {
    let src = r#"stateDiagram-v2
state Outer
%% Whole-line comments are stripped before parsing.
{
  state "Readable" as Inner
  { A --> B }
  B --> C
}
Outer --> [*]"#;
    let Diagram::State(chart) = parse(src).unwrap() else {
        panic!("expected State diagram");
    };
    let outer = chart.nodes.iter().position(|n| n.id == "Outer").unwrap();
    let inner = chart.nodes.iter().position(|n| n.id == "Inner").unwrap();
    assert_eq!(chart.nodes[outer].kind, StateKind::Composite);
    assert_eq!(chart.nodes[inner].kind, StateKind::Composite);
    assert_eq!(chart.nodes[inner].parent, Some(outer));
    assert_eq!(chart.nodes[inner].descriptions, ["Readable"]);
    assert_eq!(chart.node("A").unwrap().parent, Some(inner));
    assert_eq!(chart.node("C").unwrap().parent, Some(outer));
    assert!(render(src).unwrap().contains("<p>Readable</p>"));
    assert!(parse("stateDiagram-v2\nstate A\n\n{\nB\n}").is_err());
    assert!(parse("stateDiagram-v2\nstate A\n# comment\n{\nB\n}").is_err());
}

#[test]
fn ignores_mermaids_bare_tokens_in_prefixed_state_declarations() {
    let src = r#"stateDiagram-v2
state A &lt;&lt;fork&gt;&gt;
state A: Ignored description
state Orphan : Also ignored
A --> B
A: Kept description
state Fork <<fork>>
B --> Fork"#;
    let Diagram::State(chart) = parse(src).unwrap() else {
        panic!("expected State diagram");
    };
    assert_eq!(chart.node("A").unwrap().kind, StateKind::Normal);
    assert_eq!(chart.node("A").unwrap().descriptions, ["Kept description"]);
    assert_eq!(chart.node("Fork").unwrap().kind, StateKind::Fork);
    assert!(chart.node("Orphan").is_none());
    let svg = render(src).unwrap();
    assert!(svg.contains("<p>Kept description</p>"));
    assert!(!svg.contains("Ignored description"));
    assert_eq!(
        svg.matches(r#"stroke-width="1.3" fill="none" stroke-dasharray="0 0""#)
            .count(),
        1
    );
}

#[test]
fn cross_scope_transitions_attach_to_named_states() {
    let source = "stateDiagram-v2\nstate A {\n  B --> C\n}\nB --> X\nY --> C";
    let svg = render(source).unwrap();
    let path = |index| {
        let edge_id = format!(r#"" id="oxmaid-edge{index}""#);
        let before = svg.split_once(&edge_id).unwrap().0;
        before.rsplit_once(r#"<path d=""#).unwrap().1
    };
    // Mermaid 12.3's ELK layout: B leaves its composite from its bottom
    // side, and the transition into C enters it from above.
    assert!(svg.contains(
        r#"id="oxmaid-state-B-1" data-look="neo" transform="translate(165.93333333333334, 165.5)""#
    ));
    assert!(
        svg.contains(r#"id="oxmaid-state-C-2" data-look="neo" transform="translate(104, 262.5)""#)
    );
    assert_eq!(path(1), "M185,184L185,315L185,349.5");
    assert_eq!(
        path(2),
        "M84.93333333333334,49L84.93333333333334,89L84.93333333333334,238.5"
    );
    assert_eq!(svg.matches("marker-end=").count(), 3);
}
