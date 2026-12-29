//! Byte-for-byte comparison of the text output with Mermaid 13.0.0's.
//!
//! Each `tests/fixtures/text13/<type>.txt` holds a line per case of
//! `tests/fixtures/svg13/<type>.txt`, in the same order, then the text output's
//! own cases, each after its `>>> source` (escaped). A line is the FNV-1a 64
//! hash of the text Mermaid 13 draws in each of the [`variants`], and a status.
//! A hash `!<code>` means Mermaid 13 rejects the source, so oxmaid must reject
//! it too.
//!
//! - `ok`: oxmaid must draw the same text (or reject a rejected source);
//! - `gap`: a known difference, still to be closed.
//!
//! The fixtures are written by `tools/conformance/v13/text-oracle.mjs`, which
//! draws with `now` fixed to [`NOW`]. Environment variables:
//!
//! - `OXMAID_TEXT_RESTATUS=1` rewrites the statuses from the current output;
//! - `OXMAID_TEXT13_TYPES=flowchart,state` checks only those fixture files;
//! - `OXMAID_CONFORMANCE_OUT=dir` writes oxmaid's texts to
//!   `dir/<type>-<n>-<variant>.txt`.

use std::path::{Path, PathBuf};

use oxmaid::{RenderOptions, TextCharset, TextOptions, TextPadding};

/// The `now` of the oracle: 2026-01-01T00:00:00Z.
const NOW: i64 = 1_767_225_600_000;

/// The options each case is drawn with.
fn variants() -> [TextOptions; 3] {
    [
        TextOptions::default(),
        TextOptions {
            charset: Some(TextCharset::Ascii),
            padding: Some(TextPadding::Roomy),
            max_width: None,
        },
        TextOptions {
            max_width: Some(60),
            ..TextOptions::default()
        },
    ]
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

fn fnv1a64(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Why one case differs from Mermaid 13, if it does.
fn difference(src: &str, hashes: &str, dump: Option<&Path>, name: &str) -> Option<String> {
    let options = RenderOptions {
        now: Some(NOW),
        ..RenderOptions::mermaid13()
    };
    for (v, (text, hash)) in variants().iter().zip(hashes.split(' ')).enumerate() {
        let rejected = hash.starts_with('!');
        let result = std::panic::catch_unwind(|| oxmaid::render_text_with(src, text, &options));
        let why = match &result {
            Ok(Ok(drawn)) => {
                if let Some(dir) = dump {
                    std::fs::write(dir.join(format!("{name}-{v}.txt")), drawn).unwrap();
                }
                if rejected {
                    format!("draws, Mermaid 13 rejects it ({hash})")
                } else if format!("{:016x}", fnv1a64(drawn.as_bytes())) == hash {
                    continue;
                } else {
                    "does not match Mermaid 13".into()
                }
            }
            Ok(Err(e)) if rejected && e.kind() != oxmaid::ErrorKind::UnsupportedDiagram => continue,
            Ok(Err(e)) => format!("does not draw: {e}"),
            Err(_) => "panics".into(),
        };
        return Some(format!("variant {v} {why}"));
    }
    None
}

#[test]
fn texts_match_mermaid13() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let dump = std::env::var_os("OXMAID_CONFORMANCE_OUT").map(PathBuf::from);
    if let Some(dir) = &dump {
        std::fs::create_dir_all(dir).unwrap();
    }
    let restatus = std::env::var_os("OXMAID_TEXT_RESTATUS").is_some();
    let only: Option<Vec<String>> = std::env::var("OXMAID_TEXT13_TYPES")
        .ok()
        .map(|s| s.split(',').map(|t| t.trim().to_string()).collect());
    let mut files: Vec<_> = std::fs::read_dir(fixtures.join("text13"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let mut failures = Vec::new();
    let mut summary = Vec::new();
    let (mut all_identical, mut all_total) = (0, 0);
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        if only.as_ref().is_some_and(|o| !o.contains(&name)) {
            continue;
        }
        let shared = std::fs::read_to_string(fixtures.join(format!("svg13/{name}.txt"))).unwrap();
        let mut shared = shared.lines().step_by(2);
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        let mut rewritten = String::with_capacity(text.len());
        let (mut identical, mut total) = (0, 0);
        while let Some(line) = lines.next() {
            let (head, data) = if line.starts_with(">>> ") {
                rewritten.push_str(line);
                rewritten.push('\n');
                (line, lines.next().expect("the hashes after a source"))
            } else {
                (shared.next().expect("a case of svg13"), line)
            };
            let src = unesc(head.strip_prefix(">>> ").expect("case header"));
            let (hashes, status) = data.split_once('\t').expect("hashes and a status");
            let case = format!("{name}-{total}");
            let diff = difference(&src, hashes, dump.as_deref(), &case);
            total += 1;
            identical += usize::from(diff.is_none());
            let now = if diff.is_none() { "ok" } else { "gap" };
            rewritten.push_str(&format!("{hashes}\t{now}\n"));
            if !restatus && now != status {
                failures.push(match diff {
                    Some(why) => format!(
                        "{case} {why}:\n{}",
                        src.lines().take(12).collect::<Vec<_>>().join("\n")
                    ),
                    None => {
                        format!("{case} now matches Mermaid 13: run with OXMAID_TEXT_RESTATUS=1")
                    }
                });
            }
        }
        assert!(shared.next().is_none(), "{name}: cases of svg13 left out");
        summary.push(format!("{name}: {identical}/{total}"));
        all_identical += identical;
        all_total += total;
        if restatus {
            std::fs::write(&path, rewritten).unwrap();
        }
    }
    eprintln!(
        "text identical to Mermaid 13: {all_identical}/{all_total} ({})",
        summary.join(", ")
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
