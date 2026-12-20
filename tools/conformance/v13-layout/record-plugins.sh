#!/bin/sh
# Records the plugin layout engines' calls (layout-elk's `elkEngine`, layout-tidy-tree's
# `tidyTreeEngine`) while Mermaid 13.0.0 renders the fixture corpus, plus the raw elkjs
# graphs (`layoutSync` in and out, `elkjs.jsonl`, for debugging), then writes the fixtures
# `tests/fixtures/v13-layout/{elk,tidy}.txt`.
#
# usage: tools/conformance/v13-layout/record-plugins.sh [WORK_DIR] [types...]
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
W=${1:-/tmp/oxmaid-v13-plugins}
[ $# -gt 0 ] && shift
mkdir -p "$W"
rm -rf "$W/node_modules"
cp -r "$ROOT/tools/conformance/v13/node_modules" "$W/node_modules"
cp "$ROOT/tools/conformance/v13/package.json" "$W/package.json"
M=$W/node_modules/@mermaid-js
cp "$HERE/rec.mjs" "$M/layout-elk/dist/rec.mjs"
cp "$HERE/rec.mjs" "$M/layout-tidy-tree/dist/rec.mjs"
A=$M/layout-elk/dist/adapter.js
sed -i "1i import './rec.mjs';" "$A"
sed -i 's/^export function elkEngine(algorithm) {/export function elkEngine(algorithm) { const __e = __elkEngine(algorithm); return (g, c) => globalThis.__rec("elk", (gg, cc) => __e(gg, cc), 1, (cc) => ({ algorithm, elk: elkConfigOf(cc?.config) }))(g, c); }\nfunction __elkEngine(algorithm) {/' "$A"
grep -q '__elkEngine' "$A" || { echo "patch failed: $A" >&2; exit 1; }
S=$M/layout-elk/dist/sync.js
sed -i "1i import { appendFileSync as __append } from 'node:fs';" "$S"
sed -i 's/^export function layoutSync(graph, options = {}) {/export function layoutSync(graph, options = {}) { const __in = JSON.stringify(graph); const __r = __layoutSync(graph, options); if (process.env.ELK_OUT) __append(process.env.ELK_OUT, JSON.stringify({ case: globalThis.__recCase, in: JSON.parse(__in), out: graph }) + "\\n"); return __r; }\nfunction __layoutSync(graph, options = {}) {/' "$S"
grep -q '__layoutSync' "$S" || { echo "patch failed: $S" >&2; exit 1; }
T=$M/layout-tidy-tree/dist/engine.js
sed -i "1i import './rec.mjs';" "$T"
sed -i 's/^export const tidyTreeEngine = (graph, ctx) => {/export const tidyTreeEngine = (g, c) => globalThis.__rec("tidy", __tidy, 1, (cc) => ({ orientation: cc?.config?.tidyTree?.orientation }))(g, c);\nconst __tidy = (graph, ctx) => {/' "$T"
grep -q '__tidy' "$T" || { echo "patch failed: $T" >&2; exit 1; }
cp "$HERE/run.mjs" "$W/run.mjs"
rm -f "$W/calls.jsonl" "$W/elkjs.jsonl"
(cd "$W" && REC_OUT="$W/calls.jsonl" ELK_OUT="$W/elkjs.jsonl" FIXTURES="$ROOT/tests/fixtures/svg" TZ=UTC node run.mjs "$@")
if [ -f "$HERE/random-plugins.mjs" ]; then
  cp "$HERE/random-plugins.mjs" "$W/random-plugins.mjs"
  (cd "$W" && REC_OUT="$W/calls.jsonl" node random-plugins.mjs)
fi
node "$HERE/fixtures.mjs" "$W/calls.jsonl" "$W/fixtures" --full "$W/full"
wc -l "$W/calls.jsonl"
