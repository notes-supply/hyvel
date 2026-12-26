#!/usr/bin/env bash
# android/assets.sh FOLDER: everything the app reads that isn't code, gathered from the old app and the release notes. Beside it, in
# `pressed`, is what the phone fetches instead: every language but English.
set -euo pipefail
. "$(dirname "$0")/env.sh"; to=$(realpath -m "$1") made=$(realpath -m "$1/../pressed"); cd "$(dirname "$0")/../../android/app/src/main"; mkdir -p "$to"/{fonts,licenses,typing} "$made"
python3 -I ../../../../blood/android/notices.py > "$to/licenses/NOTICES.txt"
cp ../../../../blood/android/inter.ttf "$to/fonts/"; cp assets/emoji.tsv "$to/"
# Our button for it has another name than the old app gave it.
grep -q 'Restore previous import opens' assets/vocabulary-format.txt; sed 's/Restore previous import opens/“Undo the last import…” opens/' assets/vocabulary-format.txt > "$to/vocabulary-format.txt"
typing=$PWD/assets/typing; (cd ../../../../blood && blood run --release pack.main -- "$typing" "$made" && tools/files.sh check "$made"); cp "$made/en.pressed" "$to/typing/"
cp res/drawable-nodpi/powered_by_giphy.png "$to/giphy.png"
cp "../../../../releases/$version.md" "$to/release.md"
