#![cfg(feature = "mermaid12")]

use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};

#[test]
fn renders_the_mermaid_version() {
    let options = RenderOptions {
        id_prefix: "info & version".into(),
        ..RenderOptions::mermaid12()
    };
    for source in [
        "info",
        "info showInfo",
        "info%% comment\nshowInfo",
        "---\ntitle: Example\n---\ninfo\nshowInfo\naccTitle: Details\naccDescr {\nVersion\n}",
    ] {
        assert_eq!(detect(source).unwrap(), DiagramKind::Info);
        assert!(matches!(parse(source).unwrap(), Diagram::Info(_)));
        let svg = render_with(source, &options).unwrap();
        assert!(svg.contains("id=\"info &amp; version\""));
        assert!(svg.contains(">v12.4.1</text>"));
    }
}

#[test]
fn rejects_invalid_info_statements() {
    let error = parse("info unsupported").unwrap_err();
    assert_eq!(
        (error.kind(), error.line(), error.column()),
        (ErrorKind::Syntax, 1, 6)
    );
    assert_eq!(parse("info\nshowInfo\nshowInfo").unwrap_err().line(), 3);
    assert!(parse("info\naccDescr { missing close").is_err());
}
