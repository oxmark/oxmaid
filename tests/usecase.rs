use oxmaid::flowchart::Direction;
use oxmaid::usecase::{ActorKind, Animation, Marker, NodeKind, RelationshipKind};
use oxmaid::{detect, parse, render, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};

#[test]
fn resolves_early_references_and_preserves_actor_variants() {
    let source = r#"usecase-beta
direction RL
Customer --> Login
Customer --> Forgot
actor Customer("Account holder")@{ type: hollow, business: true } <<External>>
actor "Support agent", Icon@{ icon: "fa:user" }, Admin@{ type: awesome }
Login[Sign in]
"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::UseCase);
    let Diagram::UseCase(model) = parse(source).unwrap() else {
        panic!("expected a use case diagram");
    };
    assert_eq!(model.direction, Direction::RightLeft);
    assert_eq!(model.nodes[0].label.text, "Account holder");
    assert_eq!(model.nodes[0].kind, NodeKind::Actor(ActorKind::Hollow));
    assert!(model.nodes[0].business);
    assert_eq!(model.nodes[0].stereotype.as_deref(), Some("External"));
    assert_eq!(model.nodes[1].id, "Support_agent");
    assert_eq!(
        model.nodes[2].kind,
        NodeKind::Actor(ActorKind::Icon("fa:user".into()))
    );
    assert_eq!(model.nodes[3].kind, NodeKind::Actor(ActorKind::Awesome));
    assert_eq!(model.nodes[4].kind, NodeKind::Rectangle);
    assert_eq!(model.nodes[5].id, "Forgot");
}

#[test]
fn distinguishes_labeled_associations_from_dependencies() {
    let source = r#"usecase-beta
actor User
User opens@-- "include as a literal label" ---> Login
Login pay@..> : include Payment
Discount ..> : Extend Login
Discount --|> Login
User --o Login
Login x-- User
opens@{ animation: slow }"#;
    let Diagram::UseCase(model) = parse(source).unwrap() else {
        panic!("expected use case relationships");
    };
    let edges = &model.relationships;
    assert_eq!(edges[0].kind, RelationshipKind::Association);
    assert_eq!(
        edges[0].label.as_ref().unwrap().text,
        "include as a literal label"
    );
    assert_eq!(edges[0].min_len, 2);
    assert_eq!(edges[0].animation, Some(Animation::Slow));
    assert_eq!(edges[1].kind, RelationshipKind::Include);
    assert_eq!(edges[2].kind, RelationshipKind::Extend);
    assert_eq!(edges[3].end_marker, Some(Marker::Extension));
    assert_eq!(edges[4].end_marker, Some(Marker::Circle));
    assert_eq!(edges[5].start_marker, Some(Marker::Cross));
    let svg = render(source).unwrap();
    assert!(svg.contains("«include»"));
    assert!(svg.contains("«extend»"));
    assert!(svg.contains("relationship-generalization"));
    assert!(svg.contains(r#"marker-start="url(#oxmaid_usecase-crossStart-margin)""#));
    assert!(svg.contains("edge-animation-slow"));
}

#[test]
fn renders_boundaries_and_applies_class_and_style_precedence() {
    let source = r##"---
config:
  usecase:
    useMaxWidth: false
    actorFontSize: 16
    actorFontFamily: Arial
---
usecase-beta
style Core stroke:#123456
class Core distinct
systemBoundary Core["Account System"] @{ type: package }:::frame
  actor Staff
  Authorize(Transaction)
end
Staff --> Authorize
classDef frame fill:pink,stroke:red
classDef distinct fill:papayawhip,stroke:green"##;
    let Diagram::UseCase(model) = parse(source).unwrap() else {
        panic!("expected a boundary");
    };
    assert_eq!(model.boundaries[0].members, ["Staff", "Authorize"]);
    assert!(model.boundaries[0].package);
    assert_eq!(model.boundaries[0].style.classes, ["frame", "distinct"]);
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"data-boundary-type="package""#));
    assert!(svg.contains("boundary-tab"));
    assert!(svg.contains(r##"style="fill:papayawhip !important;stroke:#123456 !important""##));
    assert!(svg.contains(
        "--mermaid-usecase-actor-font-size: 16px; --mermaid-usecase-actor-font-family: Arial;"
    ));
    assert!(!svg.contains(r#"width="100%""#));
}

#[test]
fn flattens_json_rows_in_source_order_and_describes_associated_notes() {
    let source = r#"usecase-beta
View("Review")
note for View "Confirm the result"
json Payload@{"10": "first", "2": "second", "parts": ["One", "Two"], "nested": {"active": true}}
View --> Payload"#;
    let Diagram::UseCase(model) = parse(source).unwrap() else {
        panic!("expected a JSON table");
    };
    let NodeKind::Json { rows } = &model.nodes[2].kind else {
        panic!("expected JSON rows");
    };
    assert_eq!(rows[0].key, "10");
    assert_eq!(rows[1].key, "2");
    assert_eq!(rows[3].key, "");
    assert_eq!(rows[3].accessible_key, "parts");
    assert_eq!(rows[4].key, "nested.active");
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"aria-label="Note for Review: Confirm the result""#));
    assert!(svg.contains(
        r#"aria-label="Payload: 10: first; 2: second; parts: One; parts: Two; nested.active: true""#
    ));
    assert!(svg.contains(r#"data-usecase-kind="note-connector""#));
    assert!(svg.contains(r#"aria-hidden="true""#));
}

#[test]
fn preserves_literal_text_and_scopes_accessible_svg_ids() {
    let source = concat!(
        "usecase-beta\n",
        "accTitle: Review & approval\n",
        "accDescr {\n    Approve or decline the request.\n}\n",
        "actor User(\"**Keep the markers**\")\n",
        "Task(\"\x60**Approve** request\x60\")\n",
        "View(\"<img src=x onerror=x>\")\n",
        "User --> Task\n",
        "style View stroke:red,fill:url(https://example.test/p.svg)\n",
    );
    let svg = render_with(
        source,
        &RenderOptions {
            id_prefix: "review\"1".into(),
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(svg.contains("Review &amp; approval"));
    assert!(svg.contains("Approve or decline the request."));
    assert!(svg.contains(r#"aria-label="actor **Keep the markers**""#));
    assert!(svg.contains("<strong>Approve</strong>"));
    assert!(svg.contains(r#"id="review&quot;1-usecase-User""#));
    assert!(svg.contains("stroke:red !important"));
    assert!(!svg.contains("<img"));
    assert!(!svg.contains("https://example.test/"));
}

#[test]
fn rejects_ambiguous_and_invalid_use_case_declarations() {
    for (src, message) in [
        (
            "actor User\nUser ..> : include Pay",
            "require use-case endpoints",
        ),
        (
            "actor User@{ type: hollow, icon: bell }",
            "cannot be combined",
        ),
        ("U[Square]@{ business: true }", "cannot be a business"),
        ("systemBoundary A\nU", "unclosed system boundary"),
        ("U(First)\nU(Second)", "conflicting labels"),
        ("note for U text", "note target"),
        ("U:::x --> V", "requires an endpoint declaration"),
        ("json J@{\"a\": 1,}", "double-quoted JSON string"),
        ("U --> V %% trailing", "expected end"),
    ] {
        let error = parse(&format!("usecase-beta\n{src}")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{src}");
        assert!(error.line() >= 2, "{error}");
        assert!(error.message().contains(message), "{error}");
    }
}
