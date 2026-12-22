//! Byte-for-byte comparison of rendered SVGs with Mermaid 13.0.0.
//!
//! Each `tests/fixtures/svg13/<type>.txt` holds the cases of
//! `tests/fixtures/svg/<type>.txt` (Mermaid's e2e corpus and our own cases),
//! each as `>>> source` (escaped) followed by the FNV-1a 64 hash and the
//! length of the SVG Mermaid 13 renders with the id `d`, and a status. A hash
//! `!<code>` means Mermaid 13 rejects the source, so oxmaid must reject it too.
//!
//! - `ok`: oxmaid must render the same bytes (or reject a rejected source);
//! - `gap`: a known difference, still to be closed;
//! - `random`: Mermaid's own output changes between runs, so the case only
//!   has to render.
//!
//! The fixtures are written by `tools/conformance/v13/oracle.mjs`, which
//! renders with `now` fixed to [`NOW`]. Environment variables:
//!
//! - `OXMAID_SVG_RESTATUS=1` rewrites the statuses from the current output;
//! - `OXMAID_SVG13_TYPES=flowchart,state` checks only those fixture files;
//! - `OXMAID_CONFORMANCE_OUT=dir` writes oxmaid's SVGs to `dir/<type>-<n>.svg`.
#![cfg(feature = "mermaid13")]

use std::path::{Path, PathBuf};

use oxmaid::RenderOptions;

/// The `now` of the oracle: 2026-01-01T00:00:00Z.
const NOW: i64 = 1_767_225_600_000;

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

#[test]
fn svgs_match_mermaid13() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/svg13");
    let out_dir = std::env::var_os("OXMAID_CONFORMANCE_OUT").map(PathBuf::from);
    let restatus = std::env::var_os("OXMAID_SVG_RESTATUS").is_some();
    let only: Option<Vec<String>> = std::env::var("OXMAID_SVG13_TYPES")
        .ok()
        .map(|s| s.split(',').map(|t| t.trim().to_string()).collect());
    let options = RenderOptions {
        id_prefix: "d".into(),
        now: Some(NOW),
        ..RenderOptions::mermaid13()
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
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
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut rewritten = Vec::with_capacity(lines.len());
        let (mut identical, mut total) = (0, 0);
        for (n, pair) in lines.chunks(2).enumerate() {
            let [head, data] = pair else {
                panic!("{name}: odd line count")
            };
            let src = unesc(head.strip_prefix(">>> ").expect("case header"));
            let mut fields = data.split('\t');
            let (hash, len, status) = (
                fields.next().unwrap(),
                fields.next().unwrap().parse::<usize>().unwrap(),
                fields.next().unwrap(),
            );
            total += 1;
            let rejected = hash.starts_with('!');
            let result = std::panic::catch_unwind(|| oxmaid::render_with(&src, &options));
            let same = match &result {
                Ok(Ok(svg)) => {
                    if let Some(dir) = &out_dir {
                        std::fs::create_dir_all(dir).unwrap();
                        std::fs::write(dir.join(format!("{name}-{n}.svg")), svg).unwrap();
                    }
                    !rejected
                        && format!("{:016x}", fnv1a64(svg.as_bytes())) == hash
                        && svg.len() == len
                }
                Ok(Err(e)) => rejected && e.kind() != oxmaid::ErrorKind::UnsupportedDiagram,
                Err(_) => false,
            };
            identical += usize::from(same);
            let new_status = match (status, same) {
                ("random", _) => "random",
                (_, true) => "ok",
                (_, false) => "gap",
            };
            if !restatus {
                if status == "random" && !matches!(result, Ok(Ok(_))) {
                    failures.push(format!("{name} case {n}: does not render"));
                } else if status == "ok" && !same {
                    let why = match &result {
                        Ok(Ok(_)) if rejected => format!("renders, Mermaid 13 rejects it ({hash})"),
                        Ok(Ok(_)) => "no longer matches Mermaid 13".into(),
                        Ok(Err(e)) => format!("does not render: {e}"),
                        Err(_) => "panics".into(),
                    };
                    failures.push(format!(
                        "{name} case {n} {why}:\n{}",
                        src.lines().take(12).collect::<Vec<_>>().join("\n")
                    ));
                } else if status == "gap" && same {
                    failures.push(format!(
                        "{name} case {n} now matches Mermaid 13: run with OXMAID_SVG_RESTATUS=1"
                    ));
                }
            }
            let (head_hash, _) = data.rsplit_once('\t').unwrap();
            rewritten.push(format!("{head}\n{head_hash}\t{new_status}"));
        }
        summary.push(format!("{name}: {identical}/{total}"));
        all_identical += identical;
        all_total += total;
        if restatus {
            std::fs::write(&path, rewritten.join("\n") + "\n").unwrap();
        }
    }
    eprintln!(
        "identical to Mermaid 13: {all_identical}/{all_total} ({})",
        summary.join(", ")
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn json_needs_v13() {
    let err = oxmaid::render("json\n{}").unwrap_err();
    assert_eq!(err.kind(), oxmaid::ErrorKind::UnknownDiagram);
}

#[test]
fn v12_stays_the_default() {
    assert_eq!(
        RenderOptions::default().mermaid_version,
        oxmaid::MermaidVersion::V12
    );
    let svg = oxmaid::render("pie\n\"a\": 1").unwrap();
    assert!(!svg.contains("data-mermaid-version"));
}
