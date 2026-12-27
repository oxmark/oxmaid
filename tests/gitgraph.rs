#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::gitgraph::{CommitType, Direction};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn gitgraph_evaluates_branch_heads_merges_and_cherry_picks() {
    let source = r#"gitGraph:
commit id:"root" "Initial commit"
branch "feature work" order:2
commit id:"review" msg:"Add feature" type:HIGHLIGHT tag:"beta"
switch main
merge "feature work" id:"integration" tag:"v1" tag:"current" type:REVERSE
checkout "feature work"
cherry-pick id:"integration" parent:"review"
"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::GitGraph);
    let Diagram::GitGraph(chart) = parse(source).unwrap() else {
        panic!("expected a GitGraph diagram");
    };

    assert_eq!(chart.current_branch, "feature work");
    assert_eq!(chart.branches[0].head.as_deref(), Some("integration"));
    assert_eq!(chart.branches[1].head.as_deref(), Some("3-0000000"));
    assert_eq!(chart.branches[1].order, 2.0);
    assert_eq!(chart.commits[1].kind, CommitType::Highlight);
    assert_eq!(chart.commits[1].parents, ["root"]);
    assert_eq!(chart.commits[2].parents, ["root", "review"]);
    assert_eq!(chart.commits[2].kind, CommitType::Merge);
    assert_eq!(chart.commits[2].marker_override, Some(CommitType::Reverse));
    assert_eq!(chart.commits[2].tags, ["v1", "current"]);
    assert_eq!(chart.commits[3].kind, CommitType::CherryPick);
    assert_eq!(chart.commits[3].parents, ["review", "integration"]);
    assert_eq!(
        chart.commits[3].cherry_pick_parent.as_deref(),
        Some("review")
    );
    assert_eq!(
        chart.commits[3].tags,
        ["cherry-pick:integration|parent:review"]
    );
}

