#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::wardley::{Flow, ForceKind, NodeKind, Strategy};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

const MAP: &str = r#"wardley-beta
title Tea service
accTitle: A tea service
accDescr {
User-facing demand
and dependencies.
}
size [800, 500]
evolution Genesis@0.2 / Concept -> Build@0.5 -> Buy@0.8 -> Commodity@1.0
anchor "Tea drinker" [0.90, 0.95]
component "Hot water" [0.60, 0.50] label [-18, 25] (buy) (inertia)
component Stove [0.30, 0.20] (build)
component Grid [0.20, 0.90] (market)
"Tea drinker" -> "Hot water"
"Hot water" +> Stove; heats water
Stove -.-> Grid +<
Grid +'alternate coverage'<> Stove; ignored
evolve Stove 0.35
"#;

#[test]
fn wardley_parses_value_chains_coordinates_and_sourcing() {
    assert_eq!(detect(MAP).unwrap(), DiagramKind::Wardley);
    let diagram = parse(MAP).unwrap();
    assert_eq!(diagram.kind(), DiagramKind::Wardley);
    let Diagram::Wardley(map) = diagram else {
        panic!("expected a Wardley map");
    };
    assert_eq!(map.title.as_deref(), Some("Tea service"));
    assert_eq!(map.acc_title.as_deref(), Some("A tea service"));
    assert_eq!(
        map.acc_descr.as_deref(),
        Some("User-facing demand\nand dependencies.")
    );
    assert_eq!(map.size, Some((800.0, 500.0)));
    assert_eq!(map.stages[0].name, "Genesis / Concept");
    assert_eq!(map.stages[0].boundary, Some(0.2));
    assert_eq!(map.nodes[0].kind, NodeKind::Anchor);
    assert_eq!(map.nodes[0].position.visibility, 90.0);
    let water = &map.nodes[1];
    assert_eq!(water.position.evolution, 50.0);
    assert_eq!(water.label_offset, Some((-18.0, 25.0)));
    assert_eq!(water.strategy, Some(Strategy::Buy));
    assert!(water.inertia);
    assert_eq!(map.links[1].flow, Some(Flow::Forward));
    assert_eq!(map.links[2].flow, Some(Flow::Backward));
    assert!(map.links[2].dashed);
    assert_eq!(map.links[3].flow, Some(Flow::Bidirectional));
    assert_eq!(map.links[3].label.as_deref(), Some("alternate coverage"));
    assert_eq!(map.trends[0].target.evolution, 35.0);
    assert_eq!(map.trends[0].target.visibility, 30.0);
}

