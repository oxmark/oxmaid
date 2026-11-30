use oxmaid::timeline::Direction;
use oxmaid::{detect, parse, render, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};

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
    assert!(svg.contains(r#"viewBox="100 0 590 531.2""#));
    assert!(svg.contains(r#"class="taskWrapper" transform="translate(200, 50)""#));
    for y in [250, 310, 370] {
        assert!(svg.contains(&format!(r#"transform="translate(200, {y})""#)));
    }
    assert!(svg.contains(r#"x1="295" y1="117.8" x2="295" y2="481.2""#));
    assert!(svg.contains(r#"x1="150" y1="167.8" x2="640" y2="167.8""#));
    assert_eq!(svg.matches(r#"class="eventWrapper""#).count(), 3);
}

#[test]
fn renders_top_down_timeline_with_side_events() {
    let svg = render("timeline TD\nA: A\nB: B\nC: C").unwrap();
    assert!(svg.contains(r#"viewBox="150 -32 690 318.4""#));
    assert!(svg.contains(r#"x1="430" y1="18" x2="430" y2="236.4""#));
    assert!(svg.contains(r#"transform="translate(480, 112.8)""#));
    assert!(svg.contains(r#"x1="430" y1="129.2" x2="480" y2="129.2""#));
    assert!(svg.contains(r#"marker-end="url(#oxmaid-arrowhead)""#));
    assert!(svg.contains(r#"<marker id="oxmaid-arrowhead""#));
}

#[test]
fn applies_timeline_configuration_and_theme_variables() {
    let svg = render(
        r##"---
title: Front matter
config:
  timeline:
    leftMargin: 70
    padding: 10
    useMaxWidth: false
    disableMulticolor: true
  themeVariables:
    cScale0: '#112233'
    cScaleLabel0: '#ddeeff'
---
timeline LR
A : First
B : Second"##,
    )
    .unwrap();
    assert!(svg.contains(r#"transform="translate(120, 50)""#));
    assert!(svg.contains(r#"viewBox="60 -21 "#));
    assert!(!svg.contains(r#"width="100%""#));
    assert_eq!(svg.matches(r#"timeline-node section--1""#).count(), 4);
    assert_eq!(svg.matches(r##"fill="#112233""##).count(), 4);
    assert_eq!(svg.matches(r##"fill="#ddeeff""##).count(), 4);
    assert!(svg.contains(">Front matter</text>"));
}

#[test]
fn escapes_labels_and_emits_accessible_metadata() {
    let svg = render_with(
        "timeline\naccTitle: A & B\naccDescr {\n First line\n Second line\n}\nA : <x onload=x> & <br> #quot;",
        &RenderOptions {
            id_prefix: "tl\"one".into(),
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-labelledby="chart-title-tl&quot;one""#));
    assert!(svg.contains(r#"<title id="chart-title-tl&quot;one">A &amp; B</title>"#));
    assert!(svg.contains("First line\nSecond line</desc>"));
    assert!(svg.contains("&lt;x"));
    assert!(svg.contains(r#"dy="1.1em">&quot;</tspan>"#));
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
