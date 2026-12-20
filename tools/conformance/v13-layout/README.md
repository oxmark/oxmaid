# Mermaid 13 layout-engine replay

The layout engines of Mermaid 13 (`@mermaid-js/core/layout/*`) are pure
functions, graph in, positions and routes out. `src/v13/core/layout` ports
them, and its tests replay calls recorded from the real engines, bit for bit.

- `rec.mjs` wraps an engine so that each call appends one JSON line
  (`{e, case, g: [inputs], c, m: output | err}`) to `$REC_OUT`. NaN,
  ±Infinity and -0 are spelled as strings, maps as `{__map: [...]}`.
- `record.sh` copies the oracle's `node_modules` (`../v13`, run
  `npm install` there first), patches the engines' dist to call `rec.mjs`,
  renders every case of `tests/fixtures/svg/*.txt` (`run.mjs`), runs the
  seeded random graphs of `random.mjs`, then writes the fixtures with
  `fixtures.mjs`. About 10 s.
- `fixtures.mjs` writes `tests/fixtures/v13-layout/<engine>.txt`, one
  distinct call per line: `case TAB input-JSON TAB hash`, where the hash is
  the FNV-1a 64 of the output's canonical text (every number as JavaScript's
  `String(n)`), and with `--full DIR` the canonical texts themselves, for
  debugging.

```sh
tools/conformance/v13-layout/record.sh /tmp/oxmaid-v13-layout
cargo test --release --lib v13::core::layout
# print the first differences, one case only:
V13_LAYOUT_FULL=/tmp/oxmaid-v13-layout/full V13_LAYOUT_CASE=flowchart:12 \
  cargo test --release --lib v13::core::layout -- --nocapture
```

More random graphs than the repository keeps:

```sh
cd /tmp/oxmaid-v13-layout
RANDOM_FIRST=1000 RANDOM_CASES=6000 REC_OUT=big.jsonl node random.mjs
node <repo>/tools/conformance/v13-layout/fixtures.mjs big.jsonl extra --full extra-full
V13_LAYOUT_EXTRA=$PWD/extra cargo test --release --lib v13::core::layout
```

The swimlane engine (`swimlane.txt`) is recorded the same way: the v12
corpus's swimlane cases, then `tests/fixtures/svg13/swimlane.txt`
(`CASE_PREFIX=v13-`, deduplicated away when a call is already recorded), and
`RANDOM_SWIMLANE` (default 250) seeded random lane graphs from `random.mjs`
(lanes, nested groups, self-loops, labels, end markers, every direction and
random `swimlane` tuning). `RANDOM_SWIMLANE=3000` with `RANDOM_FIRST=1000`
makes a larger extra set for `V13_LAYOUT_EXTRA`.
