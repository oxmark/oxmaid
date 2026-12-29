#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::er::{Cardinality, Direction};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn er_parses_entity_aliases_rows_and_cardinalities() {
    let source = r#"---
title: Company database
---
erDiagram
  direction LR
  c["Customer Account"] {
    int? `account.id` PK, FK "key"
    List~int, string~ values
    DECIMAL(10,2) price
  }
  p[Profile]
  c ||--o| p : "owns profile"
  p many optionally to 1 c : belongs
  2.5 ||-.|{ p : offers
"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::Er);
    let Diagram::Er(er) = parse(source).unwrap() else {
        panic!("expected an ER diagram");
    };
    assert_eq!(er.title.as_deref(), Some("Company database"));
    assert_eq!(er.direction, Direction::LeftRight);
    assert_eq!(er.entities[0].alias.as_deref(), Some("Customer Account"));
    assert_eq!(er.entities[0].attributes[0].name, "account.id");
    assert_eq!(er.entities[0].attributes[0].data_type, "int?");
    assert_eq!(er.entities[0].attributes[0].keys, ["PK", "FK"]);
    assert_eq!(er.entities[0].attributes[0].comment.as_deref(), Some("key"));
    assert_eq!(er.entities[0].attributes[1].data_type, "List~int, string~");
    assert_eq!(er.entities[0].attributes[2].data_type, "DECIMAL(10,2)");
    assert_eq!(er.entities[2].name, "2.5");
    assert_eq!(
        er.relationships[0].from_cardinality,
        Cardinality::ExactlyOne
    );
    assert_eq!(er.relationships[0].to_cardinality, Cardinality::ZeroOrOne);
    assert!(er.relationships[0].identifying);
    assert_eq!(
        er.relationships[1].from_cardinality,
        Cardinality::ZeroOrMore
    );
    assert!(!er.relationships[1].identifying);
    assert_eq!(er.relationships[2].to_cardinality, Cardinality::OneOrMore);
}