#[test]
fn wardley_projects_stages_nodes_and_flow_links() {
    let svg = render_with(
        MAP,
        &RenderOptions {
            id_prefix: "tea".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"viewBox="0 0 800 500""#));
    assert!(svg.contains(r#"aria-describedby="chart-desc-tea""#));
    assert!(svg.contains(r#"<title id="chart-title-tea">A tea service</title>"#));
    assert!(svg.contains(r#"class="wardley-stage-label" x="118.4""#));
    assert!(svg.contains(r#"class="wardley-buy-overlay" cx="400" cy="209.60000000000002" r="12""#));
    assert!(svg.contains(r#"class="wardley-link wardley-link--dashed""#));
    assert!(svg.contains(r##"marker-start="url(#link-arrow-start-tea)""##));
    assert!(svg.contains(r##"marker-end="url(#link-arrow-end-tea)""##));
    assert!(svg.contains(r#"class="wardley-inertia""#));
    assert_eq!(svg.matches(r#"class="wardley-market-dot""#).count(), 3);
    assert!(svg.contains(r#"class="wardley-trend""#));
}

#[test]
fn wardley_resolves_pipeline_children_and_omits_links_back_to_the_parent() {
    let source = "wardley-beta\n\
        pipeline Kettle {\n\
        component Electric [0.83]\n\
        component Campfire [0.27] label [-30, 22]\n\
        }\n\
        component Kettle [0.6, 0.5]\n\
        component Water [0.7, 0.4]\n\
        Water->Kettle\n\
        Kettle -> Electric\n\
        Electric -> Kettle\n\
        Campfire -.-> Electric";
    let Diagram::Wardley(map) = parse(source).unwrap() else {
        panic!("expected a Wardley map");
    };
    assert!(map.nodes[0].pipeline_parent);
    assert_eq!(map.nodes[2].position.visibility, 60.0);
    assert_eq!(map.nodes[3].kind, NodeKind::PipelineComponent);
    assert_eq!(map.links[1].target, "Kettle_Electric");
    assert_eq!(map.links[3].source, "Kettle_Campfire");
    let svg = render(source).unwrap();
    assert_eq!(svg.matches(r#"class="wardley-pipeline-box""#).count(), 1);
    assert_eq!(
        svg.matches(r#"class="wardley-pipeline-evolution-link""#)
            .count(),
        1
    );
    assert_eq!(svg.matches(r#"class="wardley-link""#).count(), 2);
    assert_eq!(
        svg.matches(r#"class="wardley-link wardley-link--dashed""#)
            .count(),
        1
    );
    assert!(svg.contains("wardley-node--pipeline-component"));
}

#[test]
fn wardley_renders_annotations_notes_and_forces_as_escaped_svg() {
    let source = r#"wardley-beta
annotations [0.0, 0.9]
annotation 2,[0.5,0.7] "Second text"
annotation 1,[0.8,0.2] "First text"
note "<script>pwn()</script> & 😀" [0.4, 0.5]
accelerator Cloud [0.1, 0.15]
deaccelerator Legacy [0.24, 0.32]
"#;
    let Diagram::Wardley(map) = parse(source).unwrap() else {
        panic!("expected a Wardley map");
    };
    assert_eq!(map.forces[0].kind, ForceKind::Accelerator);
    assert_eq!(map.forces[1].kind, ForceKind::Deaccelerator);
    assert_eq!(map.annotations[0].number, 2.0);
    assert_eq!(map.annotations[0].position.evolution, 70.0);
    let svg = render(source).unwrap();
    assert!(svg.find("1. First text").unwrap() < svg.find("2. Second text").unwrap());
    assert!(svg.contains("wardley-annotations-box"));
    assert!(svg.contains("wardley-accelerators"));
    assert!(svg.contains("wardley-deaccelerators"));
    assert!(svg.contains("&lt;script&gt;pwn()&lt;/script&gt; &amp; 😀"));
    assert!(!svg.contains("<script>"));
}

#[test]
fn wardley_ignores_its_config_section_but_applies_theme_overrides() {
    let source = "---
config:
  theme: dark
  wardley-beta:
    width: 740
    height: 410
    padding: 32
    nodeRadius: 9
    showGrid: true
    useMaxWidth: false
  themeVariables:
    wardley:
      axisColor: orange
      componentFill: pink
---
wardley-beta
component A [0.2, 0.3]";
    let svg = render(source).unwrap();
    // Mermaid drops the `wardley-beta` section: it is not one of its config
    // keys, so the default canvas is used.
    assert!(svg.contains(r#"viewBox="0 0 900 600""#));
    assert!(svg.contains(r#"style="max-width: 900px;""#));
    assert!(!svg.contains(r#"class="wardley-grid""#));
    assert!(svg.contains(r#"r="6" fill="pink""#));
    let svg = render(&format!("{source}\nsize [500, 300]")).unwrap();
    assert!(svg.contains(r#"viewBox="0 0 500 300""#));
}

#[test]
fn wardley_rejects_malformed_clauses_at_the_original_source_line() {
    for invalid in [
        "component A [0, 1]",
        "component A [110.5, 0.5]",
        "component A [0.5, 0.5] (refactor)",
        "component A [0.5, 0.5] label [1, 0.5]",
        "annotation 1, [0.5, 0.5] missing_quotes",
        "pipeline Missing {\ncomponent X [0.5]\n}",
        "evolution Only",
        "A -> B;",
    ] {
        let error = parse(&format!("wardley-beta\n%% comment\n{invalid}")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{invalid}");
        assert_eq!(error.line(), 3, "{invalid}");
    }
}
