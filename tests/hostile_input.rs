//! Inputs that used to crash the process, panic or run for minutes.
//!
//! A server may render Markdown it does not trust, so each of these must
//! end quickly with either an SVG or an error.
#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::ErrorKind;

fn nested(open: impl Fn(usize) -> String, leaf: &str, close: &str, depth: usize) -> String {
    let mut src = String::new();
    for i in 0..depth {
        src.push_str(&open(i));
    }
    src.push_str(leaf);
    for _ in 0..depth {
        src.push_str(close);
    }
    src
}

#[test]
fn c4_boundary_without_alias_is_an_error() {
    // Used to recurse until the stack overflowed.
    for alias in ["", "global"] {
        let src = format!("C4Context\nBoundary({alias}, \"B\") {{\n  Person(p, \"P\")\n}}\n");
        let err = support::render(&src).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax, "{alias:?}");
    }
}

#[test]
fn elk_flowchart_with_a_node_named_root_renders() {
    // Used to panic in the ELK graph importer.
    let src = "---\nconfig:\n  layout: elk\n---\nflowchart LR\nroot --> d\n";
    assert!(support::render(src).is_ok());
}

#[test]
fn subgraph_without_an_id_is_an_error() {
    let src = "flowchart LR\nsubgraph [T]\n  direction TB\n  subgraph inner\n    a\n  end\nend\n";
    let err = support::render(src).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Syntax);
}

#[test]
fn contradictory_architecture_alignments_render() {
    // Used to take more than a minute and 500 MB.
    let src = "architecture-beta
  group t1(cloud)[T1]
  service a2(server)[A2] in t1
  service a3(server)[A3] in t1
  group t2(database)[T2]
  service b1(database)[B1] in t2
  service b2(database)[B2] in t2
  service b3(database)[B3] in t2
  align row b1 b2 b3 a3
  align column a2 b2
  align column a3 b3
";
    assert!(support::render(src).is_ok());
}

fn architecture_groups(depth: usize) -> String {
    let mut src = String::from("architecture-beta\n  group g0(cloud)[G0]\n");
    for i in 1..depth {
        src.push_str(&format!("  group g{i}(cloud)[G{i}] in g{}\n", i - 1));
    }
    src.push_str(&format!("  service s(server)[S] in g{}\n", depth - 1));
    src
}

#[test]
fn architecture_groups_nest_128_levels() {
    assert!(oxmaid::parse(&architecture_groups(128)).is_ok());
    let err = oxmaid::parse(&architecture_groups(129)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Syntax);
}

fn class_namespaces(depth: usize) -> String {
    let body = nested(
        |i| format!("namespace N{i} {{\n"),
        "class C\n",
        "}\n",
        depth,
    );
    format!("classDiagram\n{body}")
}

#[test]
fn class_namespaces_nest_128_levels() {
    oxmaid::parse(&class_namespaces(128)).unwrap();
    let err = oxmaid::parse(&class_namespaces(129)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Syntax);
}

fn venn(sets: usize) -> String {
    let mut src = String::from("venn-beta\n");
    for i in 0..sets {
        src.push_str(&format!("  set S{i}\n"));
    }
    src
}

