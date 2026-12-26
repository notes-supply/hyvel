#!/usr/bin/env bash
# Asks the old core and the board the same questions and prints where they differ: run.sh [keys] [fingers] [speed]. Needs the old crates beside `blood/`.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=tools/out/compare; mkdir -p "$out"
export CARGO_TARGET_DIR=$PWD/tools/out/cargo
cargo build --release --offline --quiet --manifest-path tools/compare/old/Cargo.toml
blood build --release compare.main -o "$out/new" >/dev/null
for what in "${@:-keys fingers}"; do for w in $what; do
    python3 tools/compare/ask.py "$w" > "$out/$w"
    "$CARGO_TARGET_DIR/release/old-keys" < "$out/$w" > "$out/$w.old"
    "$out/new" < "$out/$w" > "$out/$w.new"
    if [ "$w" = speed ]; then paste "$out/$w.old" "$out/$w.new" | awk 'NR == 1 { print "microseconds: old, new" } NR > 1 { print $1, $2, $4 }'; continue; fi
    echo "$w:"; python3 tools/compare/ask.py diff "$out/$w.old" "$out/$w.new" || true
done; done
