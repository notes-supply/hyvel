#!/usr/bin/env bash
# tools/commit.sh MESSAGE: commits everything here, once every check has passed. Nothing else should commit.
set -euo pipefail
cd "$(dirname "$0")/.."
quiet() { local log; log=$(mktemp); if "$@" >"$log" 2>&1; then rm "$log"; else tail -40 "$log"; echo "STOP: $*" >&2; exit 1; fi; }
quiet tools/check.sh
quiet blood test
quiet android/build.sh
quiet android/test.sh
git add -A . && git commit -q -m "$1" && git log --oneline -1
