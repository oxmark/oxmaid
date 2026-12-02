# ELK step oracle

`src/elk/layered` ports ELK Layered 0.12.2, which Mermaid 12.3 runs through
elkjs 0.12.2. These tools run the same ELK version in Java to check the port
one layout processor at a time.

## Setup

```sh
cd tools/elk-oracle
mvn -q dependency:copy-dependencies -DoutputDirectory=lib   # ELK 0.12.2 jars
mvn -q dependency:sources -DincludeGroupIds=org.eclipse.elk # Java sources, in ~/.m2
javac -d build -cp 'lib/*' src/*.java
```

## Tools

- `dump.sh input.json outdir` lays out one ELK JSON graph and writes
  `outdir/in.json`, `outdir/out.json` (the layout result) and, for each layered
  run `rK`, `steps.json` (processor, graph and whether it is the root graph,
  per step) and `sNNN.json`, the whole LGraph hierarchy before step NNN; the
  last file is the state after the last step.
- `layout.sh` lays out graphs read one per line from stdin.
- `Props` lists the property constants of ELK's option classes (used to
  generate `src/elk/layered/props_list.rs`).

The state format is described in `src/elk/layered/state.rs`. Run the Rust side
with `ELK_STEPS=<dir of dump directories> cargo test --lib elk::layered::tests -- --nocapture`
(see `src/elk/layered/tests.rs` for the filters).

## Differences between ELK Java and elkjs

elkjs is ELK compiled to JavaScript by GWT, and Mermaid's output comes from it.
The two agree except for:

- `float`: GWT keeps Java `float` values as doubles. The Rust port uses `f64`
  everywhere, so where Java rounds to `float` the oracle can differ in the
  last digits (1086 of 1087 Mermaid layouts agree within 0.01).
- `HashMap`/`HashSet`: GWT iterates them in insertion order for distinct
  hash codes, Java in hash order. The Rust port keeps insertion order.
