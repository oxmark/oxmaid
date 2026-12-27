#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::event_modeling::{DataFormat, EntityType, FrameKind};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn event_modeling_parses_frames_blocks_notes_and_scenarios() {
    let source = "---\ntitle: Checkout\n---\n\
        eventmodeling%% header comment\n\
        entity Checkout.OrderPlaced\n\
        entity PlaceOrder\n\
        /* across\nlines */ timeframe 001 ui Start\n\
        tf 1 command PlaceOrder ->> 001 { orderId: 1 } // after payload\n\
        resetframe 02 event Checkout.OrderPlaced ->> 1 [[Placed]]\n\
        data Placed `json` {\n\
        orderId: 1\n\
        %% preserved data\n\
        }\n\
        note 02 `md` {\n\
        # Placed\n\
        }\n\
        gwt 02 given evt Created rmo OrderView when cmd PlaceOrder then event Finished\n";
    assert_eq!(detect(source).unwrap(), DiagramKind::EventModeling);
    let parsed = parse(source).unwrap();
    assert_eq!(parsed.kind(), DiagramKind::EventModeling);
    let Diagram::EventModeling(model) = parsed else {
        panic!("expected an Event Modeling diagram");
    };
    assert_eq!(model.title.as_deref(), Some("Checkout"));
    assert_eq!(model.entities, ["Checkout.OrderPlaced", "PlaceOrder"]);
    assert_eq!(model.frames[0].id, "001");
    assert_eq!(model.frames[1].id, "1");
    assert_eq!(model.frames[1].entity_type, EntityType::Command);
    assert_eq!(model.frames[1].sources, ["001"]);
    assert_eq!(
        model.frames[1].inline_data.as_ref().unwrap().value,
        "{ orderId: 1 }"
    );
    assert_eq!(model.frames[2].kind, FrameKind::Reset);
    assert_eq!(model.frames[2].entity, "Checkout.OrderPlaced");
    assert_eq!(model.frames[2].data_reference.as_deref(), Some("Placed"));
    assert_eq!(model.data[0].data.format, Some(DataFormat::Json));
    assert!(model.data[0].data.value.contains("%% preserved data"));
    assert_eq!(model.notes[0].data.format, Some(DataFormat::Markdown));
    assert_eq!(model.scenarios[0].given.len(), 2);
    assert_eq!(model.scenarios[0].when[0].entity, "PlaceOrder");
    assert_eq!(model.scenarios[0].then[0].entity_type, EntityType::Event);
}

#[test]
fn event_modeling_matches_the_reference_state_view_layout() {
    let svg = render("eventmodeling\ntf 01 ui CartScreen\ntf 02 cmd AddItem\ntf 03 evt ItemAdded")
        .unwrap();
    assert!(svg.contains(r#"viewBox="-30 -30 731 470""#));
    assert!(svg.contains(r#"<rect x="250" y="15" rx="3" width="187" height="100""#));
    assert!(svg.contains(r#"<rect x="367" y="155" rx="3" width="165" height="100""#));
    assert!(svg.contains(r#"<rect x="462" y="295" rx="3" width="184" height="100""#));
    assert!(svg.contains("UI/Automation"));
    assert!(svg.contains("Command/Read Model"));
    assert!(svg.contains(">Events</text>"));
    assert_eq!(svg.matches(r#"class="em-relation""#).count(), 2);
    assert!(svg.contains("em-arrowhead-oxmaid"));
}

#[test]
fn event_modeling_resolves_explicit_links_and_infers_links_across_lanes() {
    let svg = render(
        "eventmodeling\n\
         tf 1 ui Start ->> 2\n\
         rf 2 evt Reset\n\
         tf 3 cmd Shop.Buy ->> 2 ->> 1 ->> 2 ->> 999\n\
         tf 4 rmo Shop.Owned\n\
         tf 5 evt Root.Shop.OwnershipChanged\n\
         tf 6 evt NoSameLaneLink",
    )
    .unwrap();
    assert_eq!(svg.matches(r#"class="em-relation""#).count(), 5);
    assert_eq!(svg.matches(">C/RM: Shop</text>").count(), 2);
    assert!(svg.contains("<b>Root.Shop.OwnershipChanged</b>"));
    assert!(svg.contains("<b>Buy</b>"));
}

#[test]
fn event_modeling_applies_theme_config_and_escapes_payloads() {
    let svg = render_with(
        "---\nconfig:\n  theme: dark\n  eventmodeling:\n    padding: 6\n    useMaxWidth: false\n    rowHeight: 100\n  themeVariables:\n    emUiFill: red\n    emRelationStroke: blue\n    emArrowhead: purple\n---\n\
         eventmodeling\n\
         tf 01 ui Start [[Later]] { discarded }\n\
         tf 02 cmd Next { <script>alert(1)</script> <img src=x onerror=test> }\n\
         data Later `text` {\n\
         Name & Value\n\
         }",
        &RenderOptions { id_prefix: "checkout".into(), ..RenderOptions::mermaid12() },
    ).unwrap();
    assert!(svg.contains(r#"viewBox="-6 -6"#));
    assert!(!svg.contains(r#"width="100%" style="max-width"#));
    assert!(svg.contains(r##"stroke="#555" fill="red""##));
    assert!(svg.contains(r#"stroke="blue""#));
    assert!(svg.contains(r##"marker-end="url(#em-arrowhead-checkout)""##));
    assert!(svg.contains(r#"fill="purple""#));
    assert!(svg.contains("Name&nbsp;&amp;&nbsp;Value"));
    for forbidden in ["discarded", "<script>", "alert(1)", "<img", "onerror"] {
        assert!(!svg.contains(forbidden), "{forbidden}: {svg}");
    }
}

#[test]
fn event_modeling_reports_syntax_errors_at_the_original_location() {
    let duplicate =
        parse("%% comment\neventmodeling\n  tf 01 ui Start\n  rf 01 evt End").unwrap_err();
    assert_eq!(duplicate.kind(), ErrorKind::Syntax);
    assert_eq!((duplicate.line(), duplicate.column()), (4, 3));
    for invalid in [
        "tf 1000 evt Name",
        "tf -1 evt Name",
        "tf 1 EVT Name",
        "tf 1 evt command",
        "tf 1 evt Name [[Broken]",
        "tf 1 evt Name `other` {x}",
        "tf 1 evt Name {multiline\ntext}",
        "gwt 1 given then evt End",
        "accTitle: rejects generated parser metadata",
    ] {
        assert_eq!(
            parse(&format!("eventmodeling\n{invalid}"))
                .unwrap_err()
                .kind(),
            ErrorKind::Syntax,
            "{invalid}"
        );
    }
}
