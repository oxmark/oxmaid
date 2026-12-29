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
| Write directly to the destination | Shared ELK number formatting and bounds accumulation avoid intermediate strings and vectors in neo flowcharts and class diagrams. Flowchart CSS is written directly to the output. | Keep floating-point formatting and SVG escaping rules intact when combining passes. |
| Reuse immutable defaults and parsed diagrams | `render` reuses default options with `OnceLock`. Callers rendering one diagram repeatedly can reuse a `Diagram` and pass options to `to_svg`. | Caching rendered SVG additionally needs a key that covers source, options and ID prefix. |
| Use byte scans for ASCII syntax | Sequence preprocessing checks ASCII markers before entering the Unicode-aware cleanup pipeline. A byte-oriented lexer remains a candidate for a further pass. | UTF-8 boundaries, character columns, Unicode whitespace and Mermaid lexer rule order need differential tests. |
| Tune the final binary on representative inputs | Compare thin or fat LTO, codegen units, CPU targeting and profile-guided optimization in the embedding application. | CPU-specific builds narrow portability. LTO increases build cost, and PGO depends on its training workload. [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html) · [rustc codegen options](https://doc.rust-lang.org/rustc/codegen-options/index.html) · [rustc PGO](https://doc.rust-lang.org/rustc/profile-guided-optimization.html) |

Allocation profiling can justify small inline collections or an arena for the remaining sequence DOM. A streaming renderer may remove more allocations if it can reproduce element order, including nodes inserted ahead of earlier siblings. Profile layout and formatting separately before pursuing SIMD, allocator changes, or parallelism. Independent diagrams can be rendered in parallel by callers.

## Reproduce the comparison

Run the benchmark with default optimized Cargo settings. It reports CSV with the median, minimum and maximum nanoseconds per operation. Input construction and parsing for the `svg/` cases are outside the timer. Each workload calibrates to batches of at least 40 ms, then takes nine samples. `--quick` takes three samples after a 3 ms calibration for smoke checks. A substring filter selects cases. The suite renders like Mermaid 13, the default; results recorded before 2026-12-27 are those of the Mermaid 12 renderer.

```sh
cargo bench --bench performance
cargo bench --bench performance -- 'layout/'
cargo bench --bench performance -- 'sequence/activations'
```

Use the same harness and compiler on both revisions. The base revision predates the benchmark target, so copy the harness and manifest into an isolated export of that revision.

```sh
baseline_dir=$(mktemp -d)
git archive 4c00d51 | tar -x -C "$baseline_dir"
mkdir "$baseline_dir/benches"
cp Cargo.toml "$baseline_dir/Cargo.toml"
cp benches/performance.rs "$baseline_dir/benches/"
cargo bench --manifest-path "$baseline_dir/Cargo.toml" --bench performance > before.csv
cargo bench --bench performance > after.csv
```

The layered inputs have six ranks of 32 or 128 nodes with two outgoing edges per node in the first five ranks. The wide sequence has 128 participants and 512 messages, plus periodic Unicode notes. The activation workload alternates 1,024 request/response pairs that start and end an activation. The small fixtures come from `examples/diagrams`.

## Measured results

Apple M5 Max, macOS 27.2.1 (26B131), Rust 1.98.1, `aarch64-apple-darwin`. Baseline revision `4c00d51` (after the class-diagram port) and the resolved performance branch used identical inputs, benchmark code and default Cargo optimization settings. Values are the median of two process medians per build, measured in baseline → optimized → optimized → baseline order. Detection figures include benchmark loop overhead.

| Workload | Detect (ns) | Parse (µs) | SVG only (µs) | End to end (µs) | End-to-end latency |
| --- | ---: | ---: | ---: | ---: | ---: |
| `flow/basic` | 303.14 → 15.88 | 9.09 → 4.65 | 32.75 → 24.04 | 42.58 → 29.08 | -31.7% |
| `flow/classic` | 389.02 → 48.90 | 9.66 → 5.32 | 29.24 → 23.72 | 39.46 → 29.45 | -25.4% |
| `flow/nested` | 630.88 → 16.12 | 11.04 → 5.32 | 32.16 → 24.09 | 44.03 → 30.33 | -31.1% |
| `flow/layered-32` | 8,846.52 → 16.75 | 360.09 → 156.15 | 1,586.73 → 878.86 | 1,922.59 → 1,036.82 | -46.1% |
| `flow/layered-128` | 34,209.48 → 16.63 | 1,451.01 → 634.39 | 6,407.85 → 3,810.12 | 7,842.77 → 4,426.93 | -43.6% |
| `sequence/basic` | 957.60 → 20.38 | 22.92 → 13.78 | 71.68 → 64.50 | 95.07 → 78.58 | -17.3% |
| `sequence/messages-256` | 8,318.05 → 20.44 | 426.59 → 264.43 | 1,150.25 → 1,012.01 | 1,567.61 → 1,294.27 | -17.4% |
| `sequence/participants-128` | 18,286.08 → 20.14 | 941.30 → 549.47 | 2,889.32 → 2,485.58 | 3,724.59 → 3,038.34 | -18.4% |
| `sequence/activations-1024` | 54,092.94 → 19.47 | 5,397.33 → 2,351.02 | 5,314.08 → 4,736.48 | 10,745.62 → 7,086.02 | -34.1% |

Isolated layout went from **549 to 230 µs** at 32 nodes per rank (58% less time) and **2,302 to 1,131 µs** at 128 nodes per rank (51% less time).

A separate allocator probe observed calls to allocate, allocate zeroed memory, or reallocate during one warmed operation. Requested bytes are cumulative across calls, including each new reallocation size.

| Workload | Allocation requests | Requested bytes |
| --- | ---: | ---: |
| Detect layered flow with 128 nodes per rank | 10 → 0 | 130,944 → 0 |
| Parse layered flow with 128 nodes per rank | 42,623 → 11,512 | 4,249,755 → 1,724,201 |
| Lay out 128 nodes per rank | 85,737 → 15,861 | 7,930,224 → 2,846,416 |
| Render layered flow with 128 nodes per rank | 239,537 → 83,376 | 22,268,533 → 13,635,518 |
| Render sequence with 128 participants | 83,672 → 62,172 | 11,587,669 → 8,278,001 |

Before the class-diagram port, a single run on performance commit `c24b47b` with thin LTO, one codegen unit and the Apple M5 target took 2.5% to 11.8% less time end to end than that commit’s default optimized build.

```sh
CARGO_PROFILE_BENCH_LTO=thin CARGO_PROFILE_BENCH_CODEGEN_UNITS=1 \
  RUSTFLAGS='-C target-cpu=apple-m5' cargo bench --bench performance
```

## Comparison with Mermaid

`examples/timing.rs` times `oxmaid::render` (Mermaid 12 with `MERMAID=12`) and
`tools/conformance/bench-mermaid.js` times `mermaid.render` (Mermaid 12.3.0)
in headless Chromium through Playwright, on the same files. Both report the
best of 20 renders after 3 warm-up renders. Mermaid's numbers leave out the
browser start and script loading, which a command-line tool such as
mermaid-cli pays on top, typically about a second per process.

```sh
MERMAID=12 cargo run --release --example timing -- examples/diagrams/*.mmd
(cd tools/conformance && npm install && node bench-mermaid.js ../../examples/diagrams/*.mmd)
```

Linux x86_64 cloud container (4 vCPU Xeon @ 2.30 GHz), Rust 1.97.0,
Playwright Chromium, measured on 2026-12-08 at `075ab00`, two alternated
sessions averaged. The "before" column is `7ba9553`, the revision before #73:

| Diagram | oxmaid before | oxmaid | Mermaid in Chromium | Ratio |
| --- | ---: | ---: | ---: | ---: |
| `basic.mmd` (flowchart) | 1.06 ms | 0.71 ms | 37.8 ms | 53× |
| `class.mmd` | 1.41 ms | 1.01 ms | 66.8 ms | 66× |
| `links.mmd` (flowchart) | 1.37 ms | 1.07 ms | 50.3 ms | 47× |
| `nested.mmd` (flowchart) | 1.18 ms | 0.84 ms | 38.0 ms | 45× |
| `sequence.mmd` | 0.76 ms | 0.36 ms | 15.9 ms | 45× |
| `shapes.mmd` (flowchart) | 1.28 ms | 0.96 ms | 49.5 ms | 52× |
| `subgraphs.mmd` (flowchart) | 1.30 ms | 0.95 ms | 38.4 ms | 40× |

Mermaid measures text and lays out through the browser's DOM; oxmaid does
both natively, which is where most of the difference comes from. The output
is not identical for every file (see the conformance fixtures), so this
compares the cost of producing a diagram, not byte-identical work.

### Mermaid 12.4.1 (2026-12-12)

The same commands, with `tools/conformance` on Mermaid 12.4.1, at `a98aa72`
(after 0.4.0, with the Mermaid 12.4 layered and grid layouts). The "075ab00"
column is the 2026-12-08 revision rebuilt and run in the same sessions: the
host was about 1.4 times slower than on 2026-12-08, so only compare columns
within this table. Two alternated sessions averaged:

| Diagram | oxmaid `075ab00` | oxmaid `a98aa72` | Mermaid 12.4.1 in Chromium | Ratio |
| --- | ---: | ---: | ---: | ---: |
| `basic.mmd` (flowchart) | 1.04 ms | 1.04 ms | 50.1 ms | 48× |
| `class.mmd` | 1.45 ms | 1.33 ms | 96.8 ms | 73× |
| `links.mmd` (flowchart) | 1.49 ms | 1.47 ms | 69.7 ms | 47× |
| `nested.mmd` (flowchart) | 1.22 ms | 1.23 ms | 52.1 ms | 42× |
| `sequence.mmd` | 0.50 ms | 0.50 ms | 23.5 ms | 47× |
| `shapes.mmd` (flowchart) | 1.37 ms | 2.28 ms | 68.4 ms | 30× |
| `subgraphs.mmd` (flowchart) | 1.33 ms | 1.34 ms | 52.7 ms | 39× |

`shapes.mmd` changed with #80 (layered layout port): from `8ab8d49` to
`d2a3a75` its SVG grows from 42 KB to 85 KB, with two long multi-segment
paths, and its time from 1.37 ms to 2.25 ms. The other diagrams did not move.
The two paths are the rough.js outline of the `([Stadium])` node (about 200
points), which Mermaid 12.4.1 draws the same way: its own SVG for this file
is 85 KB too.

### Faster rough.js outlines (#85)

A callgrind profile of `shapes.mmd` put half of the render in that outline:
spelling about 2,300 numbers per render, computing the circle points with
the correctly rounded `Math.sin`/`Math.cos`, and reading the numbers back
for `getBBox`. With the same output:

- numbers are spelled by a safe-Rust port of Ryū (`src/ryu.rs`, from the
  `ryu` crate 1.0.23 with its small tables), about 3 times faster than
  Rust's `{}`, and rough.js paths append them in place. The half-to-even
  check of `Decimal` and `js_num` is unchanged;
- `jsmath::sin` and `cos` compute only the double-double series they
  return, and circle points get both from one `jsmath::sin_cos` call;
- `getBBox` reads the path numbers from bytes without splitting the `d`.

Best of 20 renders, median of 6 alternated sessions, same host:

| Diagram | `8ab8d49` (before #80) | `6879bc8` | #85 |
| --- | ---: | ---: | ---: |
| `shapes.mmd` (flowchart) | 1.24 ms | 2.23 ms | 1.68 ms |
| `class.mmd` | 1.39 ms | 1.29 ms | 1.18 ms |

callgrind, 23 renders of `shapes.mmd`: 285 M instructions before #80, 510 M
at `6879bc8`, 381 M with #85. Every deterministic render of the SVG fixture
sources is byte-identical before and after.

## Correctness

The Mermaid parser and SVG conformance suites pass. A separate differential run compared the resolved branch against `4c00d51` on 2,107 cases from the checked-in fixtures and generated edge cases, including 620 class-diagram cases. Detection, parsed models, diagnostics, and SVG bytes agreed across all cases, including 1,849 successful renders.

## Number formatting, theme and stylesheet caches (2026-12-08)

A callgrind profile of the 2,077 SVG conformance fixtures
(`tests/fixtures/svg/*.txt`) showed most of the time outside layout:

- **Number formatting** (50% of flowcharts, which draw rough.js paths with
  thousands of 17-digit numbers). `Decimal` and `js_num` match JavaScript's
  half-to-even choice between two equally short spellings. To do that, each
  number was printed a second time with its exact decimal expansion, which
  goes through Rust's slow bignum (Dragon) path. A tie needs
  `v * 10^(decimals + 1)` to be an integer, and with `v = m * 2^e` (`m` odd)
  that needs `e + decimals + 1 >= 0`. That check runs first, so the
  expansion is only computed for possible ties. A full 53-bit mantissa never
  is one. 20 million random values of several shapes (plain, rounded,
  `f32`, dyadic, random bits) give the same strings as before.
- **Themes** (11%). Each flowchart, sequence, class and state diagram ran
  the `redux-color` theme program from scratch. A built-in theme without
  `themeVariables` is now computed once per process.
- **Stylesheets** (19%). Diagrams of one theme share their stylesheet but
  not their id. The stylesheet is compiled once under a placeholder id, and
  the id is put in afterwards. This only happens when the id is a plain CSS
  identifier the stylesheet never mentions, since the compiler compares
  selectors with the id. Other ids are compiled directly. `substr` slices
  ASCII strings without building a `Vec<char>`.

Wall clock, best of two runs of three passes, Linux x86_64, 4 vCPU:

| Fixtures | Diagrams | Before | After |
| --- | ---: | ---: | ---: |
| All | 2,077 | 3.08 s | 1.60 s |
| flowchart | 400 | 1048 ms | 541 ms |
| class | 227 | 448 ms | 219 ms |
| requirement | 170 | 326 ms | 151 ms |
| state | 145 | 207 ms | 140 ms |
| er | 206 | 193 ms | 118 ms |
| sequence | 193 | 164 ms | 67 ms |
| gitgraph | 135 | 60 ms | 30 ms |

Every fixture whose output is deterministic (2,068 of 2,077; the others
draw with an unseeded rough.js) renders to the same bytes before and after.

## Before and after the 2026-12-08 optimizations

The day's only performance pull request here is #73. Two measurements,
both alternating the builds of `7ba9553` (before) and `075ab00` (after):

- `examples/timing.rs` on `examples/diagrams/*.mmd`, run in a worktree of
  each revision (table in [Comparison with Mermaid](#comparison-with-mermaid)).
- oxmark's `scripts/stack_comparison` driver, which renders every `>>> `
  source of `tests/fixtures/svg` (2,077 diagrams of all types) in one pass
  and compares the total SVG size: 3161.9 ms before, 1647.9 ms after (×1.92), same
  size. The method and command are in oxmark's `docs/performance.md`
  ("Whole-stack comparison").

```sh
git worktree add --detach ../oxmaid-before 7ba9553
(cd ../oxmaid-before && MERMAID=12 cargo run --release --example timing -- examples/diagrams/*.mmd)
MERMAID=12 cargo run --release --example timing -- examples/diagrams/*.mmd
```

Nine fixtures draw with rough.js without a seed, so their SVG changes from
one run to the next in both revisions; compare output hashes over several
runs before calling a difference a regression.

## The Mermaid 13 renderer (2026-12-20)

`RenderOptions::default()` renders with the Mermaid 13.0.0 port
(`src/v13`). The tricks that sped up the Mermaid 12 renderer were applied to
it, then the profile was read again, with the same SVG on every case:

- **Numbers and escaping.** `num()` (at most two decimals, which Mermaid 13
  writes for almost every coordinate) and `String(n)` spell their digits two
  at a time from a table checked at compile time, without `core::fmt` and
  without UTF-8 validation. `Math.round` floors inline, since x86-64 calls
  the library for `f64::floor`. `toFixed` skips its exact 30-digit expansion
  unless the value can be an exact tie (the check of #73). `esc` and
  `escAttr` scan bytes against a table.
- **Theme and config caches.** A built-in theme without `themeVariables` is
  resolved by static data only, so each thread keeps its resolver, memo
  included, per diagram table. The site config (core defaults under the
  plugin's defaults) is the same for every source of a type, and so is the
  resolved config of a source that sets none: both are kept per thread, and a
  diagram holds its config behind an `Arc`. Palette slots are keyed without
  formatting, the theme's memos hash with `FoldHasher`, and the generated
  config defaults are read once.
- **Hand-drawn outlines.** `hachureLines` computed the correctly rounded sine
  and cosine of the same angle for every polygon and line: they are computed
  once per fill (this also speeds up Mermaid 12 hand-drawn fills). Path data
  is presized and `toFixed(9)` is spelled on the stack.
- **Layouts.** The swimlane crossing pass shares an edge's side candidates
  across rounds instead of copying them, and counts candidate segments
  without building them; the layered layout hashes its integer keys with
  `FoldHasher`.
- **Class lexer** (shared with Mermaid 12): the four direction rules scanned
  the rest of the line for `direction`, with two allocations, at every
  token. A line without it is now skipped to its end.

A thread-local hint for the size of the next SVG made no difference and was
left out.

### Method

`examples/corpus.rs` renders fixture files (every `>>> ` source of
`tests/fixtures/svg13/<type>.txt`, with the id `d` and `now` fixed as in the
conformance test) or Mermaid files. Instruction counts come from callgrind,
as half the difference between 3 passes and 1 pass, per file, with
`CARGO_PROFILE_RELEASE_DEBUG=true`. Wall clock is the median of 3 alternated
sessions of each build, each the best of 7 passes (corpus), 10 (plain) or
60 (large diagrams). Linux x86_64 cloud container, 4 vCPU, Rust 1.97.0.
"Before" is `cd4b2e0`, the complete Mermaid 13 port.

- **corpus**: the 2,617 sources of `tests/fixtures/svg13`;
- **plain**: the 739 of them that set no config (no front matter `config:`,
  no `%%{init}`), as most diagrams in documents;
- **large**: `examples/large/*.mmd`, a 240-node flowchart in 6
  subgraphs, a sequence diagram of 12 participants and 300 messages, a class
  diagram of 60 classes and a Gantt chart of 120 tasks. Mermaid 13 renders
  each of them to the same bytes as oxmaid.

Mermaid 13 in Node: `tools/conformance/v13/bench.mjs` on the same inputs
(`initialize({ deterministic: true })`, as the oracle), best of 6 (corpus),
8 (plain) or 20 (large) passes after warm-up passes.

```sh
CARGO_PROFILE_RELEASE_DEBUG=true cargo build --release --example corpus
valgrind --tool=callgrind ./target/release/examples/corpus v13 1 tests/fixtures/svg13/*.txt
TIME=7 ./target/release/examples/corpus v13 1 tests/fixtures/svg13/*.txt
PLAIN=1 TIME=10 ./target/release/examples/corpus v13 1 tests/fixtures/svg13/*.txt
TIME=60 ./target/release/examples/corpus v13 2 examples/large/*.mmd
HASH=1 ./target/release/examples/corpus v13 1 tests/fixtures/svg13/*.txt   # compare builds
(cd tools/conformance/v13 && npm install && TZ=UTC node bench.mjs ../../../examples/large/*.mmd)
```

### Results

| Workload | Ir before | Ir after | Before | After | Mermaid 13 in Node | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| corpus (2,617) | 7,060 M | 4,276 M (−39%) | 764 ms | 458 ms | 3,500 ms | 7.6× |
| plain (739) | 982 M | 534 M (−46%) | 110 ms | 59.8 ms | 365 ms | 6.1× |
| large flowchart | 101.1 M | 84.7 M (−16%) | 8.24 ms | 7.07 ms | 19.9 ms | 2.8× |
| large sequence | 32.4 M | 27.5 M (−15%) | 3.00 ms | 1.76 ms | 6.91 ms | 3.9× |
| large class | 21.4 M | 12.8 M (−40%) | 2.23 ms | 0.97 ms | 4.53 ms | 4.7× |
| large gantt | 7.26 M | 6.24 M (−14%) | 0.76 ms | 0.42 ms | 2.17 ms | 5.2× |

The ratio compares oxmaid after the changes with Mermaid 13 in Node. Small
diagrams gained most, as their cost was mostly the theme and the config;
large ones spend most of their time in layout.

Per type, on the corpus (wall clock is the best pass of each type):

| Type | Diagrams | Ir before (M) | Ir after (M) | Ir | Before | After | Mermaid 13 in Node |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| flowchart | 745 | 2,055.4 | 1,154.6 | −44% | 219.90 ms | 130.49 ms | 939.67 ms |
| swimlane | 50 | 1,565.9 | 1,187.6 | −24% | 154.63 ms | 108.75 ms | 724.62 ms |
| er | 208 | 635.3 | 323.3 | −49% | 65.47 ms | 37.39 ms | 455.73 ms |
| class | 229 | 565.9 | 266.1 | −53% | 54.87 ms | 26.76 ms | 255.34 ms |
| requirement | 171 | 360.3 | 201.3 | −44% | 42.73 ms | 23.06 ms | 217.47 ms |
| state | 147 | 266.0 | 181.3 | −32% | 36.56 ms | 22.92 ms | 231.68 ms |
| venn | 21 | 232.9 | 215.9 | −7% | 35.33 ms | 30.72 ms | 31.81 ms |
| json | 150 | 232.7 | 90.2 | −61% | 26.17 ms | 9.65 ms | 102.67 ms |
| sequence | 193 | 213.4 | 122.9 | −42% | 23.32 ms | 12.55 ms | 163.81 ms |
| gitgraph | 135 | 164.8 | 86.5 | −47% | 18.92 ms | 9.82 ms | 48.11 ms |
| gantt | 52 | 106.4 | 80.1 | −25% | 10.43 ms | 6.54 ms | 27.67 ms |
| agentflow | 39 | 90.5 | 51.2 | −43% | 11.31 ms | 6.60 ms | 50.63 ms |
| timeline | 30 | 83.4 | 44.3 | −47% | 6.72 ms | 3.46 ms | 10.63 ms |
| grid | 37 | 70.2 | 42.8 | −39% | 11.11 ms | 6.14 ms | 46.39 ms |
| xychart | 48 | 67.2 | 41.9 | −38% | 6.43 ms | 3.79 ms | 32.67 ms |
| block | 58 | 48.7 | 22.7 | −53% | 5.07 ms | 2.31 ms | 14.15 ms |
| usecase | 28 | 47.1 | 29.6 | −37% | 8.05 ms | 3.97 ms | 31.45 ms |
| mindmap | 34 | 44.3 | 22.9 | −48% | 4.45 ms | 2.25 ms | 22.71 ms |
| c4 | 32 | 35.4 | 17.4 | −51% | 3.90 ms | 1.85 ms | 15.77 ms |
| treemap | 26 | 29.2 | 17.6 | −40% | 3.55 ms | 1.57 ms | 7.27 ms |
| pie | 24 | 17.3 | 6.9 | −60% | 1.70 ms | 0.62 ms | 3.27 ms |
| architecture | 20 | 15.8 | 10.8 | −31% | 1.63 ms | 1.15 ms | 11.48 ms |
| journey | 18 | 15.2 | 9.7 | −37% | 1.91 ms | 0.92 ms | 7.85 ms |
| kanban | 11 | 15.2 | 2.7 | −82% | 1.27 ms | 0.21 ms | 2.89 ms |
| quadrant_chart | 14 | 13.1 | 7.6 | −42% | 1.37 ms | 0.68 ms | 7.84 ms |
| railroad | 9 | 11.8 | 5.3 | −55% | 1.16 ms | 0.45 ms | 5.53 ms |
| cynefin | 12 | 9.5 | 5.3 | −45% | 0.83 ms | 0.46 ms | 4.22 ms |
| wardley | 10 | 9.5 | 6.2 | −34% | 1.16 ms | 0.64 ms | 6.65 ms |
| sankey | 18 | 8.8 | 6.4 | −27% | 1.06 ms | 0.59 ms | 4.42 ms |
| ishikawa | 13 | 8.6 | 4.8 | −45% | 0.99 ms | 0.42 ms | 5.29 ms |
| tree_view | 15 | 7.4 | 3.8 | −48% | 0.90 ms | 0.37 ms | 4.33 ms |
| packet | 6 | 4.6 | 1.9 | −59% | 0.53 ms | 0.16 ms | 1.82 ms |
| event_modeling | 6 | 4.3 | 1.6 | −63% | 0.39 ms | 0.14 ms | 1.66 ms |
| radar | 6 | 3.8 | 2.3 | −39% | 0.40 ms | 0.24 ms | 2.09 ms |
| info | 2 | 0.3 | 0.1 | −75% | 0.03 ms | 0.01 ms | 0.06 ms |

Venn diagrams are as slow as Mermaid's: their solver evaluates `Math.acos`
about 900 times per diagram through the correctly rounded `jsmath::acos`,
which takes about 8,000 instructions a call (four double-double sines), two
thirds of their cost. The swimlane layout's crossing pass
(beta) is the other large cost of the corpus: 50 diagrams take a quarter of
its instructions.

### Mermaid 12 and Mermaid 13 renderers

On the same sources, with the Mermaid 12 renderer (default options) of the
same build: corpus 2,230 ms (it rejects `json`, which Mermaid 12 lacks),
plain 306 ms, large flowchart 75.8 ms, sequence 4.29 ms, class 4.09 ms,
gantt 0.68 ms. The two renderers do not draw the same SVG: Mermaid 12's
large flowchart is 841 KB against 272 KB, laid out by dagre. The Mermaid 12
renderer also gained from the shared changes (hachure fills, class lexer):
corpus 2,605 → 2,230 ms, class fixtures 177 → 163 ms.
