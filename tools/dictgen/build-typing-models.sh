#!/usr/bin/env bash
# Build the Swedish typing model in Hex's HXTM v3 format and its validity
# list (android/app/src/main/assets/typing/sv.hextm, sv.valid), then list
# every file of that folder in its SHA256SUMS.
#   ./fetch-data.sh && ./build-typing-models.sh [out-dir]
set -euo pipefail
cd "$(dirname "$0")"
OUT=${1:-../../android/app/src/main/assets/typing}
./fetch-data.sh --verify >/dev/null
cargo build -q --release --locked --offline --bin hextm
./target/release/hextm "$OUT"
(
  cd "$OUT"
  find . -maxdepth 1 -type f ! -name 'SHA256SUMS*' -printf '%f\n' | LC_ALL=C sort | xargs sha256sum
) > "$OUT/SHA256SUMS.tmp"
mv "$OUT/SHA256SUMS.tmp" "$OUT/SHA256SUMS"
cat "$OUT/SHA256SUMS"
