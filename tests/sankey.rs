#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn parses_both_aliases_quoted_fields_and_numeric_prefixes() {
    let source = "sankey-beta\r\n\r\n\
                  \"North, \"\"NY\"\"\",\"South\r\n\r\n Carolina\",+.25e2junk\r\n\
                  \"South\r\n Carolina\",__proto__,3\r\n\
                  \"North, \"\"NY\"\"\",\"South\r\n Carolina\",2";
    assert_eq!(detect(source).unwrap(), DiagramKind::Sankey);
    assert_eq!(detect("sankey\nA,B,1").unwrap(), DiagramKind::Sankey);
    let Diagram::Sankey(diagram) = parse(source).unwrap() else {
        panic!("expected a Sankey diagram");
    };
    assert_eq!(
        diagram.nodes,
        ["North, \"NY\"", "South\n Carolina", "__proto__"]
    );
    let links: Vec<_> = diagram
        .links
        .iter()
        .map(|link| (link.source, link.target, link.value))
        .collect();
    assert_eq!(links, [(0, 1, 25.0), (1, 2, 3.0), (0, 1, 2.0)]);
}

#[test]
fn renders_weighted_node_totals_and_keeps_parallel_links() {
    let svg = render("sankey\nA,B,1\nA,B,2\nB,C,5\nA,C,1").unwrap();
    assert!(svg.contains(r#"viewBox="0 0 600 400""#));
    assert!(svg.contains(r#"<rect height="266.66666666666674" width="10""#));
    assert!(svg.contains(r#"<rect height="333.33333333333337" width="10""#));
    assert!(svg.contains(r#"<rect height="400" width="10""#));
    assert_eq!(svg.matches(r#"class="link""#).count(), 4);
    assert_eq!(
        svg.matches(r#"stroke-width="66.66666666666667""#).count(),
        2
    );
    assert!(svg.contains("A\n4</text>"));
    assert!(svg.contains("B\n5</text>"));
    assert!(svg.contains("C\n6</text>"));
}

#[test]
fn applies_each_alignment_for_shorter_paths() {
    for (align, source_x, sink_x) in [
        ("left", 0, 300),
        ("right", 100, 400),
        ("center", 100, 300),
        ("justify", 0, 400),
    ] {
        let input = format!(
            "---\nconfig:\n  sankey:\n    width: 410\n    nodeAlignment: {align}\n    useMaxWidth: false\n---\nsankey\na,b,8\nb,c,8\nc,d,8\nd,e,8\nx,c,4\nc,y,4"
        );
        let svg = render(&input).unwrap();
        assert!(svg.contains(r#"width="410""#) && svg.contains(r#"height="400""#));
        assert!(svg.contains(&format!(r#"id="node-6" transform="translate({source_x},"#)));
        assert!(svg.contains(&format!(r#"id="node-7" transform="translate({sink_x},"#)));
    }
}

#[test]
fn renders_outlined_values_and_source_colors() {
    let svg = render(
        r##"---
config:
  sankey:
    labelStyle: outlined
    nodeWidth: 20
    prefix: $
    suffix: B
    linkColor: source
    nodeColors:
      A: '#ddbbee'
---
sankey
A,B,10
B,C,10"##,
    )
    .unwrap();
    assert_eq!(svg.matches(r#"class="sankey-label-bg""#).count(), 3);
    assert_eq!(svg.matches(r#"class="sankey-label-fg""#).count(), 3);
    assert!(svg.contains("A\n$10B</text>"));
    assert!(svg.contains(r##"stroke="#ddbbee" stroke-width="400""##));
    assert!(svg.contains(r##"fill="#4e79a7""##));
    assert!(svg.contains(r##"width="20" fill="#ddbbee""##));
    assert!(!svg.contains("<linearGradient"));
}

#[test]
fn emits_safe_svg_for_node_labels_ids_and_zero_flows() {
    let svg = render_with(
        "sankey\n\"<i>Test</i>\",\"with \"\"quotes\"\" & text\",0",
        &RenderOptions {
            id_prefix: "san\"key".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.starts_with(r#"<svg id="san&quot;key""#));
    assert!(svg.contains(r#"id="node-1""#));
    assert!(svg.contains(r#"id="linearGradient-3""#));
    assert!(svg.contains("&lt;i&gt;Test&lt;/i&gt;"));
    assert!(svg.contains(r#"with "quotes" &amp; text"#));
    // Zero flows leave d3-sankey's geometry undefined, as in Mermaid.
    assert!(svg.contains(r#"stroke-width="NaN""#));
    assert!(svg.contains(r#"viewBox="16 -13 568.20703125 16""#));
    assert!(!svg.contains("<i>"));
}

#[test]
fn rejects_invalid_weights_csv_and_cycles() {
    for (source, message) in [
        ("sankey", "expected at least one"),
        ("sankey\nA,B,", "nonempty CSV field"),
        ("sankey\nA,B,1,2", "three-field CSV record"),
        ("sankey\n\"A,B,1", "unclosed quoted CSV field"),
        ("sankey\nA,B,-1", "finite and nonnegative"),
        ("sankey\nA,B,NaN", "finite and nonnegative"),
        ("sankey\nA,B,1e9999", "finite and nonnegative"),
        ("sankey\nA,B,1e308\nA,C,1e308", "total flow exceeds"),
        ("sankey\nA,B,1\nB,A,2", "circular link"),
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{source}");
        assert!(error.message().contains(message), "{error}");
        assert!(error.column() > 0, "{error}");
    }
}

#[test]
fn sankey_dense_adjacency_keeps_stable_geometry() {
    use std::fmt::Write;

    let mut source = String::from(
        "---\nconfig:\n  sankey:\n    showValues: false\n    nodePadding: 2\n---\nsankey\n",
    );
    for i in 0..8 {
        for j in 0..6 {
            writeln!(source, "S{i},T{j},{}", (i * 3 + j * 7) % 11 + 1).unwrap();
            if (i + j) % 3 == 0 {
                writeln!(source, "S{i},T{j},0.125").unwrap();
            }
        }
    }
    for j in 0..6 {
        writeln!(source, "T{j},All,{}", (j + 1) * 4).unwrap();
    }
    let svg = render(&source).unwrap();
    let paths: Vec<_> = svg
        .split("<path d=\"")
        .skip(1)
        .map(|path| path.split_once('"').unwrap().0)
        .collect();
    assert_eq!(paths.len(), 70);
    assert_eq!(
        paths[..3],
        [
            "M10,40.20833333333333C152.5,40.20833333333333,152.5,275.50850340136043,295,275.50850340136043",
            "M10,40.9468537414966C152.5,40.9468537414966,152.5,276.2470238095237,295,276.2470238095237",
            "M10,5.2517006802721085C152.5,5.2517006802721085,152.5,5.2517006802721085,295,5.2517006802721085",
        ]
    );
    assert_eq!(
        paths[69],
        "M305,356.11989795918356C447.5,356.11989795918356,447.5,234.10800823159445,590,234.10800823159445"
    );
}
