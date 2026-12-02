//! Step oracle tests: each layered processor against ELK Java.
//!
//! The oracle lives in `tools/elk-oracle` (see its README). It writes, per
//! case, `in.json` (the ELK input), `out.json` (ELK's result) and per layered
//! run `rK/steps.json` plus `rK/sNNN.json`, the full LGraph state before step
//! NNN (and after the last step).
//!
//! `ELK_STEPS=<dir with case directories> cargo test --lib elk::layered::tests -- --nocapture`
//! runs every step; `ELK_PROC=BKNodePlacer,LongEdgeSplitter` keeps only those
//! processors, `ELK_CASE=c12` only one case, `ELK_TOL=1e-9` sets the number
//! tolerance (default 0) and `ELK_SHOW=5` the number of diff lines shown per
//! failing step.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use super::graph::GraphId;
use super::processors::Processor;
use super::state::{diff, dump, load, ElkIds};
use crate::elk::json::Json;

/// Property ids the comparison skips: Java-only objects.
const IGNORED: &[&str] = &[
    "org.eclipse.elk.resolvedAlgorithm",
    "processors",
    "spacings",
];

fn read_json(p: &Path) -> Json {
    let s = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Json::parse(&s).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn env_list(name: &str) -> Option<Vec<String>> {
    std::env::var(name)
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| s.split(',').map(str::to_string).collect())
}

/// One step's result.
#[derive(Default)]
struct Tally {
    pass: usize,
    fail: usize,
    panic: usize,
    first_failures: Vec<String>,
}

fn case_dirs(root: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.join("in.json").exists())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Loading a state and dumping it again gives the same state.
#[test]
fn states_round_trip() {
    let Ok(root) = std::env::var("ELK_STEPS") else {
        return;
    };
    let mut checked = 0;
    let limit: usize = std::env::var("ELK_ROUNDTRIP")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    for case in case_dirs(Path::new(&root)).into_iter().take(limit) {
        let elk = ElkIds::from_json(&read_json(&case.join("in.json")));
        for run in std::fs::read_dir(&case)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
        {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&run)
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('s') && n != "steps.json")
                })
                .collect();
            files.sort();
            for f in files {
                let state = read_json(&f);
                let (arena, cx) =
                    load(&state, &elk).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
                let _ = &cx;
                let ignore: HashSet<String> = IGNORED.iter().map(|s| s.to_string()).collect();
                let d = diff(&state, &dump(&arena, GraphId(0), &elk), &ignore, 0.0);
                assert!(d.is_empty(), "{}: {}", f.display(), d.join("\n"));
                checked += 1;
            }
        }
    }
    eprintln!("round-tripped {checked} states");
}

/// The name of the greedy switch `LayerSweepCrossingMinimizer` of step `k`,
/// from the root graph's greedy switch type.
fn greedy_switch_name(run: &Path, k: usize) -> String {
    let state = read_json(&run.join(format!("s{k:03}.json")));
    let ty = state
        .get("graphs")
        .and_then(|g| g.get("g0"))
        .and_then(|g| g.get("props"))
        .and_then(|p| p.get("org.eclipse.elk.layered.crossingMinimization.greedySwitch.type"))
        .and_then(Json::as_str)
        .unwrap_or("TWO_SIDED");
    format!("LayerSweepCrossingMinimizer({ty}_GREEDY_SWITCH)")
}

