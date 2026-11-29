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
