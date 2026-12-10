#!/bin/sh
# Bundles Mermaid 12.4.1's `layout: layered` engine (TypeScript sources) into
# a node module. Usage: build.sh /tmp/mermaid /tmp/layered.mjs
set -e
here=$(dirname "$0")
sed "s#MERMAID#$1#" "$here/entry.mjs" > "$2.entry.mjs"
npx --yes esbuild@0.28 "$2.entry.mjs" --bundle --format=esm --platform=node --outfile="$2" --log-level=warning
rm "$2.entry.mjs"
