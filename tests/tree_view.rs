#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

#[test]
fn parses_indentation_annotations_and_metadata() {
    let src = "treeView-beta\ntitle Repo files\naccTitle: Layout & folders\naccDescr {\n  Contents\n}\nproject/\n  \"a  b.rs\" :::highlight icon(file) ## entry point\n  'README.md' icon()\nLICENSE";
    assert_eq!(detect(src).unwrap(), DiagramKind::TreeView);
    let Diagram::TreeView(tree) = parse(src).unwrap() else {
        panic!("expected TreeView");
    };
    assert_eq!(tree.title.as_deref(), Some("Repo files"));
    assert_eq!(tree.acc_description.as_deref(), Some("Contents"));
    assert!(tree.nodes[0].directory);
    assert_eq!(tree.nodes[1].name, "a  b.rs");
    assert_eq!(tree.nodes[1].parent, Some(0));
    assert_eq!(tree.nodes[1].description.as_deref(), Some("entry point"));
    assert_eq!(tree.nodes[2].icon.as_deref(), Some("none"));
    assert_eq!(tree.nodes[3].parent, None);
    let svg = render(src).unwrap();
    assert!(svg.contains("class=\"treeView-highlight-bg\""));
    assert!(svg.contains(">Layout &amp; folders</title>"));
    assert!(svg.contains("class=\"treeView-node-description\""));
    assert_eq!(svg.matches("class=\"treeView-node-icon\"").count(), 1);
}

#[test]
fn box_drawing_and_indentation_produce_the_same_hierarchy() {
    let box_input = "treeView-beta\nproject/\n├── src/\n│   └── main.rs\n└── README.md";
    let indent_input = "treeView-beta\nproject/\n  src/\n    main.rs\n  README.md";
    assert_eq!(parse(box_input).unwrap(), parse(indent_input).unwrap());
    let base = render("treeView-beta").unwrap();
    assert!(base.contains("viewBox=\"-0.5 0 15 27.015625\""));
    let svg = render(box_input).unwrap();
    assert_eq!(svg.matches("class=\"treeView-node-line\"").count(), 8);
    assert!(svg.contains("x1=\"20\" y1=\"55.015625\" x2=\"20\" y2=\"123.0546875\""));
}

#[test]
fn reports_malformed_box_and_annotation_syntax() {
    for (src, line) in [
        ("treeView-beta\nroot/\n└──", 3),
        ("treeView-beta\nroot/\n  file icon(abc", 3),
        ("treeView-beta\nroot/\n  \"unclosed", 3),
    ] {
        let error = parse(src).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, line));
    }
}

#[test]
fn reads_multiline_tree_view_quoted_names() {
    let src = "treeView-beta\nRoot/\n  \"one  \n\n two\" :::highlight\n  'three\nfour'\n  next";
    let Diagram::TreeView(tree) = parse(src).unwrap() else {
        panic!("expected TreeView");
    };
    assert_eq!(tree.nodes.len(), 4);
    assert_eq!(tree.nodes[1].name, "one  \n\n two");
    assert_eq!(tree.nodes[1].class.as_deref(), Some("highlight"));
    assert_eq!(tree.nodes[2].name, "three\nfour");
    assert_eq!(tree.nodes[3].name, "next");
    assert!(tree.nodes[1..].iter().all(|node| node.parent == Some(0)));
    let svg = render(src).unwrap();
    assert!(svg.contains(">one  \n\n two</text>"));
    assert!(svg.contains(">three\nfour</text>"));
}
