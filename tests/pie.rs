#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn pie_parses_pinned_mermaid_syntax() {
    let source = "---\nconfig:\n  pie:\n    donutHole: 0.4\n---\n%% comment\n\
        pie showData title Two   slices %% inline comment\n\
        accTitle:  Accessible title\n\
        accDescr {\n first   line\n\n second line\n }\n\
        'x\\'y': 001.42\n\
        \"escaped \\\"quote\\\"\": 0.1234\n\
        \"multiline\nlabel\": 0\n\
        'x\\'y': 90\n";
    assert_eq!(detect(source).unwrap(), DiagramKind::Pie);
    let Diagram::Pie(pie) = parse(source).unwrap() else {
        panic!("expected pie diagram");
    };
    assert!(pie.show_data);
    assert_eq!(pie.title.as_deref(), Some("Two slices"));
    assert_eq!(pie.acc_title.as_deref(), Some("Accessible title"));
    assert_eq!(pie.acc_descr.as_deref(), Some("first line\nsecond line"));
    let sections: Vec<_> = pie
        .sections
        .iter()
        .map(|s| (s.label.as_str(), s.value))
        .collect();
    assert_eq!(
        sections,
        [
            ("x'y", 1.42),
            ("escaped \"quote\"", 0.1234),
            ("multiline\nlabel", 0.0)
        ]
    );
    assert!(parse("pie%% comment\n\"A\": 1").is_ok());
    assert!(parse("pie \"A\": -0").is_ok());
}

#[test]
fn pie_rejects_malformed_sections() {
    for tail in [
        "\"A\": -1",
        "\"A\" : 2\n\"A\" : -1",
        "A: 1",
        "\"A\" 1",
        "\"A\": +1",
        "\"A\": .1",
        "\"A\": 1.",
        "\"A\": 01",
        "\"A\": 1e2",
        "\"A\": 1;",
        "\"A\": 1 \"B\": 2",
        "\"A: 1",
        "accDescr { never closes",
        "showData",
    ] {
        let error = parse(&format!("pie\n{tail}")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{tail}");
        assert!(error.line() >= 2 && error.column() > 0, "{tail}: {error}");
    }
}

#[test]
fn pie_uses_mermaid_arc_geometry_and_keeps_legend_order() {
    let svg =
        render("pie showData title Test\n\"A\": 90\n\"B\": 9.5\n\"C\": 0.5\n\"D\": 0").unwrap();
    assert!(svg.contains("M0,-185A185,185,0,1,1,-104.444,-152.697L0,0Z"));
    assert!(svg.contains("M-104.444,-152.697A185,185,0,0,1,0,-185L0,0Z"));
    assert!(svg.contains("fill=\"#ECECFF\" class=\"pieCircle\""));
    assert!(svg.contains("fill=\"#ffffde\" class=\"pieCircle\""));
    assert_eq!(svg.matches("class=\"pieCircle\"").count(), 2);
    assert!(svg.contains(">90%</text>"));
    assert!(svg.contains(">10%</text>"));
    let entries = ["A [90]", "B [9.5]", "C [0.5]", "D [0]"];
    assert!(entries
        .windows(2)
        .all(|p| svg.find(p[0]).unwrap() < svg.find(p[1]).unwrap()));
    let svg = render("pie\n\"only\": 1").unwrap();
    assert!(svg.contains("M0,-185A185,185,0,1,1,0,185A185,185,0,1,1,0,-185Z"));
    assert_eq!(
        render("pie\n\"zero\": 0").unwrap().matches("<path").count(),
        0
    );
    assert!(!render("pie").unwrap().contains("Infinity"));
}

#[test]
fn pie_renders_donut_legend_positions_highlights_and_theme() {
    for (position, legend_transform, pie_transform) in [
        ("right", "translate(216,-11)", None),
        (
            "left",
            "translate(-207,-11)",
            Some("<g transform=\"translate("),
        ),
        (
            "top",
            ", -185)\"",
            Some("<g transform=\"translate(0, 44)\""),
        ),
        ("bottom", ",207)\"", None),
        ("center", ",-11)\"", None),
    ] {
        let svg = render(&format!(
            "---\ntitle: Front title\nconfig:\n  theme: dark\n  themeVariables:\n    pieOuterStrokeWidth: '5px'\n    pie1: '#f00'\n  pie:\n    useMaxWidth: false\n    donutHole: 0.5\n    legendPosition: {position}\n    highlightSlice: A\n    textPosition: 0\n---\npie\n\"A\": 2"
        )).unwrap();
        assert!(svg.contains("class=\"legend\""));
        assert!(svg.contains(legend_transform), "{position}: {svg}");
        if let Some(transform) = pie_transform {
            assert_eq!(svg.matches("<g transform=\"translate(").count(), 2);
            assert!(svg.contains(transform));
        }
        assert!(svg.contains("r=\"187.5\""));
        assert!(svg.contains("M0,-92.5A92.5,92.5,0,1,0,0,92.5A92.5,92.5,0,1,0,0,-92.5Z"));
        assert!(svg.contains("fill=\"#f00\" class=\"pieCircle highlighted\""));
        assert!(svg.contains("fill:lightgrey"));
        assert!(svg.contains("translate(0,0)\" class=\"slice\""));
        assert!(svg.contains(">Front title</text>"));
        assert!(!svg.contains("width=\"100%\""));
    }
    let svg = render("%%{init: {pie: {highlightSlice: 'hover'}}}%%\npie\n\"A\": 1").unwrap();
    assert!(svg.contains("class=\"pieCircle highlightedOnHover\""));
}

#[test]
fn pie_escapes_visible_and_accessible_text_and_bounds_css() {
    let source = r#"---
config:
  themeVariables:
    pie1: 'red; background: url(test)'
---
pie title A <script>removed()</script> B
accTitle: A <b>safe</b> B
accDescr: A & B
"<script> & #quot;": 1"#;
    let options = RenderOptions {
        id_prefix: "pie\" <id>".to_owned(),
        ..RenderOptions::mermaid12()
    };
    let svg = render_with(source, &options).unwrap();
    assert!(svg.contains(r#"id="pie&quot; &lt;id&gt;""#));
    assert!(svg.contains(r#"aria-labelledby="chart-title-pie&quot; &lt;id&gt;""#));
    assert!(svg.contains(">A  B</text>"));
    assert!(!svg.contains("removed()"));
    assert!(svg.contains("A &lt;b&gt;safe&lt;/b&gt; B"));
    assert!(svg.contains(">A &amp; B</desc>"));
    assert!(svg.contains("&lt;script&gt; &amp; \""));
    assert!(!svg.contains("<script>"));
    assert!(!svg.contains("url(test)"));
}