/// Every processor step against the oracle.
#[test]
fn processor_steps() {
    let Ok(root) = std::env::var("ELK_STEPS") else {
        return;
    };
    let procs = env_list("ELK_PROC");
    let cases = env_list("ELK_CASE");
    let tol: f64 = std::env::var("ELK_TOL")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let show: usize = std::env::var("ELK_SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);
    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    std::panic::set_hook(Box::new(|_| {}));
    for case in case_dirs(Path::new(&root)) {
        let name = case.file_name().unwrap().to_string_lossy().to_string();
        if cases.as_ref().is_some_and(|c| !c.contains(&name)) {
            continue;
        }
        let elk = ElkIds::from_json(&read_json(&case.join("in.json")));
        let mut runs: Vec<PathBuf> = std::fs::read_dir(&case)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        runs.sort();
        for run in runs {
            let steps = read_json(&run.join("steps.json"));
            let all_steps = steps.as_arr();
            // The last state is dumped after ELK recombines the components, so
            // the last step has no faithful "after" state: skip it.
            let n_steps = all_steps.len().saturating_sub(1);
            let mut crossmin_seen = 0;
            for step in &all_steps[..n_steps] {
                let k = step.get("step").and_then(Json::as_f64).unwrap() as usize;
                let mut pname = step.get("proc").and_then(Json::as_str).unwrap().to_string();
                if pname == "LayerSweepCrossingMinimizer" {
                    // Older dumps name the greedy switch run (the second
                    // LayerSweepCrossingMinimizer of a run) like the first.
                    crossmin_seen += 1;
                    if crossmin_seen == 2 {
                        pname = greedy_switch_name(&run, k);
                    }
                }
                let base = pname.split('(').next().unwrap().to_string();
                if procs
                    .as_ref()
                    .is_some_and(|p| !p.contains(&base) && !p.contains(&pname))
                {
                    continue;
                }
                let tally = tallies.entry(pname.clone()).or_default();
                let Some(proc) = Processor::from_name(&pname) else {
                    tally.panic += 1;
                    continue;
                };
                let graph = step.get("graph").and_then(Json::as_str).unwrap();
                let g = GraphId(graph[1..].parse().unwrap());
                let before = read_json(&run.join(format!("s{k:03}.json")));
                let after = read_json(&run.join(format!("s{:03}.json", k + 1)));
                let where_ = format!(
                    "{}/{} step {k} {pname} on {graph}",
                    name,
                    run.file_name().unwrap().to_string_lossy()
                );
                let (mut arena, cx) = match load(&before, &elk) {
                    Ok(x) => x,
                    Err(e) => {
                        tally.panic += 1;
                        if tally.first_failures.len() < 3 {
                            tally.first_failures.push(format!("{where_}: load: {e}"));
                        }
                        continue;
                    }
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    proc.run(&mut arena, g);
                    arena
                }));
                match result {
                    Err(e) => {
                        tally.panic += 1;
                        let msg = e
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_default();
                        if tally.first_failures.len() < 3 {
                            tally.first_failures.push(format!("{where_}: panic: {msg}"));
                        }
                    }
                    Ok(arena) => {
                        // Undeclared properties are carried through as JSON and compared too.
                        let _ = &cx;
                        let ignore: HashSet<String> =
                            IGNORED.iter().map(|s| s.to_string()).collect();
                        let actual = dump(&arena, GraphId(0), &elk);
                        let d = diff(&after, &actual, &ignore, tol);
                        if d.is_empty() {
                            tally.pass += 1;
                        } else {
                            tally.fail += 1;
                            if tally.first_failures.len() < 3 {
                                let lines: Vec<String> = d.iter().take(show).cloned().collect();
                                tally.first_failures.push(format!(
                                    "{where_}: {} differences\n    {}",
                                    d.len(),
                                    lines.join("\n    ")
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    eprintln!(
        "{:<40} {:>6} {:>6} {:>6}",
        "processor", "pass", "fail", "panic"
    );
    for (p, t) in &tallies {
        eprintln!("{:<40} {:>6} {:>6} {:>6}", p, t.pass, t.fail, t.panic);
    }
    for (p, t) in &tallies {
        for f in &t.first_failures {
            eprintln!("--- {p}: {f}");
        }
    }
    if std::env::var("ELK_STRICT").is_ok() {
        assert!(
            tallies.values().all(|t| t.fail == 0 && t.panic == 0),
            "some steps differ"
        );
    }
}
