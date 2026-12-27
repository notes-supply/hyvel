#!/usr/bin/env bash
# tools/shot.sh NAME...: draws scenes from shot/shot.blood as the phone does, to tools/out/NAME.png.
set -euo pipefail
cd "$(dirname "$0")/.."; mkdir -p tools/out
blood build --dev shot -o tools/out/shot >/dev/null
for name in "$@"; do tools/out/shot "$name" "tools/out/$name.list"; done
said=$(android/test.sh shots "$*" 2>&1) || { grep -A9 -E "^There w|error" <<<"$said"; exit 1; }
rm -f tools/out/*.list; printf 'tools/out/%s.png\n' "$@"
