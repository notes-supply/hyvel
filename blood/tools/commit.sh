#!/usr/bin/env bash
# tools/commit.sh MESSAGE: commits everything here, once every check has passed. Nothing else should commit.
set -euo pipefail
cd "$(dirname "$0")/.."
message=${1:?commit message required}
. android/env.sh
out=android/out/commit
mkdir -p "$out"
exec 8>"$out/lock"; flock 8
logs=$(mktemp -d); trap 'rm -rf "$logs"' EXIT
quiet() {
    local log=$logs/$1
    shift
    if "$@" >"$log" 2>&1; then return; fi
    if [[ $log == "$logs/apk" ]]; then tail -n 40 "$log" >&2; else cat "$log" >&2; fi
    echo "STOP: ${log##*/}" >&2
    return 1
}
inputs() { python3 -I android/test/inputs.py commit "$version" "$tools" "$jar"; }
before=$(inputs)
read -r tests apk <<< "$before"
quiet check tools/check.sh

skip=()
if [[ ! ${BLOOD_NO_VERDICT_CACHE:-} && ! ${HYVEL_RETEST:-} && -f $out/tests && $(<"$out/tests") == "$tests" ]]; then
    skip=(--skip-tag hosted --skip-tag timing)
fi
rm -f "$out/tests"
quiet tests env -u BLOOD_DB ${HYVEL_RETEST:+BLOOD_NO_VERDICT_CACHE=1} blood --slot verify test "${skip[@]}" &
pids=("$!")
if [[ ${HYVEL_RETEST:-} || ! -s android/out/hyvel.apk || ! -f $out/apk || $(<"$out/apk") != "$apk $(sha256sum android/out/hyvel.apk)" ]]; then
    rm -f "$out/apk"
    slot=$(printf %s "$PWD" | sha256sum | cut -d' ' -f1)
    quiet apk env BLOOD_DB="$cache/commit/$slot" android/build.sh &
    pids+=("$!")
fi
quiet android android/test.sh &
pids+=("$!")
failed=0
for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
(( failed == 0 )) || exit 1
[[ "$before" == "$(inputs)" ]] || { echo "STOP: inputs changed during checks" >&2; exit 1; }
echo "$tests" > "$out/tests.new"; mv "$out/tests.new" "$out/tests"
built=$(sha256sum android/out/hyvel.apk)
echo "$apk $built" > "$out/apk.new"; mv "$out/apk.new" "$out/apk"
git add -A -- :/ && git commit -q -m "$message" && git log --oneline -1
