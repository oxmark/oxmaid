#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, Diagram, DiagramKind};
use support::render;

#[test]
fn uses_dedicated_lane_bands_and_preserves_flowchart_api() {
    let source="swimlane-beta LR\nsubgraph requester [Requester]\n  request[Request]\nend\nsubgraph support [Support]\n  review[Review]\nend\nrequest -->|handoff| review";
    assert_eq!(detect(source).unwrap(), DiagramKind::Flowchart);
    let Diagram::Flowchart(chart) = parse(source).unwrap() else {
        panic!("expected flowchart model");
    };
    assert_eq!(chart.config.layout.as_deref(), Some("swimlane"));
    let svg = render(source).unwrap();
    assert_eq!(svg.matches("class=\"swimlane-body\"").count(), 2);
    assert_eq!(svg.matches("class=\"swimlane-title\"").count(), 2);
    assert!(svg.contains("aria-roledescription=\"swimlane\""));
    assert!(svg.contains("rotate(-90)"));
    assert!(svg.contains("handoff"));
}

#[test]
fn top_level_groups_form_lanes_and_nested_groups_keep_their_shape() {
    let source="swimlane-beta TB\nsubgraph one [Lane One]\n  subgraph detail [Detail]\n    A\n  end\nend\nsubgraph two [Lane Two]\n  B\nend\nA --> B";
    let svg = render(source).unwrap();
    assert_eq!(svg.matches("class=\"swimlane-title\"").count(), 2);
    assert!(svg.contains("class=\"cluster\" id=\"oxmaid-detail\""));
    assert!(!svg.contains("rotate(-90)"));
    assert!(svg.contains("A"));
    assert!(svg.contains("B"));
}

#[test]
fn supports_layout_overrides_and_cross_lane_rank_options() {
    let source = "swimlane-beta LR\nsubgraph a\n  A\nend\nsubgraph b\n  B\nend\nA --> B";
    let original = render(source).unwrap();
    let use_all_edges =
        format!("---\nconfig:\n  swimlane:\n    ignoreCrossLaneEdges: false\n---\n{source}");
    assert_ne!(render(&use_all_edges).unwrap(), original);
    let custom_layout = format!("---\nconfig:\n  swimlane:\n    layout: elk\n---\n{source}");
    assert!(!render(&custom_layout)
        .unwrap()
        .contains("class=\"swimlane-title\""));
}

#[test]
fn an_implicit_lane_groups_unassigned_nodes_at_render_time() {
    let source = "swimlane-beta LR\nsubgraph one\nA\nend\nsubgraph duplicate\nA\nend\nB\n  --> A";
    let Diagram::Flowchart(chart) = parse(source).unwrap() else {
        panic!("expected flowchart model");
    };
    assert_eq!(chart.edges.len(), 1);
    assert_eq!(chart.subgraphs.len(), 1);
    assert_eq!(
        chart
            .nodes
            .iter()
            .find(|node| node.id == "B")
            .unwrap()
            .subgraph,
        None
    );
    let svg = render(source).unwrap();
    assert_eq!(svg.matches("class=\"swimlane-title\"").count(), 2);
}

#[test]
fn preserves_an_empty_lane_with_empty_nested_groups() {
    let source = "swimlane-beta\nsubgraph parent [Department]\n subgraph waiting [Waiting]\n end\nend\nsubgraph after [Later]\n A\nend";
    let Diagram::Flowchart(chart) = parse(source).unwrap() else {
        panic!("expected a flowchart");
    };
    assert!(chart.subgraphs.iter().any(|group| group.id == "parent"));
    let svg = render(source).unwrap();
    assert_eq!(svg.matches("class=\"swimlane-title\"").count(), 2);
    assert!(svg.contains("Department"));
}

