//! Hostile sequence diagrams under Mermaid 13: each must end quickly with an SVG or an error,
//! never a panic, a stack overflow or a runaway.
#![cfg(feature = "mermaid13")]

use std::time::{Duration, Instant};

use oxmaid::{ErrorKind, RenderOptions};

fn options() -> RenderOptions {
    RenderOptions::mermaid13()
}

/// No text-size cap, so that the diagram's own limits are what is checked.
fn unbounded() -> RenderOptions {
    RenderOptions {
        max_edges: usize::MAX,
        max_text_size: usize::MAX,
        ..options()
    }
}

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn fixture_sources() -> Vec<String> {
    include_str!("fixtures/svg13/sequence.txt")
        .lines()
        .filter_map(|l| l.strip_prefix(">>> "))
        .map(unesc)
        .collect()
}

#[test]
fn truncated_and_mutated_fixtures_do_not_panic() {
    let options = options();
    let splices = [
        "\"", "+", "-", ">>", "\n", ";", "#", "%%", "@{", "}", "<br>", "end\n",
    ];
    for src in fixture_sources() {
        let bounds: Vec<usize> = (0..=src.len())
            .filter(|&i| src.is_char_boundary(i))
            .step_by(5)
            .collect();
        for &at in &bounds {
            let _ = oxmaid::render_with(&src[..at], &options);
        }
        for (k, &at) in bounds.iter().enumerate().step_by(3) {
            let splice = splices[k % splices.len()];
            let mutated = format!("{}{}{}", &src[..at], splice, &src[at..]);
            let _ = oxmaid::render_with(&mutated, &options);
        }
    }
}

#[test]
fn deep_fragment_nesting_is_rejected_without_overflow() {
    let mut src = String::from("sequenceDiagram\n");
    for i in 0..20_000 {
        src.push_str(if i % 2 == 0 { "loop x\n" } else { "rect red\n" });
    }
    src.push_str("A->>B: hi\n");
    for _ in 0..20_000 {
        src.push_str("end\n");
    }
    let err = oxmaid::render_with(&src, &unbounded()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn too_many_participants_is_rejected() {
    let mut src = String::from("sequenceDiagram\n");
    for i in 0..20_000 {
        src.push_str(&format!("participant p{i}\n"));
    }
    let err = oxmaid::render_with(&src, &unbounded()).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn many_messages_render_in_linear_time() {
    let mut src = String::from("sequenceDiagram\nautonumber\n");
    for i in 0..5_000 {
        let (a, b) = (i % 60, (i * 7 + 3) % 60);
        src.push_str(&format!("p{a}->>+p{b}: message {i}\n"));
        src.push_str(&format!("Note over p{a},p{b}: note {i}\n"));
        src.push_str(&format!("p{b}-->>-p{a}: reply\n"));
    }
    let options = unbounded();
    let start = Instant::now();
    // Past Mermaid 13's output limit, which `render_with` applies: render without it.
    let svg = oxmaid::parse_with(&src, &options).unwrap().to_svg(&options);
    assert!(svg.starts_with("<svg"));
    assert!(start.elapsed() < Duration::from_secs(20));
    let err = oxmaid::render_with(&src, &options).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn odd_statements_end_with_an_svg_or_an_error() {
    let cases = [
        "sequenceDiagram\n",
        "sequenceDiagram\nend\n",
        "sequenceDiagram\nelse x\n",
        "sequenceDiagram\nand x\n",
        "sequenceDiagram\nloop\n",
        "sequenceDiagram\ndeactivate A\n",
        "sequenceDiagram\nactivate A\nactivate A\ndeactivate A\n",
        "sequenceDiagram\nA->>A: self\nA-xA: self\nA<<->>A: self\n",
        "sequenceDiagram\ncreate participant A\ndestroy A\nA->>B: x\n",
        "sequenceDiagram\ndestroy A\ndestroy A\nA->>B: x\n",
        "sequenceDiagram\nautonumber 1e308 1e308\nA->>B: x\nA->>B: y\n",
        "sequenceDiagram\nautonumber -5 -0.1\nA->>B: x\nA->>B: y\n",
        "sequenceDiagram\nparticipant A@{ \"type\": \"nope\" }\n",
        "sequenceDiagram\nparticipant A@{ type: database, alias: \n",
        "sequenceDiagram\nbox\nbox\nend\nend\n",
        "sequenceDiagram\nbox rgb(1,2,3) x\nparticipant A\nend\nparticipant A\n",
        "sequenceDiagram\nNote left of A: x\nNote over A,A,A: y\n",
        "sequenceDiagram\nA->>B: \u{0}\u{1}\u{fffe}&#0;&#x110000;&amp\n",
        "sequenceDiagram\nA()->>()B: x\nA()-)B: y\n",
        "sequenceDiagram\n%%{init: {\"sequence\": {\"actorMargin\": -1e309, \"width\": \"NaN\"}}}%%\nA->>B: x\n",
        "%%{init: {\"sequence\": {\"wrap\": true, \"width\": 0, \"messageFontSize\": 1e30}}}%%\nsequenceDiagram\nA->>B: some long text to wrap\n",
    ];
    for src in cases {
        let _ = oxmaid::render_with(src, &options());
    }
}

#[test]
fn participant_names_can_hold_any_character() {
    for name in ["Zoé", "Éric", "李雷", "😀", "a\u{200d}b", "é\u{a0}"] {
        for keyword in ["participant", "actor"] {
            let src = format!("sequenceDiagram\n{keyword} {name}\n{name}->>Bob: hé\n");
            let svg = oxmaid::render_with(&src, &options()).unwrap();
            assert!(svg.contains(name.trim_end()), "{keyword} {name}");
        }
    }
    let svg = oxmaid::render_with(
        "sequenceDiagram\nparticipant Zoé as Zoé B.\ncreate actor Éric\nZoé->>Éric: x\n",
        &options(),
    )
    .unwrap();
    assert!(svg.contains("Zoé B."));
}
