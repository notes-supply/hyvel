#!/usr/bin/env bash
# android/check.sh APK: whether an APK is one that phones and the updater inside the app people have take. `build.sh` asks it of each it
# makes, and `mise run release:public` of the one that was signed.
set -euo pipefail
apk=$(realpath "$1"); cd "$(dirname "$0")"; . ./env.sh
stop() { echo "STOP: $apk: $*" >&2; exit 1; }
about=$("$tools/aapt2" dump badging "$apk"); has=$("$tools/aapt2" dump xmltree --file AndroidManifest.xml "$apk" | grep -oP '(name|authorities)\(0x[0-9a-f]+\)="\K[^"]+' | sort -u)
# The one beside has an id that says spike, as it was first called: an installed one must keep updating.
grep -q "^package: name='supply.notes.hyvel.spike'" <<< "$about" && own='s/^supply\.notes\.devkeyboard\.dev/supply.notes.hyvel.spike/' || own=
while read -r name; do grep -qxF "$(sed "$own" <<< "$name")" <<< "$has" || stop "no $name"; done < <(grep -v '^#' names.txt)
[ "$own" ] || grep -q "^package: name='supply.notes.devkeyboard.dev'" <<< "$about" || stop "another application id"
grep -q "^minSdkVersion:'31'$" <<< "$about" || stop "another minimum Android version"
for file in assets/licenses/NOTICES.txt assets/release.md classes.dex; do unzip -l "$apk" "$file" > /dev/null || stop "no $file"; done
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT; unzip -q "$apk" 'lib/*' 'assets/*' classes.dex -d "$work"
"$tools/dexdump" -d "$work/classes.dex" | python3 -I apis.py "${jar%/*}/data/api-versions.xml" || stop "not for the oldest Android it says it is for"
# The updater refuses more than 256 MB.
size=$(stat -c %s "$apk"); [ "$size" -le $((256 << 20)) ] || stop "$size bytes"
# Blood makes nothing for other chips yet. Android would take a library of the wrong one, or do without, and Hyvel then crash.
libs=$(unzip -Z1 "$apk" 'lib/*' | sort | xargs); [ "$libs" = "$(printf 'lib/arm64-v8a/lib%s.so ' hyvel speech tiny whistle | xargs)" ] || stop "other libraries: $libs"
# What each part may take in the APK, so that it can't grow unnoticed. Raise one only for something worth its size, and say so then.
# The library of the one beside is built in a hurry. The official build alone has GIPHY's key, so one for people without it leaves room for that.
while read -r most part; do
    now=$(unzip -v "$apk" | awk -v part="$part" '$8 ~ "^" part { n += $3 } END { print n + 0 }')
    [ "$now" -le "$most" ] || stop "$part takes $now bytes, and may take $most"
done <<END
$([ "$own" ] && [ -z "${people:-}" ] && echo 4600000 || echo 3625000) lib/arm64-v8a/libhyvel.so
2050000 lib/arm64-v8a/libspeech.so
650000 lib/arm64-v8a/libwhistle.so
386000 lib/arm64-v8a/libtiny.so
850000 assets/typing/
350000 assets/(emoji|licenses|release|vocabulary|giphy)
$([ "${people:-}" ] && [ -z "${HYVEL_GIPHY_API_KEY:-}" ] && echo 151900 || echo 152000) classes.dex
END
# Android maps libraries straight from the APK, also on phones with pages of 16 KB.
"$tools/zipalign" -c -P 16 4 "$apk" || stop "not aligned"
twice=$(find "$work/assets" -type f -exec sha256sum {} + | grep -F "$(grep -o '[0-9a-f]\{64\}' ../config/files.blood)" || true); [ -z "$twice" ] || stop "what is fetched lies in it too: $(sed 's/.*assets/assets/' <<< "$twice" | xargs)"
packed=$(unzip -Zl "$apk" 'lib/*' | awk '/\.so$/ && !/ stor / { print $NF }'); [ -z "$packed" ] || stop "compressed: $packed"
for lib in "$work"/lib/*/*.so; do
    pages=$("$llvm/llvm-readelf" -lW "$lib" | awk '$1 == "LOAD" { print $NF }'); [ "$pages" ] || stop "$(basename "$lib") has nothing to load"
    for page in $pages; do ((page >= 16384)) || stop "$(basename "$lib") is made for pages of $((page)) bytes"; done
done
echo "$size bytes $apk: $(sed -n "s/^package: name='\([^']*\)' versionCode='\([^']*\)' versionName='\([^']*\)'.*/\1 \3, build \2/p" <<< "$about")"
