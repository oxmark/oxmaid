#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::flowchart::{Arrow, Direction, EdgeEnd, NodeShape, Stroke};
use oxmaid::{Diagram, ErrorKind};

fn chart(src: &str) -> oxmaid::flowchart::Flowchart {
    match oxmaid::parse(src).unwrap() {
        Diagram::Flowchart(f) => f,
        #[allow(unreachable_patterns)]
        _ => panic!("not a flowchart"),
    }
}

#[test]
fn header_and_direction() {
    assert_eq!(chart("graph LR\nA").direction, Direction::LeftRight);
    assert_eq!(chart("flowchart").direction, Direction::TopBottom);
    assert_eq!(chart("graph TD;A-->B").edges.len(), 1);
}

#[test]
fn shapes() {
    let src = "flowchart TD\n a[r] & b(r) & c([s]) & d[[s]] & e[(c)] & f((c)) & g(((d))) & h{d} & i{{h}} & j>a] & k[/p/] & l[\\p\\] & m[/t\\] & n[\\t/] & o[\"quoted [x]\"] & p[/path]";
    let f = chart(src);
    let shapes: Vec<NodeShape> = f.nodes.iter().map(|n| n.shape).collect();
    use NodeShape::*;
    assert_eq!(
        shapes,
        [
            Rect,
            Rounded,
            Stadium,
            Subroutine,
            Cylinder,
            Circle,
            DoubleCircle,
            Diamond,
            Hexagon,
            Odd,
            LeanRight,
            LeanLeft,
            TrapezoidBottom,
            TrapezoidTop,
            Rect,
            Rect
        ]
    );
    assert_eq!(f.node("o").unwrap().label, "quoted [x]");
    assert_eq!(f.node("p").unwrap().label, "/path");
}

#[test]
fn links() {
    let f = chart("graph TD\nA---B\nB-.->C\nC==>D\nD-- t1 -->E\nE-. t2 .->F\nF== t3 ==>G\nG<-->H\nH--oI\nI--xJ\nJ--->A\nK~~~L\nM-->|t4|N");
    let e: Vec<_> = f
        .edges
        .iter()
        .map(|e| (e.stroke, e.start, e.end, e.length, e.label.as_deref()))
        .collect();
    use Arrow::*;
    use Stroke::*;
    assert_eq!(
        e,
        [
            (Normal, None, None, 1, Option::None),
            (Dotted, None, Point, 1, Option::None),
            (Thick, None, Point, 1, Option::None),
            (Normal, None, Point, 1, Some("t1")),
            (Dotted, None, Point, 1, Some("t2")),
            (Thick, None, Point, 1, Some("t3")),
            (Normal, Point, Point, 1, Option::None),
            (Normal, None, Circle, 1, Option::None),
            (Normal, None, Cross, 1, Option::None),
            (Normal, None, Point, 2, Option::None),
            (Invisible, None, None, 1, Option::None),
            (Normal, None, Point, 1, Some("t4")),
        ]
    );
}

#[test]
fn chains_and_groups() {
    let f = chart("graph TD\nA & B --> C --> D & E");
    let pairs: Vec<(String, String)> = f
        .edges
        .iter()
        .map(|e| (f.end_id(e.from).to_string(), f.end_id(e.to).to_string()))
        .collect();
    let expected = [("A", "C"), ("B", "C"), ("C", "D"), ("C", "E")];
    assert_eq!(pairs, expected.map(|(a, b)| (a.to_string(), b.to_string())));
}

#[test]
fn edge_ids_keep_pair_order_and_address_annotations() {
    let f = chart(
        "flowchart TD\nA & B custom@--> C & D\nB --> C\nB again@--> C\nB --> C\nC --> B\ncustom@{ animate: true }\nL_B_C_2@{ animation: fast }",
    );
    let ids: Vec<_> = f.edges.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        ["L_A_C_0", "L_A_D_0", "custom", "L_B_D_0", "L_B_C_2", "again", "L_B_C_4", "L_C_B_0"]
    );
    assert!(f.edges[2].animate);
    assert_eq!(f.edges[4].animation.as_deref(), Some("fast"));
}

