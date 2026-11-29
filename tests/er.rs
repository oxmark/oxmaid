use oxmaid::er::{Cardinality, Direction};
use oxmaid::{detect, parse, render, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};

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
    assert!(svg.contains(">PK</text>"));
    assert!(svg.contains(">display</text>"));
    assert!(svg.contains(r#"class="row-rect-even""#));
    assert!(svg.contains(r#"marker-start="url(#oxmaid_er-onlyOneStart)""#));
    assert!(svg.contains(r#"marker-end="url(#oxmaid_er-zeroOrMoreEnd)""#));
    assert!(svg.contains(r#"class="edge-thickness-normal edge-pattern-dashed relationshipLine""#));
    assert!(svg.contains(r#"stroke-dasharray="8 8""#));
    assert!(svg.contains(">places</text>"));
    assert!(svg.contains(">online</text>"));
    assert!(svg.contains(">refers</text>"));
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
    let svg = Diagram::Er(er).to_svg(&RenderOptions::default());
    assert!(svg.contains(">Commerce Data</text>"));
    assert!(svg.contains(">Stock System</text>"));
    assert!(svg.contains(r##"fill="#eef""##));
    assert!(svg.contains(r##"fill="#e9f" stroke="#444""##));
    assert!(svg.contains(">joins</text>"));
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
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-labelledby="chart-title-model&quot;er""#));
    assert!(svg.contains("Data &amp; relationships"));
    assert!(svg.contains("API schema\nwith two tables."));
    assert!(svg.contains(">Tables &amp; columns</text>"));
    assert!(svg.contains("Customer &lt;script&gt;"));
    assert!(svg.contains("&lt;svg onload=alert(1)&gt;"));
    assert!(svg.contains("list&lt;String&gt;"));
    assert!(svg.contains("points at &amp; names"));
    assert!(svg.contains(r#"marker-end="url(#_oxmaid_6d6f64656c226572_er-zeroOrOneEnd)""#));
    assert!(!svg.contains("stroke=\"url("));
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
fn er_subgraphs_honor_local_direction() {
    let source = r#"erDiagram
direction TB
subgraph G [Group]
  direction LR
  A ||--o{ B : contains
end
B ||--o{ Z : leaves
Q ||--o{ A : enters"#;
    let position = |svg: &str, id| {
        let node = svg
            .split_once(&format!(r#"id="oxmaid-entity-{id}-"#))
            .unwrap()
            .1;
        let mut attrs = node
            .split_once(r#"class="basic label-container" "#)
            .unwrap()
            .1;
        let mut number = |key| {
            let prefix = format!(r#"{key}=""#);
            let (raw, rest) = attrs
                .split_once(&prefix)
                .unwrap()
                .1
                .split_once('"')
                .unwrap();
            attrs = rest;
            raw.parse::<f64>().unwrap()
        };
        (number("x"), number("y"), number("width"), number("height"))
    };
    let path = |svg: &str, edge| {
        let start = format!(r#"id="oxmaid-relation-{edge}" d=""#);
        svg.split_once(&start)
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .to_string()
    };

    let svg = render(source).unwrap();
    let (ax, ay, aw, _) = position(&svg, "A");
    let (bx, by, bw, bh) = position(&svg, "B");
    assert_eq!(ay, by);
    assert!(ax + aw < bx);
    assert!(path(&svg, 1).starts_with(&format!("M{},{}", bx + bw / 2.0, by + bh)));
    assert!(path(&svg, 2).ends_with(&format!("L{},{ay}", ax + aw / 2.0)));

    let reverse = render(&source.replace("direction LR", "direction BT")).unwrap();
    let (ax, ay, _, _) = position(&reverse, "A");
    let (bx, by, _, bh) = position(&reverse, "B");
    assert_eq!(ax, bx);
    assert!(by + bh < ay);
}
