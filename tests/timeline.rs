#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::timeline::Direction;
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn parses_sections_periods_and_event_continuations_in_order() {
    let source = "timeline td\n\
                  title A chronology\n\
                  section Survey\n\
                  2021 : First: Second : [Link](https://example.test)\n\
                  : Third\n\
                  2022\n\
                  section Complete\n\
                  2023 : Done";
    assert_eq!(detect(source).unwrap(), DiagramKind::Timeline);
    let Diagram::Timeline(timeline) = parse(source).unwrap() else {
        panic!("expected a timeline");
    };
    assert_eq!(timeline.direction, Direction::TopDown);
    assert_eq!(timeline.title.as_deref(), Some("A chronology"));
    assert_eq!(timeline.sections, ["Survey", "Complete"]);
    assert_eq!(timeline.periods[0].label, "2021 ");
    assert_eq!(timeline.periods[0].section.as_deref(), Some("Survey"));
    assert_eq!(
        timeline.periods[0].events,
        ["First", "Second ", "[Link](https://example.test)", "Third"]
    );
    assert!(timeline.periods[1].events.is_empty());
    assert_eq!(timeline.periods[2].section.as_deref(), Some("Complete"));
}

#[test]
fn renders_horizontal_timeline_around_the_axis() {
    let svg = render("timeline\nA : One: Two\n : Three").unwrap();
    assert!(svg.contains(r#"viewBox="100 0 590 524.2468872070312""#));
    assert!(svg.contains(r#"class="taskWrapper" transform="translate(200, 50)""#));
    for y in [250, 310, 370] {
        assert!(svg.contains(&format!(r#"transform="translate(200, {y})""#)));
    }
    assert!(svg.contains(r#"x1="295" y1="116.8" x2="295" y2="474.246875""#));
    assert!(svg.contains(r#"x1="150" y1="166.8" x2="640" y2="166.8""#));
    assert_eq!(svg.matches(r#"class="eventWrapper""#).count(), 3);
}

#[test]
fn renders_top_down_timeline_with_side_events() {
    let svg = render("timeline TD\nA: A\nB: B\nC: C").unwrap();
    assert!(svg.contains(r#"viewBox="150 -32 690 315.40000915527344""#));
    // Mermaid lowers the axis in front of the stylesheet.
    assert!(svg.contains(
        r#"aria-roledescription="timeline"><g class="lineWrapper"><line x1="430" y1="18" x2="430" y2="233.40000915527344""#
    ));
    assert!(svg.contains(r#"transform="translate(480, 111.8)""#));
    assert!(svg.contains(r#"x1="430" y1="127.2078125" x2="480" y2="127.2078125""#));
    // The vertical renderer loses the diagram id, as in Mermaid.
    assert!(svg.contains(r#"marker-end="url(#arrowhead)""#));
    assert!(svg.contains(r#"<marker id="undefined-arrowhead""#));
}

#[test]
fn applies_timeline_configuration() {
    let svg = render(
        r##"---
title: Front matter
config:
  timeline:
    leftMargin: 70
    padding: 10
    useMaxWidth: false
    disableMulticolor: true
---
timeline LR
A : First
B : Second"##,
    )
    .unwrap();
    assert!(svg.contains(r#"transform="translate(120, 50)""#));
    assert!(svg.contains(
        r#"width="550" xmlns="http://www.w3.org/2000/svg" height="332.6156311035156" viewBox="60 40 550 332.6156311035156""#
    ));
    assert_eq!(svg.matches(r#"timeline-node section--1""#).count(), 4);
    // The timeline database ignores the front matter title.
    assert!(!svg.contains(">Front matter</text>"));
}

#[test]
fn escapes_labels_like_mermaid() {
    let svg = render_with(
        "timeline\naccTitle: A & B\naccDescr {\n First line\n Second line\n}\nA : <x onload=x> & <br> #quot;",
        &RenderOptions {
            id_prefix: "tl\"one".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    // Mermaid's timeline keeps its accessibility fields to itself.
    assert!(!svg.contains("aria-labelledby"));
    assert!(svg.contains(r#"<svg id="tl&quot;one""#));
    assert!(svg.contains("&lt;x   onload=x&gt;   &amp;</tspan>"));
    assert!(svg.contains(r#"dy="1.1em">"</tspan>"#));
    assert!(!svg.contains("<x onload"));
}

#[test]
fn rejects_events_without_valid_period_syntax() {
    for (source, message) in [
        (
            "timeline\n: Without period",
            "event must follow a time period",
        ),
        ("timeline\nA:No space", "expected whitespace after ':'"),
        ("timeline\nA: \n", "expected an event after ':'"),
        ("timeline\naccDescr { unclosed", "unclosed accDescr block"),
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{source}");
        assert!(error.line() >= 2, "{error}");
        assert_eq!(error.message(), message);
    }
}
