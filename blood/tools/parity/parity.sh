#!/usr/bin/env bash
# tools/parity/parity.sh [record]: asks Blood's `typing` and `convert` everything the recorder asked the old core, tells
# `Touch` what adaptive touch was told, and counts what differs. Nothing is left out of Rust's answers. Costs and times are
# compared too. `record` first asks Rust again, which takes half an hour; `ONLY=packs` does the parts whose names start
# like that. It builds a copy of ../crates in ../target with `oracle.patch` and `record.rs`, so the old crates stay as they are.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../.." && pwd); target=$root/target; oracle=$target/oracle
export CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR="$target/oracle-build"
gate() { (cd "$oracle" && cargo test -q -p hyvel-core --release --locked --offline "typing_gate::$1" -- "${@:2}" --nocapture); }
if [ "${1:-}" = record ] || [ ! -e "$target/parity/swipe-de-fr-it.tsv" ]; then
    rm -rf "$oracle"; mkdir -p "$oracle"
    cp -r "$root"/{crates,Cargo.toml,Cargo.lock,rust-toolchain.toml} "$oracle"
    ln -s ../../android ../../third_party ../../licenses "$oracle"
    patch -s -p0 -d "$oracle" < "$here/oracle.patch"
    cp "$here/record.rs" "$oracle/crates/core/src/typing/"
    # The lock is for building only: the recording then runs alone for minutes.
    (cd "$oracle" && flock "${CARGO_LOCK:-$target/cargo.lock}" cargo test -q -p hyvel-core --release --locked --offline --no-run)
    gate record --ignored
fi
cd "$root/blood"; export BLOOD_JOBS=4
for entry in replay.main replay.readings.main pack.main; do blood build "$entry" -o "$target/$entry"; done
at() { printf "$target/parity/%s.tsv " "$@"; }
models=$root/android/app/src/main/assets/typing; status=0
mkdir -p "$target/pressed"; "$target/pack.main" "$models" "$target/pressed"
for code in ja zh; do
    "$target/pack.main" "$target/pressed/$code.pressed" "$target/$code.words"
    "$target/replay.readings.main" "$target/parity/$code.tsv" "$target/$code.words" || status=1
done
"$target/replay.main" "$models" en,sv $(at marks critical en sv en-missed sv-missed en-alone sv-alone hasty uncorrected shouted curly unspaced over-bar refused rules \
    spelled-en spelled-en-GB packs packs-en packs-uk packs-slang packs-nl packs-nl-few touch touch-split touch-old \
    swipe-en swipe-sv swipe-en-alone swipe-sv-alone swipe-rough swipe-split swipe-rules swipe-scribble swipe-uk swipe-us swipe-uk-sv) || status=1
"$target/replay.main" "$models" en,sv,de,es,fr,it,nb,pt $(at de-shouted de es fr it nb pt de-fr-it nb-sv-es \
    swipe-de swipe-es swipe-fr swipe-it swipe-nb swipe-pt swipe-de-fr-it) || status=1
exit $status
