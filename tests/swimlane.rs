use oxmaid::{detect, parse, render, Diagram, DiagramKind};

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
            assert!(ax == bx || ay == by);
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
