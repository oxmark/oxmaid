#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::sequence::{LineType, ParticipantKind};
use oxmaid::zenuml::{Marker, ZenUml};
use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

fn model(source: &str) -> ZenUml {
    let Diagram::ZenUml(model) = parse(source).unwrap() else {
        panic!("expected a ZenUML diagram");
    };
    model
}

#[test]
fn participant_order_aliases_and_annotations() {
    let source = r#"zenuml
title Participant order
@Database Db as "Book Database"
@Actor R as Reader
R -> Db: Find a book
Db -> R: Found"#;
    assert_eq!(detect(source).unwrap(), DiagramKind::ZenUml);
    let chart = model(source);
    let participants = &chart.sequence.participants;
    assert_eq!(participants[0].id, "Db");
    assert_eq!(participants[0].description, "Book Database");
    assert_eq!(participants[0].kind, ParticipantKind::Database);
    assert_eq!(participants[0].next.as_deref(), Some("R"));
    assert_eq!(participants[1].kind, ParticipantKind::Actor);
    assert_eq!(chart.sequence.title.as_deref(), Some("Participant order"));
    let svg = render(source).unwrap();
    assert!(svg.contains("frame-title"));
    assert_eq!(svg.matches(r#"class="participant-icon""#).count(), 2);
    assert_eq!(svg.matches(r#"class="message-line""#).count(), 2);
}

#[test]
fn resolves_nested_sync_calls_and_returns() {
    let source = r#"zenuml
Client->API.find(id) {
  Item item = Repo.read(key = id) {
    return result
  }
  Repo->Cache: warm = true
  @reply
  API->Client: ready
}"#;
    let d = model(source);
    assert!(d.starter.is_none());
    let arrows: Vec<_> = d
        .sequence
        .messages
        .iter()
        .filter(|m| m.kind.is_arrow())
        .map(|m| {
            (
                m.kind,
                m.from.as_deref().unwrap(),
                m.to.as_deref().unwrap(),
                m.text.as_str(),
            )
        })
        .collect();
    assert_eq!(
        arrows,
        [
            (LineType::SolidPoint, "Client", "API", "find(id)"),
            (LineType::SolidPoint, "API", "Repo", "read(key=id)"),
            (LineType::DottedOpen, "Repo", "API", "result"),
            (LineType::DottedOpen, "Repo", "API", "item"),
            (LineType::SolidOpen, "Repo", "Cache", "warm = true"),
            (LineType::DottedOpen, "API", "Client", "ready"),
        ]
    );
    let svg = render(source).unwrap();
    assert_eq!(svg.matches(r#"class="occurrence""#).count(), 2);
    assert!(svg.contains("1.1.1"));
    assert!(svg.contains("return-line"));
}

#[test]
fn handles_named_and_implicit_starters_and_creation() {
    let source = r#"zenuml
@Starter(User)
API.start() {
  child = new Worker(name, flags) {
    Store.save(name)
  }
  return child
}"#;
    let d = model(source);
    assert_eq!(d.starter.as_deref(), Some("User"));
    let created = &d.sequence.created[0];
    assert_eq!(created.0, "child:Worker");
    let arrow = &d.sequence.messages[created.1];
    assert_eq!(arrow.from.as_deref(), Some("API"));
    assert_eq!(arrow.text, "«name,flags»");
    assert_eq!(d.sequence.participants[0].id, "User");
    let implicit = model("zenuml\nAPI.start()\n");
    assert_eq!(implicit.starter.as_deref(), Some("_STARTER_"));
    assert_eq!(implicit.sequence.participants[0].id, "_STARTER_");
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"class="creation-message""#));
    assert!(svg.contains(r#"data-participant="child:Worker""#));
}

#[test]
fn parses_fragment_families_and_branch_captions() {
    let source = r#"zenuml
A->B: start
for (i = 0; i < 3; i++) {
  if (ok) {
    B.accept()
  } else if (retry) {
    opt (enabled) { B.retry() }
  } else {
    B.reject()
  }
}
par {
  A.sync()
  B.sync()
}
try {
  C.run()
} catch (problem) {
  C.recover()
} finally {
  C.close()
}"#;
    let d = model(source);
    let controls: Vec<_> = d
        .sequence
        .messages
        .iter()
        .filter(|m| {
            matches!(
                m.kind,
                LineType::LoopStart
                    | LineType::AltStart
                    | LineType::AltElse
                    | LineType::OptStart
                    | LineType::ParStart
                    | LineType::ParAnd
                    | LineType::BreakStart
                    | LineType::CriticalOption
            )
        })
        .map(|m| (m.kind, m.text.as_str()))
        .collect();
    assert_eq!(
        controls,
        [
            (LineType::LoopStart, "i = 0; i < 3; i++"),
            (LineType::AltStart, "ok"),
            (LineType::AltElse, "retry"),
            (LineType::OptStart, "enabled"),
            (LineType::AltElse, "else"),
            (LineType::ParStart, ""),
            (LineType::ParAnd, ""),
            (LineType::BreakStart, ""),
            (LineType::CriticalOption, "catch problem"),
            (LineType::CriticalOption, "finally"),
        ]
    );
    let svg = render(source).unwrap();
    for kind in ["loop", "alt", "opt", "par", "try"] {
        assert!(svg.contains(&format!(r#"data-kind="{kind}""#)));
    }
}

#[test]
fn comments_dividers_config_and_safe_svg() {
    let source = r#"---
title: Header
config:
  sequence:
    useMaxWidth: false
---
zenuml
accTitle: A & B
accDescr {
  Summary <not markup>
}
// ignored comment
@Boundary A
B
// **Important** < & >
A->B: <script>danger</script> & https://example.org/
== Stage II ==
ref("Audit", A, B)"#;
    let d = model(source);
    assert_eq!(d.sequence.acc_title.as_deref(), Some("A & B"));
    assert!(d.markers.values().any(|m| m == &Marker::Divider));
    assert!(d
        .markers
        .values()
        .any(|m| matches!(m, Marker::Reference(ids) if ids == &["A", "B"])));
    let svg = render(source).unwrap();
    assert!(svg.contains("A &amp; B"));
    assert!(svg.contains("Summary &lt;not markup&gt;"));
    assert!(svg.contains(r#"<tspan font-weight="bold">Important</tspan>"#));
    assert!(svg.contains("&lt;script&gt;danger&lt;/script&gt;"));
    assert!(!svg.contains("<script>"));
    assert!(!svg.contains("ignored comment"));
    assert!(!svg.contains(r#"width="100%""#));
}

#[test]
fn rejects_malformed_statements_and_unbalanced_blocks() {
    for source in [
        "zenuml\nif (ready)\nA.sync()",
        "zenuml\nwhile (ready) {\nA.sync()",
        "zenuml\nelse { A.sync() }",
        "zenuml\nnew",
        "zenuml\nA.doSomething(",
        "zenuml\n@reply",
        "zenuml\nA->: incomplete",
    ] {
        let err = parse(source).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Syntax, "{source}");
        assert!(err.line() >= 2);
    }
}

#[test]
fn simple_async_frame_matches_pinned_core_geometry() {
    let svg = render("zenuml\nA->B: hello").unwrap();
    assert!(svg.contains(r#"viewBox="0 0 222 179""#));
    assert!(svg.contains(r#"" x="11" y="29" width="78" height="38" rx="3""#));
    assert!(svg.contains(r#"x1="51" y1="87" x2="150" y2="87""#));
    assert!(svg.contains(r#"class="message-label">hello"#));
}

#[test]
fn title_text_does_not_change_following_statements() {
    for title in ["Today's messages", "Requests {cached}; review // follow-up"] {
        let source = format!("zenuml\ntitle {title}\nClient->Server: fetch");
        let diagram = model(&source);
        assert_eq!(diagram.sequence.title.as_deref(), Some(title));
        assert!(render(&source).unwrap().contains(">fetch</text>"));
    }
}

#[test]
fn comments_preserve_zenuml_continuations() {
    let chart = model(
        r#"zenuml
if (ready) {
    Client->Service: start
}
// alternative
else {
    Client->Service: wait
}
try {
    Client->Service: request
}
// catch
catch (problem) {
    Client->Service: retry
}
// finally
finally {
    Client->Service: done
}
Client->Service.run() // opened on the next line
{
    Worker.finish()
}
// kept with the next message
Client->Service: end"#,
    );
    let messages = &chart.sequence.messages;
    assert_eq!(
        messages
            .iter()
            .filter(|message| matches!(message.kind, LineType::AltElse | LineType::CriticalOption))
            .map(|message| message.text.as_str())
            .collect::<Vec<_>>(),
        ["else", "catch problem", "finally"],
    );
    assert!(messages.iter().any(|message| {
        message.kind == LineType::SolidPoint
            && message.from.as_deref() == Some("Service")
            && message.to.as_deref() == Some("Worker")
    }));
    assert!(messages.iter().any(|message| {
        message.kind == LineType::Note && message.text == "kept with the next message"
    }));
}

#[test]
fn declared_participants_still_have_creation_messages() {
    for source in [
        "zenuml\nWorker\nnew Worker()",
        "zenuml\nManager->Worker: prepare\nnew Worker()",
    ] {
        let chart = model(source);
        let [(participant, index)] = chart.sequence.created.as_slice() else {
            panic!("expected one creation event");
        };
        assert_eq!(participant, "Worker");
        let message = &chart.sequence.messages[*index];
        assert_eq!(message.to.as_deref(), Some("Worker"));
        assert_eq!(message.text, "«create»");
        assert_eq!(
            chart
                .sequence
                .messages
                .iter()
                .position(|m| m.text == "«create»"),
            Some(*index)
        );
        assert!(render(source)
            .unwrap()
            .contains(r#"class="creation-message""#));
    }
}

#[test]
fn group_outline_uses_positioned_participant_bounds() {
    let source = "zenuml\nA\nB\ngroup Swapped {\n B\n A\n}\nA->B: hello";
    let svg = render(source).unwrap();
    assert!(svg.contains(
        r#"<rect x="8" y="9.5" width="184" height="135.5" rx="4" class="group-outline"/>"#
    ));
}

#[test]
fn accepts_awaited_sync_calls() {
    let chart = model(
        r#"zenuml
Client->Service.run() {
    await Worker.fetch()
    Item result = await Store.read(id)
    awaiter.flush()
}"#,
    );
    let arrows = chart
        .sequence
        .messages
        .iter()
        .filter(|message| message.kind.is_arrow())
        .map(|message| {
            (
                message.kind,
                message.from.as_deref().unwrap(),
                message.to.as_deref().unwrap(),
                message.text.as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        arrows,
        [
            (LineType::SolidPoint, "Client", "Service", "run()"),
            (LineType::SolidPoint, "Service", "Worker", "fetch()"),
            (LineType::SolidPoint, "Service", "Store", "read(id)"),
            (LineType::DottedOpen, "Store", "Service", "result"),
            (LineType::SolidPoint, "Service", "awaiter", "flush()"),
        ],
    );
}

#[test]
fn targetless_dashed_replies_use_the_enclosing_caller() {
    let source = r#"zenuml
Client->A.foo() {
    B.bar() {
        B -->
    }
}"#;
    let chart = model(source);
    let replies: Vec<_> = chart
        .sequence
        .messages
        .iter()
        .filter(|message| message.kind == LineType::DottedOpen)
        .collect();
    let [reply] = replies.as_slice() else {
        panic!("expected one reply");
    };
    assert_eq!(reply.from.as_deref(), Some("B"));
    assert_eq!(reply.to.as_deref(), Some("A"));
    assert!(reply.text.is_empty());
    assert!(parse("zenuml\nB -->").is_err());
}

#[test]
fn self_reply_does_not_overlap_the_next_message() {
    let source = "zenuml\nA.start() {\n A-->A: status\n A->B: next\n}";
    let svg = render(source).unwrap();
    let path = svg
        .split(r#"class="return-line" fill="none" d=""#)
        .nth(1)
        .unwrap();
    let bottom: f64 = path
        .split('V')
        .nth(1)
        .unwrap()
        .split('H')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let line = svg
        .split("<line ")
        .filter_map(|line| line.split_once("/>").map(|(attrs, _)| attrs))
        .filter(|attrs| attrs.ends_with(r#"class="message-line""#))
        .nth(1)
        .unwrap();
    let next: f64 = line
        .split(r#"y1=""#)
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        next > bottom,
        "the next arrow at {next} overlaps the self-return ending at {bottom}"
    );
}

#[test]
fn assigned_self_calls_do_not_draw_a_return() {
    let source = r#"zenuml
A.run() {
    text = A.get() {
        return explicit
    }
    result = B.get()
}"#;
    let chart = model(source);
    let replies: Vec<_> = chart
        .sequence
        .messages
        .iter()
        .filter(|message| message.kind == LineType::DottedOpen)
        .map(|message| {
            (
                message.from.as_deref().unwrap(),
                message.to.as_deref().unwrap(),
                message.text.as_str(),
            )
        })
        .collect();
    assert_eq!(replies, [("A", "A", "explicit"), ("B", "A", "result")]);
    let svg = render(source).unwrap();
    assert!(svg.contains(r#"class="message-label">get()"#));
    assert!(!svg.contains(r#"class="return-label">text"#));
}

#[test]
fn rejects_unbalanced_constructor_arguments() {
    for source in [
        "zenuml\nnew Worker(",
        "zenuml\nnew Worker(task(1)",
        "zenuml\nnew Worker(task))",
        "zenuml\nnew Worker(list[1))",
        "zenuml\nnew Worker(\"task)",
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{source}");
        assert_eq!(error.line(), 2, "{source}");
    }

    for (source, label) in [
        ("zenuml\nnew Worker", "«create»"),
        ("zenuml\nnew Worker()", "«create»"),
        ("zenuml\nnew Worker(\"task)\")", "«\"task)\"»"),
    ] {
        let chart = model(source);
        let (id, index) = &chart.sequence.created[0];
        assert_eq!(id, "Worker");
        assert_eq!(chart.sequence.messages[*index].text, label);
        assert!(render(source).unwrap().contains("creation-message"));
    }
}

#[test]
fn wide_zenuml_annotations_fit_the_canvas() {
    let text = "Inventory reconciliation results follow after external accounting validation";
    let condition =
        "requestCanBeProcessedWithoutReauthentication && profileAllowsCrossRegionOperations";
    let cases = [
        ("title", format!("title {text}\nA->B: go")),
        ("divider", format!("A->B: go\n== {text} ==")),
        ("fragment", format!("if ({condition}) {{\nA->B: go\n}}")),
        (
            "branch",
            format!("if (ok) {{\nA->B: go\n}} else if ({condition}) {{\nB->A: stop\n}}"),
        ),
        ("comment", format!("A->B: go\n// **{text}**\nB->A: stop")),
        ("reference", format!("A->B: go\nref(\"{text}\",B)")),
        ("group", format!("group \"{text}\" {{\nA\nB\n}}\nA->B: go")),
        ("stereotype", format!("<<{text}>> B\nA->B: go")),
        ("participant", format!("B as \"{text} {text}\"\nA->B: go")),
    ];
    for (kind, source) in cases {
        let svg = render(&format!("zenuml\n{source}")).unwrap();
        let width: f64 = svg
            .split_once(r#"viewBox="0 0 "#)
            .unwrap()
            .1
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(width > 400.0, "{kind} was clipped to {width}px");
        if kind == "group" {
            let translation: f64 = svg
                .split_once(r#"<g transform="translate("#)
                .unwrap()
                .1
                .split_once(',')
                .unwrap()
                .0
                .parse()
                .unwrap();
            assert!(translation > 100.0, "the centered group title was clipped");
        }
    }

    let nested = render(&format!(
        "zenuml\nif (ready) {{\nwhile ({condition}) {{\nA->B: go\n}}\n}}"
    ))
    .unwrap();
    let right_edges: Vec<_> = nested
        .split(r#"<rect class="fragment-border" x=""#)
        .skip(1)
        .map(|rect| {
            let (x, rest) = rect.split_once('"').unwrap();
            let width = rest
                .split_once(r#" width=""#)
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0;
            x.parse::<f64>().unwrap() + width.parse::<f64>().unwrap()
        })
        .collect();
    let [inner, outer] = right_edges.as_slice() else {
        panic!("expected two nested frames");
    };
    assert!(outer >= &(inner + 10.0), "nested frame escapes its parent");
}

#[test]
fn accepts_zenuml_participant_widths_before_aliases() {
    let svg = render("zenuml\nA 250 as \"Billing\"\nB 200\nA->B: hello").unwrap();
    assert!(svg.contains(">Billing</text>"));
    assert!(svg.contains(">B</text>"));
    assert!(svg.contains(">hello</text>"));
}

#[test]
fn renders_each_repeated_constructor_event() {
    let source = "zenuml\nA.go() {\n new B()\n new B()\n}";
    let chart = model(source);
    assert_eq!(
        chart
            .sequence
            .participants
            .iter()
            .filter(|p| p.id == "B")
            .count(),
        1
    );
    let [first, second] = chart.sequence.created.as_slice() else {
        panic!("expected two creation events");
    };
    assert_eq!((first.0.as_str(), second.0.as_str()), ("B", "B"));
    assert!(first.1 < second.1);

    let svg = render(source).unwrap();
    assert_eq!(svg.matches("class=\"creation-message\"").count(), 2);
    let positions: Vec<_> = svg
        .split("data-participant=\"B\">")
        .skip(1)
        .map(|item| {
            item.split_once(" y=\"")
                .unwrap()
                .1
                .split_once('"')
                .unwrap()
                .0
        })
        .collect();
    assert_eq!(positions.len(), 2);
    assert_ne!(positions[0], positions[1]);
}
