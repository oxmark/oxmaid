#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::radar::Graticule;
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn radar_resolves_named_entries_in_axis_order() {
    let source = r#"---
title: Chart fallback
---
%% leading comment
radar-beta: title Skill Comparison
accTitle: Radar & Skills
accDescr {
  Two   competitors

  Across  three axes.
}
curve first["First < Competitor"]{
  Power: 3,
  agile 1.5,
  fast: 2
}, second{2,
  3, 1
}
axis agile['Agility'], fast["Speed"], Power
"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::Radar);
    let Diagram::Radar(chart) = parse(source).unwrap() else {
        panic!("expected a Radar chart");
    };

    assert_eq!(chart.title.as_deref(), Some("Skill Comparison"));
    assert_eq!(chart.acc_title.as_deref(), Some("Radar & Skills"));
    assert_eq!(
        chart.acc_descr.as_deref(),
        Some("Two competitors\nAcross three axes.")
    );
    assert_eq!(chart.axes[0].label, "Agility");
    assert_eq!(chart.axes[1].label, "Speed");
    assert_eq!(chart.axes[2].label, "Power");
    assert_eq!(chart.curves[0].label, "First < Competitor");
    assert_eq!(chart.curves[0].entries, [1.5, 2.0, 3.0]);
    assert_eq!(chart.curves[1].entries, [2.0, 3.0, 1.0]);
}

#[test]
fn radar_draws_default_rings_cubic_curves_and_legend() {
    let svg = render("radar-beta :\naxis A,B,C\ncurve demo{1,2,3}\ntitle Test").unwrap();
    assert!(svg.contains(r#"viewBox="0 0 700 700""#));
    assert!(svg.contains(r#"transform="translate(350, 350)""#));
    assert!(svg.contains(r#"r="60" class="radarGraticule""#));
    assert!(svg.contains(r#"r="300" class="radarGraticule""#));
    assert_eq!(svg.matches("class=\"radarGraticule\"").count(), 5);
    assert_eq!(svg.matches("class=\"radarAxisLine\"").count(), 3);
    assert!(svg.contains(r#"x2="1.8369701987210297e-14" y2="-300" class="radarAxisLine""#));
    assert!(svg.contains(
        "M6.123233995736766e-15,-100 C73.61215932167728,-108.50000000000003 217.37237634989413,57.49999999999995 173.20508075688775,99.99999999999997"
    ));
    assert!(svg.contains(r#"class="radarLegendBox-0""#));
    assert!(svg.contains(">demo</text>"));
    assert!(svg.contains(">Test</text>"));
}

#[test]
fn radar_applies_polygon_options_and_layout_overrides() {
    let input = r#"---
title: Polygon chart
config:
  theme: base
  radar:
    width: 400
    height: 200
    marginTop: 100
    useMaxWidth: false
  themeVariables:
    cScale0: '#FF0000'
    radar:
      axisColor: '#221144'
---
radar-beta%% comment
axis N,E,S,W
curve demo{0, 40, 25, 15}
ticks 64, ticks 2, min 10, max 30
graticule polygon, showLegend false
"#;
    assert_eq!(detect(input).unwrap(), DiagramKind::Radar);
    let Diagram::Radar(chart) = parse(input).unwrap() else {
        panic!("expected a Radar chart");
    };
    assert_eq!(chart.options.graticule, Graticule::Polygon);
    assert_eq!(chart.options.ticks, 2.0);
    let svg = Diagram::Radar(chart).to_svg(&RenderOptions::mermaid12());
    assert!(svg.contains(r#"viewBox="0 0 500 350""#));
    assert!(svg.contains(r#"width="500" xmlns="http://www.w3.org/2000/svg" height="350""#));
    assert!(svg.contains(
        r#"points="3.061616997868383e-15,-50 50,0 3.061616997868383e-15,50 -50,6.123233995736766e-15" class="radarGraticule""#
    ));
    assert!(svg.contains(
        r#"points="0,0 100,0 4.592425496802574e-15,75 -25,3.061616997868383e-15" class="radarCurve-0""#
    ));
    assert!(svg.contains("radarCurve-0{color:#FF0000;fill:#FF0000;"));
    assert!(svg.contains("radarAxisLine{stroke:#221144;"));
    assert!(svg.contains(">Polygon chart</text>"));
    assert!(!svg.contains("class=\"radarLegendBox"));
}

#[test]
fn radar_rejects_invalid_grammar_with_positions() {
    for source in [
        "radar-beta\n  axis A,",
        "radar-beta\n  axis A[Unquoted]",
        "radar-beta\n  axis A,B curve c{1, B 2}",
        "radar-beta\n  axis A,B curve c{A 1}",
        "radar-beta\n  curve c{A 1}",
        "radar-beta\n  axis A curve c{1e3}",
        "radar-beta\n  axis A curve c{-1}",
        "radar-beta\n  showLegend maybe",
        "radar-beta\n  graticule square",
        "radar-beta\n  accDescr {Unclosed",
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{source}");
        assert_eq!(error.line(), 2, "{source}");
        assert!(error.column() > 0, "{source}");
    }
}

#[test]
fn radar_escapes_labels_and_accessibility() {
    let input = r#"---
config:
  themeVariables:
    radar:
      axisColor: 'url(https://example.invalid/resource)'
---
radar-beta
accTitle: Safety & testing
accDescr: A description
axis axis_1["<svg onload=alert(1)> & #quot;"]
curve c["One & two"]{0}, skipped{1, 2}
ticks 100
"#;
    let svg = render_with(
        input,
        &RenderOptions {
            id_prefix: "radar\"safe".to_string(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert_eq!(svg.matches("class=\"radarGraticule\"").count(), 100);
    assert!(svg.contains(r#"aria-labelledby="chart-title-radar&quot;safe""#));
    assert!(svg.contains(r#"aria-describedby="chart-desc-radar&quot;safe""#));
    assert!(svg.contains("Safety &amp; testing"));
    assert!(svg.contains(">&lt;svg onload=alert(1)&gt; &amp; \"</text>"));
    assert!(svg.contains("One &amp; two"));
    assert!(svg.contains("class=\"radarCurve-0\""));
    assert!(!svg.contains("class=\"radarCurve-1\""));
    assert!(svg.contains("class=\"radarLegendBox-1\""));
    // Mermaid only drops `url(data:` theme values, so the stylesheet keeps
    // this one (it stays a CSS value, never markup).
    assert!(svg.contains(".radarAxisLine{stroke:url(https://example.invalid/resource);"));
}
