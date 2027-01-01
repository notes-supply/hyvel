#!/usr/bin/env bash
# android/assets.sh FOLDER: everything the app reads that isn't code. Beside it, in `pressed`, is what the phone fetches instead:
# every language but English.
set -euo pipefail
. "$(dirname "$0")/env.sh"; to=$(realpath -m "$1") made=$(realpath -m "$1/../pressed"); cd "$(dirname "$0")/.."; mkdir -p "$to"/{licenses,typing} "$made"
python3 -I android/notices.py > "$to/licenses/NOTICES.txt"
cp ../data/{vocabulary-format.txt,giphy.png} "$to/"
blood build pack.main --release -o "$made/pack"
key=$( (sha256sum android/assets.sh ../data/typing/*; sha256sum < "$made/pack") | sha256sum | cut -d' ' -f1)
press() { "$made/pack" ../data/typing "$1"; }
cached "$cache/pressed/$key" press
"$made/pack" ../data/emoji.tsv "$to/emoji.bin"
rm "$made/pack"
rm -f "$made"/*.pressed
cp "$cache/pressed/$key"/*.pressed "$made/"
tools/files.sh check "$made"
cp "$made/en.pressed" "$to/typing/"
cp "../releases/$version.md" "$to/release.md"
