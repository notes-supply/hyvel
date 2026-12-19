#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

BASELINE=87978 # build 76, measured by this script
TARGET=$((BASELINE / 2))

total=$(tokei -o json -t Rust,Java,Kotlin,C,C++,"C Header",Python,Shell,TOML \
    -e third_party -e target -e build -e '*.hextm' . |
    python3 -I -c 'import json, sys; d = json.load(sys.stdin); print(sum(v["code"] for k, v in d.items() if k != "Total"))')

printf 'code lines: %d (baseline %d, target %d, %d%% of baseline)\n' \
    "$total" "$BASELINE" "$TARGET" $((total * 100 / BASELINE))
if [[ ${1:-} == --check && $total -gt $TARGET ]]; then
    echo "over budget by $((total - TARGET)) lines" >&2
    exit 1
fi