#[test]
fn cross_lane_links_avoid_intermediate_nodes() {
    fn attr<'a>(xml: &'a str, name: &str) -> &'a str {
        xml.split_once(&format!(" {name}=\""))
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
    }

    fn pair(text: &str) -> (f64, f64) {
        let (x, y) = text.split_once(',').unwrap();
        (x.trim().parse().unwrap(), y.trim().parse().unwrap())
    }

    for (direction, edge) in [("LR", "A --> B"), ("TB", "B --> A")] {
        let src = format!(
            "---\nconfig:\n  flowchart:\n    curve: linear\n---\nswimlane-beta {direction}\nsubgraph one\nA\nend\nsubgraph middle\nC\nend\nsubgraph three\nB\nend\n{edge}"
        );
        let svg = render(&src).unwrap();
        let blocker = svg.split_once("id=\"oxmaid-flowchart-C-1\"").unwrap().1;
        let transform = attr(blocker, "transform");
        let (x, y) = pair(
            transform
                .trim_start_matches("translate(")
                .trim_end_matches(')'),
        );
        let rect = blocker.split_once("<rect ").unwrap().1;
        let left = x + attr(rect, "x").parse::<f64>().unwrap();
        let top = y + attr(rect, "y").parse::<f64>().unwrap();
        let right = left + attr(rect, "width").parse::<f64>().unwrap();
        let bottom = top + attr(rect, "height").parse::<f64>().unwrap();

        let edges = svg.split_once("class=\"edges edgePaths\"").unwrap().1;
        let points: Vec<_> = attr(edges, "d")
            .split(['M', 'L'])
            .filter(|point| !point.is_empty())
            .map(pair)
            .collect();
        assert!(points.len() > 2, "no detour in {direction}");
        for segment in points.windows(2) {
            let [(ax, ay), (bx, by)] = [segment[0], segment[1]];
            // Mermaid's `fixCorners` chamfers linear corners with short
            // diagonal cuts; every longer run stays orthogonal.
            assert!(ax == bx || ay == by || (ax - bx).abs().max((ay - by).abs()) <= 10.0);
            assert!(
                ax.max(bx) <= left
                    || ax.min(bx) >= right
                    || ay.max(by) <= top
                    || ay.min(by) >= bottom,
                "edge {edge} crosses the intermediate node in {direction}"
            );
        }
    }
}

