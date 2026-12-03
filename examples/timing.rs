//! Times `oxmaid::render` on Mermaid files: 3 warm-up renders, then the best
//! of 20 (see docs/performance.md).
//!
//! ```sh
//! cargo run --release --example timing -- examples/diagrams/*.mmd
//! ```
use std::hint::black_box;
use std::time::Instant;

fn main() {
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            eprintln!("cannot read {path}: {e}");
            std::process::exit(2);
        });
        for _ in 0..3 {
            black_box(oxmaid::render(&src).ok());
        }
        let mut best = f64::MAX;
        for _ in 0..20 {
            let start = Instant::now();
            black_box(oxmaid::render(&src).ok());
            best = best.min(start.elapsed().as_secs_f64());
        }
        let name = std::path::Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy();
        println!("{name}\t{:.3} ms", best * 1e3);
    }
}
