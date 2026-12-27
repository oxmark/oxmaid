#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::RenderOptions;

#[test]
fn render_options_apply_to_classic_flowcharts() {
    let src = "---\nconfig:\n  look: classic\n---\nflowchart TB\nA --> B & C";
    let options = RenderOptions {
        font_family: "serif".into(),
        font_size: 28.0,
        node_spacing: 100.0,
        rank_spacing: 110.0,
        padding: 48.0,
        theme: oxmaid::Theme {
            node_fill: "#123456".into(),
            ..oxmaid::Theme::default()
        },
        ..RenderOptions::mermaid12()
    };
    let svg = oxmaid::render_with(src, &options).unwrap();
    assert!(svg.contains(r#"<g font-family="serif" font-size="28">"#));
    assert!(svg.contains(r##"fill="#123456""##));
    let bounds = |svg: &str| {
        svg.split_once("viewBox=\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap()
            .split_whitespace()
            .map(|part| part.parse::<f64>().unwrap())
            .collect::<Vec<_>>()
    };
    let sized = bounds(&svg);
    for (field, axis) in [("nodes", 2), ("ranks", 3), ("padding", 2)] {
        let mut smaller = options.clone();
        match field {
            "nodes" => smaller.node_spacing = 20.0,
            "ranks" => smaller.rank_spacing = 20.0,
            _ => smaller.padding = 20.0,
        }
        let svg = oxmaid::render_with(src, &smaller).unwrap();
        assert!(sized[axis] > bounds(&svg)[axis], "{field}");
    }
}

#[test]
fn all_renderers_use_the_configured_prefix_on_the_root() {
    let options = RenderOptions {
        id_prefix: "diagram-42".into(),
        ..RenderOptions::mermaid12()
    };
    for src in [
        "flowchart TB\nA --> B",
        "---\nconfig:\n  look: classic\n---\nflowchart TB\nA --> B",
        "sequenceDiagram\nA->>B: hello",
    ] {
        let svg = oxmaid::render_with(src, &options).unwrap();
        assert!(svg
            .split_once('>')
            .unwrap()
            .0
            .contains(r#"id="diagram-42""#));
    }
}

/// A configured font or `themeCSS` can hold `</style>`: like the browser,
/// the SVG keeps it escaped inside the `<style>` element.
#[test]
fn style_text_is_escaped() {
    for header in ["flowchart LR", "agentflow-beta", "classDiagram"] {
        let body = if header == "classDiagram" {
            "  A <|-- B"
        } else {
            "  A --> B"
        };
        let src = format!(
            "%%{{init: {{\"themeCSS\": \".a{{fill:red}} </style><script>alert(1)</script>\", \"fontFamily\": \"</style><script>\"}}}}%%\n{header}\n{body}\n"
        );
        let svg = support::render(&src).unwrap();
        assert!(!svg.contains("<script"), "{header}: {svg}");
        assert_eq!(svg.matches("</style>").count(), 1, "{header}");
    }
}
