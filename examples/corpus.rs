//! Renders many diagrams for profiling and timing (see docs/performance.md): each argument is
//! a Mermaid file (one diagram) or a fixture file (`tests/fixtures/svg13/<type>.txt`, every
//! `>>> ` source in it), rendered as the conformance tests render them (id `d`, `now` fixed).
//!
//! ```sh
//! cargo run --release --example corpus -- v13 1 tests/fixtures/svg13/*.txt
//! TIME=7 cargo run --release --example corpus -- v13 1 examples/large/*.mmd
//! ```
//!
//! Arguments: `v12` or `v13`, the number of passes, then the files. Environment:
//!
//! - `TIME=n`: after the passes, prints each file's best time over `n` more passes;
//! - `PLAIN=1`: skips the sources that set config (front matter `config:`, `%%{init}`);
//! - `HASH=1`: prints the FNV-1a hash of each file's SVGs, to compare two builds.
//!
//! Each file renders in its own copy of [`passes`], so that callgrind attributes its
//! instructions: with `CARGO_PROFILE_RELEASE_DEBUG=true`, the cost of one pass of file `i` is
//! half the difference of the inclusive cost of `passes::<i>` between `n + 2` passes and `n`.
use std::hint::black_box;
use std::time::Instant;

fn unescape(s: &str) -> String {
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

fn fnv(h: u64, b: &[u8]) -> u64 {
    b.iter().fold(h, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Renders every source: the hash of the SVGs (with `hash`) and their total length.
fn render_all(srcs: &[String], o: &oxmaid::RenderOptions, hash: bool) -> (u64, usize) {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut n = 0;
    for s in srcs {
        match oxmaid::render_with(s, o) {
            Ok(svg) => {
                if hash {
                    h = fnv(h, svg.as_bytes());
                }
                n += svg.len();
            }
            Err(e) => h = fnv(h, e.to_string().as_bytes()),
        }
    }
    (h, n)
}

#[inline(never)]
fn passes<const FILE: usize>(
    srcs: &[String],
    o: &oxmaid::RenderOptions,
    n: usize,
    hash: bool,
) -> (u64, usize) {
    let mut r = (0, 0);
    for _ in 0..n {
        // Keeps the copies apart (identical functions would be merged).
        black_box(FILE);
        r = black_box(render_all(black_box(srcs), o, hash));
    }
    r
}

macro_rules! by_file {
    ($i:expr, $($k:literal)*) => {
        match $i {
            $($k => passes::<$k> as fn(&[String], &oxmaid::RenderOptions, usize, bool) -> (u64, usize),)*
            _ => passes::<64>,
        }
    };
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: corpus <v12|v13> <passes> <files...>");
        std::process::exit(2);
    }
    let mut o = match args[0].as_str() {
        "v13" => oxmaid::RenderOptions::mermaid13(),
        _ => oxmaid::RenderOptions::mermaid12(),
    };
    o.id_prefix = "d".into();
    o.now = Some(1_767_225_600_000);
    let n: usize = args[1].parse().expect("a number of passes");
    let plain = std::env::var_os("PLAIN").is_some();
    let hash = std::env::var_os("HASH").is_some();
    let time: usize = std::env::var("TIME").map_or(0, |s| s.parse().expect("TIME=<passes>"));
    let mut total = 0.0;
    for (i, f) in args[2..].iter().enumerate() {
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("{f}: {e}"));
        let mut srcs: Vec<String> = if f.ends_with(".txt") {
            text.lines()
                .filter_map(|l| l.strip_prefix(">>> "))
                .map(unescape)
                .collect()
        } else {
            vec![text]
        };
        if plain {
            srcs.retain(|s| !s.contains("config:") && !s.contains("%%{"));
        }
        let name = std::path::Path::new(f)
            .file_stem()
            .unwrap()
            .to_string_lossy();
        let run = by_file!(i, 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47);
        let (h, len) = run(&srcs, &o, n, hash);
        let mut line = format!("{name}\t{}\t{len}", srcs.len());
        if hash {
            line.push_str(&format!("\t{h:016x}"));
        }
        if time > 0 {
            let mut best = f64::MAX;
            for _ in 0..time {
                let t = Instant::now();
                black_box(render_all(&srcs, &o, false));
                best = best.min(t.elapsed().as_secs_f64());
            }
            total += best;
            line.push_str(&format!("\t{:.3} ms", best * 1e3));
        }
        println!("{line}");
    }
    if time > 0 {
        println!("TOTAL\t{:.3} ms", total * 1e3);
    }
}
