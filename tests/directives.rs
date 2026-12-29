#![cfg(feature = "mermaid12")]

mod support;

#[test]
fn multiline_init_applies_before_and_after_the_header() {
    let init = "%%{init: {\r\n  \"sequence\": { \"mirrorActors\": false }\r\n}}%%";
    let header = "sequenceDiagram";
    let message = "Alice->>Bob: Hello";
    for src in [
        format!("{init}\r\n{header}\r\n{message}"),
        format!("{header}\r\n{init}\r\n{message}"),
    ] {
        assert_eq!(oxmaid::detect(&src).unwrap(), oxmaid::DiagramKind::Sequence);
        assert!(!support::render(&src).unwrap().contains("actor-bottom"));
    }
    let without = format!("{header}\n{message}");
    assert!(support::render(&without).unwrap().contains("actor-bottom"));
}

#[test]
fn multiline_init_works_for_flowchart_and_keeps_error_positions() {
    let init = "%%{init: {\n  look: 'classic'\n}}%%";
    let src = format!("{init}\nflowchart LR\nA --> B");
    assert!(support::render(&src).unwrap().contains("oxmaid flowchart"));
    let src = format!("{init}\nflowchart LR\nA -->");
    assert_eq!(oxmaid::parse(&src).unwrap_err().line(), 5);
}

#[test]
fn quoted_terminators_remain_part_of_the_config() {
    let init = r#"%%{init: {curve: "ends }%% here", look: 'classic'}}%%"#;
    let src = format!("{init}\nflowchart LR\nA --> B");
    let flow = oxmaid::flowchart::parse(&src).unwrap();
    assert_eq!(flow.config.look.as_deref(), Some("classic"));
    assert_eq!(
        flow.config
            .lookup("flowchart", "curve")
            .and_then(oxmaid::config::Value::as_str),
        Some("ends }%% here")
    );
}

#[test]
fn detects_the_header_after_an_inline_directive_with_unicode() {
    let src = "\r\n---\r\nconfig: {}\r\n---\r\n\u{2003}%%{init: {note: 'é'}}%% 未知\r\n";
    let err = oxmaid::detect(src).unwrap_err();
    assert_eq!(err.kind(), oxmaid::ErrorKind::UnknownDiagram);
    assert_eq!((err.line(), err.column()), (5, 26));
    let flow = src.replace("未知", "graph LR");
    assert_eq!(
        oxmaid::detect(&flow).unwrap(),
        oxmaid::DiagramKind::Flowchart
    );
}
