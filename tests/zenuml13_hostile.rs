//! Hostile ZenUML diagrams under Mermaid 13: each must end quickly with an SVG or an error,
//! never a panic, a stack overflow or a runaway.

use std::time::{Duration, Instant};

use oxmaid::{ErrorKind, RenderOptions};

/// No text-size cap, so that the diagram's own limits are what is checked.
fn unbounded() -> RenderOptions {
    RenderOptions {
        max_text_size: usize::MAX,
        ..RenderOptions::default()
    }
}

fn error(src: &str) -> ErrorKind {
    oxmaid::render_with(src, &unbounded()).unwrap_err().kind()
}

/// The sources of the conformance fixture. Its escapes stand for a line break and a tab, or for
/// the character itself.
fn fixture_sources() -> impl Iterator<Item = String> {
    include_str!("fixtures/svg13/zenuml.txt")
        .lines()
        .filter_map(|l| l.strip_prefix(">>> "))
        .map(|l| {
            let mut out = String::new();
            let mut it = l.chars();
            while let Some(c) = it.next() {
                out.push(match c {
                    '\\' => match it.next() {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        other => other.unwrap_or('\\'),
                    },
                    c => c,
                });
            }
            out
        })
}

#[test]
fn truncated_and_mutated_fixtures_do_not_panic() {
    let junk = [
        "{", "}", "(", ")", "\"", "[", "é", "\\", "->", "=", "@", "\n",
    ];
    for (k, src) in fixture_sources().enumerate() {
        let cuts: Vec<usize> = src.char_indices().map(|(i, _)| i).collect();
        for step in 0..4 {
            let at = cuts[(k * 31 + step * 17) % cuts.len()];
            let _ = oxmaid::render(&src[..at]);
            let mut mutated = src.clone();
            mutated.insert_str(at, junk[(k + step * 5) % junk.len()]);
            let _ = oxmaid::render(&mutated);
        }
    }
}

#[test]
fn deep_nesting_is_rejected_without_overflow() {
    for open in [
        "if(x) {\n",
        "A.m() {\n",
        "m() {\n",
        "group {\n",
        "new A() {\n",
        "try {\n",
        "{\n",
    ] {
        let nested =
            |depth: usize| format!("zenuml\n{}{}", open.repeat(depth), "}\n".repeat(depth));
        assert_eq!(error(&nested(20_000)), ErrorKind::LimitExceeded, "{open}");
        assert_eq!(error(&nested(101)), ErrorKind::LimitExceeded, "{open}");
        let _ = oxmaid::render(&nested(100));
    }
    for part in ["(", "A.m(", "new ", "@Actor ", "a = ", "<<", "[", "a()."] {
        let _ = oxmaid::render_with(&format!("zenuml\n{}", part.repeat(50_000)), &unbounded());
    }
}

#[test]
fn huge_diagrams_are_rejected() {
    let calls = |n: usize, call: &str| format!("zenuml\n{}", call.repeat(n));
    assert_eq!(error(&calls(5_001, "A->B: x\n")), ErrorKind::LimitExceeded);
    // ZenUML draws an indexed argument as four messages.
    assert_eq!(
        error(&calls(1_251, "A.m(a[1], b)\n")),
        ErrorKind::LimitExceeded
    );
    let participants: String = (0..10_001).map(|i| format!("P{i}\n")).collect();
    assert_eq!(
        error(&format!("zenuml\n{participants}")),
        ErrorKind::LimitExceeded
    );
    // Within the other limits, but over Mermaid's bound on layout work.
    assert_eq!(
        error(&calls(4_000, "opt { A.b() }\n")),
        ErrorKind::LimitExceeded
    );
}

#[test]
fn long_lines_parse_in_linear_time() {
    let start = Instant::now();
    for part in [
        "\"\" ",
        "\"a\" ",
        "A ",
        "A.b(\"x\") ",
        "// *",
        "[a](",
        "`",
        "**a** ",
        "<<a",
    ] {
        let _ = oxmaid::render_with(&format!("zenuml\n{}", part.repeat(60_000)), &unbounded());
        let comment = format!("zenuml\n// {}\nA.b()", part.repeat(60_000));
        let _ = oxmaid::render_with(&comment, &unbounded());
    }
    assert!(start.elapsed() < Duration::from_secs(40));
}
