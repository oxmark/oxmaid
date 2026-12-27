#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

const SCHEDULE: &str = r#"---
config:
  gantt:
    useWidth: 700
    topAxis: true
---
gantt
 title Parity Gantt
 dateFormat YYYY-MM-DD
 axisFormat %m/%d
 tickInterval 1day
 todayMarker off
 excludes weekends, 2024-01-10
 includes 2024-01-06
 section First section
 A :done, a, 2024-01-05, 2d
 B :crit, active, b, after a, 2d
 C :c, after a b, until d
 section Second section
 Deadline :milestone, d, 2024-01-13, 0d
 Marker :vert, v, 2024-01-10, 0d
 E :after d, 1d"#;

#[test]
fn resolves_compound_dependencies_and_calendar_exceptions() {
    assert_eq!(detect(SCHEDULE).unwrap(), DiagramKind::Gantt);
    let Diagram::Gantt(chart) = parse(SCHEDULE).unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.sections, ["First section", "Second section"]);
    assert!(chart.top_axis);
    assert_eq!(
        chart
            .tasks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c", "d", "v", "task1"]
    );
    for (task, (start, end, drawn)) in chart.tasks.iter().zip([
        ("2024-01-05", "2024-01-08", Some("2024-01-07")),
        ("2024-01-08", "2024-01-11", Some("2024-01-10")),
        ("2024-01-11", "2024-01-15", Some("2024-01-13")),
        ("2024-01-13", "2024-01-13", None),
        ("2024-01-10", "2024-01-10", None),
        ("2024-01-13", "2024-01-15", Some("2024-01-14")),
    ]) {
        assert_eq!(&task.start.to_string()[..10], start);
        assert_eq!(&task.end.to_string()[..10], end);
        assert_eq!(
            task.render_end
                .map(|d| d.to_string()[..10].to_owned())
                .as_deref(),
            drawn
        );
    }
    assert!(chart.tasks[1].flags.active && chart.tasks[1].flags.critical);
    assert!(chart.tasks[3].flags.milestone && chart.tasks[4].flags.vertical);
}

