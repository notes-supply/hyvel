#!/usr/bin/env bash
# Android's own java.* classes, packed as `javac --system` wants them, so that using a method Android lacks doesn't compile.
# It also has javac call a buffer's `limit` as Android declares it, which gives back a Buffer, and not as Java does since 9.
# Prints the folder; made once.
set -euo pipefail
. "$(dirname "$0")/env.sh"; core=$ANDROID_HOME/platforms/android-36/core-for-system-modules.jar
key=$(sha256sum "$0" "$core" "$JAVA_HOME/release" | sha256sum | cut -d' ' -f1)
to=$(cd "$(dirname "$0")" && pwd)/out/system/$key
if [ ! -d "$to" ]; then
    work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
    { echo 'module java.base {'; unzip -Z1 "$core" '*.class' | sed -n 's|/[^/]*$||p' | sort -u | sed 's|/|.|g; s|.*|exports &;|'; echo '}'; } > "$work/module-info.java"
    javac --system=none --patch-module java.base="$core" -d "$work" "$work/module-info.java"
    cp "$core" "$work/core.jar"; jar uf "$work/core.jar" -C "$work" module-info.class
    mkdir "$work/mods"
    jmod create --module-version "$(javac -version 2>&1 | sed -n 's/^javac //p')" --target-platform LINUX-OTHER --class-path "$work/core.jar" "$work/mods/java.base.jmod"
    jlink --module-path "$work/mods" --add-modules java.base --disable-plugin system-modules --output "$work/system"
    cp "$JAVA_HOME/lib/jrt-fs.jar" "$work/system/lib/"
    mkdir -p "$(dirname "$to")"; mv "$work/system" "$to"
fi >&2
echo "$to"
