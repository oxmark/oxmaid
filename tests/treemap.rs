#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

#[test]
fn lays_out_weighted_sections_and_leaves_at_mermaid_coordinates() {
    let src = "treemap-beta\n  \"Category A\"\n    \"Item A1\": 10\n    \"Item A2\": 20\n  \"Category B\"\n    \"Item B1\": 15\n    \"Item B2\": 25";
    assert_eq!(detect(src).unwrap(), DiagramKind::Treemap);
    let Diagram::Treemap(tree) = parse(src).unwrap() else {
        panic!("expected treemap");
    };
    assert_eq!(tree.nodes[2].parent, Some(0));
    assert_eq!(tree.nodes[5].parent, Some(3));
    assert_eq!(tree.nodes[5].value, Some(25.0));
    let svg = render(src).unwrap();
    assert!(svg.contains("viewBox=\"2 27 996 371\""));
    assert!(
        svg.contains("translate(20,70)\"><rect width=\"331\" height=\"310\" class=\"treemapLeaf\"")
    );
    assert!(svg.contains(">Item B2</text>"));
    assert_eq!(svg.matches("class=\"treemapLeaf\"").count(), 4);
}

#[test]
fn supports_metadata_styles_and_formatted_values() {
    let src = r##"---
config:
  treemap:
    valueFormat: '$.2f'
---
treemap
  title Expenses
  accTitle: Budget & Costs
  'All'
    'A & B', 1,234.5:::highlight
  classDef highlight fill:#fff, color:#abc, stroke:#222
"##;
    let svg = render(src).unwrap();
    assert!(svg.contains(">Budget &amp; Costs</title>"));
    assert!(svg.contains(">Expenses</text>"));
    assert!(svg.contains(">A &amp; B</text>"));
    assert!(svg.contains(">$1234.50</text>"));
    assert!(svg.contains("style=\"fill:#fff !important;stroke:#222 !important\""));
    assert!(svg.contains("#oxmaid .highlight&gt;*{fill:rgb(255, 255, 255)!important;color:rgb(170, 187, 204)!important;stroke:rgb(34, 34, 34)!important;}"));
}

#[test]
fn rejects_malformed_treemap_items() {
    for tail in [
        "section",
        "\"a\": -5",
        "\"a\": not-a-number",
        "\"a\" :::name?",
        "\"a\": 1 :::name",
    ] {
        let error = parse(&format!("treemap\n{tail}")).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, 2));
    }
}

#[test]
fn formats_treemap_values_with_d3_specifiers() {
    for (format, value, expected) in [
        (".2s", "1234567", "1.2M"),
        (".2s", "0.00001234", "12µ"),
        (".2s", "999999", "1.0M"),
        ("$0,0", "1234.5", "$1,234.5"),
        ("$,.2f", "1234567.123", "$1.2e+6"),
        ("$.2f", "1234.5", "$1234.50"),
        (".1%", "0.125", "12.5%"),
    ] {
        let source = format!(
            "---\nconfig:\n  treemap:\n    valueFormat: '{format}'\n---\ntreemap-beta\n  'Amount': {value}"
        );
        let svg = render(&source).unwrap();
        assert!(svg.contains(&format!(">{expected}</text>")), "{svg}");
    }
}
