# Oxmaid performance

## Rust techniques

| Technique | Where it applies in Oxmaid | Trade-off |
| --- | --- | --- |
| Stop when the answer is known | `detect` reads through the first meaningful line. The scanner still handles front matter, comments, directives and character columns. | Detection cost depends on the length of the prefix, including directives before the header. |
| Replace repeated scans with incremental state | Sequence parsing maintains activation counts by participant. This changes deactivation checks from scanning all preceding messages to an expected constant-time lookup. | The parser holds a counter for each activated participant. |
| Borrow slices and move owned data | Sequence lexer tokens borrow character slices. The parser moves message endpoints and text into the public model. Sequence rendering borrows participant index keys and lifecycle events. | A borrowed public model would introduce lifetimes into the API. The public model stays owned. |
| Borrow the common case with `Cow` | SVG escaping returns the original string when it is already safe. DOM attributes borrow static strings and own dynamic values. | Escaped content still needs a buffer. |
| Put bounded scratch space inline | Hex color decoding uses an eight-byte array. Integer formatting writes through Rust's integer formatter directly to SVG. | Reserve inline storage for small, proven bounds. Large inline buffers inflate stack frames and data structures. |
| Reuse heap buffers and reserve where sizes are known | The flowchart parser reuses one logical line and its source positions. Layout reuses barycenter keys, crossing counters, and port-order scratch. | Buffer reuse retains the capacity of the largest item for the remainder of the operation. [Rust `Vec` documentation](https://doc.rust-lang.org/std/vec/struct.Vec.html) |
| Prefer contiguous storage and dense IDs | Layout stores adjacency as offset and endpoint arrays. Dummy chains use contiguous ID ranges, and block indegrees use a vector indexed by node ID. | The adjacency constructor walks edge endpoints twice to retain insertion order. |
| Use an allocation-free sort where ties permit it | The flat layer sweep uses an unstable sort with the previous slot as a tie-breaker, preserving the previous left-to-right order. | Sort tie-breakers affect rendered geometry and must be checked against the output. |
| Write directly to the destination | Flowchart number formatting, bounds accumulation and CSS template substitution avoid intermediate strings and vectors. | Keep floating-point formatting and SVG escaping rules intact when combining passes. |
| Reuse immutable defaults and parsed diagrams | `render` reuses default options with `OnceLock`. Callers rendering one diagram repeatedly can reuse a `Diagram` and pass options to `to_svg`. | Caching rendered SVG additionally needs a key that covers source, options and ID prefix. |
| Use byte scans for ASCII syntax | Sequence preprocessing checks ASCII markers before entering the Unicode-aware cleanup pipeline. A byte-oriented lexer remains a candidate for a further pass. | UTF-8 boundaries, character columns, Unicode whitespace and Mermaid lexer rule order need differential tests. |
| Tune the final binary on representative inputs | Compare thin or fat LTO, codegen units, CPU targeting and profile-guided optimization in the embedding application. | CPU-specific builds narrow portability. LTO increases build cost, and PGO depends on its training workload. [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) · [rustc codegen options](https://doc.rust-lang.org/rustc/codegen-options/index.html) · [rustc PGO](https://doc.rust-lang.org/rustc/profile-guided-optimization.html) |

Allocation profiling can justify small inline collections or an arena for the remaining sequence DOM. A streaming renderer may remove more allocations if it can reproduce element order, including nodes inserted ahead of earlier siblings. Profile layout and formatting separately before pursuing SIMD, allocator changes, or parallelism. Independent diagrams can be rendered in parallel by callers.

## Reproduce the comparison

Run the benchmark with default optimized Cargo settings. It reports CSV with the median, minimum and maximum nanoseconds per operation. Input construction and parsing for the `svg/` cases are outside the timer. Each workload calibrates to batches of at least 40 ms, then takes nine samples. `--quick` takes three samples after a 3 ms calibration for smoke checks. A substring filter selects cases.

```sh
cargo bench --bench performance
cargo bench --bench performance -- 'layout/'
cargo bench --bench performance -- 'sequence/activations'
```

Use the same harness and compiler on both revisions. The base revision predates the benchmark target, so copy the harness and manifest into an isolated export of that revision.

```sh
baseline_dir=$(mktemp -d)
git archive 5b9382f | tar -x -C "$baseline_dir"
mkdir "$baseline_dir/benches"
cp Cargo.toml "$baseline_dir/Cargo.toml"
cp benches/performance.rs "$baseline_dir/benches/"
cargo bench --manifest-path "$baseline_dir/Cargo.toml" --bench performance > before.csv
cargo bench --bench performance > after.csv
```

The layered inputs have six ranks of 32 or 128 nodes with two outgoing edges per node in the first five ranks. The wide sequence has 128 participants and 512 messages, plus periodic Unicode notes. The activation workload alternates 1,024 request/response pairs that start and end an activation. The small fixtures come from `examples/diagrams`.

## Measured results

Apple M5 Max, macOS 27.2.1 (26B131), Rust 1.98.1, `aarch64-apple-darwin`. Baseline revision `5b9382f` and the performance branch used identical inputs, benchmark code and default Cargo optimization settings. Values are the median of two process medians per build, measured in baseline → optimized → optimized → baseline order. Detection figures include benchmark loop overhead.

| Workload | Detect (ns) | Parse (µs) | SVG only (µs) | End to end (µs) | End-to-end latency |
| --- | ---: | ---: | ---: | ---: | ---: |
| `flow/basic` | 316.62 → 17.19 | 9.71 → 5.04 | 36.21 → 25.99 | 47.51 → 31.68 | -33.3% |
| `flow/classic` | 412.07 → 51.22 | 10.39 → 5.54 | 30.62 → 26.49 | 43.68 → 31.86 | -27.1% |
| `flow/nested` | 721.52 → 17.16 | 12.04 → 5.64 | 35.45 → 25.73 | 48.41 → 32.79 | -32.3% |
| `flow/layered-32` | 9,627.05 → 17.62 | 391.22 → 168.05 | 1,757.00 → 955.34 | 2,146.64 → 1,133.62 | -47.2% |
| `flow/layered-128` | 37,276.85 → 18.06 | 1,565.90 → 689.91 | 6,927.08 → 4,175.83 | 8,640.89 → 4,759.30 | -44.9% |
| `sequence/basic` | 1,037.39 → 20.84 | 25.54 → 16.36 | 79.48 → 76.24 | 102.21 → 88.57 | -13.3% |
| `sequence/messages-256` | 9,018.22 → 21.71 | 476.28 → 315.21 | 1,204.34 → 1,100.00 | 1,673.60 → 1,428.94 | -14.6% |
| `sequence/participants-128` | 19,984.12 → 20.98 | 1,036.03 → 664.28 | 2,942.64 → 2,690.11 | 3,916.88 → 3,317.90 | -15.3% |
| `sequence/activations-1024` | 56,152.31 → 21.19 | 5,850.96 → 2,882.70 | 5,818.15 → 5,144.91 | 11,484.70 → 7,907.27 | -31.1% |

Isolated layout went from **558 to 246 µs** at 32 nodes per rank (56% less time) and **2,331 to 1,194 µs** at 128 nodes per rank (49% less time).

A separate allocator probe observed calls to allocate, allocate zeroed memory, or reallocate during one warmed operation. Requested bytes are cumulative across calls, including each new reallocation size.

| Workload | Allocation requests | Requested bytes |
| --- | ---: | ---: |
| Detect layered flow with 128 nodes per rank | 10 → 0 | 130,944 → 0 |
| Parse layered flow with 128 nodes per rank | 42,623 → 11,512 | 4,249,755 → 1,724,201 |
| Lay out 128 nodes per rank | 85,737 → 15,861 | 7,930,224 → 2,846,416 |
| Render layered flow with 128 nodes per rank | 239,535 → 83,374 | 22,162,037 → 13,529,022 |
| Render sequence with 128 participants | 83,672 → 62,172 | 11,587,669 → 8,278,001 |

A single additional run with thin LTO, one codegen unit and the Apple M5 target took 2.5% to 11.8% less time end to end than the default optimized build. Treat the figures as specific to that host and the measured workloads.

```sh
CARGO_PROFILE_BENCH_LTO=thin CARGO_PROFILE_BENCH_CODEGEN_UNITS=1 \
  RUSTFLAGS='-C target-cpu=apple-m5' cargo bench --bench performance
```

## Correctness

The Mermaid parser and SVG conformance suites pass. A separate differential run compared the original and optimized builds on 1,487 cases from the checked-in fixtures and generated edge cases. Detection, parsed models, diagnostics, and SVG bytes agreed across all cases, including 1,286 successful renders.
