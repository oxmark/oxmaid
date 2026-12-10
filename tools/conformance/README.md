# Conformance fixtures

`tests/conformance.rs` compares oxmaid's flowchart parser with Mermaid 12.4.1
itself. The expected results in `tests/fixtures/flowchart-mermaid-12.4.1.txt`
come from Mermaid's own `flowDb`, run in Chromium through the full
`mermaid.mermaidAPI.getDiagramFromText` pipeline (so entity encoding and
directives apply, as in a real render).

The inputs are every string passed to `.parse(` in Mermaid's flowchart spec
files (MIT licensed, © Knut Sveidqvist and contributors), plus generated link,
length, keyword and edge-id cases.

## Regenerating

```sh
git clone --depth 1 --branch mermaid@12.4.1 https://github.com/mermaid-js/mermaid /tmp/mermaid
cd tools/conformance
npm install
python3 inputs.py /tmp/mermaid/packages/mermaid/src/diagrams/flowchart/parser inputs.json
node oracle.js inputs.json oracle.json
python3 fixture.py oracle.json ../../tests/fixtures/flowchart-mermaid-12.4.1.txt
```

To see what differs, run the test with `OXMAID_CONFORMANCE_OUT=/tmp/actual.txt`:
it writes oxmaid's dump there and the normalized expectations next to it
(`/tmp/actual.txt.expected`).

## Rendered SVGs

`tests/svg_conformance.rs` compares oxmaid's SVGs byte for byte with the ones
Mermaid 12.4.1 renders, for every `.mmd` file of Mermaid's e2e corpus
(`e2e/diagrams/<type>/`), plus our own cases laid out the same way under
`svg/extra/<type>/`. Each `tests/fixtures/svg/<type>.txt` stores, per
case, the source, the FNV-1a 64 hash and length of Mermaid's SVG (rendered
with the id `d`), and a status:

- `ok`: oxmaid renders the same bytes, and must keep doing so;
- `gap`: a known difference, still to be closed;
- `random`: two Mermaid runs disagree (random ids or layout), so the case
  only has to render.

```sh
python3 svg/inputs.py /tmp/mermaid svg-inputs.json
node svg/oracle.js svg-inputs.json svg-oracle1.json
node svg/oracle.js svg-inputs.json svg-oracle2.json
python3 svg/fixture.py svg-oracle1.json svg-oracle2.json ../../tests/fixtures/svg
cd ../.. && OXMAID_SVG_RESTATUS=1 cargo test --test svg_conformance
```

After a renderer change, rerun the test with `OXMAID_SVG_RESTATUS=1` to turn
the cases that now match into `ok`, and with `OXMAID_CONFORMANCE_OUT=dir` to
write oxmaid's SVGs to `dir/<type>-<n>.svg` and diff them with the oracle's.

The oracle renders in a fresh Chromium page per case. Chromium has no
Trebuchet MS or Verdana here, so text falls back to Arial (Liberation Sans):
`src/text.rs` reproduces the widths `getBBox` reports for it.

### What a matching SVG depends on

- **Themes.** `src/theme/js/*.js` are Mermaid's theme classes, extracted by
  `tools/themes/extract.py` and run by the small JavaScript interpreter in
  `src/theme/js.rs`, with the khroma color functions of `src/color.rs`.
  `tools/conformance/theme/` checks every theme variable against Mermaid
  (`tests/fixtures/theme-mermaid-12.3.txt`).
- **Stylesheets.** `src/styles.rs` fills Mermaid's `getStyles` templates and
  `src/css.rs` compiles them like stylis, the way Mermaid namespaces them.
- **Directives.** `src/config.rs` applies Mermaid's `sanitizeDirective`,
  which drops every key absent from Mermaid's default config
  (`src/config_keys.rs`, written by `node config_keys.js ../../src/config_keys.rs`).
