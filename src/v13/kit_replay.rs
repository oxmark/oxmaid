//! The replay harness of the shared kit's tests: JSON-lines fixtures recorded from Mermaid
//! 13.0.0 by `tools/conformance/v13/kit/record.mjs`, in `tests/fixtures/v13kit/<name>.jsonl`,
//! and more of them in the folder `V13_KIT_EXTRA` names (`<name>*.jsonl`).

use crate::elk::json::Json;

/// A number, with `record.mjs`'s spellings of the values JSON cannot hold.
pub(crate) fn num(j: &Json) -> Option<f64> {
    match j {
        Json::Num(n) => Some(*n),
        Json::Str(s) => match s.as_str() {
            "NaN" => Some(f64::NAN),
            "Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            "-0" => Some(-0.0),
            _ => None,
        },
        _ => None,
    }
}

/// The same JavaScript number: equal bits, or both NaN.
pub(crate) fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

/// The same numbers.
pub(crate) fn nums(got: &[f64], want: &[Json]) -> bool {
    got.len() == want.len()
        && got
            .iter()
            .zip(want)
            .all(|(g, w)| num(w).is_some_and(|w| same(*g, w)))
}

/// Calls `f` with each line's number and parsed JSON.
pub(crate) fn each_line(text: &str, mut f: impl FnMut(usize, &Json)) {
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match Json::parse(line) {
            Ok(j) => f(i + 1, &j),
            Err(e) => panic!("line {}: {e}", i + 1),
        }
    }
}

/// Replays the fixture `name` and the extra ones, failing with the first mismatches.
pub(crate) fn run(name: &str, replay: impl Fn(&str, &str) -> (usize, Vec<String>)) {
    let mut files = vec![std::path::PathBuf::from(format!(
        "{}/tests/fixtures/v13kit/{name}.jsonl",
        env!("CARGO_MANIFEST_DIR")
    ))];
    if let Ok(dir) = std::env::var("V13_KIT_EXTRA") {
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut extra: Vec<_> = rd
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(name) && n.ends_with(".jsonl"))
                })
                .collect();
            extra.sort();
            files.extend(extra);
        }
    }
    let mut total = 0;
    let mut bad = Vec::new();
    for file in &files {
        let text =
            std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let shown = file.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        let (n, b) = replay(&text, shown);
        total += n;
        bad.extend(b);
    }
    assert!(total > 0, "no {name} cases");
    if !bad.is_empty() {
        let shown: Vec<_> = bad.iter().take(8).cloned().collect();
        panic!(
            "{} of {total} {name} checks differ:\n{}",
            bad.len(),
            shown.join("\n")
        );
    }
    eprintln!("{name}: {total} cases match");
}
