#!/usr/bin/env bash
# An APK in android/out, without Gradle: aapt2, javac, d8, apksigner.
#   android/build.sh           `beside`, an app of its own beside the one people have, to try things in: hyvel.apk
#   android/build.sh test      the same, with the library that people get: slow to build, small and quick
#   android/build.sh private   the app itself: hyvel-VERSION-BUILD.apk, signed as HYVEL_SIGNING_PROPERTIES or ../.signing says, or for a test
#   android/build.sh public    the same without a signature, as CI hands it to the release script: app-release-unsigned.apk
# What follows goes to `blood build`: --dev is faster to build and slower to run. The two for people get LTO: a tenth less work for each key.
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh; kind=beside people=; case ${1:-} in beside) shift ;; test) people=1; shift ;; private | public) kind=$1 people=1; shift ;; esac
native_key() (
    cd ..
    {
        blood --version
        printf '%s\0' "$people" "${BLOOD_CPU:-}"
        sha256sum package.lock android/{env,build,small}.sh
        find . \( -path ./android/out -o -path ./tools/out \) -prune -o \
            \( -name '*.blood' -o -name '*.c' -o -name '*.h' \) -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    } | sha256sum | cut -d' ' -f1
)
if [ "${1:-}" = key ]; then people=1; native_key; exit; fi
# Whoever gets one of these fetches the languages from there.
[ $kind = beside ] || ! grep -q '"0\{40\}/' ../config/files.blood || { echo "STOP: the languages have no address yet. tools/files.sh says how they get one" >&2; exit 1; }
./speech.sh; rm -rf out/work; mkdir -p out/work/{apk/lib/arm64-v8a,classes}; ./assets.sh out/work/assets
name=hyvel; cp AndroidManifest.xml out/work/
case $kind in
    beside) sed -i 's/supply\.notes\.devkeyboard\.dev/supply.notes.hyvel.spike/g; s/Hyvel (dev)\|Hyvel settings/Hyvel (beside)/g' out/work/AndroidManifest.xml ;;
    private) name=hyvel-$version-$build ;;
    public) name=app-release-unsigned ;;
esac
library() (
    local lib=$1/libhyvel.so cc
    shift
    cd ..
    native() { blood build android --emit cdylib --target android-arm64 "$@" -o "$lib"; }
    if [ -z "$people" ]; then native "$@"; exit; fi
    # Blood takes a Clang of our own for one only by this name and with these beside it, and refuses links in a package's folder.
    cc=$(mktemp -d); trap 'rm -rf "$cc"' EXIT; cp android/small.sh "$cc/clang"; export BLOOD_CC=$cc/clang
    ln -s "$llvm"/{ld.lld,llvm-ar,llvm-profdata} "$cc"
    native --lto full "$@"
    grep -qF '.lto.o:(.text.hyvel_open)' "$cc/link.map" || { echo "STOP: LTO did nothing" >&2; exit 1; }
)
libs=$PWD/out/work/apk/lib/arm64-v8a
if [ "$#" != 0 ] || [ -n "${BLOOD_CC:-}${BLOOD_STD_STORE:-}" ] || [ "${BLOOD_OBJ_CACHE:-}" = 0 ]; then
    library "$libs" "$@"
else
    key=$(native_key)
    cached "$cache/native/$key" library
    cp "$cache/native/$key/libhyvel.so" "$libs/"
fi
./app.sh out/work out/work/AndroidManifest.xml 36; cp out/speech/lib/*.so out/work/apk/lib/arm64-v8a; cd out/work
dex() {
    javac -nowarn -Xlint:-options -source 21 -target 21 --system "$(../../system.sh)" -classpath "$jar" -d classes $(find ../../java gen -name '*.java')
    "$tools/d8" --release --min-api 31 --lib "$jar" --output "$1" $(find classes -name '*.class')
}
if [ -n "${HYVEL_GIPHY_API_KEY:-}" ]; then
    dex apk
else
    key=$({
        sha256sum ../../{build,system,env}.sh "$JAVA_HOME/release" "$jar" "${jar%/*}/core-for-system-modules.jar" "$tools"/{d8,lib/d8.jar}
        find ../../java gen -name '*.java' -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    } | sha256sum | cut -d' ' -f1)
    cached "$cache/dex/$key" dex
    cp "$cache/dex/$key/classes.dex" apk/
fi
(cd apk && export TZ=UTC && touch -t 198001010000 lib/arm64-v8a/* classes.dex &&
    zip -qX -0 ../app.apk lib/arm64-v8a/* && zip -qX ../app.apk classes.dex)
"$tools/zipalign" -f -P 16 4 app.apk "../$name.apk"; cd ../..
if [ $kind != public ]; then
    [ -f out/test.ks ] || keytool -genkeypair -keystore out/test.ks -storepass android -alias a -keyalg RSA -keysize 2048 -validity 10000 -dname CN=test 2>/dev/null
    key=(--ks out/test.ks --ks-pass pass:android)
    mine=${HYVEL_SIGNING_PROPERTIES:-../../.signing/dev-signing.properties}
    if [ $kind = private ] && [ -n "${HYVEL_SIGNING_PROPERTIES:-}" -o -f "$mine" ]; then
        get() { sed -n "s/^$1=//p" "$mine"; }
        # The store's path begins beside the folder that has the properties. Passwords stay out of the process list.
        store=$(get storePassword) one=$(get keyPassword); export store one
        key=(--ks "$(realpath "$(dirname "$mine")/..")/$(get storeFile)" --ks-key-alias "$(get keyAlias)" --ks-pass env:store --key-pass env:one)
    fi
    "$tools/apksigner" sign --v4-signing-enabled false "${key[@]}" "out/$name.apk"
fi
rm -rf out/work; people=$people ./check.sh "out/$name.apk"
