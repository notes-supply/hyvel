#!/usr/bin/env bash
# tools/shot.sh NAME...: renders scenes from shot/shot.blood to tools/out/NAME.png.
set -euo pipefail
cd "$(dirname "$0")/.."; mkdir -p tools/out
for name in "$@"; do
    blood run --dev shot -- "$name" "tools/out/$name.list"
    java -Djava.awt.headless=true tools/Shot.java "tools/out/$name.list" "tools/out/$name.png"
    rm "tools/out/$name.list"; echo "tools/out/$name.png"
done
