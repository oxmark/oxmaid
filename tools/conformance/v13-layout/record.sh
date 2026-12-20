#!/bin/sh
# Records every layout-engine call Mermaid 13.0.0 makes while rendering the
# fixture corpus, then writes the replay fixtures.
#
# usage: tools/conformance/v13-layout/record.sh [WORK_DIR]
# Needs `npm install` in tools/conformance/v13 first. WORK_DIR (default
# /tmp/oxmaid-v13-layout) receives a patched copy of the oracle's
# node_modules, calls.jsonl and full/ (canonical outputs for debugging).
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
W=${1:-/tmp/oxmaid-v13-layout}
mkdir -p "$W"
rm -rf "$W/node_modules"
cp -r "$ROOT/tools/conformance/v13/node_modules" "$W/node_modules"
cp "$ROOT/tools/conformance/v13/package.json" "$W/package.json"
D=$W/node_modules/@mermaid-js/core/dist/layout
cp "$HERE/rec.mjs" "$D/rec.mjs"
# Wraps each engine's export in globalThis.__rec (see rec.mjs).
p() { # file, sed expression
  grep -q "__rec(" "$1" && return 0
  sed -i "1i import '../rec.mjs';" "$1"
  sed -i "$2" "$1"
  grep -q "__rec(" "$1" || { echo "patch failed: $1" >&2; exit 1; }
}
p "$D/layered/index.js" 's/^export const layered = (graph, ctx) => {/export const layered = (...a) => globalThis.__rec("layered", __layered)(...a);\nconst __layered = (graph, ctx) => {/'
p "$D/tree/index.js" 's/^export const tree = (graph) => layoutTree(graph);/export const tree = (graph) => globalThis.__rec("tree", layoutTree)(graph);/'
p "$D/compass/index.js" 's/^const layout = (graph) => layoutCompass(graph);/const layout = (graph) => globalThis.__rec("compass", layoutCompass)(graph);/'
p "$D/swimlane/index.js" 's/^export const swimlane = (graph, ctx) => swimlaneLayout(graph, ctx?.config?.swimlane);/export const swimlane = (graph, ctx) => globalThis.__rec("swimlane", swimlaneLayout, 2)(graph, ctx?.config?.swimlane);/'
p "$D/layered/sides.js" 's/^export function honourSides(graph, model) {/export function honourSides(...a) { return globalThis.__rec("sides", __honourSides, 2)(...a); }\nfunction __honourSides(graph, model) {/'
p "$D/hops/hops.js" 's/^export function hopPaths(paths, style) {/export function hopPaths(...a) { return globalThis.__rec("hops", __hopPaths, 2)(...a); }\nfunction __hopPaths(paths, style) {/'
cp "$HERE/run.mjs" "$W/run.mjs"
rm -f "$W/calls.jsonl"
(cd "$W" && REC_OUT="$W/calls.jsonl" FIXTURES="$ROOT/tests/fixtures/svg" TZ=UTC node run.mjs)
# The Mermaid 13 corpus's swimlane cases (the v12 corpus has few that reach the engine).
(cd "$W" && REC_OUT="$W/calls.jsonl" FIXTURES="$ROOT/tests/fixtures/svg13" CASE_PREFIX=v13- TZ=UTC node run.mjs swimlane)
cp "$HERE/random.mjs" "$W/random.mjs"
(cd "$W" && REC_OUT="$W/calls.jsonl" node random.mjs)
node "$HERE/fixtures.mjs" "$W/calls.jsonl" "$ROOT/tests/fixtures/v13-layout" --full "$W/full"
wc -l "$W/calls.jsonl"
