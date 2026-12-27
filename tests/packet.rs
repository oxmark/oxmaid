#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn parses_packet_aliases_and_mixed_field_syntax() {
    let source = r#"%% Leading comment
packet-beta title Header %% Inline comment
0 - 7: 'First'
+ 3: "Count with \"quotes\" and %% text" %% Trailing comment
11: "Last"
"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::Packet);
    assert_eq!(detect("packet\n").unwrap(), DiagramKind::Packet);
    let Diagram::Packet(packet) = parse(source).unwrap() else {
        panic!("expected a packet");
    };
    assert_eq!(packet.title.as_deref(), Some("Header"));
    let fields: Vec<_> = packet
        .fields
        .iter()
        .map(|field| (field.start, field.end, field.label.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            (0, 7, "First"),
            (8, 10, "Count with \"quotes\" and %% text"),
            (11, 11, "Last"),
        ]
    );
    assert!(render("packet")
        .unwrap()
        .contains(r#"viewBox="0 0 1026 15""#));
}

#[test]
fn renders_words_and_single_bits_at_mermaid_positions() {
    let svg = render("packet\n0: \"A\"\n1: \"B\"\n+31: \"Across\"").unwrap();
    assert!(svg.contains(r#"viewBox="0 0 1026 109""#));
    assert!(svg.contains(r#"<svg id="oxmaid" width="100%""#));
    assert!(svg.contains(r#"style="max-width: 1026px;""#));
    assert!(svg.contains(r#"<rect x="65" y="15" width="955" height="32" class="packetBlock""#));
    assert!(svg.contains(r#"<rect x="1" y="62" width="27" height="32" class="packetBlock""#));
    assert!(svg.contains(r#"<text x="14.5" y="60" class="packetByte start""#));
    assert!(svg.contains(r#"text-anchor="middle">32</text>"#));
    assert_eq!(svg.matches(">Across</text>").count(), 2);
}

#[test]
fn mirrors_each_row_and_honors_packet_geometry() {
    let svg = render(
        r#"---
config:
  packet:
    bitsPerRow: 8
    bitOrder: descending
    rowHeight: 24
    bitWidth: 20
    paddingX: 2
    paddingY: 4
    useMaxWidth: false
---
packet
+6: "First"
+5: "Across""#,
    )
    .unwrap();
    assert!(svg.contains(r#"viewBox="0 0 162 90""#));
    assert!(svg.contains(r#"width="162""#) && svg.contains(r#"height="90""#));
    assert!(svg.contains(r#"<rect x="41" y="14" width="118" height="24""#));
    assert!(svg.contains(r#"<rect x="1" y="14" width="38" height="24""#));
    assert!(svg.contains(r#"<rect x="101" y="52" width="58" height="24""#));
    assert!(svg.contains(r#"<text x="101" y="50" class="packetByte start""#));
    assert!(svg.contains(r#"text-anchor="start">10</text>"#));
    assert!(svg.contains(r#"text-anchor="end">8</text>"#));
}

#[test]
fn applies_init_options_and_hides_bit_numbers() {
    let svg = render(
        r#"%%{init: {config: {bitsPerRow: 4, showBits: false}}}%%
packet
+5: 'Two rows'"#,
    )
    .unwrap();
    assert!(svg.contains(r#"viewBox="0 0 130 79""#));
    assert!(svg.contains(r#"<rect x="1" y="5" width="123" height="32""#));
    assert!(svg.contains(r#"<rect x="1" y="42" width="27" height="32""#));
    assert!(!svg.contains(r#"class="packetByte"#));
}

#[test]
fn escapes_labels_and_accessibility_and_validates_paint_values() {
    let svg = render_with(
        r#"---
title: "Front & title"
config:
  theme: dark
  themeVariables:
    packet:
      labelColor: red
      blockFillColor: 'url(https://example.test/a.svg)'
---
packet
accTitle: A & B
accDescr {
    two   lines
    <description>
}
0: "<svg onload=alert(1)> & #quot;""#,
        &RenderOptions {
            id_prefix: "p\"acket".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"id="p&quot;acket""#));
    assert!(svg.contains(r#"aria-labelledby="chart-title-p&quot;acket""#));
    assert!(svg.contains(r#"<title id="chart-title-p&quot;acket">A &amp; B</title>"#));
    assert!(svg.contains("two lines\n&lt;description&gt;</desc>"));
    assert!(svg.contains(">&lt;svg onload=alert(1)&gt; &amp; \"</text>"));
    assert!(svg.contains(">Front &amp; title</text>"));
    assert!(!svg.contains("<svg onload="));
    // The only url() left is Mermaid's own neo gradient, now that the id is
    // escaped and the stylesheet compiles.
    assert!(!svg.contains("example.test"));

    // Mermaid drops `blockFillColor`, which is not one of its config keys.
    let svg = support::render(
        "%%{init: {theme: 'dark', themeVariables: {packet: {labelColor: 'red', blockFillColor: 'url(x)'}}}}%%\npacket\n0: \"A\"",
    )
    .unwrap();
    assert!(svg.contains(".packetLabel{fill:red;font-size:12px;}"));
    assert!(!svg.contains("url(x)"));
}

#[test]
fn rejects_invalid_field_ranges_and_syntax() {
    for (source, line, message) in [
        ("packet\n1: \"Gap\"", 2, "not contiguous"),
        ("packet\n+8: \"First\"\n7: \"Overlap\"", 3, "not contiguous"),
        ("packet\n1-0: \"Reversed\"", 2, "invalid"),
        ("packet\n+0: \"Empty\"", 2, "zero bit field"),
        ("packet\n0: unquoted", 2, "quoted packet label"),
        ("packet\n0: \"Unclosed", 2, "unclosed packet label"),
        ("packet\n0: \"One\";\n", 2, "end of line"),
        ("packet\n+01: \"Leading zero\"", 2, "expected ':'"),
        (
            "packet\n0-9007199254740992: \"Too wide\"",
            2,
            "supported range",
        ),
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{source}");
        assert_eq!(error.line(), line, "{source}");
        assert!(error.message().contains(message), "{source}: {error}");
    }
}
