#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::cynefin::Domain;
use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

#[test]
fn parses_domain_blocks_and_labeled_transitions() {
    let source="cynefin-beta:\ntitle Sense & respond\naccTitle: Framework\ncomplex\n  \"Observe\"\n  'Iterate'\nclear \"Standardize\"\ncomplex --> clear: \"Stabilize\"\nclear --> clear: 'ignored'";
    assert_eq!(detect(source).unwrap(), DiagramKind::Cynefin);
    let Diagram::Cynefin(model) = parse(source).unwrap() else {
        panic!("expected Cynefin diagram");
    };
    assert_eq!(model.domains[&Domain::Complex], ["Observe", "Iterate"]);
    assert_eq!(model.transitions.len(), 1);
    assert_eq!(model.transitions[0].to, Domain::Clear);
    assert_eq!(model.transitions[0].label.as_deref(), Some("Stabilize"));
    let svg = render(source).unwrap();
    assert!(svg.contains("viewBox=\"0 0 880 680\""));
    assert!(svg.contains("d=\"M200,150 Q355,360 600,450\""));
    assert!(svg.contains(">Sense &amp; respond</text>"));
    assert!(svg.contains(">Framework</title>"));
    assert_eq!(svg.matches("class=\"cynefinDomainLabel\"").count(), 5);
}

#[test]
fn supports_configuration_and_confusion_overflow() {
    let source="---\nconfig:\n  cynefin:\n    width: 400\n    height: 320\n    padding: 10\n    showDomainDescriptions: false\n    boundaryAmplitude: 0\n---\ncynefin-beta\nconfusion\n  \"A\"\n  \"B\"\n  \"C\"\n  \"D\"\n  \"E\"";
    let svg = render(source).unwrap();
    assert!(svg.contains("viewBox=\"0 0 420 340\""));
    assert!(svg.contains(
        "d=\"M200,0 C200,22.857142857142858 200,22.857142857142858 200,45.714285714285715 "
    ));
    assert!(svg.contains("class=\"cynefinItemOverflow\""));
    assert!(svg.contains(">+2 more</text>"));
    assert!(!svg.contains("class=\"cynefinSubtitle\""));
}

#[test]
fn preserves_source_positions_for_invalid_statements() {
    for input in [
        "cynefin-beta\nunknown",
        "cynefin-beta\n\"orphan\"",
        "cynefin-beta\ncomplex --> clear: bad",
    ] {
        let error = parse(input).unwrap_err();
        assert_eq!((error.kind(), error.line()), (ErrorKind::Syntax, 2));
    }
}
