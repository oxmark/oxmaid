# Mermaid 13 oracle

`tests/svg13_conformance.rs` compares the SVGs oxmaid renders under
`MermaidVersion::V13` byte for byte with Mermaid 13.0.0's. It uses the same
cases as the Mermaid 12 check (`tests/fixtures/svg/<type>.txt`), stored with
Mermaid 13's hashes in `tests/fixtures/svg13/<type>.txt`.

Mermaid 13 renders without a DOM, so the oracle runs in Node, not Chromium:

- `@mermaid-js/mermaid-max` (every first-party diagram, plus the hand-drawn,
  math, ELK, grid and tidy-tree plugins; HTML labels need a browser and stay SVG
  text);
- `initialize({ deterministic: true })`, so text is measured with Mermaid's
  own font tables (`@mermaid-js/core/text`), never with a canvas;
- the id `d`, and `now` fixed to 2026-01-01T00:00:00Z, with `TZ=UTC`.

Every case renders the same bytes on every run, so no case is `random`.

```sh
cd tools/conformance/v13
npm install
TZ=UTC node oracle.mjs            # every type, about 10 s
TZ=UTC node oracle.mjs flowchart  # one type
cd ../../.. && OXMAID_SVG_RESTATUS=1 cargo test --release --test svg13_conformance
```

`oracle.mjs` keeps the status of each case whose expected SVG did not
change.

A type Mermaid 12 lacks has no `tests/fixtures/svg/<type>.txt`: its cases
live only in `tests/fixtures/svg13/<type>.txt`, and `oracle.mjs` re-renders
the sources already there. `json.txt` was collected from the Mermaid 13.0.0
repository (`packages/docs/syntax/json.md`, the `diagram-json` README and
spec files, `packages/examples`, `packages/mermaid/src/json.spec.ts`,
`plugin-interactions` fold specs, `v13/docs/research/json-diagram.md`) plus
cases of our own; to add one, append `>>> <escaped source>` and a placeholder
line `0000000000000000\t0\tgap`, then run `TZ=UTC node oracle.mjs json`. To see what differs for one case:

```sh
OXMAID_SVG13_TYPES=pie OXMAID_CONFORMANCE_OUT=/tmp/ox cargo test --release --test svg13_conformance
TZ=UTC node tools/conformance/v13/render.mjs case.mmd > expected.svg
```

## Text output

`text-oracle.mjs` draws the same cases with `format: 'ascii'` and writes
`tests/fixtures/text13/<type>.txt`, which `tests/text13_conformance.rs` checks.
Each case is drawn three times: with the defaults, with the `ascii` charset and
`roomy` padding, and with `maxWidth: 60`. The files also hold cases of their own,
collected from the Mermaid 13.0.0 repository's specs and docs. A `gap` there is a
source whose SVG differs from Mermaid 13's as well.

```sh
node text-oracle.mjs              # every type
node text-oracle.mjs flowchart    # one type
OXMAID_TEXT_RESTATUS=1 cargo test --release --test text13_conformance
```

`graphemes.mjs` writes the grapheme table of `src/v13/core/ascii/generated.rs`.

## Formulas

`math-oracle.mjs` typesets each formula of `tests/fixtures/math13.txt` with the
engine of `@mermaid-js/plugin-math` and records the hash of its paths, which
`cargo test --lib math` checks. `tests/fixtures/svg13/math.txt` holds diagrams of
every type with formulas in their labels, which `oracle.mjs math` renders.

`gen-math.mjs` writes the port's tables and font from the npm packages of
MathJax 4.1.3: `operators.rs`, `tex/tables.rs`, `output/font_tables.rs` and
`output/font.bin` in `src/v13/plugins/math`. Run `cargo fmt` after it.

The TypeScript sources the port follows are in the Mermaid repository at
the tag `mermaid@13.0.0` (`git clone --depth 1 --branch mermaid@13.0.0
https://github.com/mermaid-js/mermaid`): `packages/core`, `packages/shared`
and `packages/diagram-<type>`. The npm packages ship no source maps.
