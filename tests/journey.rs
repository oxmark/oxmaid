#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn journey_parses_sections_actors_scores_and_accessible_metadata() {
    let input = r#"---
title: Frontmatter title
---
%% Header comment
journey
  accTitle: Work & Home
  accDescr {
    A journey from
    the office.
  }
  title My working day
  section Work
    Make tea: 5: Me
    Do work: 1.5: Me, Cat
  section Home
    Sit down: -2
    Pet Cat: 3: Cat,
"#;
    assert_eq!(detect(input).unwrap(), DiagramKind::Journey);
    let Diagram::Journey(chart) = parse(input).unwrap() else {
        panic!("expected a User Journey");
    };
    assert_eq!(chart.title.as_deref(), Some("My working day"));
    assert_eq!(chart.acc_title.as_deref(), Some("Work & Home"));
    assert_eq!(
        chart.acc_descr.as_deref(),
        Some("A journey from\nthe office.")
    );
    assert_eq!(chart.sections, ["Work", "Home"]);
    assert_eq!(chart.tasks[1].section, Some(0));
    assert_eq!(chart.tasks[1].score, Some(1.5));
    assert_eq!(chart.tasks[1].actors, ["Me", "Cat"]);
    assert_eq!(chart.tasks[2].section, Some(1));
    assert_eq!(chart.tasks[2].score, Some(-2.0));
    assert!(chart.tasks[2].actors.is_empty());
    assert_eq!(chart.tasks[3].actors, ["Cat", ""]);
}

#[test]
fn journey_renders_its_legend_section_geometry_and_faces() {
    let svg = render(
        "journey\nsection Onboarding\nSign up: 5: Zara\nBrowse: 3: Zara, Alice\nLeave: 1: Alice",
    )
    .unwrap();
    assert!(svg.contains(r#"viewBox="0 -25 900 470""#));
    assert!(svg.contains(
        r#"width="550" height="50" rx="3" ry="3" class="journey-section section-type-0""#
    ));
    assert!(svg.contains(r#"cx="225" cy="300" class="face""#));
    assert!(svg.contains(r#"cx="425" cy="360" class="face""#));
    assert!(svg.contains(r#"cx="625" cy="420" class="face""#));
    assert!(svg.contains(r#"d="M7.5,0A7.5"#));
    assert!(svg.contains(r#"d="M-7.5,0A7.5"#));
    assert!(svg.contains(r#"<line class="mouth""#));
    assert!(svg.find(">Alice</tspan>").unwrap() < svg.find(">Zara</tspan>").unwrap());
    assert!(svg.contains(r#"marker-end="url(#oxmaid-arrowhead)""#));
}

#[test]
fn journey_uses_configured_layout_title_and_multiline_text() {
    let input = r#"---
title: Onboarding
config:
  theme: dark
  journey:
    useMaxWidth: false
    width: 140
    height: 40
    leftMargin: 160
    taskMargin: 20
    diagramMarginX: 20
    diagramMarginY: 5
    titleColor: '#2900A5'
    titleFontFamily: 'Times New Roman'
    titleFontSize: 5rem
    textPlacement: tspan
    taskFontSize: 20
---
journey
section Welcome <br> phase
Sign <BR/> up: 3: Sam
"#;
    let svg = render(input).unwrap();
    assert!(svg.contains(r#"viewBox="0 -25 400 530""#));
    assert!(svg.contains(r#"width="400""#));
    assert!(svg.contains(r#"y1="85" x2="230" y2="450""#));
    assert!(svg.contains(r##"font-size="5rem" font-weight="bold" y="25" fill="#2900A5" font-family="Times New Roman""##));
    assert!(svg.contains(r#"dy="-10">Welcome </tspan>"#));
    assert!(svg.contains(r#"dy="10"> up</tspan>"#));
    assert!(!svg.contains("<foreignObject"));
}

#[test]
fn journey_wraps_and_hyphenates_actor_labels() {
    let input = r#"---
config:
  journey:
    maxLabelWidth: 100
---
journey
title Long Word Test
section Test
Visit: 5: Supercalifragilisticexpialidocious
"#;
    let svg = render(input).unwrap();
    assert_eq!(svg.matches(r#"class="legend""#).count(), 3);
    for line in ["Supercalifrag-", "ilisticexpialid-", "ocious"] {
        assert!(svg.contains(&format!(">{line}</tspan>")));
    }
    assert!(svg.contains(r#"viewBox="0 -25 699.21875 540""#));
    assert!(svg.contains("<title>Supercalifragilisticexpialidocious</title>"));
}

#[test]
fn journey_handles_empty_and_invalid_input_and_escapes_labels() {
    assert!(render("journey").is_ok());
    for source in [
        "journey\nMissing colon",
        "journey\nA:",
        "journey\nA: 1;B: 2",
        "journey\naccDescr {unfinished",
    ] {
        let err = parse(source).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax);
        assert!(err.line() >= 2);
        assert!(err.column() > 0);
    }
    let svg = render_with(
        "journey %% comment\naccTitle: Work & Home\nTask<svg onload=alert(1)>: unscored: Me & You",
        &RenderOptions {
            id_prefix: "journey\"safe".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-labelledby="chart-title-journey&quot;safe""#));
    assert!(svg.contains("Work &amp; Home"));
    assert!(svg.contains("Task&lt;svg onload=alert(1)&gt;"));
    assert!(svg.contains("Me &amp; You"));
    // Mermaid scores an unparsable score as NaN and still draws its face.
    assert!(svg.contains(r#"cy="NaN" class="face""#));
}
