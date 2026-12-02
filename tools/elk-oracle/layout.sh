#!/bin/bash
# Lays out ELK JSON graphs (one per line on stdin) with ELK Java, one result per line on stdout.
here=$(cd "$(dirname "$0")" && pwd)
exec java -cp "$here/build:$here/lib/*" Run
