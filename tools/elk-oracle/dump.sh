#!/bin/bash
# Step oracle for one ELK JSON graph: dump.sh input.json outdir
# Needs `mvn -q dependency:copy-dependencies -DoutputDirectory=lib` and
# `javac -d build -cp 'lib/*' src/*.java` once (see README.md).
here=$(cd "$(dirname "$0")" && pwd)
exec java --add-opens java.base/java.util=ALL-UNNAMED --add-opens java.base/java.util.concurrent.atomic=ALL-UNNAMED \
  -cp "$here/build:$here/lib/*" Dump "$1" "$2"
