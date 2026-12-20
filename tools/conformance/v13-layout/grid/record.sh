#!/bin/sh
# Records every call of the `grid` layout plugin (@mermaid-js/layout-grid) that Mermaid 13.0.0
# makes while rendering the fixture corpus, plus seeded random graphs, and writes
# tests/fixtures/v13-layout/grid.txt (see ../README.md for the line format).
#
# usage: tools/conformance/v13-layout/grid/record.sh [WORK_DIR]
# Needs `npm install` in tools/conformance/v13 first. WORK_DIR (default
# /tmp/oxmaid-v13-grid) receives a patched copy of the oracle's node_modules,
# calls.jsonl and full/ (canonical outputs for debugging).
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
W=${1:-/tmp/oxmaid-v13-grid}
mkdir -p "$W"
rm -rf "$W/node_modules"
cp -r "$ROOT/tools/conformance/v13/node_modules" "$W/node_modules"
cp "$ROOT/tools/conformance/v13/package.json" "$W/package.json"
D=$W/node_modules/@mermaid-js/layout-grid/dist
cp "$HERE/../rec.mjs" "$D/rec.mjs"
# Wraps the engine so that each call also records its warnings, and its `grid` config section.
sed -i "1i import './rec.mjs';" "$D/engine.js"
sed -i 's/^export const grid = (graph, ctx) => layoutGrid(graph, ctx);/export const grid = (graph, ctx) => globalThis.__rec("grid", (g, c) => { const warns = []; const model = layoutGrid(g, { ...c, warn: (w) => { warns.push(w); c?.warn?.(w); } }); return { model, warns }; }, 1, (c) => ({ grid: c?.config?.grid }))(graph, ctx).model;/' "$D/engine.js"
grep -q '__rec("grid"' "$D/engine.js" || { echo "patch failed: $D/engine.js" >&2; exit 1; }
cp "$HERE/../run.mjs" "$W/run.mjs"
cp "$HERE/random.mjs" "$W/random-grid.mjs"
rm -f "$W/calls.jsonl"
# The Mermaid 12 corpus and the Mermaid 13 grid cases.
(cd "$W" && REC_OUT="$W/calls.jsonl" FIXTURES="$ROOT/tests/fixtures/svg" TZ=UTC node run.mjs)
mkdir -p "$W/svg13"
cp "$ROOT/tests/fixtures/svg13/grid.txt" "$W/svg13/grid13.txt"
(cd "$W" && REC_OUT="$W/calls.jsonl" FIXTURES="$W/svg13" TZ=UTC node run.mjs)
(cd "$W" && REC_OUT="$W/calls.jsonl" node random-grid.mjs)
node "$HERE/fixtures.mjs" "$W/calls.jsonl" "$ROOT/tests/fixtures/v13-layout" --full "$W/full"
wc -l "$W/calls.jsonl" "$ROOT/tests/fixtures/v13-layout/grid.txt"
