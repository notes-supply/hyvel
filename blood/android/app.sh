#!/usr/bin/env bash
# android/app.sh FOLDER MANIFEST SDK: all of the app but its code, from FOLDER/assets, as FOLDER/app.apk for that Android; and the
# Java that only a build knows in FOLDER/gen.
set -euo pipefail
to=$(realpath "$1") says=$(realpath "$2"); cd "$(dirname "$0")"; . ./env.sh; mkdir -p "$to/gen"
# Ships in the APK, so it is never a server's key or a person's.
giphy=${HYVEL_GIPHY_API_KEY:-}
[[ $giphy =~ ^([A-Za-z0-9_-]{8,128})?$ ]] || { echo "HYVEL_GIPHY_API_KEY isn't a GIPHY client key" >&2; exit 1; }
echo "package supply.notes.hyvel; final class Giphy { static final String KEY = \"$giphy\"; }" > "$to/gen/Giphy.java"
"$tools/aapt2" compile --dir res -o "$to/res.zip"
"$tools/aapt2" link -o "$to/app.apk" -I "$jar" --manifest "$says" --java "$to/gen" --custom-package supply.notes.hyvel \
    --min-sdk-version 31 --target-sdk-version "$3" -0 pressed -0 bin -A "$to/assets" "$to/res.zip"
