#!/usr/bin/env bash
# tools/logs/run.sh [LOGS] [SEED]: reads the demo session and random logs, LOGS of every kind, with the old core and with
# `dataset`, for the reading view and for hex, and says what differs and why. It fails if anything is unexplained.
set -euo pipefail
cd "$(dirname "$0")/../.."
n=${1:-500} seed=${2:-1} out=tools/out/logs bad=0
mkdir -p "$out"
flock "${CARGO_LOCK:-$out/cargo.lock}" env CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR="$PWD/tools/out/cargo" cargo build --release --offline --quiet --manifest-path tools/logs/old/Cargo.toml
BLOOD_JOBS=${BLOOD_JOBS:-4} blood build logs.main --release -o "$out/new" >/dev/null
both() { # WHAT LOG [WORDS]
    tools/out/cargo/release/old-logs "$@" >"$2.old"; "$out/new" "$@" >"$2.new"
    python3 tools/logs/compare.py "$2" "$2.old" "$2.new" || bad=1
}
{
    printf '%%\n{"type":"segment","schema":"hyvel.personal-dataset","schema_version":6,"epoch":1,"created_wall_ms":1791326124375,"created_elapsed_ms":344741304,"app":{"version":"1","version_code":1},"device":{"manufacturer":"Synthetic","model":"Demo","android_api":36},"display":{"density":2.5,"width_px":2200,"height_px":2200}}\n'
    cat ../android/app/src/test/resources/agent-log-demo-records.jsonl
} >"$out/demo"
for what in reading hex; do
    echo "== $what: the demo session"; both $what "$out/demo"
    for kind in whole old cut damaged; do
        python3 tools/logs/make.py "$n" "$seed" $kind >"$out/$kind"
        echo "== $what: $n $kind, $(du -h "$out/$kind" | cut -f1)"; both $what "$out/$kind"
    done
done
echo "== hex: 60 personal vocabularies"
for i in $(seq 60); do python3 tools/logs/make.py words $((seed + i)) >"$out/words.json"; both hex "$out/demo" "$out/words.json" 2>/dev/null; done | sort | uniq -c
exit $bad
