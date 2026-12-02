//! Oracle tests of the import, configuration, driver and export of a layout
//! (`ElkGraphImporter`, `GraphConfigurator`, `ElkLayered`,
//! `ComponentsProcessor`, `ElkGraphLayoutTransferrer`,
//! `RecursiveGraphLayoutEngine`).
//!
//! `ELK_STEPS=/home/user/elk-steps cargo test --lib elk::layered::driver_tests -- --nocapture`
//!
//! - `driver_replay` lays out every case with the engine, but replaces the
//!   processors by the oracle: each layered run is imported (and, for a flat
//!   run, configured and split) by Rust and compared with the run's `s000`;
//!   the processor sequence is compared with `steps.json`; then the run's
//!   final oracle state is loaded, recombined and transferred back into the
//!   ElkGraph, which is compared with `out.json` and `elkjs.json` at the end.
//! - `driver_end_to_end` lays out every case with the Rust processors and
//!   compares with `elkjs.json`. It reports and never fails.
//!
//! `ELK_CASE=a,b` filters cases, `ELK_SHOW=n` sets the number of diff lines
//! shown per failure.

use std::collections::{BTreeMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use super::elk_layered::{hierarchical_schedule, resize_graph};
use super::graph::{Arena, GraphId};
use super::graph_configurator::{prepare_graph_for_layout, LayoutProcessor};
use super::options::HierarchyHandling;
use super::processors::Processor;
use super::props::*;
use super::recursive_graph_layout_engine::{layout, layout_with};
use super::state::{diff, dump, load, ElkIds};
use super::transform::elk_graph_layout_transferrer::apply_layout_replayed;
use super::transform::elk_graph_transformer::import_graph;
use crate::elk::graph::ElkGraph;
use crate::elk::graph_json;
use crate::elk::json::Json;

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

fn show() -> usize {
    std::env::var("ELK_SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5)
}

fn ignored(extra: &[&str]) -> HashSet<String> {
    IGNORED
        .iter()
        .chain(extra.iter())
        .map(|s| s.to_string())
        .collect()
}

fn cases() -> Vec<PathBuf> {
    let Ok(root) = std::env::var("ELK_STEPS") else {
        return Vec::new();
    };
    let filter = env_list("ELK_CASE");
    let mut v: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.join("in.json").exists())
                .filter(|p| {
                    filter.as_ref().is_none_or(|f| {
                        f.contains(&p.file_name().unwrap().to_string_lossy().to_string())
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The run directories `r0`, `r1`, ... of a case in numeric order.
fn run_dirs(case: &Path) -> Vec<PathBuf> {
    let mut runs: Vec<(usize, PathBuf)> = std::fs::read_dir(case)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .filter_map(|p| {
            let n = p
                .file_name()?
                .to_string_lossy()
                .strip_prefix('r')?
                .parse()
                .ok()?;
            Some((n, p))
        })
        .collect();
    runs.sort();
    runs.into_iter().map(|(_, p)| p).collect()
}

/// The state files `sNNN.json` of a run, in order.
fn state_count(run: &Path) -> usize {
    (0..)
        .take_while(|k| run.join(format!("s{k:03}.json")).exists())
        .count()
}

fn panic_message(e: &(dyn std::any::Any + Send)) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// Pass, fail and panic counts of one check, with the first failures.
#[derive(Default)]
struct Tally {
    pass: usize,
    fail: usize,
    panic: usize,
    first: Vec<String>,
}

impl Tally {
    fn record(&mut self, what: &str, result: Result<Vec<String>, String>) {
        match result {
            Ok(d) if d.is_empty() => self.pass += 1,
            Ok(d) => {
                self.fail += 1;
                if self.first.len() < 3 {
                    let lines: Vec<String> = d.iter().take(show()).cloned().collect();
                    self.first.push(format!(
                        "{what}: {} differences\n    {}",
                        d.len(),
                        lines.join("\n    ")
                    ));
                }
            }
            Err(e) => {
                self.panic += 1;
                if self.first.len() < 3 {
                    self.first.push(format!("{what}: {e}"));
                }
            }
        }
    }
}

fn print_tallies(tallies: &BTreeMap<String, Tally>) {
    eprintln!("{:<44} {:>6} {:>6} {:>6}", "check", "pass", "fail", "panic");
    for (k, t) in tallies {
        eprintln!("{:<44} {:>6} {:>6} {:>6}", k, t.pass, t.fail, t.panic);
    }
    for (k, t) in tallies {
        for f in &t.first {
            eprintln!("--- {k}: {f}");
        }
    }
}

// ----- the ElkGraph against the ELK JSON output ---------------------------

/// The node, port, edge and label objects of an ELK JSON graph in the index
/// order of [`ElkIds`].
struct JsonElems<'a> {
    nodes: Vec<&'a Json>,
    ports: Vec<&'a Json>,
    edges: Vec<&'a Json>,
    labels: Vec<&'a Json>,
}

fn json_elems(root: &Json) -> JsonElems<'_> {
    fn node<'a>(j: &'a Json, out: &mut JsonElems<'a>, edges: &mut Vec<&'a Json>) {
        out.nodes.push(j);
        for l in j.get("labels").map(Json::as_arr).unwrap_or(&[]) {
            out.labels.push(l);
        }
        for p in j.get("ports").map(Json::as_arr).unwrap_or(&[]) {
            out.ports.push(p);
            for l in p.get("labels").map(Json::as_arr).unwrap_or(&[]) {
                out.labels.push(l);
            }
        }
        for e in j.get("edges").map(Json::as_arr).unwrap_or(&[]) {
            edges.push(e);
        }
        for c in j.get("children").map(Json::as_arr).unwrap_or(&[]) {
            node(c, out, edges);
        }
    }
    let mut out = JsonElems {
        nodes: Vec::new(),
        ports: Vec::new(),
        edges: Vec::new(),
        labels: Vec::new(),
    };
    let mut edges = Vec::new();
    node(root, &mut out, &mut edges);
    for e in edges {
        out.edges.push(e);
        for l in e.get("labels").map(Json::as_arr).unwrap_or(&[]) {
            out.labels.push(l);
        }
    }
    out
}

/// Differences between the geometry of `g` and the ELK JSON `expected`.
fn compare_geometry(g: &ElkGraph, expected: &Json, tol: f64) -> Vec<String> {
    let out = std::cell::RefCell::new(Vec::new());
    let e = json_elems(expected);
    let num = |what: String, j: &Json, key: &str, actual: f64| {
        if let Some(x) = j.get(key).and_then(Json::as_f64) {
            if !(x == actual || (x - actual).abs() <= tol) {
                out.borrow_mut()
                    .push(format!("{what}.{key}: {x:?} != {actual:?}"));
            }
        }
    };
    for (i, j) in e.nodes.iter().enumerate() {
        let n = &g.nodes[i];
        let w = format!("node {}", n.id);
        num(w.clone(), j, "x", n.x);
        num(w.clone(), j, "y", n.y);
        num(w.clone(), j, "width", n.width);
        num(w, j, "height", n.height);
    }
    for (i, j) in e.ports.iter().enumerate() {
        let p = &g.ports[i];
        let w = format!("port {}", p.id);
        num(w.clone(), j, "x", p.x);
        num(w.clone(), j, "y", p.y);
        num(w.clone(), j, "width", p.width);
        num(w, j, "height", p.height);
    }
    for (i, j) in e.labels.iter().enumerate() {
        let l = &g.labels[i];
        let w = format!("label {i} '{}'", l.text);
        num(w.clone(), j, "x", l.x);
        num(w.clone(), j, "y", l.y);
        num(w.clone(), j, "width", l.width);
        num(w, j, "height", l.height);
    }
    for (i, j) in e.edges.iter().enumerate() {
        let edge = &g.edges[i];
        let sections = j.get("sections").map(Json::as_arr).unwrap_or(&[]);
        if sections.len() != edge.sections.len() {
            out.borrow_mut().push(format!(
                "edge {}: {} sections != {}",
                edge.id,
                sections.len(),
                edge.sections.len()
            ));
            continue;
        }
        for (s, a) in sections.iter().zip(&edge.sections) {
            let w = format!("edge {}", edge.id);
            if let Some(p) = s.get("startPoint") {
                num(format!("{w}.start"), p, "x", a.start.x);
                num(format!("{w}.start"), p, "y", a.start.y);
            }
            if let Some(p) = s.get("endPoint") {
                num(format!("{w}.end"), p, "x", a.end.x);
                num(format!("{w}.end"), p, "y", a.end.y);
            }
            let bends = s.get("bendPoints").map(Json::as_arr).unwrap_or(&[]);
            if bends.len() != a.bends.len() {
                out.borrow_mut()
                    .push(format!("{w}: {} bends != {}", bends.len(), a.bends.len()));
            } else {
                for (k, (b, ab)) in bends.iter().zip(&a.bends).enumerate() {
                    num(format!("{w}.bend{k}"), b, "x", ab.x);
                    num(format!("{w}.bend{k}"), b, "y", ab.y);
                }
            }
        }
    }
    out.into_inner()
}

// ----- oracle replay ------------------------------------------------------

/// Renames the elements of a state: `n3` becomes `n{3 + off.n}`, and so on,
/// so that several states can be loaded into one arena.
fn shift_state(j: &Json, off: &[u32; 6], key: Option<&str>) -> Json {
    const KINDS: &[u8; 6] = b"gynpel";
    let shift = |s: &str| -> Option<String> {
        let b = s.as_bytes();
        let first = *b.first()?;
        let k = KINDS.iter().position(|&c| c == first)?;
        let n: u32 = s[1..].parse().ok()?;
        if s[1..].starts_with('+') || (s.len() > 2 && s[1..].starts_with('0')) {
            return None;
        }
        Some(format!("{}{}", b[0] as char, n + off[k]))
    };
    let protected = matches!(
        key,
        Some("text" | "elkNode" | "elkPort" | "elkEdge" | "elkLabel" | "str")
    );
    match j {
        Json::Str(s) if !protected => Json::Str(shift(s).unwrap_or_else(|| s.clone())),
        Json::Arr(v) => Json::Arr(v.iter().map(|x| shift_state(x, off, None)).collect()),
        Json::Obj(v) => Json::Obj(
            v.iter()
                .map(|(k, x)| {
                    let name = if key.is_some_and(|p| {
                        matches!(
                            p,
                            "graphs" | "layers" | "nodes" | "ports" | "edges" | "labels"
                        )
                    }) {
                        shift(k).unwrap_or_else(|| k.clone())
                    } else {
                        k.clone()
                    };
                    (name, shift_state(x, off, Some(k)))
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The number of elements of each kind of a state (`g y n p e l`).
fn state_sizes(j: &Json) -> [u32; 6] {
    let mut out = [0u32; 6];
    for (i, sec) in ["graphs", "layers", "nodes", "ports", "edges", "labels"]
        .iter()
        .enumerate()
    {
        out[i] = j.get(sec).map_or(0, |s| {
            s.as_obj()
                .iter()
                .map(|(k, _)| k[1..].parse::<u32>().unwrap_or(0) + 1)
                .max()
                .unwrap_or(0)
        });
    }
    out
}

/// Merges states into one (each shifted after the previous ones); returns
/// the merged state and the root graph of each.
fn merge_states(states: &[Json]) -> (Json, Vec<GraphId>) {
    let mut off = [0u32; 6];
    let mut roots = Vec::new();
    let mut sections: Vec<(String, Vec<(String, Json)>)> =
        ["graphs", "layers", "nodes", "ports", "edges", "labels"]
            .iter()
            .map(|s| (s.to_string(), Vec::new()))
            .collect();
    for s in states {
        let shifted = shift_state(s, &off, None);
        for (name, entries) in sections.iter_mut() {
            if let Some(sec) = shifted.get(name) {
                entries.extend(sec.as_obj().iter().cloned());
            }
        }
        roots.push(GraphId(off[0]));
        let sizes = state_sizes(s);
        for k in 0..6 {
            off[k] += sizes[k];
        }
    }
    let merged = Json::Obj(
        sections
            .into_iter()
            .map(|(k, v)| (k, Json::Obj(v)))
            .collect(),
    );
    (merged, roots)
}

/// What one layered run does and what the oracle did.
struct Replay<'a> {
    case: String,
    ids: &'a ElkIds,
    runs: Vec<PathBuf>,
    next_run: usize,
    tallies: &'a mut BTreeMap<String, Tally>,
}

impl Replay<'_> {
    fn take_run(&mut self) -> Result<PathBuf, String> {
        let r = self
            .runs
            .get(self.next_run)
            .cloned()
            .ok_or_else(|| format!("no oracle run r{}", self.next_run))?;
        self.next_run += 1;
        Ok(r)
    }

    fn tally(&mut self, check: &str, what: &str, result: Result<Vec<String>, String>) {
        self.tallies
            .entry(check.to_string())
            .or_default()
            .record(what, result);
    }

    /// The oracle replacement of `LayeredLayoutProvider.layout`.
    fn layered_run(&mut self, elk: &mut ElkGraph, node: u32) -> Result<(), String> {
        let mut a = Arena::default();
        let lg = import_graph(elk, &mut a, node);
        if elk.nodes[node as usize]
            .props
            .get::<HierarchyHandlingProp>()
            == HierarchyHandling::IncludeChildren
        {
            self.hierarchical_run(elk, a, lg)
        } else {
            self.flat_run(elk, a, lg)
        }
    }

    fn hierarchical_run(
        &mut self,
        elk: &mut ElkGraph,
        a: Arena,
        lg: GraphId,
    ) -> Result<(), String> {
        let run = self.take_run()?;
        let where_ = format!(
            "{}/{}",
            self.case,
            run.file_name().unwrap().to_string_lossy()
        );
        // (a) The imported graph is the state before CompoundGraphPreprocessor.
        let s000 = read_json(&run.join("s000.json"));
        let d = diff(&s000, &dump(&a, lg, self.ids), &ignored(&[]), 0.0);
        self.tally("a: import (hierarchical)", &where_, Ok(d));
        // (b) Configuration and processor sequence, from the oracle's s000
        // through the Rust CompoundGraphPreprocessor if it runs, else from
        // the oracle's s001 (configured again).
        let steps = read_json(&run.join("steps.json"));
        let steps = steps.as_arr();
        let s001 = read_json(&run.join("s001.json"));
        let (mut b, _) = load(&s000, self.ids)?;
        let pre = catch_unwind(AssertUnwindSafe(|| {
            Processor::CompoundGraphPreprocessor.run(&mut b, GraphId(0));
            b
        }));
        let (mut b, from_s001) = match pre {
            Ok(b) => (b, false),
            Err(_) => (load(&s001, self.ids)?.0, true),
        };
        let schedule = catch_unwind(AssertUnwindSafe(|| {
            let s = hierarchical_schedule(&mut b, GraphId(0));
            (s, b)
        }))
        .map_err(|e| format!("panic: {}", panic_message(e.as_ref())))?;
        let (schedule, b) = schedule;
        let d = diff(&s001, &dump(&b, GraphId(0), self.ids), &ignored(&[]), 0.0);
        self.tally(
            if from_s001 {
                "b: configuration (hierarchical, s001 again)"
            } else {
                "b: configuration (hierarchical)"
            },
            &where_,
            Ok(d),
        );
        let mut seq = Vec::new();
        let mut expected = Vec::new();
        for st in steps {
            let p = st.get("proc").and_then(Json::as_str).unwrap_or("");
            let g = st.get("graph").and_then(Json::as_str).unwrap_or("");
            expected.push((p.to_string(), g.to_string()));
        }
        seq.push(("CompoundGraphPreprocessor".to_string(), "g0".to_string()));
        for (k, (g, p)) in schedule.iter().enumerate() {
            let mut name = format!("g{}", g.0);
            // Graph names follow the dump order, which changes as nodes move
            // into layers: compare origins when the names differ.
            if let Some((_, eg)) = expected.get(k + 1) {
                if *eg != name {
                    let state = read_json(&run.join(format!("s{:03}.json", k + 1)));
                    let eo = state
                        .get("graphs")
                        .and_then(|gs| gs.get(eg))
                        .and_then(|x| x.get("props"))
                        .and_then(|x| x.get("origin"));
                    let mine = s001
                        .get("graphs")
                        .and_then(|gs| gs.get(&name))
                        .and_then(|x| x.get("props"))
                        .and_then(|x| x.get("origin"));
                    if eo.is_some() && eo.map(|x| x.to_string()) == mine.map(|x| x.to_string()) {
                        name = eg.clone();
                    }
                }
            }
            seq.push((p.java_name(), name));
        }
        seq.push(("CompoundGraphPostprocessor".to_string(), "g0".to_string()));
        let d: Vec<String> = sequence_diff(&expected, &seq);
        self.tally(
            if from_s001 {
                "b: sequence (hierarchical, from s001)"
            } else {
                "b: sequence (hierarchical)"
            },
            &where_,
            Ok(d),
        );
        // (c) Transfer the final state.
        let last = read_json(&run.join(format!("s{:03}.json", state_count(&run) - 1)));
        let (mut f, _) = load(&last, self.ids)?;
        // The oracle dumps the final state after the transfer.
        apply_layout_replayed(elk, &mut f, GraphId(0), &|_| true);
        Ok(())
    }

    fn flat_run(&mut self, elk: &mut ElkGraph, mut a: Arena, lg: GraphId) -> Result<(), String> {
        let algorithm = prepare_graph_for_layout(&mut a, lg);
        let mut cp = super::components::components_processor::ComponentsProcessor::default();
        let comps = cp.split(&mut a, lg);
        let mut finals = Vec::new();
        let names: Vec<(String, String)> = algorithm
            .iter()
            .map(|p| (p.java_name(), "g0".to_string()))
            .collect();
        for (j, &c) in comps.iter().enumerate() {
            let run = self.take_run()?;
            let where_ = format!(
                "{}/{}",
                self.case,
                run.file_name().unwrap().to_string_lossy()
            );
            let s000 = read_json(&run.join("s000.json"));
            // Later components start with the Random of the earlier ones.
            let extra: &[&str] = if j > 0 { &["random"] } else { &[] };
            let d = diff(&s000, &dump(&a, c, self.ids), &ignored(extra), 0.0);
            self.tally("a: import+configure+split (flat)", &where_, Ok(d));
            let steps = read_json(&run.join("steps.json"));
            let expected: Vec<(String, String)> = steps
                .as_arr()
                .iter()
                .map(|st| {
                    (
                        st.get("proc")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_string(),
                        st.get("graph")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_string(),
                    )
                })
                .collect();
            self.tally(
                "b: sequence (flat)",
                &where_,
                Ok(sequence_diff(&expected, &names)),
            );
            finals.push(read_json(
                &run.join(format!("s{:03}.json", state_count(&run) - 1)),
            ));
        }
        // (c) Recombine the final states (the last one was dumped after the
        // recombination) and transfer.
        let (merged, roots) = merge_states(&finals);
        let (mut b, _) = load(&merged, self.ids)?;
        let target = b.new_graph();
        b[target].props = a[lg].props.clone();
        b[target].padding = a[lg].padding;
        b[target].size = a[lg].size;
        b[target].offset = a[lg].offset;
        let mut comps_b = roots.clone();
        cp.already_placed = roots.last().copied();
        cp.combine(&mut b, &mut comps_b, target);
        resize_graph(&mut b, target);
        // The last component's final state was dumped after the transfer.
        let first_edge = {
            let sizes = state_sizes(finals.last().unwrap());
            b.edges.len() as u32 - sizes[4]
        };
        apply_layout_replayed(elk, &mut b, target, &|e| e.0 >= first_edge);
        Ok(())
    }
}

fn sequence_diff(expected: &[(String, String)], actual: &[(String, String)]) -> Vec<String> {
    let mut d = Vec::new();
    for k in 0..expected.len().max(actual.len()) {
        let e = expected.get(k);
        let a = actual.get(k);
        if e != a {
            d.push(format!("step {k}: {e:?} != {a:?}"));
        }
    }
    d
}

/// Every case with the oracle in place of the processors.
#[test]
fn driver_replay() {
    let cases = cases();
    if cases.is_empty() {
        return;
    }
    let mut tallies: BTreeMap<String, Tally> = BTreeMap::new();
    std::panic::set_hook(Box::new(|_| {}));
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy().to_string();
        let input = read_json(&case.join("in.json"));
        let ids = ElkIds::from_json(&input);
        let mut elk = match graph_json::import(&input) {
            Ok(g) => g,
            Err(e) => {
                tallies
                    .entry("json import".into())
                    .or_default()
                    .record(&name, Err(e));
                continue;
            }
        };
        let runs = run_dirs(&case);
        let mut replay = Replay {
            case: name.clone(),
            ids: &ids,
            runs,
            next_run: 0,
            tallies: &mut tallies,
        };
        let mut errors = Vec::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            layout_with(&mut elk, &mut |g, n| {
                if let Err(e) = replay.layered_run(g, n) {
                    errors.push(e);
                }
            });
        }));
        let used = replay.next_run;
        let total = replay.runs.len();
        let outcome = match result {
            Err(e) => Err(format!("panic: {}", panic_message(e.as_ref()))),
            Ok(()) if !errors.is_empty() => Err(errors.join("; ")),
            Ok(()) if used != total => Err(format!("used {used} of {total} oracle runs")),
            Ok(()) => Ok(()),
        };
        match outcome {
            Err(e) => {
                for check in ["c: transfer vs out.json", "c: transfer vs elkjs.json"] {
                    tallies
                        .entry(check.into())
                        .or_default()
                        .record(&name, Err(e.clone()));
                }
            }
            Ok(()) => {
                let out = read_json(&case.join("out.json"));
                tallies
                    .entry("c: transfer vs out.json".into())
                    .or_default()
                    .record(&name, Ok(compare_geometry(&elk, &out, 0.0)));
                let elkjs = read_json(&case.join("elkjs.json"));
                tallies
                    .entry("c: transfer vs elkjs.json".into())
                    .or_default()
                    .record(&name, Ok(compare_geometry(&elk, &elkjs, 0.0)));
                tallies
                    .entry("c: transfer vs elkjs.json (tol 1e-3)".into())
                    .or_default()
                    .record(&name, Ok(compare_geometry(&elk, &elkjs, 1e-3)));
            }
        }
    }
    let _ = std::panic::take_hook();
    print_tallies(&tallies);
    if std::env::var("ELK_STRICT").is_ok() {
        assert!(
            tallies.values().all(|t| t.fail == 0 && t.panic == 0),
            "some checks differ"
        );
    }
}

/// Every case with the Rust processors, against `elkjs.json`. Reports only.
#[test]
fn driver_end_to_end() {
    let cases = cases();
    if cases.is_empty() {
        return;
    }
    let mut tally = Tally::default();
    let mut panics: BTreeMap<String, usize> = BTreeMap::new();
    std::panic::set_hook(Box::new(|_| {}));
    for case in cases {
        let name = case.file_name().unwrap().to_string_lossy().to_string();
        let input = read_json(&case.join("in.json"));
        let Ok(mut elk) = graph_json::import(&input) else {
            tally.record(&name, Err("json import".into()));
            continue;
        };
        match catch_unwind(AssertUnwindSafe(|| layout(&mut elk))) {
            Err(e) => {
                let msg = panic_message(e.as_ref());
                *panics.entry(msg.clone()).or_default() += 1;
                tally.panic += 1;
            }
            Ok(()) => {
                let elkjs = read_json(&case.join("elkjs.json"));
                tally.record(&name, Ok(compare_geometry(&elk, &elkjs, 1e-3)));
            }
        }
    }
    let _ = std::panic::take_hook();
    let mut tallies = BTreeMap::new();
    tallies.insert("end to end vs elkjs.json (tol 1e-3)".to_string(), tally);
    print_tallies(&tallies);
    let mut by_count: Vec<(String, usize)> = panics.into_iter().collect();
    by_count.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (msg, n) in by_count.iter().take(10) {
        eprintln!("panic x{n}: {msg}");
    }
}

/// The configurator's processor names are the ones the oracle and
/// [`Processor::from_name`] use.
#[test]
fn processor_names_round_trip() {
    use super::graph_configurator::IntermediateProcessorStrategy as S;
    for s in [
        S::DirectionPreprocessor,
        S::DirectionPostprocessor,
        S::EdgeAndLayerConstraintEdgeReverser,
        S::LabelDummyInserter,
        S::SelfLoopPreprocessor,
        S::LayerConstraintPreprocessor,
        S::LayerConstraintPostprocessor,
        S::HierarchicalPortConstraintProcessor,
        S::LongEdgeSplitter,
        S::PortSideProcessor,
        S::InvertedPortProcessor,
        S::PortListSorter,
        S::SortByInputOrderOfModel,
        S::SelfLoopPortRestorer,
        S::InLayerConstraintProcessor,
        S::LabelAndNodeSizeProcessor,
        S::InnermostNodeMarginCalculator,
        S::SelfLoopRouter,
        S::EndLabelPreprocessor,
        S::LabelDummySwitcher,
        S::LabelSideSelector,
        S::HierarchicalPortDummySizeProcessor,
        S::LayerSizeAndGraphHeightCalculator,
        S::HierarchicalPortPositionProcessor,
        S::HierarchicalPortOrthogonalEdgeRouter,
        S::LongEdgeJoiner,
        S::SelfLoopPostprocessor,
        S::LabelDummyRemover,
        S::EndLabelSorter,
        S::ReversedEdgeRestorer,
        S::EndLabelPostprocessor,
        S::HierarchicalNodeResizer,
    ] {
        let p = s.create();
        let LayoutProcessor::Run(proc) = p else {
            panic!("{s:?} is not ported");
        };
        assert_eq!(Processor::from_name(&p.java_name()), Some(proc), "{s:?}");
    }
}