#[test]
fn venn_set_pairs_count_as_edges() {
    // 32 sets make 496 pairs, 33 make 528: over the 500 edge limit.
    assert!(oxmaid::parse_with(&venn(32), &oxmaid::RenderOptions::mermaid12()).is_ok());
    let err = support::render(&venn(33)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn repeated_venn_regions_count_with_each_repeat() {
    // 31 unions list 31 pairs and their 30 repeats make 465; 32 make 528.
    let repeats = |n: usize| format!("venn-beta\nset A\nset B\n{}", "union A,B\n".repeat(n));
    support::render(&repeats(31)).unwrap();
    let err = support::render(&repeats(32)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    // Every overlap of five sets is far below the limit.
    let mut src = String::from("venn-beta\nset A\nset B\nset C\nset D\nset E\n");
    for mask in 1u32..32 {
        let sets: Vec<&str> = ["A", "B", "C", "D", "E"]
            .into_iter()
            .enumerate()
            .filter_map(|(i, set)| (mask >> i & 1 == 1).then_some(set))
            .collect();
        if sets.len() > 1 {
            src.push_str(&format!("union {}\n", sets.join(",")));
        }
    }
    oxmaid::parse_with(&src, &oxmaid::RenderOptions::mermaid12()).unwrap();
}

#[test]
fn mermaid_13_venn_pairs_weigh_ten_edges() {
    let options = oxmaid::RenderOptions::mermaid13();
    oxmaid::parse_with(&venn(32), &options).unwrap();
    for src in [venn(33), format!("venn-beta\n{}", "set A\n".repeat(500))] {
        let err = oxmaid::render_with(&src, &options).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    }
}

#[test]
fn nodes_and_flows_without_edges_count_against_the_limit() {
    let lines = |head: &str, line: &dyn Fn(usize) -> String, n: usize| {
        let mut src = String::from(head);
        for i in 0..n {
            src.push_str(&line(i));
        }
        src
    };
    let mindmap = |n| lines("mindmap\n root\n", &|i| format!("  n{i}\n"), n);
    let sankey = |n| lines("sankey-beta\n", &|_| "a,b,4\n".into(), n);
    let architecture = |n| {
        let service = |i| format!("service s{i}(server)[S]\n");
        lines("architecture-beta\n", &service, n)
    };
    for (accepted, refused) in [
        (mindmap(500), mindmap(501)),
        (sankey(500), sankey(501)),
        (architecture(500), architecture(501)),
    ] {
        oxmaid::parse_with(&accepted, &oxmaid::RenderOptions::mermaid12()).unwrap();
        let err = support::render(&refused).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    }
}

fn blocks(depth: usize) -> String {
    let body = nested(|i| format!("block:b{i}\n"), "leaf\n", "end\n", depth);
    format!("block\n{body}")
}

#[test]
fn block_nesting_is_capped_by_layout_cost() {
    // Layout time doubled with each level.
    oxmaid::parse_with(&blocks(22), &oxmaid::RenderOptions::mermaid12()).unwrap();
    let err = oxmaid::parse_with(&blocks(23), &oxmaid::RenderOptions::mermaid12()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

fn swimlane(links: usize) -> String {
    let mut src = String::from("---\nconfig:\n  layout: swimlane\n---\nflowchart LR\n");
    for i in 0..links {
        src.push_str(&format!("  n{i} --> n{}\n", i + 1));
    }
    src
}

#[test]
fn swimlane_links_count_once_like_mermaid() {
    let options = oxmaid::RenderOptions::mermaid12();
    let diagram = oxmaid::parse(&swimlane(500)).unwrap();
    assert!(diagram.check_limits(&options).is_ok());
    let err = support::render(&swimlane(501)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    assert!(err
        .message()
        .starts_with("Edge limit exceeded. 501 edges found"));
}

#[test]
fn font_settings_cannot_load_external_resources() {
    let src = "---\nconfig:\n  fontFamily: \"x; background: url(https://example.com/t)\"\n  themeCSS: \"@import 'https://example.com/a.css';\"\n---\nflowchart LR\nA --> B\n";
    let svg = support::render(src).unwrap();
    assert!(!svg.contains("example.com"));
}

/// Renders on a thread with the 2 MB stack that Rust gives its threads.
fn render_on_a_thread(src: String) -> Result<String, oxmaid::Error> {
    std::thread::spawn(move || support::render(&src))
        .join()
        .unwrap()
}

#[test]
fn deeply_nested_configuration_does_not_overflow_the_stack() {
    // A stack overflow aborts the process: no caller can catch it.
    let deep = |open: &str, close: &str, n: usize| open.repeat(n) + "1" + &close.repeat(n);
    let body = "flowchart LR\nA --> B\n";
    let cases = [
        format!("%%{{init: {}}}%%\n{body}", deep("{\"a\":", "}", 60_000)),
        format!("%%{{init: {}}}%%\n{body}", deep("{\"a\":[", "]}", 60_000)),
        format!("---\nconfig: {}\n---\n{body}", deep("[", "]", 60_000)),
        format!(
            "---\nconfig:\n  a: {}\n---\n{body}",
            deep("{a: ", "}", 60_000)
        ),
        format!("---\n{}a: 1\n---\n{body}", "- ".repeat(20_000)),
        format!(
            "---\n{}---\n{body}",
            (0..2_000)
                .map(|i| " ".repeat(i) + "a:\n")
                .collect::<String>()
        ),
        format!(
            "%%{{init: {{\"themeCSS\": \"{}\"}}}}%%\n{body}",
            deep("a{", "}", 60_000)
        ),
        format!(
            "%%{{init: {{\"themeCSS\": \"a{{b:{}}}\"}}}}%%\n{body}",
            deep("(", ")", 60_000)
        ),
        format!("flowchart LR\nA@{{ a: {} }}\n", deep("[", "]", 20_000)),
        format!("flowchart LR\nA@{{ a: {} }}\n", deep("{a: ", "}", 8_000)),
        format!(
            "sequenceDiagram\nlinks A: {{\"a\": {}}}\n",
            deep("[", "]", 20_000)
        ),
    ];
    for src in cases {
        let _ = render_on_a_thread(src);
    }
}

#[test]
fn nested_configuration_still_applies() {
    let src = "---\nconfig:\n  themeVariables:\n    primaryColor: \"#123456\"\n---\nclassDiagram\nclass A\n";
    let with = support::render(src).unwrap();
    assert_ne!(with, support::render("classDiagram\nclass A\n").unwrap());
}

fn with_elk(setting: &str, body: &str) -> String {
    format!("---\nconfig:\n  layout: elk\n  elk:\n    {setting}\n---\n{body}\n")
}

#[test]
fn elk_strategies_that_are_not_ported_render_with_the_default_ones() {
    let settings = [
        "cycleBreakingStrategy: GREEDY",
        "cycleBreakingStrategy: INTERACTIVE",
        "cycleBreakingStrategy: MODEL_ORDER",
        "cycleBreakingStrategy: GREEDY_MODEL_ORDER",
        "cycleBreakingStrategy: typo",
        "nodePlacementStrategy: SIMPLE",
        "nodePlacementStrategy: NETWORK_SIMPLEX",
        "nodePlacementStrategy: LINEAR_SEGMENTS",
        "nodePlacementStrategy: INTERACTIVE",
        "layeringStrategy: LONGEST_PATH",
        "layeringStrategy: COFFMAN_GRAHAM",
        "considerModelOrder: PREFER_EDGES",
        "forceNodeModelOrder: true",
        "mergeEdges: true",
        "preset: legacy",
        "preset: modelOrder",
        "preset: depthFirst",
    ];
    let bodies = [
        "flowchart LR\nA --> B --> C --> A",
        "flowchart LR\nsubgraph s\ndirection TB\nA --> B --> A\nend\nB --> C --> A",
        "stateDiagram-v2\nA --> B\nB --> A",
        "erDiagram\nA ||--|| B : x\nB ||--|| A : y",
        "classDiagram\nA --> B\nB --> A",
        "agentflow\nA --> B --> A",
    ];
    for body in bodies {
        for setting in settings {
            let src = with_elk(setting, body);
            assert!(support::render(&src).is_ok(), "{src}");
        }
    }
}

#[test]
fn a_link_to_the_container_of_its_node_renders() {
    // ELK cannot route these links.
    for src in [
        "flowchart LR\nsubgraph Outer\ndirection TB\nsubgraph Inner\nA --> Inner\nend\nend\n",
        "stateDiagram-v2\nstate Order {\nstate Payment {\nPayment --> Ship\n}\nstate Ship {\na --> b\n}\n}\n",
    ] {
        assert!(support::render(src).unwrap().contains("marker-end"), "{src}");
    }
}

#[test]
fn er_subgraphs_with_the_same_name_render() {
    let src = "erDiagram\nsubgraph orders\nA\nend\nsubgraph orders\nB\nend\n";
    assert!(support::render(src).is_ok());
}
