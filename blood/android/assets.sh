#!/usr/bin/env bash
# android/assets.sh FOLDER: everything the app reads that isn't code. Beside it, in `pressed`, is what the phone fetches instead:
# every language but English.
set -euo pipefail
. "$(dirname "$0")/env.sh"; to=$(realpath -m "$1") made=$(realpath -m "$1/../pressed"); cd "$(dirname "$0")/.."; mkdir -p "$to"/{fonts,licenses,typing} "$made"
python3 -I android/notices.py > "$to/licenses/NOTICES.txt"
cp android/inter.ttf "$to/fonts/"; cp ../data/{emoji.tsv,vocabulary-format.txt,giphy.png} "$to/"
blood run --release pack.main -- ../data/typing "$made"; tools/files.sh check "$made"; cp "$made/en.pressed" "$to/typing/"
cp "../releases/$version.md" "$to/release.md"
