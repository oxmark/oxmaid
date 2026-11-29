use oxmaid::{detect, parse, render, Diagram, DiagramKind, ErrorKind};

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
        svg.contains("translate(20,70)\"><rect class=\"treemapLeaf\" width=\"331\" height=\"310\"")
    );
    assert!(svg.contains(">Item B2</text>"));
    assert_eq!(svg.matches("class=\"treemapLeaf\"").count(), 4);
}

#[test]
fn supports_metadata_styles_and_formatted_values() {
    let src = r##"---
config:
  treemap:
    valueFormat: '$,.2f'
---
treemap
  title Expenses
  accTitle: Budget & Costs
  'All'
    'A & B', 1,234.5 :::highlight
  classDef highlight fill:#fff, color:#abc, stroke:#222
"##;
    let svg = render(src).unwrap();
    assert!(svg.contains(">Budget &amp; Costs</title>"));
    assert!(svg.contains(">Expenses</text>"));
    assert!(svg.contains(">A &amp; B</text>"));
    assert!(svg.contains(">$1,234.50</text>"));
    assert!(svg.contains("fill=\"#fff\""));
    assert!(svg.contains("stroke=\"#222\""));
}

#[test]
fn rejects_malformed_treemap_items() {
    for tail in [
        "section",
        "\"a\": -5",
        "\"a\": not-a-number",
        "\"a\" :::name?",
    ] {
        let error = parse(&format!("treemap\n{tail}")).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, 2));
    }
}
