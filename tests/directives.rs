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
        assert!(!oxmaid::render(&src).unwrap().contains("actor-bottom"));
    }
    let without = format!("{header}\n{message}");
    assert!(oxmaid::render(&without).unwrap().contains("actor-bottom"));
}

#[test]
fn multiline_init_works_for_flowchart_and_keeps_error_positions() {
    let init = "%%{init: {\n  look: 'classic'\n}}%%";
    let src = format!("{init}\nflowchart LR\nA --> B");
    assert!(oxmaid::render(&src).unwrap().contains("oxmaid flowchart"));
    let src = format!("{init}\nflowchart LR\nA -->");
    assert_eq!(oxmaid::parse(&src).unwrap_err().line(), 5);
}

#[test]
fn quoted_terminators_remain_part_of_the_config() {
    let init = r#"%%{init: {note: "ends }%% here", look: 'classic'}}%%"#;
    let src = format!("{init}\nflowchart LR\nA --> B");
    let flow = oxmaid::flowchart::parse(&src).unwrap();
    assert_eq!(flow.config.look.as_deref(), Some("classic"));
    assert_eq!(
        flow.config
            .lookup("flowchart", "note")
            .and_then(oxmaid::config::Value::as_str),
        Some("ends }%% here")
    );
}
