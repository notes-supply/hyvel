#!/usr/bin/env bash
# tools/speed/run.sh [ROUNDS]: how fast `typing` answers a key, beside the same engine in Rust. Both are asked the same
# recorded requests (`tools/parity/parity.sh record` makes them), in turn on one core, and must give the recorded answers.
#
#   rust, shipped    ../crates as Hyvel ships them: opt-level 3, thin LTO, one codegen unit, any x86-64
#   rust             the same settings with Blood's algorithm (`rival/rival.patch`), trimmed as hard as Blood was
#   rust, same CPU   that for Blood's default CPU; "checked" also stops at an overflow, as Blood does
#   blood            `blood build`; "full LTO" adds `--lto full`
#
# Times are the best of ROUNDS (10) for each request, of every 10th; instructions are callgrind's, of every 60th.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../.." && pwd); out=$root/target/speed-run; mkdir -p "$out"
# copy NAME PATCH: a copy of the Rust crates with the patch and the program that asks them.
copy() {
    rm -rf "$out/$1"; mkdir -p "$out/$1"
    cp -r "$root"/{crates,Cargo.toml,Cargo.lock,rust-toolchain.toml} "$out/$1"; ln -s ../../../{android,third_party,licenses} "$out/$1"
    patch -s -p1 -d "$out/$1" < "$here/rival/$2.patch"
    mkdir -p "$out/$1/crates/core/src/bin"; cp "$here/rival/main.rs" "$out/$1/crates/core/src/bin/rival.rs"
}
# rust NAME COPY RUSTFLAGS: builds it twice, as it is timed and counting what it allocates.
rust() {
    local flags=(--release --locked --offline -p hyvel-core --bin rival); export CARGO_TARGET_DIR=$out/build-$1 RUSTFLAGS=$3
    (cd "$out/$2" && flock "${CARGO_LOCK:-$out/cargo.lock}" env CARGO_BUILD_JOBS=6 sh -c '
        cargo rustc -q "$@" && cp "$CARGO_TARGET_DIR/release/rival" "$0" && cargo rustc -q "$@" -- --cfg count && cp "$CARGO_TARGET_DIR/release/rival" "$0.count"' "$out/$1.bin" "${flags[@]}")
    unset CARGO_TARGET_DIR RUSTFLAGS
}
copy old harness; copy new rival
rust rust-shipped old ""; rust rust new ""; rust rust-same-cpu new "-C target-cpu=x86-64-v3"
rust rust-checked new "-C target-cpu=x86-64-v3 -C overflow-checks=yes"
cd "$root/blood"
BLOOD_JOBS=4 blood build speed.main --symbols -o "$out/blood.bin"; BLOOD_JOBS=4 blood build speed.main --symbols --lto full -o "$out/blood-full-lto.bin"
exec python3 "$here/table.py" "$out" "$root" "${1:-10}" rust-shipped rust rust-same-cpu rust-checked blood blood-full-lto
