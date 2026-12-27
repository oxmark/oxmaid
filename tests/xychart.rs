#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::xychart::{Domain, Orientation, PlotKind, Position};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn parses_chart_alias_axes_named_plots_and_labels() {
    let src = r#"xychart-beta horizontal
      title "Sales Revenue"
      x-axis "Months" [jan, "Early Feb", mar]
      y-axis "Money" -.5 --> +10.5
      bar "Quota" [5, 7, 9, 10]
      line "Actual" [7 "Peak", 4, .8]
      accTitle: Yearly sales
      accDescr { three months
         two plots }
    "#;
    assert_eq!(detect(src).unwrap(), DiagramKind::XYChart);
    assert_eq!(
        detect("xychart%%Comment\nline [1]").unwrap(),
        DiagramKind::XYChart
    );
    let Diagram::XYChart(chart) = parse(src).unwrap() else {
        panic!("expected XY chart");
    };
    assert_eq!(chart.orientation, Orientation::Horizontal);
    assert_eq!(chart.title, "Sales Revenue");
    assert_eq!(chart.acc_title, "Yearly sales");
    assert_eq!(chart.acc_descr, "three months\ntwo plots");
    assert_eq!(chart.x_axis.title, "Months");
    assert_eq!(
        chart.x_axis.domain,
        Domain::Categories(vec!["jan".into(), "Early Feb".into(), "mar".into()])
    );
    assert_eq!(
        chart.y_axis.domain,
        Domain::Range {
            min: -0.5,
            max: 10.5
        }
    );
    assert_eq!(chart.plots[0].kind, PlotKind::Bar);
    assert_eq!(chart.plots[0].title, "Quota");
    assert_eq!(chart.plots[0].points.len(), 3);
    assert_eq!(chart.plots[1].kind, PlotKind::Line);
    assert_eq!(chart.plots[1].points[0].label, "Peak");
    assert_eq!(chart.plots[1].points[2].y, 0.8);
}

#[test]
fn derives_ranges_in_mermaid_plot_order() {
    let Diagram::XYChart(chart) = parse("xychart\nline [1]\nbar [-3, 6, 1]").unwrap() else {
        panic!("expected XY chart");
    };
    assert_eq!(chart.x_axis.domain, Domain::Range { min: 1.0, max: 1.0 });
    assert_eq!(
        chart.y_axis.domain,
        Domain::Range {
            min: -3.0,
            max: 6.0
        }
    );
    assert!(chart.plots[1]
        .points
        .iter()
        .all(|p| p.x == Position::Number(1.0)));
    let Diagram::XYChart(chart) = parse("xychart\nx-axis 3 --> -1\nline [1,2,3]").unwrap() else {
        panic!("expected XY chart");
    };
    assert_eq!(chart.plots[0].points[1].x, Position::Number(1.0));
    assert_eq!(chart.plots[0].points[2].x, Position::Number(-1.0));
}

#[test]
fn rejects_malformed_charts_and_keeps_empty_parse_valid() {
    for input in [
        "xychart diagonal",
        "xychart\nx-axis []\nline [1]",
        "xychart\ny-axis [one, two]\nline [1]",
        "xychart\nx-axis a --> 2\nline [1]",
        "xychart\nline [1e3]",
        "xychart\nline [1,]",
        "xychart\nline []",
        "xychart\nline [\n1, 2\n]",
        "xychart\nbar [1, 2",
        "xychart\nbar \"unclosed [1]",
    ] {
        assert_eq!(
            parse(input).unwrap_err().kind(),
            ErrorKind::Syntax,
            "{input}"
        );
    }
    assert!(parse("xychart").is_ok());
    assert!(render("xychart\nline \"\" [1]")
        .unwrap()
        .contains("line-plot-0"));
}

#[test]
fn renders_pinned_geometry_for_both_chart_orientations() {
    let config = r#"---
config:
  xyChart:
    xAxis: {showLabel: false, showTick: false, showTitle: false, showAxisLine: false}
    yAxis: {showLabel: false, showTick: false, showTitle: false, showAxisLine: false}
---
"#;
    for (header, line_path) in [
        ("xychart", "M81,400L350,300L619,200"),
        ("xychart horizontal", "M140,58L280,250L420,442"),
    ] {
        let svg = render(&format!(
            "{config}{header}\nx-axis [A,B,C]\ny-axis 10 --> 20\nbar [12,14,16]\nline [12,14,16]"
        ))
        .unwrap();
        assert!(svg.contains("viewBox=\"0 0 700 500\""));
        assert_eq!(svg.matches("<rect ").count(), 4);
        assert!(svg.contains(line_path), "{svg}");
        assert!(svg.contains("stroke=\"#8493A6\""));
        assert!(!svg.contains("class=\"ticks\""));
    }
}

#[test]
fn renders_legend_axes_theme_line_labels_and_bar_values() {
    let src = r#"---
title: Values
config:
  theme: dark
  xyChart:
    width: 640
    height: 320
    showDataLabel: true
    showDataLabelOutsideBar: true
    xAxis:
      labelRotation: 35
  themeVariables:
    xyChart:
      plotColorPalette: '#dd6611,#08e'
      xAxisLabelColor: '#abc'
---
xychart
x-axis "Months" [jan, feb, mar]
y-axis "Money" 0 --> 10
bar "Quota" [5, 7, 9]
line "Actual" [7 "Peak", 4, 8]"#;
    let svg = render(src).unwrap();
    for fragment in [
        "viewBox=\"0 0 640 320\"",
        "class=\"background\" fill=\"#333\"",
        "class=\"legend\"",
        ">Quota</text>",
        ">Actual</text>",
        ">Peak</text>",
        ">Values</text>",
        ">Months</text>",
        ">Money</text>",
        "rotate(35)",
        "fill=\"#abc\"",
        "stroke=\"#08e\"",
        "fill=\"#dd6611\"",
        "dominant-baseline=\"auto\"",
        ">9</text>",
    ] {
        assert!(svg.contains(fragment), "missing {fragment}");
    }
}

#[test]
fn escapes_text_and_ids_and_filters_css_values() {
    let src = r#"---
config:
  themeVariables:
    xyChart:
      backgroundColor: 'url(test)'
---
xychart
accTitle: Chart & name
accDescr: Value <b>here</b>
title "A & B"
x-axis ["X #lt;tag#gt;", "Y"]
line [1 "<script>removed()</script> tag", 2]"#;
    let opts = RenderOptions {
        id_prefix: "a\" <b>".into(),
        ..RenderOptions::mermaid12()
    };
    let svg = render_with(src, &opts).unwrap();
    assert!(svg.contains("chart-title-a&quot; &lt;b&gt;"));
    assert!(svg.contains("Chart &amp; name"));
    assert!(svg.contains("X &lt;tag&gt;"));
    assert!(svg.contains("Value &lt;b&gt;here&lt;/b&gt;"));
    // Mermaid writes theme colors as they are.
    assert!(svg.contains("fill=\"url(test)\""));
    assert!(!svg.contains("<script>"));
    assert!(!svg.contains("removed()"));
}
