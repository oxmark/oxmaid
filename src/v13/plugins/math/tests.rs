//! Formulas checked against Mermaid 13's math plugin (`tools/conformance/v13/math-oracle.mjs`),
//! and what a hostile one may cost.

use std::fmt::Write;
use std::time::{Duration, Instant};

use super::*;
use crate::v13::core::svg::fragment::FragChild;
use crate::v13::core::svg::js_number;
use crate::v13::core::svg::writer::Attr;

const FONT: Font<'_> = Font {
    ex: 8.0,
    em: 16.0,
    measure: &measure,
};

fn measure(text: &str, _: bool, _: bool) -> f64 {
    text.encode_utf16().map(|c| 10.0 + f64::from(c % 7)).sum()
}

/// What `drawn` of the oracle writes, before the hash.
fn drawn(tex: &str) -> Option<String> {
    let formula = typeset(tex, &FONT, &Cost::default()).ok()?;
    let [width, height, baseline] =
        [formula.width, formula.height, formula.baseline].map(js_number);
    let mut out = format!("{width} {height} {baseline}\n");
    for child in &formula.children {
        let FragChild::Node(node) = child else {
            continue;
        };
        out += node.tag;
        for (name, value) in &node.attrs {
            let _ = match value {
                Attr::Num(n) => write!(out, "\t{name}={}", js_number(*n)),
                Attr::Str(s) => write!(out, "\t{name}={s}"),
                Attr::Owned(s) => write!(out, "\t{name}={s}"),
                _ => panic!("{name} of {tex}"),
            };
        }
        for child in &node.children {
            if let FragChild::Text(text) = child {
                let _ = write!(out, "\t{text}");
            }
        }
        out.push('\n');
    }
    Some(out)
}

fn hash(text: &str) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in text.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn unescape(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(c) => c,
                None => break,
            },
            c => c,
        });
    }
    out
}

#[test]
fn formulas_are_drawn_as_by_mermaid() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/math13.txt");
    let file = std::fs::read_to_string(path).expect("the fixture");
    let lines: Vec<&str> = file.lines().collect();
    let differ = |lines: &[&str]| -> Vec<String> {
        let mut bad = Vec::new();
        for line in lines {
            let (tex, expected) = line.split_once('\t').expect("a tab");
            let tex = unescape(tex);
            let got = drawn(&tex).map_or("!".to_owned(), |d| hash(&d));
            if got != expected {
                bad.push(tex);
            }
        }
        bad
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let bad: Vec<String> = std::thread::scope(|scope| {
        let parts: Vec<_> = lines
            .chunks(lines.len().div_ceil(threads))
            .map(|part| scope.spawn(move || differ(part)))
            .collect();
        let parts = parts.into_iter().map(|part| part.join().expect("no panic"));
        parts.flatten().collect()
    });
    let first = &bad[..bad.len().min(20)];
    assert!(bad.is_empty(), "{} differ, first {first:#?}", bad.len());
}

/// A formula that repeats and nests what costs most ends soon, on a small stack.
#[test]
fn hostile_formulas_are_bounded() {
    let nest = |open: &str, middle: &str, close: &str, n: usize| {
        format!("{}{middle}{}", open.repeat(n), close.repeat(n))
    };
    let mut cases = Vec::new();
    for n in [20, 30, 59, 5000] {
        for (open, close) in [
            ("{", "}"),
            ("\\frac{", "}{x}"),
            ("\\frac{x}{", "}"),
            ("\\sqrt{", "}"),
            ("\\sqrt[", "]{x}"),
            ("\\left(", "\\right)"),
            ("x^{", "}"),
            ("\\sum_{", "}"),
            ("\\overline{", "}"),
            ("\\overbrace{", "}"),
            ("\\text{$", "$}"),
            ("\\begin{matrix}", "\\end{matrix}"),
            ("\\begin{aligned}a&", "\\end{aligned}"),
            ("\\begin{array}{c|c}", "&y\\\\\\hline z&t\\end{array}"),
            ("\\fbox{$", "$}"),
            ("\\color{red}{", "}"),
            ("\\mathop{", "}\\limits^a"),
            ("\\mathchoice{", "}{x}{y}{z}"),
            ("\\prescript{a}{", "}{x}"),
            ("\\underset{a}{", "}"),
            ("\\smash{", "}"),
            ("\\phantom{", "}"),
            ("\\cancel{", "}"),
            ("\\operatorname{", "}"),
        ] {
            cases.push(nest(open, "x", close, n));
            cases.push(open.repeat(n));
        }
    }
    {
        let n = 5000;
        for part in [
            "x",
            "x+",
            "x'",
            "'",
            "x^2_3",
            "\\,",
            "\\\\",
            "a\\\\",
            "a&",
            "\\sum",
            "\\over",
            "\\left(x\\right)",
            "\\middle|",
            "日",
            "\\text{日 é}",
            "(",
            "\\begin{matrix}a&b\\\\c\\end{matrix}",
            "\\hline",
            "\\hskip 1em",
            "\\not",
            "\\big(",
            "$",
        ] {
            let row = part.repeat(n);
            cases.push(format!("\\left({row}\\right)"));
            cases.push(format!("\\begin{{array}}{{c}}{row}\\end{{array}}"));
            cases.push(format!("\\hsize=10em {row}"));
            cases.push(format!("\\begin{{array}}{{p{{3em}}}}{row}\\end{{array}}"));
            cases.push(row);
        }
    }
    cases.push("\\begin{array}{*{100000}{c}}x\\end{array}".to_owned());
    cases.push(format!(
        "\\begin{{array}}{{{}}}x\\end{{array}}",
        "*{99}{".repeat(40)
    ));
    let run = |cases: &[String]| {
        for tex in cases {
            let head: String = tex.chars().take(60).collect();
            let start = Instant::now();
            let _ = typeset(tex, &FONT, &Cost::default());
            let took = start.elapsed();
            assert!(took < Duration::from_secs(10), "{took:?} for {head}");
        }
    };
    std::thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(4)) {
            let thread = std::thread::Builder::new().stack_size(2 << 20);
            let _ = thread
                .spawn_scoped(scope, move || run(part))
                .expect("a thread");
        }
    });
}
