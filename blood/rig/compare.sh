#!/usr/bin/env bash
# rig/compare.sh [SEQUENCES] [SEED]: runs the scripts and random sequences through the old session and through `edit`.
# The summary goes to the terminal, every difference to rig/out/differences.txt.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p rig/out
(cd rig/old && flock "${CARGO_LOCK:-../out/cargo.lock}" env CARGO_BUILD_JOBS=6 cargo build --release --offline --quiet)
rig/old/target/release/old-field rig/scripts.txt "${1:-20000}" "${2:-1}" > rig/out/trace.tsv
BLOOD_JOBS=${BLOOD_JOBS:-4} blood build rig.main -o rig/out/replay
rig/out/replay rig/out/trace.tsv rig/words.tsv > rig/out/differences.txt