#[test]
fn swimlane_classic_look_keeps_lane_bands() {
    let source = r#"---
title: Order dispatch
config:
  theme: default
  look: classic
---
swimlane-beta LR
  subgraph Customer
    subgraph Account
      Browse[Browse catalogue]
    end
    Pay(Pay)
  end
  subgraph Warehouse
    Pick{Items ready?}
  end
  Ship[Ship order]
  Browse --> Pay
  Pay -->|assign| Pick
  Pick --> Ship
  linkStyle default stroke:#247,stroke-width:3px
  linkStyle 1 stroke:#d33,stroke-width:5px
"#;
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"aria-roledescription="swimlane""#));
    assert_eq!(svg.matches(r#"class="swimlane-body""#).count(), 3);
    assert_eq!(svg.matches(r#"class="swimlane-title""#).count(), 3);
    assert_eq!(svg.matches(r#"class="swimlane-label""#).count(), 3);
    assert_eq!(svg.matches("rotate(-90)").count(), 3);
    assert!(svg.contains(r#"class="cluster" id="oxmaid-Account""#));
    assert!(svg.contains(r#"id="oxmaid-node-Browse""#));
    assert!(svg.contains(r##"fill="#ECECFF" stroke="#9370DB""##));
    assert!(svg.contains(r##"fill="#FFFFDE" stroke="#AAAA33""##));
    assert!(svg.contains(r#"data-look="classic""#));
    assert!(svg.contains(r#"class="flowchartTitleText""#));
    assert!(svg.contains(">Order dispatch</tspan>"));
    assert!(svg.contains(">assign</tspan>"));
    for text in ["Browse catalogue", "Pay", "Items ready?", "Ship order"] {
        assert!(svg.contains(&format!(">{text}</tspan>")), "{svg}");
    }
    let edge_tags: Vec<_> = svg
        .split(r#"<path class="flowchart-link""#)
        .skip(1)
        .map(|tag| tag.split_once("/>").unwrap().0)
        .collect();
    assert_eq!(edge_tags.len(), 3);
    assert!(edge_tags[0].contains(r##"style="stroke:#247;stroke-width:3px;""##));
    assert!(edge_tags[1].contains(
        r##"style="stroke:#247;stroke-width:3px;stroke:#d33;stroke-width:5px;fill:none;""##,
    ));
    assert!(edge_tags[2].contains(r##"style="stroke:#247;stroke-width:3px;""##));
    assert_eq!(svg.matches(r#"marker-end="url(#oxmaid-point)""#).count(), 3);
    assert!(!svg.contains("<foreignObject"));

    let shapes = render(
        "---\nconfig:\n  look: classic\n---\nswimlane-beta LR\n\
         A@{shape: ellipse}\nB@{shape: start}\nC@{shape: disk}\nD@{shape: text}\nE[[Subprocess]]",
    )
    .unwrap();
    let node = |id| {
        let start = format!(r#"id="oxmaid-node-{id}">"#);
        shapes
            .split_once(&start)
            .unwrap()
            .1
            .split_once("</g>")
            .unwrap()
            .0
    };
    assert!(node("A").starts_with("<ellipse "));
    assert!(node("B").starts_with("<circle "));
    assert!(node("C").starts_with("<path "));
    assert!(node("D").starts_with("<text "));
    let line = node("E").split_once("<path ").unwrap().1;
    let line = line.split_once("/>").unwrap().0;
    assert_eq!(line.matches(" fill=").count(), 1);

    let route = render(
        "---\nconfig:\n  look: classic\n  flowchart:\n    curve: linear\n---\n\
         swimlane-beta TB\nsubgraph one\nA\nend\nsubgraph two\nB[/Data/]\nend\nA --> B",
    )
    .unwrap();
    let pair = |point: &str| {
        let (x, y) = point.split_once(',').unwrap();
        (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap())
    };
    let path = route.split_once(r#"class="flowchart-link""#).unwrap().1;
    let path = path.split_once(r#" d=""#).unwrap().1;
    let path = path.split_once('"').unwrap().0;
    let (end_x, end_y) = pair(path.rsplit('L').next().unwrap());
    let outline = route.split_once(r#"id="oxmaid-node-B""#).unwrap().1;
    let outline = outline.split_once(r#"points=""#).unwrap().1;
    let outline = outline.split_once('"').unwrap().0;
    let mut points = outline.split_whitespace().map(pair);
    let (top_x, top_y) = points.next().unwrap();
    let (bottom_x, bottom_y) = points.next_back().unwrap();
    let border_x = top_x + (bottom_x - top_x) * (end_y - top_y) / (bottom_y - top_y);
    assert!((end_x - border_x).abs() < 0.02, "{path} misses {outline}");
}

#[test]
fn classic_swimlane_keeps_authored_subgraph_styles_and_classes() {
    let source = r#"---
config:
  look: classic
---
swimlane-beta TD
subgraph lane[Queue]
  subgraph nested[Today]
    A
  end
end
style lane fill:#fc0,stroke:#609,stroke-width:2,stroke-dasharray:4 2,color:#321
classDef hot fill:#0cf,stroke:#456,color:#234;
class nested hot;
"#;
    let svg = render(source).unwrap();
    assert_eq!(
        svg.matches(r##"fill="#fc0" stroke="#609" stroke-width="2" stroke-dasharray="4 2""##)
            .count(),
        2
    );
    assert!(svg.contains(r#"class="cluster hot" id="oxmaid-nested""#));
    assert!(svg.contains(r##"fill="#0cf" stroke="#456""##));
    assert!(svg.contains(r##"fill="#321"><tspan"##));
    assert!(svg.contains(r##"fill="#234"><tspan"##));
}

#[test]
fn classic_swimlane_uses_svg_emphasis_for_markdown_labels() {
    let source = r#"---
config:
  look: classic
---
swimlane-beta LR
subgraph lane["`**Priority**`"]
  A["`**Sign in** and *check & save*
on the next line`"]
  B["literal **asterisks**"]
end
"#;
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"<tspan font-weight="bold">Priority</tspan>"#));
    assert!(svg.contains(r#"<tspan font-weight="bold">Sign in</tspan> and "#));
    assert!(svg.contains(r#"<tspan font-style="italic">check &amp; save</tspan>"#));
    assert!(svg.contains(">on the next line</tspan>"));
    assert!(svg.contains(">literal **asterisks**</tspan>"));
    assert!(!svg.contains("<foreignObject"));
}
