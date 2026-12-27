//! Byte-for-byte comparison of rendered SVGs with Mermaid 12.3.
//!
//! Each `tests/fixtures/svg/<type>.txt` lists the diagrams of Mermaid's e2e
//! corpus for one type, as `>>> source` (escaped) followed by the FNV-1a 64
//! hash and the length of the SVG Mermaid rendered with the id `d`, and a
//! status:
//!
//! - `ok`: oxmaid must render the same bytes;
//! - `gap`: a known difference, still to be closed;
//! - `random`: Mermaid's own output changes between runs (random ids or
//!   layout), so the case only has to render.
//!
//! The fixtures are written by `tools/conformance/svg/fixture.py`. Run with
//! `OXMAID_SVG_RESTATUS=1` to rewrite the statuses from the current output,
//! and with `OXMAID_CONFORMANCE_OUT=dir` to write oxmaid's SVGs to
//! `dir/<type>-<n>.svg` for diffing.
#![cfg(feature = "mermaid12")]

use std::path::{Path, PathBuf};

use oxmaid::RenderOptions;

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
fn svgs_match_mermaid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/svg");
    let out_dir = std::env::var_os("OXMAID_CONFORMANCE_OUT").map(PathBuf::from);
    let restatus = std::env::var_os("OXMAID_SVG_RESTATUS").is_some();
    let options = RenderOptions {
        id_prefix: "d".into(),
        ..RenderOptions::mermaid12()
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    let mut failures = Vec::new();
    let mut summary = Vec::new();
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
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
            let svg = std::panic::catch_unwind(|| oxmaid::render_with(&src, &options));
            let svg = match svg {
                Ok(Ok(svg)) => svg,
                Ok(Err(e)) => {
                    if status != "gap" {
                        failures.push(format!("{name} case {n}: does not render: {e}"));
                    }
                    rewritten.push(format!("{head}\n{data}"));
                    continue;
                }
                Err(_) => {
                    if status != "gap" {
                        failures.push(format!("{name} case {n}: panics"));
                    }
                    rewritten.push(format!("{head}\n{data}"));
                    continue;
                }
            };
            if let Some(dir) = &out_dir {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join(format!("{name}-{n}.svg")), &svg).unwrap();
            }
            let same = format!("{:016x}", fnv1a64(svg.as_bytes())) == hash && svg.len() == len;
            identical += usize::from(same);
            let new_status = match (status, same) {
                ("random", _) => "random",
                (_, true) => "ok",
                (_, false) => "gap",
            };
            if !restatus {
                if status == "ok" && !same {
                    failures.push(format!(
                        "{name} case {n} no longer matches Mermaid:\n{}",
                        src.lines().take(12).collect::<Vec<_>>().join("\n")
                    ));
                } else if status == "gap" && same {
                    failures.push(format!(
                        "{name} case {n} now matches Mermaid: run with OXMAID_SVG_RESTATUS=1"
                    ));
                }
            }
            let (head_hash, _) = data.rsplit_once('\t').unwrap();
            rewritten.push(format!("{head}\n{head_hash}\t{new_status}"));
        }
        summary.push(format!("{name}: {identical}/{total}"));
        if restatus {
            std::fs::write(&path, rewritten.join("\n") + "\n").unwrap();
        }
    }
    eprintln!("identical SVGs per type: {}", summary.join(", "));
    assert!(
        failures.is_empty(),
        "{} failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// Empties every ` d="..."` attribute, like `tools/conformance/svg/seeded.py`.
fn mask_paths(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find(" d=\"") {
        out.push_str(&rest[..i + 4]);
        rest = &rest[i + 4..];
        let end = rest.find('"').unwrap_or(rest.len());
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The cases whose Mermaid output is random, rendered again by Mermaid with
/// `handDrawnSeed: 1` (see `tools/conformance/svg/seeded.py`): rough.js is
/// then deterministic, so oxmaid can be checked against them. A `masked`
/// case must match everything but the path data, an `ok` case every byte.
#[test]
fn seeded_svgs_match_mermaid() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/svg-seeded");
    let restatus = std::env::var_os("OXMAID_SVG_RESTATUS").is_some();
    let options = RenderOptions {
        id_prefix: "d".into(),
        ..RenderOptions::mermaid12()
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    let mut failures = Vec::new();
    let mut summary = Vec::new();
    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let mut rewritten = Vec::with_capacity(lines.len());
        let (mut identical, mut masked, mut total) = (0, 0, 0);
        for (n, pair) in lines.chunks(2).enumerate() {
            let [head, data] = pair else {
                panic!("{name}: odd line count")
            };
            let src = unesc(head.strip_prefix(">>> ").expect("case header"));
            let fields: Vec<&str> = data.split('\t').collect();
            let [hash, len, masked_hash, status] = fields[..] else {
                panic!("{name} case {n}: bad data line")
            };
            let len: usize = len.parse().unwrap();
            total += 1;
            let svg = match std::panic::catch_unwind(|| oxmaid::render_with(&src, &options)) {
                Ok(Ok(svg)) => svg,
                _ => {
                    if status != "gap" {
                        failures.push(format!("{name} case {n}: does not render"));
                    }
                    rewritten.push(format!("{head}\n{data}"));
                    continue;
                }
            };
            let same = format!("{:016x}", fnv1a64(svg.as_bytes())) == hash && svg.len() == len;
            let same_masked =
                same || format!("{:016x}", fnv1a64(mask_paths(&svg).as_bytes())) == masked_hash;
            identical += usize::from(same);
            masked += usize::from(same_masked);
            let new_status = match (status, same, same_masked) {
                ("random", _, _) => "random",
                (_, true, _) => "ok",
                (_, _, true) => "masked",
                _ => "gap",
            };
            let rank = |s: &str| match s {
                "ok" => 2,
                "masked" => 1,
                _ => 0,
            };
            if !restatus && status != "random" {
                if rank(new_status) < rank(status) {
                    failures.push(format!(
                        "{name} case {n} regressed from {status} to {new_status}:\n{}",
                        src.lines().take(12).collect::<Vec<_>>().join("\n")
                    ));
                } else if rank(new_status) > rank(status) {
                    failures.push(format!(
                        "{name} case {n} is now {new_status}: run with OXMAID_SVG_RESTATUS=1"
                    ));
                }
            }
            rewritten.push(format!(
                "{head}\n{hash}\t{len}\t{masked_hash}\t{new_status}"
            ));
        }
        summary.push(format!(
            "{name}: {identical} identical, {masked} masked of {total}"
        ));
        if restatus {
            std::fs::write(&path, rewritten.join("\n") + "\n").unwrap();
        }
    }
    eprintln!("seeded SVGs per type: {}", summary.join(", "));
    assert!(
        failures.is_empty(),
        "{} failures:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// The conformance table of the README, from the statuses of the fixtures.
/// Rewritten with `OXMAID_SVG_RESTATUS=1`.
#[test]
fn readme_table_is_current() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = std::fs::read_dir(root.join("tests/fixtures/svg"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "txt"))
        .collect();
    files.sort();
    let mut table = String::from(
        "| Diagram | Cases | Byte-identical | With seed | Known gaps | Random in Mermaid |\n| --- | ---: | ---: | ---: | ---: | ---: |\n",
    );
    let mut totals = [0; 5];
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        // The seeded fixture holds the random cases of this type, in order.
        let seeded_path = root
            .join("tests/fixtures/svg-seeded")
            .join(path.file_name().unwrap());
        let seeded = std::fs::read_to_string(&seeded_path).unwrap_or_default();
        let mut seeded_statuses = seeded
            .lines()
            .skip(1)
            .step_by(2)
            .map(|data| data.rsplit('\t').next().unwrap());
        // cases, identical, identical with the seed, gaps, random
        let mut counts = [0; 5];
        for data in text.lines().skip(1).step_by(2) {
            counts[0] += 1;
            match data.rsplit('\t').next().unwrap() {
                "ok" => counts[1] += 1,
                "gap" => counts[3] += 1,
                _ => match seeded_statuses.next() {
                    Some("ok") => counts[2] += 1,
                    Some("random") | None => counts[4] += 1,
                    Some(_) => counts[3] += 1,
                },
            }
        }
        assert!(
            seeded_statuses.next().is_none(),
            "{}: more seeded cases than random ones",
            seeded_path.display()
        );
        for (total, count) in totals.iter_mut().zip(counts) {
            *total += count;
        }
        let name = path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .replace('_', " ");
        table.push_str(&format!(
            "| {name} | {} | {} | {} | {} | {} |\n",
            counts[0], counts[1], counts[2], counts[3], counts[4]
        ));
    }
    table.push_str(&format!(
        "| **total** | **{}** | **{}** | **{}** | **{}** | **{}** |\n",
        totals[0], totals[1], totals[2], totals[3], totals[4]
    ));

    let readme_path = root.join("README.md");
    let readme = std::fs::read_to_string(&readme_path).unwrap();
    let (start, end) = ("<!-- conformance:start -->\n", "<!-- conformance:end -->");
    let from = readme.find(start).expect("conformance start marker") + start.len();
    let to = readme.find(end).expect("conformance end marker");
    if std::env::var_os("OXMAID_SVG_RESTATUS").is_some() {
        std::fs::write(
            &readme_path,
            format!("{}{table}{}", &readme[..from], &readme[to..]),
        )
        .unwrap();
    } else {
        assert_eq!(
            readme[from..to],
            table,
            "the README conformance table is stale: run with OXMAID_SVG_RESTATUS=1"
        );
    }
}
