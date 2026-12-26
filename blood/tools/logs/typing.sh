#!/usr/bin/env bash
# tools/logs/typing.sh [SEQUENCES] [SEED]: the same typing on the keys of the old keyboard and of this one, both with the
# shipped models and their typing logs on, and what the two logs say of it, sorted by why they differ. It fails if anything
# is unexplained.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$PWD/tools/out/logs; mkdir -p "$out"
(cd rig/old && flock "${CARGO_LOCK:-$out/cargo.lock}" env CARGO_BUILD_JOBS=6 cargo build --release --offline --quiet)
python3 tools/logs/type.py "${1:-1000}" "${2:-1}" >"$out/script"
rig/old/target/release/old-field record ../android/app/src/main/assets/typing "$out/script" >"$out/typed.old"
rm -f "$out/typed.new"
LOG_SCRIPT=$out/script LOG_OUT=$out/typed.new BLOOD_JOBS=${BLOOD_JOBS:-4} blood test keyboard -k "a script is played" --release --timeout 600 >"$out/played" 2>&1 || { tail -20 "$out/played"; exit 1; }
python3 tools/logs/recorded.py "$out/typed.old" "$out/typed.new"
