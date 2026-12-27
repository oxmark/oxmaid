#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::agentflow::{Agentflow, EdgeKind, NodeKind};
use oxmaid::config::Value;
use oxmaid::flowchart::{Direction, EdgeEnd, NodeShape};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

fn model(source: &str) -> Agentflow {
    let Diagram::Agentflow(agent) = parse(source).unwrap() else {
        panic!("expected an Agentflow diagram")
    };
    agent
}

#[test]
fn detects_agentflow_and_render_shapes_by_kind() {
    let source = r#"agentflow-beta LR
    source["Input"]@{ shape: input }
    task["Plan"]
    tool[["Search"]]
    check{"Ready?"}
    document["Notes"]@{ shape: refdoc }
    action{{"Publish"}}
    connector search["Search API"]
    source --> task --> tool --> check --> action
    check -.- document"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::Agentflow);
    let agent = model(source);
    assert_eq!(agent.graph.direction, Direction::LeftRight);
    for (id, kind, shape) in [
        ("source", NodeKind::Input, NodeShape::LeanRight),
        ("task", NodeKind::Task, NodeShape::Rounded),
        ("tool", NodeKind::Tool, NodeShape::Subroutine),
        ("check", NodeKind::Decision, NodeShape::Diamond),
        ("document", NodeKind::Refdoc, NodeShape::LinedDocument),
        ("action", NodeKind::Action, NodeShape::Hexagon),
        ("search", NodeKind::Connector, NodeShape::Rounded),
    ] {
        assert_eq!(agent.kinds[id], kind);
        assert_eq!(agent.graph.node(id).unwrap().shape, shape);
    }
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"aria-roledescription="agentflow""#));
    assert!(svg.contains("af-kind-connector"));
    assert!(svg.contains(r#"<g class="basic label-container outer-path" transform="translate(0,"#));
    assert!(svg.contains("_agentflow-hierarchyEnd\""));
}

#[test]
fn models_metadata_and_the_three_edge_semantics() {
    let source = r#"agentflow-beta TB
    start["New request"]@{ shape: input, description: "A; B" }
    connector service["Service"]@{ protocol: http, endpoint: "https://example.org/api" }
    use_tool["Fetch"]
    use_tool@{
      shape: tool
      connectorRef: service.fetch
      params: [one, two]
      __proto__: "discard me"
    }
    start request@--> use_tool
    request@{ instruction: "Read once", animate: true }
    use_tool -- failed --x start
    use_tool -..- document"#;
    let agent = model(source);
    assert_eq!(
        agent.edge_kinds,
        [EdgeKind::Sequence, EdgeKind::Failure, EdgeKind::Reference]
    );
    let edge = &agent.graph.edges[0];
    assert_eq!(edge.id, "request");
    assert!(edge.animate);
    assert_eq!(agent.graph.edges[1].label.as_deref(), Some("failed"));
    assert_eq!(
        agent.metadata["request"]
            .get("instruction")
            .and_then(Value::as_str),
        Some("Read once")
    );
    assert_eq!(
        agent.metadata["service"]
            .get("endpoint")
            .and_then(Value::as_str),
        Some("https://example.org/api")
    );
    let tool = &agent.metadata["use_tool"];
    assert_eq!(
        tool.get("connectorRef").and_then(Value::as_str),
        Some("service.fetch")
    );
    assert!(matches!(tool.get("params"), Some(Value::List(items)) if items.len() == 2));
    assert!(tool.get("__proto__").is_none());
}

#[test]
fn global_scope_is_independent_of_declaration_order() {
    let source = r#"agentflow-beta
    flow outer["Outer"]
      flow inner
        direction LR
        input --> process --> result
      end
    end
    global
      input["Shared input"]
    end
    flow
      standalone
    end"#;
    let agent = model(source);
    let sg = &agent.graph.subgraphs;
    assert_eq!(agent.global, ["input"]);
    assert_eq!(sg[0].id, "inner");
    assert_eq!(sg[0].title, "");
    assert_eq!(sg[0].direction, Some(Direction::LeftRight));
    assert_eq!(sg[0].parent, Some(1));
    assert_eq!(sg[2].id, "subGraph2");
    assert_eq!(agent.graph.node("input").unwrap().subgraph, None);
    assert_eq!(agent.graph.node("process").unwrap().subgraph, Some(0));
    assert_eq!(agent.graph.node("standalone").unwrap().subgraph, Some(2));
}

#[test]
fn collapsed_flows_hide_descendants_and_keep_cross_boundary_routes() {
    let source = r#"agentflow-beta TB
    start --> internal
    flow outer["Outer"]@{ view: collapsed }
      flow inner["Inner"]
        internal --> secret
        secret --> secret
      end
    end
    secret --> finish
    outer --x finish"#;
    let agent = model(source);
    assert_eq!(agent.graph.edges.len(), 5);
    assert_eq!(agent.graph.edges[4].from, EdgeEnd::Subgraph(1));
    assert_eq!(agent.graph.subgraphs[0].parent, Some(1));
    let svg = render(source).unwrap();
    assert!(svg.contains("collapsed-indicator"));
    assert!(svg.contains("Outer"));
    assert!(!svg.contains("-agentflow-internal-"));
    assert!(!svg.contains("-agentflow-secret-"));
    assert_eq!(svg.matches("data-edge=\"true\"").count(), 4);
}

#[test]
fn removed_and_unsupported_shapes_fall_back_but_unknown_names_fail() {
    let agent =
        model("agentflow-beta\nold((Circle))\noldDoc@{ shape: doc }\nbox@{ shape: folder }\n");
    assert_eq!(agent.kinds["old"], NodeKind::Task);
    assert_eq!(agent.kinds["oldDoc"], NodeKind::Task);
    assert_eq!(agent.kinds["box"], NodeKind::Task);
    assert_eq!(agent.shape_diagnostics.len(), 3);
    assert!(agent.shape_diagnostics[0].removed);
    assert!(agent.shape_diagnostics[1].removed);
    assert!(!agent.shape_diagnostics[2].removed);

    for source in [
        "agentflow-beta\nnode@{ shape: unknown-shape }",
        "agentflow-beta\nnode@{ shape: INPUT }",
        "agentflow-beta\nnode@{ shape: 42 }",
        "agentflow-beta\nA ==> B",
        "agentflow-beta\nA -.-> B",
        "agentflow-beta\nA --- B",
        "agentflow-beta\nflow a\nA",
        "agentflow-beta\nA@{ shape: input",
        "agentflow-beta\nglobal Scope\nA\nend",
    ] {
        assert_eq!(
            parse(source).unwrap_err().kind(),
            ErrorKind::Syntax,
            "{source}"
        );
    }
}

#[test]
fn supports_front_matter_accessibility_and_sanitizes_labels() {
    let source = r#"---
title: Review queue
config:
  agentflow:
    theme: dark
    useMaxWidth: false
---
agentflow-beta
accTitle: A & B
accDescr {
  Review & scheduling
}
flow team["Team"]
  title["Safe <script>alert(1)</script>"]
  decision{What's next?}
  title --> decision
end"#;
    let agent = model(source);
    assert_eq!(agent.graph.title.as_deref(), Some("Review queue"));
    assert_eq!(agent.graph.config.theme.as_deref(), Some("dark"));
    let svg = render(source).unwrap();
    assert!(svg.contains("A &amp; B"));
    assert!(svg.contains("Review &amp; scheduling"));
    assert!(svg.contains("Review queue"));
    assert!(svg.contains("agentflowTitleText"));
    assert!(svg.contains("flow-cluster"));
    assert!(!svg.contains("<script"));
    assert!(!svg.contains("width=\"100%\""));
}

#[test]
fn cross_flow_links_do_not_create_containment_cycles() {
    let source = r#"agentflow-beta TB
flow A["Alpha"]
    a["Task A"]
    a --> B
end
flow B["Beta"]
    b["Task B"]
    b --> A
end"#;
    let agent = model(source);
    let a = agent
        .graph
        .subgraphs
        .iter()
        .position(|flow| flow.id == "A")
        .unwrap();
    let b = agent
        .graph
        .subgraphs
        .iter()
        .position(|flow| flow.id == "B")
        .unwrap();
    assert_eq!(agent.graph.subgraphs[a].parent, Some(b));
    assert_eq!(agent.graph.subgraphs[b].parent, None);
    assert_eq!(agent.graph.node("a").unwrap().subgraph, Some(a));
    assert_eq!(agent.graph.node("b").unwrap().subgraph, Some(b));
    assert_eq!(agent.graph.edges.len(), 2);
    assert_eq!(agent.graph.edges[0].to, EdgeEnd::Subgraph(b));
    assert_eq!(agent.graph.edges[1].to, EdgeEnd::Subgraph(a));
    let svg = render(source).unwrap();
    for label in ["Alpha", "Beta", "Task A", "Task B"] {
        assert!(svg.contains(label), "missing {label} in SVG");
    }
}

#[test]
fn joins_continued_agentflow_edges() {
    let source = r#"agentflow-beta LR
a["First"] -->
  b["Second"]
b
  --x c["Third"]
c -..-
  doc["Document"]
c -->|look up|
  d["Result"]"#;
    let agent = model(source);
    let edges: Vec<_> = agent
        .graph
        .edges
        .iter()
        .zip(&agent.edge_kinds)
        .map(|(edge, kind)| {
            let (EdgeEnd::Node(a), EdgeEnd::Node(b)) = (edge.from, edge.to) else {
                panic!("expected two node endpoints");
            };
            (
                agent.graph.nodes[a].id.as_str(),
                agent.graph.nodes[b].id.as_str(),
                *kind,
                edge.label.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        edges,
        [
            ("a", "b", EdgeKind::Sequence, None),
            ("b", "c", EdgeKind::Failure, None),
            ("c", "doc", EdgeKind::Reference, None),
            ("c", "d", EdgeKind::Sequence, Some("look up")),
        ],
    );
}

/// Cases of Mermaid's e2e corpus given `layout: layered`, with the FNV-1a 64
/// hash and length of the SVG Mermaid 12.4.1 renders for them (id `d`).
#[test]
fn layered_layouts_match_mermaid() {
    let cases = [
        (
            r#"---
description: >-
  Three levels of nested `flow` containers (review_agent > pipeline >
  extract/assess), each holding its own simple two-node chain, to verify
  deeply nested flow container layout.
config:
  layout: layered
---
agentflow-beta LR
  flow review_agent["Code Review Agent"]
    flow pipeline["Review Pipeline"]
      flow extract["Extract Changes"]
        receive_pr("Receive PR")
        analysis["Code Analysis"]
        receive_pr --> analysis
      end
      flow assess["Assess Risk"]
        evaluate("Evaluate")
        risk["Risk Assessment"]
        evaluate --> risk
      end
      extract --> assess
    end
  end
"#,
            0xec1f81af33b009e2_u64,
            17365,
        ),
        (
            r#"---
description: >-
  A single `decision`-shaped node with three labeled outgoing branches
  (bug/feature/question), each routing to a different downstream node.
config:
  layout: layered
---
agentflow-beta TB
  triage["Triage"]@{ shape: decision }
  triage -- bug --> bugfix["Bug Fix"]
  triage -- feature --> feature_work["Feature Work"]
  triage -- question --> answer["Answer"]
"#,
            0x6546e3bf2e8d6c8c_u64,
            17066,
        ),
        (
            r#"---
description: >-
  Two flow containers where the first (f1) is set to `view: "collapsed"`
  and has an outgoing edge to the second (f2), checking basic collapsed
  container rendering and the edge leaving it.
config:
  layout: layered
---
agentflow-beta LR
  flow f1["Flow One"]
    step1["Step 1"]
    step2["Step 2"]
    step1 --> step2
  end
  flow f2["Flow Two"]
    step3["Step 3"]
  end
  f1@{ view: "collapsed" }
  f1 --> f2
"#,
            0xeb371213df5cfd63_u64,
            14185,
        ),
    ];
    let options = RenderOptions {
        id_prefix: "d".into(),
        ..RenderOptions::mermaid12()
    };
    for (n, (source, hash, len)) in cases.into_iter().enumerate() {
        let svg = render_with(source, &options).unwrap();
        let got = svg.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        assert_eq!((got, svg.len()), (hash, len), "case {n}");
    }
}