#[test]
fn gitgraph_renders_commits_arrows_labels_and_tags() {
    let source = r#"gitGraph
commit id:"root" type:REVERSE
branch feat/changes
commit id:"work" type:HIGHLIGHT
checkout main
merge feat/changes id:"integrated" tag:"v1"
cherry-pick id:"work" tag:""
"#;
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"class="branch branch0""#));
    assert!(svg.contains(r#"class="arrow arrow1""#));
    // The merge arrow from feat/changes curves up into main.
    assert!(svg.contains(
        r#"<path d="M 60 88 L 90 88 A 20 20, 0, 0, 0, 110 68 L 110 -2" class="arrow arrow1">"#
    ));
    assert!(svg.contains("commit-reverse"));
    assert!(svg.contains("commit-highlight-outer"));
    assert!(svg.contains("commit-merge"));
    assert!(svg.contains("commit-cherry-pick"));
    assert!(svg.contains(">integrated</text>"));
    assert!(svg.contains(">v1</text>"));
    assert_eq!(svg.matches(r#"class="tag-label""#).count(), 1);
}

#[test]
fn gitgraph_configures_vertical_parallel_layout_without_branch_or_commit_labels() {
    let source = r#"---
config:
  gitGraph:
    mainBranchName: trunk
    mainBranchOrder: 3
    showBranches: false
    showCommitLabel: false
    rotateCommitLabel: false
    parallelCommits: true
---
gitGraph TB:
commit id:"a"
branch feature- order:1
commit id:"b" tag:"feature-ready"
checkout trunk
commit id:"c"
"#;
    let Diagram::GitGraph(chart) = parse(source).unwrap() else {
        panic!("expected a GitGraph diagram");
    };
    assert_eq!(chart.direction, Direction::TopBottom);
    assert_eq!(chart.branches[0].name, "trunk");
    assert_eq!(chart.branches[0].order, 3.0);
    let svg = Diagram::GitGraph(chart).to_svg(&RenderOptions::mermaid12());
    assert!(svg.contains(r#"<circle cx="0" cy="90" r="10" class="commit b commit0">"#));
    assert!(svg.contains("feature-ready"));
    assert!(!svg.contains("branchLabel"));
    assert!(!svg.contains(r#"class="commit-label""#));
    assert!(svg.contains(
        r#"<path d="M 77.5703125 40 L 20 40 A 20 20, 0, 0, 0, 0 60 L 0 90" class="arrow arrow0">"#
    ));
    assert!(svg.contains(r#"<path d="M 77.5703125 40 L 77.5703125 90" class="arrow arrow1">"#));
}

#[test]
fn gitgraph_uses_bottom_to_top_order_and_deterministic_automatic_ids() {
    let source = "gitGraph BT:\ncommit\ncommit\ncommit";
    let Diagram::GitGraph(chart) = parse(source).unwrap() else {
        panic!("expected a GitGraph diagram");
    };
    assert_eq!(chart.direction, Direction::BottomTop);
    assert_eq!(chart.commits[0].id, "0-0000000");
    assert_eq!(chart.commits[2].parents, ["1-0000000"]);
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"<circle cx="0" cy="40" r="10" class="commit 2-0000000 commit0">"#));
    assert!(svg.contains(r#"<circle cx="0" cy="140" r="10" class="commit 0-0000000 commit0">"#));
    assert_eq!(svg, render(source).unwrap());
}

#[test]
fn gitgraph_rejects_invalid_commands_and_escapes_metadata_and_styles() {
    for source in [
        "gitGraph\ncommit id:bare",
        "gitGraph\ncommit type:BAD",
        "gitGraph\nbranch 123",
        "gitGraph\nbranch feature order:-1",
        "gitGraph\nbranch main",
        "gitGraph\nswitch missing",
        "gitGraph\ncommit id:\"a\"\nbranch b\ncheckout main\nmerge b",
        "gitGraph\ncommit id:\"a\"\ncherry-pick id:\"a\"",
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{source}");
        assert!(error.line() >= 2);
        assert!(error.column() > 0);
    }
    let source = r#"---
config:
  themeVariables:
    git0: 'url(https://example.invalid/a)'
---
gitGraph:commit id:'A & B' tag:'<svg onload=alert(1)>'
title Changes & releases
accTitle: Changes & releases
accDescr {
  The current branch
  and its first commit.
}
"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::GitGraph);
    let svg = render_with(
        source,
        &RenderOptions {
            id_prefix: "git\"safe".into(),
            ..RenderOptions::mermaid12()
        },
    )
    .unwrap();
    assert!(svg.contains(r#"aria-labelledby="chart-title-git&quot;safe""#));
    assert!(svg.contains("Changes &amp; releases"));
    assert!(svg.contains("The current branch\nand its first commit."));
    assert!(svg.contains("A &amp; B"));
    assert!(!svg.contains("<svg onload="));
    assert!(!svg.contains("example.invalid"));
}

#[test]
fn authored_git_ids_do_not_collide_with_generated_ids() {
    let source = r#"gitGraph
commit id:"1-0000000"
branch work
commit
commit
checkout main
merge work id:"2-0000000"
branch release
cherry-pick id:"2-0000000" parent:"2-0000001"
"#;
    let Diagram::GitGraph(chart) = parse(source).unwrap() else {
        panic!("expected a GitGraph diagram");
    };
    let ids: Vec<_> = chart
        .commits
        .iter()
        .map(|commit| commit.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "1-0000000",
            "1-0000001",
            "2-0000001",
            "2-0000000",
            "4-0000000"
        ]
    );
    assert_eq!(chart.commits[1].parents, ["1-0000000"]);
    assert_eq!(chart.commits[2].parents, ["1-0000001"]);
    assert_eq!(chart.commits[3].parents, ["1-0000000", "2-0000001"]);
    assert_eq!(
        chart.commits[4].cherry_pick_parent.as_deref(),
        Some("2-0000001")
    );
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"class="commit commit-merge 2-0000000 commit0""#));
    assert_eq!(svg, render(source).unwrap());
}
