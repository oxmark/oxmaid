//! Formulas between `$$` in the labels of Mermaid 13 diagrams.

use std::time::{Duration, Instant};

#[cfg(feature = "math")]
fn svg(src: &str) -> String {
    oxmaid::render(src).unwrap()
}

#[cfg(feature = "math")]
#[test]
fn a_formula_is_drawn_as_paths() {
    let svg = svg("flowchart LR\n  a[\"Energy $$E = mc^2$$ now\"]");
    assert!(
        svg.contains(r#"role="math" aria-label="E = mc^2""#),
        "{svg}"
    );
    assert!(svg.contains("Energy") && svg.contains("now"), "{svg}");
    assert!(!svg.contains("$$"), "{svg}");
}

#[cfg(feature = "math")]
#[test]
fn tex_that_does_not_parse_stays_as_written() {
    let svg = svg("flowchart LR\n  a[\"$$\\nope$$ and $$x$$\"]");
    assert!(svg.contains(r"$$\nope$$"), "{svg}");
    assert!(svg.contains(r#"aria-label="x""#), "{svg}");
}

#[cfg(feature = "math")]
#[test]
fn a_formula_cannot_close_its_attribute() {
    let svg = svg("flowchart LR\n  a[\"$$x \\text{'<script>&}$$\"]");
    assert!(!svg.contains("<script"), "{svg}");
}

#[cfg(not(feature = "math"))]
#[test]
fn labels_keep_the_tex_without_the_feature() {
    let svg = oxmaid::render("flowchart LR\n  a[\"$$x^2$$\"]").unwrap();
    assert!(svg.contains("$$x^2$$"), "{svg}");
}

/// Many formulas that each go to their own limits share one more.
#[test]
fn hostile_diagrams_end_soon() {
    let nest =
        |open: &str, close: &str, n: usize| format!("{}x{}", open.repeat(n), close.repeat(n));
    let formulas = [
        nest("\\overbracket{", "}", 14),
        nest("\\overbracket{", "}", 25),
        nest("\\mathchoice{", "}{x}{y}{z}", 30),
        nest("\\hat{", "}", 20),
        "\\begin{array}{*{9999}{c}}x\\end{array}".to_owned(),
        format!(
            "\\begin{{array}}{{*{{300}}{{c|}}}}{}\\end{{array}}",
            "x&".repeat(100)
        ),
    ];
    std::thread::scope(|scope| {
        for formula in &formulas {
            scope.spawn(move || {
                for (head, line) in [
                    ("flowchart TB\n", " n@[\"$$#$$\"]\n"),
                    ("sequenceDiagram\n", " a->>b: $$#$$\n"),
                    ("pie\n", " \"$$#$$\" : @\n"),
                ] {
                    let mut src = head.to_owned();
                    for i in 1..450 {
                        let line = line
                            .replace('#', &format!("{formula} {i}"))
                            .replace('@', &i.to_string());
                        if src.len() + line.len() > 49_000 {
                            break;
                        }
                        src += &line;
                    }
                    let start = Instant::now();
                    // An SVG, or the error of one that is too long.
                    let _ = oxmaid::render(&src);
                    let took = start.elapsed();
                    assert!(took < Duration::from_secs(60), "{took:?} for {formula}");
                }
            });
        }
    });
}
