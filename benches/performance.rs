//! Dependency-free wall-clock benchmarks for the public API.
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::{Duration, Instant};

use oxmaid::layout::{layout, LayoutConfig, LayoutEdge, LayoutNode};
use oxmaid::{detect, parse_with, render, RenderOptions};

fn layered_edges(width: usize) -> impl Iterator<Item = (usize, usize, usize)> {
    (0..5).flat_map(move |rank| {
        (0..width)
            .flat_map(move |node| [node, (node * 7 + 3) % width].map(|target| (rank, node, target)))
    })
}

fn flow_layers(width: usize) -> String {
    let mut source = String::from("flowchart TB\n");
    for (rank, node, target) in layered_edges(width) {
        writeln!(source, "n{rank}_{node} --> n{}_{target}", rank + 1).unwrap();
    }
    source
}

fn sequence(participants: usize, messages: usize) -> String {
    let mut source = String::from("sequenceDiagram\nautonumber\n");
    for actor in 0..participants {
        writeln!(source, "participant P{actor} as Service {actor}").unwrap();
    }
    for i in 0..messages {
        let from = i % participants;
        let to = (i * 7 + 1) % participants;
        writeln!(source, "P{from}->>P{to}: Request {i} & response").unwrap();
        if i % 16 == 0 {
            writeln!(source, "Note over P{from},P{to}: Sérvice ready<br/>続行").unwrap();
        }
    }
    source
}

fn batch(f: &mut impl FnMut(), iterations: u64) -> Duration {
    let start = Instant::now();
    for _ in 0..iterations {
        f();
    }
    start.elapsed()
}

fn measure(
    name: &str,
    bytes: Option<usize>,
    target: Duration,
    samples: usize,
    mut f: impl FnMut(),
) {
    let mut iterations = 1;
    // The calibration batches double as warmup and amortize timer overhead.
    while batch(&mut f, iterations) < target {
        iterations *= 2;
    }
    let mut times: Vec<_> = (0..samples)
        .map(|_| batch(&mut f, iterations).as_secs_f64() * 1e9 / iterations as f64)
        .collect();
    times.sort_unstable_by(f64::total_cmp);
    let bytes = bytes.map_or_else(String::new, |n| n.to_string());
    println!(
        "{name},{bytes},{iterations},{:.2},{:.2},{:.2}",
        times[samples / 2],
        times[0],
        times[samples - 1]
    );
}

fn main() {
    let mut quick = cfg!(debug_assertions);
    let mut filter = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--quick" => quick = true,
            "--bench" => {} // Cargo passes this to harness-free benches.
            _ => assert!(filter.replace(arg).is_none(), "expected at most one filter"),
        }
    }
    let (millis, samples) = if quick { (3, 3) } else { (40, 9) };
    let target = Duration::from_millis(millis);
    let mut matched = false;
    let selected = |name: &str| filter.as_ref().is_none_or(|f| name.contains(f));
    println!("workload,input_bytes,iterations,median_ns,min_ns,max_ns");

    let basic = include_str!("../examples/diagrams/basic.mmd");
    let classic = format!("---\nconfig:\n  theme: classic\n---\n{basic}");
    let layered_small = flow_layers(32);
    let layered_large = flow_layers(128);
    let sequence_many = sequence(12, 256);
    let sequence_wide = sequence(128, 512);
    let activations = format!(
        "sequenceDiagram\n{}",
        "A->>+B: Request\nB-->>-A: Response\n".repeat(1024)
    );
    let workloads = [
        ("flow/basic", basic),
        ("flow/classic", &classic),
        (
            "flow/nested",
            include_str!("../examples/diagrams/nested.mmd"),
        ),
        ("flow/layered-32", &layered_small),
        ("flow/layered-128", &layered_large),
        (
            "sequence/basic",
            include_str!("../examples/diagrams/sequence.mmd"),
        ),
        ("sequence/messages-256", &sequence_many),
        ("sequence/participants-128", &sequence_wide),
        ("sequence/activations-1024", &activations),
    ];
    let options = RenderOptions::default();
    for (workload, source) in workloads {
        let name = format!("detect/{workload}");
        if selected(&name) {
            matched = true;
            measure(&name, Some(source.len()), target, samples, || {
                black_box(detect(black_box(source)).unwrap());
            });
        }
        let name = format!("parse/{workload}");
        if selected(&name) {
            matched = true;
            measure(&name, Some(source.len()), target, samples, || {
                black_box(parse_with(black_box(source), &options).unwrap());
            });
        }
        let name = format!("svg/{workload}");
        if selected(&name) {
            matched = true;
            let diagram = parse_with(source, &options).unwrap();
            measure(&name, Some(source.len()), target, samples, || {
                black_box(black_box(&diagram).to_svg(black_box(&options)));
            });
        }
        let name = format!("render/{workload}");
        if selected(&name) {
            matched = true;
            measure(&name, Some(source.len()), target, samples, || {
                black_box(render(black_box(source)).unwrap());
            });
        }
    }
    for width in [32, 128] {
        let name = format!("layout/layered-{width}");
        if !selected(&name) {
            continue;
        }
        matched = true;
        let nodes = vec![
            LayoutNode {
                width: 150.0,
                height: 50.0,
                cluster: None,
            };
            6 * width
        ];
        let edges: Vec<_> = layered_edges(width)
            .map(|(rank, from, to)| LayoutEdge {
                from: rank * width + from,
                to: (rank + 1) * width + to,
                min_len: 1,
                label: None,
                rank_only: false,
                from_any: Vec::new(),
                to_any: Vec::new(),
            })
            .collect();
        let config = LayoutConfig {
            elk_ranks: true,
            ..LayoutConfig::default()
        };
        measure(&name, None, target, samples, || {
            black_box(layout(
                black_box(&nodes),
                black_box(&edges),
                &[],
                black_box(&config),
            ));
        });
    }
    assert!(matched, "no benchmark matched {filter:?}");
}