#[test]
fn er_renders_tables_labeled_crow_foot_edges_and_self_loops() {
    let input = r#"erDiagram
  CUSTOMER {
    int id PK
    string name "display"
  }
  CUSTOMER ||--o{ ORDER : "places<br>online"
  CUSTOMER ||..o{ CUSTOMER : refers
"#;
    let svg = render(input).unwrap();
    assert!(svg.contains(r#"aria-roledescription="er""#));
    assert!(svg.contains(r#"class="label attribute-keys""#));
    assert!(svg.contains("<p>PK</p>"));
    assert!(svg.contains("<p>display</p>"));
    assert!(svg.contains(r#"class="row-rect-even""#));
    assert!(svg.contains(r#"marker-start="url(#oxmaid_er-onlyOneStart)""#));
    assert!(svg.contains(r#"marker-end="url(#oxmaid_er-zeroOrMoreEnd)""#));
    assert!(svg.contains(r#"class="edge-thickness-normal edge-pattern-dashed relationshipLine""#));
    assert!(svg.contains("stroke-dasharray: 0 0 2 2"));
    assert!(svg.contains("<p>places<br>online</p>"));
    assert!(svg.contains("<p>refers</p>"));
    assert!(svg.contains(r#"id="oxmaid-id_entity-CUSTOMER-0_entity-CUSTOMER-0_1""#));
}

#[test]
fn er_keeps_nested_subgraphs_and_styles_their_members() {
    let input = r#"erDiagram
  subgraph commerce["Commerce Data"]
    Customer:::highlight
    subgraph stock[Stock System]
      direction LR
      Product
    end
  end
  stock ||--o{ Customer : joins
  classDef highlight fill:#e9f,stroke:#444
  style commerce fill:#eef
  class Product highlight
"#;
    let Diagram::Er(er) = parse(input).unwrap() else {
        panic!("expected an ER diagram");
    };
    assert_eq!(er.subgraphs[0].id, "stock");
    assert_eq!(er.subgraphs[0].direction, Some(Direction::LeftRight));
    assert_eq!(er.subgraphs[0].members, ["Product"]);
    assert_eq!(er.subgraphs[1].members, ["Customer", "stock"]);
    assert_eq!(er.entities[0].classes, ["default", "highlight"]);
    assert_eq!(er.entities[1].classes, ["default", "highlight"]);
    assert_eq!(er.relationships[0].from, "stock");
    let svg = Diagram::Er(er).to_svg(&RenderOptions::mermaid12());
    assert!(svg.contains("<p>Commerce Data</p>"));
    assert!(svg.contains("<p>Stock System</p>"));
    assert!(svg.contains(r#"<rect style="fill:#eef !important""#));
    assert!(svg.contains(r#"style="fill:#e9f !important;stroke:#444 !important""#));
    assert!(svg.contains("<p>joins</p>"));
    assert!(svg.contains(r#"id="oxmaid-id_stock_entity-Customer-0_0""#));
}

#[test]
fn er_escapes_titles_comments_and_links_with_distinct_marker_ids() {
    let source = r#"---
title: Tables & columns
config:
  er:
    useMaxWidth: false
---
erDiagram
  accTitle: Data & relationships
  accDescr {API schema
    with two tables.}
  A["Customer <script>"] {
    list~String~ name "<svg onload=alert(1)>"
  }
  B ||--o| A : "points at & names"
  style A stroke:url(bad),fill:#abc
"#;
    let svg = render_with(
        source,
        &RenderOptions {
            id_prefix: "model\"er".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-labelledby="chart-title-model&quot;er""#));
    assert!(svg.contains("Data &amp; relationships"));
    assert!(svg.contains("API schema\nwith two tables."));
    assert!(svg.contains(r#"class="erDiagramTitleText">Tables &amp; columns</text>"#));
    assert!(svg.contains("<p>Customer &lt;script&gt;</p>"));
    assert!(!svg.contains("<script"));
    assert!(svg.contains("<p>&lt;svg onload=alert(1)&gt;</p>"));
    assert!(!svg.contains("<svg onload"));
    // Mermaid's `&lt;` workaround leaves a generic type as plain text in
    // the div, without its span.
    assert!(svg.contains(r#"text-align: start;">list&lt;String&gt;</div>"#));
    assert!(svg.contains("<p>points at &amp; names</p>"));
    assert!(svg.contains(r#"marker-end="url(#model&quot;er_er-zeroOrOneEnd)""#));
    assert!(!svg.contains("url(bad)"));
    assert!(!svg.contains(r#"width="100%""#));
}

#[test]
fn er_rejects_malformed_diagrams_with_syntax_positions() {
    for source in [
        "erDiagram\nCustomer { int }",
        "erDiagram\nA ||-- B : labels",
        "erDiagram\nA ||--|| B",
        "erDiagram\nA ||--|| B : 1",
        "erDiagram\nA[\"\"]",
        "erDiagram\nsubgraph group\nThing",
        "erDiagram\nend",
    ] {
        let err = parse(source).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax, "{source}");
        assert!(err.line() >= 2);
        assert!(err.column() > 0);
    }
}

#[test]
fn er_subgraphs_lay_out_like_mermaid() {
    // Mermaid's ELK layout keeps a subgraph's own direction out of a graph
    // whose edges cross its border: the entities stack in the diagram's
    // direction either way.
    let source = r#"erDiagram
direction TB
subgraph G [Group]
  direction LR
  A ||--o{ B : contains
end
B ||--o{ Z : leaves
Q ||--o{ A : enters"#;
    let options = RenderOptions {
        id_prefix: "d".into(),
        ..RenderOptions::mermaid12()
    };
    for source in [
        source.to_string(),
        source.replace("direction LR", "direction BT"),
    ] {
        let svg = render_with(&source, &options).unwrap();
        for (id, at) in [
            ("A-0", "86, 292.5"),
            ("B-1", "86, 442.5"),
            ("Z-2", "86, 658.5"),
            ("Q-3", "86, 52.5"),
        ] {
            assert!(
                svg.contains(&format!(
                    r#"id="d-entity-{id}" data-color-id="color-{}" data-look="neo" transform="translate({at})""#,
                    &id[2..]
                )),
                "{id}"
            );
        }
        for path in [
            r#"<path d="M86,333L86,402" id="d-id_entity-A-0_entity-B-1_0""#,
            r#"<path d="M86,483L86,517L86,618" id="d-id_entity-B-1_entity-Z-2_1""#,
            r#"<path d="M86,93L86,194L86,252" id="d-id_entity-Q-3_entity-A-0_2""#,
        ] {
            assert!(svg.contains(path), "{path}");
        }
    }
}

#[test]
fn er_crossing_relationships_hop_like_mermaid() {
    let source = "erDiagram
  A ||--o{ D : x
  A ||--o{ E : x
  A ||--o{ F : x
  B ||--o{ D : y
  B ||--o{ E : y
  B ||..o{ F : y
  C ||--o{ D : z
  C ||--o{ E : z
  C ||--o{ F : z
";
    let options = RenderOptions {
        id_prefix: "d".into(),
        ..RenderOptions::mermaid12()
    };
    let svg = render_with(source, &options).unwrap();
    // Mermaid 12.3's path, with its two hops and the dash length of the
    // rewritten path.
    assert!(svg.contains(
        r#"<path d="M62,93 L62,226.929 Q62,234 69.071,234 L139.5,234 A6,6 0 0 1 151.5,234 L159.5,234 A6,6 0 0 1 171.5,234 L258.429,234 Q265.5,234 265.5,241.071 L265.5,274" id="d-id_entity-A-0_entity-E-2_1" class="edge-thickness-normal edge-pattern-solid relationshipLine" style="stroke-dasharray: 0 0 392.87646484375 0; stroke-dashoffset: 0;fill:none;fill:none""#
    ));
}
