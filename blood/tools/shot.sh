#!/usr/bin/env bash
# tools/shot.sh NAME...: draws scenes from shot/shot.blood as the phone does, to tools/out/NAME.png.
set -euo pipefail
cd "$(dirname "$0")/.."; mkdir -p tools/out
blood build --dev shot -o tools/out/shot >/dev/null
for name in "$@"; do tools/out/shot "$name" "tools/out/$name.list"; done
android/test.sh shots "$*" >/dev/null
for name in "$@"; do rm -f -- "tools/out/$name.list"; done
printf 'tools/out/%s.png\n' "$@"
