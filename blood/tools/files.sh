#!/usr/bin/env bash
# What of the languages is fetched, and so isn't in the APK: everything that `pack` makes but English.
#   tools/files.sh                 makes it, for a commit of its own: android/out/files/languages/CODE-DIGEST8.pressed. Prints its rows of
#                                  `config.FILES`. Push that folder as `files/languages`, and put the commit in `config/files.blood`.
#   tools/files.sh check FOLDER    fails when the table has something else than FOLDER, where `pack` wrote
set -euo pipefail
cd "$(dirname "$0")/.."
rows() { for f in "$1"/*.pressed; do [ "$(basename "$f")" = en.pressed ] || printf 'File { name: "%s", size: %d, digest: "%s" }\n' "$(basename "$f")" "$(stat -c %s "$f")" "$(sha256sum < "$f" | cut -c1-64)"; done; }
if [ "${1:-}" = check ]; then
    diff <(sed -n 's/^ *\(File { name: "[^"]*\.pressed".*\)$/\1/p' config/files.blood) <(rows "$2") >&2 || { echo "STOP: config/files.blood (<) isn't what pack makes (>). tools/files.sh makes files to push, and their rows" >&2; exit 1; }
    exit
fi
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT; to=android/out/files/languages; rm -rf "$to"; mkdir -p "$to"
blood run --release pack.main -- "$PWD/../android/app/src/main/assets/typing" "$work" >&2
rows "$work" | tee "$work/rows" | sed 's/^/    /'
while IFS='"' read -r _ name _ digest _; do cp "$work/$name" "$to/${name%.pressed}-${digest:0:8}.pressed"; done < "$work/rows"