#[test]
fn renders_pinned_bars_shaded_ranges_and_axes() {
    let svg = render(SCHEDULE).unwrap();
    assert!(svg.contains(r#"viewBox="0 0 700 220""#));
    assert_eq!(svg.matches(r#"class="grid""#).count(), 2);
    assert_eq!(svg.matches(r#"class="tick""#).count(), 22);
    assert_eq!(svg.matches(r#"class="exclude-range""#).count(), 3);
    assert!(
        svg.contains(r#"id="oxmaid-exclude-2024-01-13" x="515" y="35" width="110" height="135" transform-origin="542.5px 158px""#)
    );
    assert!(svg.contains(r#"id="oxmaid-b" rx="3" ry="3" x="240" y="74" width="110" height="20" transform-origin="322.5px 84px" class="task activeCrit0""#));
    assert!(svg.contains(r#"id="oxmaid-d" rx="3" ry="3" x="505" y="122" width="20" height="20" transform-origin="515px 132px" class="task milestone  task1""#));
    assert!(svg.contains(r#"id="oxmaid-v" rx="3" ry="3" x="350" y="35" width="1.6" height="160" transform-origin="350px 36px" class="task vert  task1""#));
    assert!(svg.contains(">01/07</text>"));
    assert!(!svg.contains(r#"class="today""#));
}

#[test]
fn compact_layout_reuses_rows_after_previous_tasks_finish() {
    let svg = render(
        r#"---
displayMode: compact
config:
  gantt: { useWidth: 700 }
---
gantt
 todayMarker off
 section Work
 A :a, 2024-01-01, 5d
 B :b, 2024-01-02, 2d
 C :c, 2024-01-04, 2d
 D :d, 2024-01-06, 1d"#,
    )
    .unwrap();
    assert!(svg.contains(r#"viewBox="0 0 700 148""#));
    assert!(svg.contains(r#"id="oxmaid-c" rx="3" ry="3" x="350" y="74" width="183""#));
    assert!(svg.contains(r#"id="oxmaid-d" rx="3" ry="3" x="533" y="50" width="92""#));
}

#[test]
fn uses_custom_input_formats_and_duration_units() {
    let source = r#"gantt
 inclusiveEndDates
 dateFormat DD/MM/YYYY
 A :a, 29/02/2024, 01/03/2024
 B :b, after a, 1M
 C :1.5d
 D :1w
 E :4h
 F :30m
 G :30s
 H :500ms"#;
    let Diagram::Gantt(chart) = parse(source).unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.tasks[0].start.to_string(), "2024-02-29T00:00:00.000Z");
    assert_eq!(chart.tasks[0].end.to_string(), "2024-03-02T00:00:00.000Z");
    assert_eq!(chart.tasks[1].end.to_string(), "2024-04-02T00:00:00.000Z");
    assert_eq!(chart.tasks[7].end.to_string(), "2024-04-11T04:30:30.500Z");
    let Diagram::Gantt(chart) =
        parse("gantt\ndateFormat MMM Do YYYY h:mm A Z\nA :Feb 29th 2024 5:40 PM +02:00, 20m")
            .unwrap()
    else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.tasks[0].end.to_string(), "2024-02-29T16:00:00.000Z");
    let Diagram::Gantt(chart) = parse("gantt\nA :2024-01-31, 1M\nB :1y\nC :3dX").unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.tasks[0].end.to_string(), "2024-02-29T00:00:00.000Z");
    assert_eq!(chart.tasks[1].end.to_string(), "2025-02-28T00:00:00.000Z");
    assert_eq!(chart.tasks[2].start, chart.tasks[2].end);
}

#[test]
fn handles_legacy_directives_short_dates_and_empty_marker_ends() {
    let source =
        "gantt\n  dateFormat   :YYYY-MM-DD\n  title   :Project\nA :2019-09-1, 1d\nB :202-12-01, 1d";
    let Diagram::Gantt(chart) = parse(source).unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.date_format, ":YYYY-MM-DD");
    // Mermaid keeps everything after `title` and one space.
    assert_eq!(chart.title, "  :Project");
    assert_eq!(chart.tasks[0].start.to_string(), "2019-09-01T00:00:00.000Z");
    assert_eq!(chart.tasks[1].start.to_string(), "0202-12-01T00:00:00.000Z");

    let source = "gantt\n  dateFormat ss\nA :00, 6s\nMarker :vert, 01,\nLegacy :0, 20";
    let Diagram::Gantt(chart) = parse(source).unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert!(chart.tasks[1].flags.vertical);
    assert_eq!(chart.tasks[1].start, chart.tasks[1].end);
    assert_eq!(chart.tasks[2].start.to_string(), "2000-01-01T00:00:00.000Z");
}

#[test]
fn supports_weekday_ticks_friday_weekends_and_forward_references() {
    let src = "gantt\nweekday monday\nweekend friday\nexcludes weekends\ntickInterval 1week\naxisFormat %a %d\ntopAxis\ntodayMarker off\nA :a, after b, 8d\nB :b, 2024-01-04, 1d";
    let Diagram::Gantt(chart) = parse(src).unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.tasks[1].end.to_string(), "2024-01-07T00:00:00.000Z");
    assert_eq!(chart.tasks[0].start, chart.tasks[1].end);
    let svg = render(src).unwrap();
    assert!(svg.contains(">Mon 08</text>"));
    assert_eq!(svg.matches(r#"class="grid""#).count(), 2);
}

#[test]
fn reports_invalid_dates_and_cycles_and_escapes_svg() {
    for src in [
        "gantt\nNo dates :3d",
        "gantt\nInvalid :2024-02-30, 1d",
        "gantt\nA :a, after b, 1d\nB :b, after a, 1d",
        "gantt\nA :a, 2024-01-01, 1d, extra",
        "gantt\naccDescr {Never closed",
    ] {
        let error = parse(src).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{src}");
        assert!(error.line() >= 2);
    }
    let source = r#"---
config:
  securityLevel: loose
---
gantt
 title A & B
 accTitle: Project & schedule
 accDescr { Work A
   Work B }
 todayMarker stroke:#0f0,stroke-width:5px,stroke-dasharray:url(test)
 A <script> :a, 2024-01-02, 1d
 B :b, 2024-01-04, 1d
 click a href "https://example.com/?q=1&x=2"
 click b href "javascript:alert(1)""#;
    let opts = RenderOptions {
        id_prefix: "g\" <id>".into(),
        ..RenderOptions::mermaid12()
    };
    let svg = render_with(source, &opts).unwrap();
    assert!(svg.contains("chart-title-g&quot; &lt;id&gt;"));
    assert!(svg.contains(">Project &amp; schedule</title>"));
    assert!(svg.contains(">Work A\nWork B</desc>"));
    assert!(svg.contains("A &lt;script&gt;"));
    // Outside the sandbox, Mermaid only marks linked tasks as clickable.
    assert!(svg.contains(r#"class="task task0 clickable""#));
    assert!(!svg.contains("javascript:"));
    assert!(!svg.contains("<a "));
    // Mermaid copies the marker style, commas turned into semicolons.
    assert!(svg.contains(r#"style="stroke:#0f0;stroke-width:5px;stroke-dasharray:url(test)""#));
}

#[test]
fn out_of_range_gantt_years_do_not_panic() {
    let source =
        "gantt\ndateFormat x\ntodayMarker off\nA: a, -62198755200000, 10000000000000000000y";
    let Diagram::Gantt(chart) = parse(source).unwrap() else {
        panic!("expected a Gantt diagram");
    };
    assert_eq!(chart.tasks[0].start, chart.tasks[0].end);
}
