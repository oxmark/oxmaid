use oxmaid::{detect, parse, render, Diagram, DiagramKind, ErrorKind};

#[test]
fn parses_weighted_sets_intersections_annotations_and_styles() {
    let input = r##"venn-beta
  title Team skills
  set "Frontend team"[Frontend]:20
    text js[JavaScript]
  set B[Backend]:12
  union B,"Frontend team"[Shared]:3
    text api[API]
  style B,"Frontend team" fill:rgba(127, 63, 0, 0.5), color:#000
  style api color:red
"##;
    assert_eq!(detect(input).unwrap(), DiagramKind::Venn);
    let Diagram::Venn(diagram) = parse(input).unwrap() else {
        panic!("expected Venn diagram");
    };
    assert_eq!(diagram.regions[0].sets, ["Frontend team"]);
    assert_eq!(diagram.regions[0].size, 20.0);
    assert_eq!(diagram.regions[2].sets, ["B", "Frontend team"]);
    assert_eq!(diagram.regions[2].size, 3.0);
    assert_eq!(diagram.text_nodes[0].label.as_deref(), Some("JavaScript"));
    assert_eq!(diagram.text_nodes[1].sets, ["B", "Frontend team"]);
    let svg = render(input).unwrap();
    assert!(svg.contains("viewBox=\"0 0 800 450\""));
    assert!(svg.contains("fill=\"rgba(127, 63, 0, 0.5)\""));
    assert!(svg.contains("fill=\"red\""));
    assert!(svg.contains(">Shared</tspan>"));
    assert!(svg.contains(">API</tspan>"));
}

#[test]
fn draws_a_shared_region_when_only_a_three_set_union_is_declared() {
    let input = "venn-beta\nset A\nset B\nset C\nunion A,B,C[Shared]\nstyle A,B,C fill:#beaded";
    let svg = render(input).unwrap();
    assert_eq!(svg.matches("class=\"venn-area venn-circle").count(), 3);
    assert!(svg.contains("data-venn-sets=\"A_B_C\"><path"));
    assert!(svg.contains("fill=\"#beaded\""));
    assert!(svg.contains(">Shared</tspan>"));
    assert!(!svg.contains("NaN"));
}

#[test]
fn matches_the_pinned_two_circle_layout_and_rejects_unknown_sets() {
    let svg = render("venn-beta set A set B union A,B").unwrap();
    assert!(svg.contains("<circle cx=\"266.71\" cy=\"225\" r=\"210\""));
    assert!(svg.contains("<circle cx=\"533.29\" cy=\"225\" r=\"210\""));
    let error = parse("venn-beta\nset A\nunion A,B").unwrap_err();
    assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, 3));
}

#[test]
fn implicit_pair_regions_keep_styles_and_text() {
    let input = "venn-beta\nset A\nset B\nset C\nunion A,B,C: 2\nstyle A,B fill:#aabbcc\ntext A,B x[In both]";
    let svg = render(input).unwrap();
    let pair = svg.split_once("data-venn-sets=\"A_B\">").unwrap().1;
    assert!(pair
        .split_once("</g>")
        .unwrap()
        .0
        .contains("fill=\"#aabbcc\""));
    assert!(svg.contains(">In both</tspan>"));
    let Diagram::Venn(diagram) = parse(input).unwrap() else {
        panic!("expected Venn diagram");
    };
    assert_eq!(diagram.regions.len(), 4);
}
