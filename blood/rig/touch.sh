#!/usr/bin/env bash
# rig/touch.sh: what a key costs, without and with a typing log, the same touches with the same models on the new keyboard and on the old one's Rust.
# The old one's Java, which reads the JSON and draws, isn't measured.
set -euo pipefail
cd "$(dirname "$0")/.."; mkdir -p rig/out
line=$(sed -n 's/^const SAID: str = "\(.*\)"/\1/p' keyboard/speed_tests.blood)
(cd rig/old && flock "${CARGO_LOCK:-../out/cargo.lock}" env CARGO_BUILD_JOBS=6 cargo build --release --offline --quiet)
rig/old/target/release/old-field touches ../android/app/src/main/assets/typing "$line"
# One after the other, or they slow each other down.
for what in "key costs" "swipe costs"; do BLOOD_JOBS=${BLOOD_JOBS:-4} blood test keyboard -k "$what" --release --show-output 2>&1 | grep '^new'; done
