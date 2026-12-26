#!/usr/bin/env bash
# android/app.sh FOLDER: writes the Java that only a build knows into FOLDER, and prints what aapt2 must know of this app.
set -euo pipefail
. "$(dirname "$0")/env.sh"
# Ships in the APK, so it is never a server's key or a person's.
giphy=${HYVEL_GIPHY_API_KEY:-}
[[ $giphy =~ ^([A-Za-z0-9_-]{8,128})?$ ]] || { echo "HYVEL_GIPHY_API_KEY isn't a GIPHY client key" >&2; exit 1; }
echo "package supply.notes.hyvel; final class Giphy { static final String KEY = \"$giphy\"; }" > "$1/Giphy.java"
echo "--min-sdk-version 31 --target-sdk-version 36 --version-code $build --version-name $version --custom-package supply.notes.hyvel -0 ttf -0 pressed"
