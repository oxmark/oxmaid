# `layout: layered` oracle

`src/layered` ports Mermaid 12.4.1's `layout: layered` engine
(`rendering-util/layout-algorithms/layered`), and its tests require every
number of every model to come out as Mermaid computes it:

- `tests/fixtures/layered/corpus.json`: each `layered()` call made while
  Mermaid 12.4.1 rendered the e2e corpus cases that use `layout: layered`
  (recorded in Chromium by patching `runLayeredLayoutCore` in the unminified
  `mermaid.js`), with a hash of the model it returned;
- `tests/fixtures/layered/random.txt`: the seed and hashes of the models of
  random graphs, which `oracle.mjs` and `src/layered/tests.rs` generate alike.

A hash is FNV-1a 64 over the model's numbers (see `stream` in `oracle.mjs`).

```sh
./build.sh /tmp/mermaid /tmp/layered.mjs      # bundles the TypeScript engine
node oracle.mjs /tmp/layered.mjs corpus calls.json ../../../tests/fixtures/layered/corpus.json
node oracle.mjs /tmp/layered.mjs random 5000 1 ../../../tests/fixtures/layered/random.txt
```

To stress the port further, write another run and check it, with the full
models for diagnostics:

```sh
node oracle.mjs /tmp/layered.mjs random 20000 7 /tmp/r7.txt /tmp/r7.json
OXMAID_LAYERED_RANDOM=/tmp/r7.txt OXMAID_LAYERED_FULL=/tmp/r7.json \
  cargo test --release --lib layered::tests
```

`node oracle.mjs /tmp/layered.mjs one 20000 7 INDEX` prints one graph and its
model.
