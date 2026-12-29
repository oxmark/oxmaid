//! Hostile sources drawn as text: each must end quickly with a drawing or an error, never a
//! panic, a stack overflow or a runaway.

use std::path::Path;
use std::time::{Duration, Instant};

use oxmaid::{ErrorKind, RenderOptions, TextCharset, TextOptions, TextPadding};

const VARIANTS: [TextOptions; 3] = [
    TextOptions {
        charset: None,
        padding: None,
        max_width: None,
    },
    TextOptions {
        charset: Some(TextCharset::Ascii),
        padding: Some(TextPadding::Roomy),
        max_width: None,
    },
    TextOptions {
        charset: None,
        padding: None,
        max_width: Some(12),
    },
];

fn draw(src: &str) {
    for text in &VARIANTS {
        let _ = oxmaid::render_text_with(src, text, &RenderOptions::default());
    }
}

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => out.push(match it.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(o) => o,
                None => '\\',
            }),
            c => out.push(c),
        }
    }
    out
}

#[test]
fn truncated_and_mutated_fixtures_do_not_panic() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/svg13");
    let splices = [
        "\"", "-", ">>", "\n", ";", "}", "1e9", "漢", "end\n", "[", ":",
    ];
    let sources: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flat_map(|e| {
            let text = std::fs::read_to_string(e.unwrap().path()).unwrap();
            let cases = text.lines().filter_map(|l| l.strip_prefix(">>> "));
            cases.step_by(5).map(unesc).collect::<Vec<_>>()
        })
        .filter(|s| s.len() < 2_000)
        .collect();
    assert!(sources.len() > 500);
    std::thread::scope(|scope| {
        for part in 0..4 {
            let sources = &sources;
            scope.spawn(move || {
                for (k, src) in sources.iter().enumerate().skip(part).step_by(4) {
                    let cuts: Vec<usize> = src.char_indices().map(|(i, _)| i).collect();
                    let at = |n: usize| cuts.get(n * 7919 % cuts.len().max(1)).copied();
                    for n in 1..4 {
                        let (Some(cut), Some(splice)) = (at(k + n), at(2 * k + n)) else {
                            continue;
                        };
                        let options = RenderOptions::default();
                        let text = &VARIANTS[(k + n) % 3];
                        let _ = oxmaid::render_text_with(&src[..cut], text, &options);
                        let word = splices[(k + n) % splices.len()];
                        let mutated = format!("{}{word}{}", &src[..splice], &src[splice..]);
                        let _ = oxmaid::render_text_with(&mutated, text, &options);
                    }
                }
            });
        }
    });
}

#[test]
fn deep_nesting_does_not_overflow_the_stack() {
    for depth in [100, 400, 5_000] {
        let nested = |head: &str, open: &dyn Fn(usize) -> String, leaf: &str, close: &str| {
            let open: String = (0..depth).map(open).collect();
            format!("{head}{open}{leaf}{}", close.repeat(depth))
        };
        let indented = |head: &str, leaf: &str| {
            let lines: String = (1..250)
                .map(|i| format!("{}n{i}\n", " ".repeat(i)))
                .collect();
            format!("{head}{lines}{}{leaf}\n", " ".repeat(250))
        };
        let sources = [
            nested(
                "flowchart LR\n",
                &|i| format!("subgraph s{i}\n"),
                "a-->b\n",
                "end\n",
            ),
            nested("block-beta\n", &|i| format!("block:b{i}\n"), "a\n", "end\n"),
            nested(
                "C4Context\n",
                &|i| format!("Boundary(b{i}, \"B\") {{\n"),
                "Person(a, \"A\")\n",
                "}\n",
            ),
            nested(
                "stateDiagram-v2\n",
                &|i| format!("state s{i} {{\n"),
                "a-->b\n",
                "}\n",
            ),
            nested(
                "sequenceDiagram\n",
                &|_| "loop x\n".into(),
                "A->>B: x\n",
                "end\n",
            ),
            nested("zenuml\n", &|_| "opt {\n".into(), "A.b()\n", "}\n"),
            nested("zenuml\n", &|_| "A.b() {\n".into(), "", "}\n"),
            nested("json-beta\n", &|_| "{\"a\":".into(), "1", "}"),
            nested("railroad-ebnf\nx = ", &|_| "[".into(), "\"a\"", "]") + " ;",
            indented("mindmap\n", "leaf"),
            indented("treeView-beta\n", "leaf"),
            indented("ishikawa-beta\n", "leaf"),
            indented("treemap-beta\n", "\"leaf\": 3"),
        ];
        for src in sources {
            // The 2 MB stack that Rust gives its threads; unoptimised frames take more.
            let stack = if cfg!(debug_assertions) {
                8 << 20
            } else {
                2 << 20
            };
            let thread = std::thread::Builder::new().stack_size(stack);
            thread.spawn(move || draw(&src)).unwrap().join().unwrap();
        }
    }
}

#[test]
fn huge_lengths_end_quickly() {
    let long = "x".repeat(40_000);
    let mut sources = vec![
        format!("flowchart LR\nA[{long}] -->|{long}| B"),
        format!("block-beta\na[\"{long}\"] b\na -- \"{long}\" --> b"),
        format!("C4Context\nPerson(a, \"A\")\nPerson(b, \"B\")\nRel(a, b, \"{long}\")"),
        format!("zenuml\nA.b({long})\n// {long}\nref(\"{long}\", A)\n== {long} =="),
        "zenuml\nA 1000000000\nB 1e300\nA->B: x".to_string(),
        "---\nconfig:\n  zenuml:\n    actorMargin: 1e300\n---\nzenuml\nA->B: x".to_string(),
        "block-beta\ncolumns 100000000\na:90000000 b:3\na-->b".to_string(),
        "block-beta\nspace:100000000\na b\na-->b".to_string(),
        "wardley-beta\ncomponent a [5e8, 5e8]\ncomponent b [0.5, 0.5]\na->b".to_string(),
        "gantt\ndateFormat YYYY-MM-DD\na : 0001-01-01, 3d\nb : 9999-01-01, 3d".to_string(),
        "xychart-beta\nbar [1e308, -1e308]".to_string(),
    ];
    let body =
        "C4Context\nBoundary(z, \"Z\") {\nPerson(a, \"A\")\n}\nPerson(b, \"B\")\nRel(a, b, \"l\")";
    for key in ["c4ShapeMargin", "c4ShapePadding", "width", "diagramMarginX"] {
        for value in ["1e9", "1e300", "-1e9", "0"] {
            sources.push(format!(
                "---\nconfig:\n  c4:\n    {key}: {value}\n---\n{body}"
            ));
        }
    }
    let start = Instant::now();
    for src in &sources {
        draw(src);
    }
    assert!(start.elapsed() < Duration::from_secs(60));
}

#[test]
fn a_drawing_over_the_work_limit_is_an_error() {
    let mut src = String::from("flowchart LR\n");
    for i in 0..2_000 {
        src.push_str(&format!("a -->|l| b{i}\n"));
    }
    let err = oxmaid::render_text(&src).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[cfg(feature = "mermaid12")]
#[test]
fn mermaid_12_diagrams_have_no_text_output() {
    let diagram = oxmaid::parse("zenuml\nA.b()").unwrap();
    let text = diagram.try_to_text(&TextOptions::default(), &RenderOptions::default());
    let err = text.unwrap_err();
    assert_eq!(err.kind(), ErrorKind::UnsupportedDiagram);
}