#[test]
fn edge_ids_are_unique_across_pairs_and_explicit_ids() {
    let src = "flowchart TD\nA_B --> C\nU L_A_B_C_0-1@--> V\nA --> B_C\nW L_A_B_C_0@--> X\nP L_Y_Z_0@--> Q\nY --> Z\nL_A_B_C_0@{ animate: true }\nL_A_B_C_0-2@{ animation: fast }";
    let f = chart(src);
    let ids: Vec<_> = f.edges.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "L_A_B_C_0",
            "L_A_B_C_0-1",
            "L_A_B_C_0-2",
            "L_W_X_0",
            "L_Y_Z_0",
            "L_Y_Z_0-3"
        ]
    );
    assert!(f.edges[0].animate);
    assert_eq!(f.edges[2].animation.as_deref(), Some("fast"));
    let svg = support::render(src).unwrap();
    for id in ids {
        assert_eq!(svg.matches(&format!(r#"data-id="{id}""#)).count(), 1);
    }
}

#[test]
fn ids_with_dashes_and_redefinition() {
    let f = chart("graph TD\nmy-node-->other.node\nmy-node[Label<br>two lines]");
    assert_eq!(f.nodes.len(), 2);
    assert_eq!(f.node("my-node").unwrap().label, "Label\ntwo lines");
    assert!(f.node("other.node").is_some());
}

#[test]
fn subgraphs_and_classes() {
    let f = chart(
        "---\ntitle: x\n---\n%% comment\nflowchart TB\nsubgraph one [First]\n a1 --> a2\n subgraph inner\n  a3\n end\nend\nsubgraph two\n b1\nend\nclassDef hot fill:#f96\nclass a1,b1 hot\na2:::hot\nstyle a3 fill:#bbf",
    );
    // Subgraphs are listed in closing order, as in Mermaid.
    let ids: Vec<&str> = f.subgraphs.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["inner", "one", "two"]);
    assert_eq!(f.title.as_deref(), Some("x"));
    assert_eq!(f.subgraphs[1].title, "First");
    assert_eq!(f.subgraphs[0].parent, Some(1));
    assert_eq!(f.node("a1").unwrap().subgraph, Some(1));
    assert_eq!(f.node("a3").unwrap().subgraph, Some(0));
    assert_eq!(f.node("b1").unwrap().subgraph, Some(2));
    assert_eq!(f.node("a1").unwrap().classes, ["hot"]);
    assert_eq!(f.node("a2").unwrap().classes, ["hot"]);
    assert_eq!(
        f.node("a3").unwrap().styles,
        [("fill".to_string(), "#bbf".to_string())]
    );
}

#[test]
fn links_to_subgraphs() {
    let f = chart(
        "flowchart TB\nsubgraph one\n a1\nend\nsubgraph two\n b1\nend\none --> two\nb1 --> one",
    );
    assert_eq!(f.nodes.len(), 2);
    assert_eq!(f.edges[0].from, EdgeEnd::Subgraph(0));
    assert_eq!(f.edges[0].to, EdgeEnd::Subgraph(1));
    assert_eq!(f.edges[1].from, EdgeEnd::Node(f.node_index("b1").unwrap()));
    assert!(support::render("flowchart TB\nsubgraph one\n a1\nend\nsubgraph two\n b1\nend\none --> two\nsubgraph empty\nend\nempty --> a1").is_ok());
}

#[test]
fn errors_have_positions() {
    let e = oxmaid::parse("flowchart TD\n  A --> \n").unwrap_err();
    assert_eq!((e.kind(), e.line()), (ErrorKind::Syntax, 2));
    let e = oxmaid::parse("flowchart TD\n  A[open --> B").unwrap_err();
    assert_eq!((e.line(), e.column()), (2, 4));
    let e = oxmaid::parse("flowchart TD\nsubgraph s\nA").unwrap_err();
    assert!(e.message().contains("never closed"));
    let e = oxmaid::parse("flowchart XY").unwrap_err();
    assert_eq!(e.column(), 11);
    assert_eq!(oxmaid::parse("").unwrap_err().kind(), ErrorKind::Empty);
    assert_eq!(
        oxmaid::parse("nope").unwrap_err().kind(),
        ErrorKind::UnknownDiagram
    );
}

#[test]
fn renders_svg() {
    for dir in ["TD", "BT", "LR", "RL"] {
        let svg = support::render(&format!(
            "flowchart {dir}\nA[Start] -->|go| B{{Ok?}}\nB --> A\nB --> B\nC"
        ))
        .unwrap();
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains("<p>Start</p>") && svg.contains("<p>go</p>"));
        assert_eq!(svg.matches(r#"class="node default""#).count(), 3);
        assert!(svg.contains(r#"data-look="neo""#));
        // The stylesheet has `infinite` animations; no number may be inf.
        assert!(!svg.contains("NaN") && !svg.replace("infinite", "").contains("inf"));
    }
}

#[test]
fn renders_classic_look() {
    for dir in ["TD", "BT", "LR", "RL"] {
        let svg = support::render(&format!(
            "---\nconfig:\n  look: classic\n---\nflowchart {dir}\nA[Start] -->|go| B{{Ok?}}\nB --> A\nB --> B\nC"
        ))
        .unwrap();
        assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
        assert!(svg.contains(">Start</tspan>") && svg.contains(">go</tspan>"));
        assert_eq!(svg.matches(r#"class="node""#).count(), 3);
        assert!(!svg.contains("NaN") && !svg.contains("inf"));
    }
}

#[test]
fn classic_renders_click_links_and_accessibility_metadata() {
    let svg = support::render(concat!(
        "---\nconfig:\n  look: classic\n---\n",
        "flowchart TD\n",
        "accTitle: Diagram & links\n",
        "accDescr: Steps <1> and 2\n",
        "A --> B\n",
        "click A href \"https://example.test/path?a=1&b=2\" \"Open & read\" _blank\n",
    ))
    .unwrap();
    assert!(svg.contains(r#"aria-labelledby="chart-title-oxmaid""#));
    assert!(svg.contains(r#"aria-describedby="chart-desc-oxmaid""#));
    assert!(svg.contains(r#"<title id="chart-title-oxmaid">Diagram &amp; links</title>"#));
    assert!(svg.contains(r#"<desc id="chart-desc-oxmaid">Steps &lt;1&gt; and 2</desc>"#));
    assert!(svg.contains(concat!(
        r#"<a href="https://example.test/path?a=1&amp;b=2" target="_blank">"#,
        r#"<g class="node" id="oxmaid-node-A"><title>Open &amp; read</title>"#,
    )));
    assert!(svg.contains(r#"</g></a><g class="node" id="oxmaid-node-B">"#));
}

#[test]
fn classic_draws_parent_subgraphs_behind_and_around_children() {
    for dir in ["TD", "BT", "LR", "RL"] {
        let svg = support::render(&format!(
            "---\nconfig:\n  look: classic\n---\nflowchart {dir}\n\
             subgraph outer\nsubgraph middle\nsubgraph inner\nA\nend\nend\nend"
        ))
        .unwrap();
        let cluster = |id: &str| {
            let marker = format!(r#"class="cluster" id="oxmaid-{id}"><rect "#);
            let start = svg.find(&marker).unwrap();
            let attrs = &svg[start + marker.len()..];
            let attr = |name| {
                attrs
                    .split_once(&format!("{name}=\""))
                    .unwrap()
                    .1
                    .split_once('"')
                    .unwrap()
                    .0
                    .parse::<f64>()
                    .unwrap()
            };
            let (x, y) = (attr("x"), attr("y"));
            (start, [x, y, x + attr("width"), y + attr("height")])
        };
        let (outer_start, outer) = cluster("outer");
        let (middle_start, middle) = cluster("middle");
        let (inner_start, inner) = cluster("inner");
        assert!(outer_start < middle_start && middle_start < inner_start);
        for (parent, child) in [(outer, middle), (middle, inner)] {
            assert!(parent[0] < child[0] && parent[1] < child[1]);
            assert!(parent[2] > child[2] && parent[3] > child[3]);
        }
    }
}

#[test]
fn neo_layout_keeps_chains_straight() {
    // Brandes-Köpf placement lines a simple chain up on one column.
    let svg = support::render("flowchart TD\nA --> B --> C --> D").unwrap();
    let xs: Vec<&str> = svg
        .split(r#"class="node default""#)
        .skip(1)
        .filter_map(|s| s.split("translate(").nth(1)?.split(',').next())
        .collect();
    assert_eq!(xs.len(), 4);
    assert!(xs.iter().all(|x| *x == xs[0]), "{xs:?}");
}

#[test]
fn neo_writes_edge_styles_in_precedence_order_like_mermaid() {
    let svg = support::render(concat!(
        "flowchart TD\nA --> B\n",
        "linkStyle default stroke:#f00,opacity:0.5\n",
        "linkStyle 0 stroke:#00f,stroke-width:3px\n",
    ))
    .unwrap();
    let edge = svg
        .split('<')
        .find(|tag| tag.starts_with("path ") && tag.contains(r#"data-edge="true""#))
        .unwrap();
    let style = edge
        .split_once(r#" style=""#)
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    // Mermaid 12.3 writes the merged styles twice: once after the dash
    // array, once more after `;;`.
    assert_eq!(
        style,
        "stroke-dasharray: 0 0 32 4; stroke-dashoffset: 0;stroke:#f00;opacity:0.5;stroke:#00f;stroke-width:3px;fill:none;;;stroke:#f00;opacity:0.5;stroke:#00f;stroke-width:3px;fill:none"
    );
}

#[test]
fn escapes_text_and_drops_unsafe_styles() {
    let svg =
        support::render("graph TD\nA[\"<script>&\"]\nstyle A fill:url(javascript:x),stroke:#f00")
            .unwrap();
    assert!(svg.contains("&lt;script&gt;&amp;"));
    assert!(!svg.contains("javascript"));
    assert!(svg.contains("stroke:#f00 !important"));
}

#[test]
fn sample_diagrams_render() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/diagrams");
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        support::render(&src).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
}

#[test]
fn link_on_a_continuation_line() {
    // Mermaid's link tokens start with `\s*`, newlines included.
    let f = chart("flowchart TB\n  a{{\"x\"}}\n  --> b\n  b\n  -- text --> c");
    assert_eq!(f.edges.len(), 2);
    assert_eq!(f.nodes.len(), 3);
}

#[test]
fn quotes_stay_raw_in_html_labels() {
    let svg = support::render("flowchart TB\n  a[\"it's #quot;x#quot;\"]").unwrap();
    assert!(svg.contains("<p>it's \"x\"</p>"), "{svg}");
}
