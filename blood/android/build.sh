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
# Whoever gets one of these fetches the languages from there.
[ $kind = beside ] || ! grep -q '"0\{40\}/' ../config/files.blood || { echo "STOP: the languages have no address yet. tools/files.sh says how they get one" >&2; exit 1; }
./speech.sh; rm -rf out/work; mkdir -p out/work/{apk/lib/arm64-v8a,classes,gen}; ./assets.sh out/work/assets
read -ra app < <(./app.sh out/work/gen)
name=hyvel; cp AndroidManifest.xml out/work/
case $kind in
    beside) sed -i 's/supply\.notes\.devkeyboard\.dev/supply.notes.hyvel.spike/g; s/Hyvel (dev)\|Hyvel settings/Hyvel (beside)/g' out/work/AndroidManifest.xml ;;
    private) name=hyvel-$version-$build ;;
    public) name=app-release-unsigned ;;
esac
lib=android/out/work/apk/lib/arm64-v8a/libhyvel.so
native() { (cd .. && blood build android --emit cdylib --target android-arm64 "$@"); }
if [ -z "$people" ]; then native "$@" -o $lib; else
    # Blood takes a Clang of our own for one only by this name and with these beside it, and refuses links in a package's folder.
    cc=$(mktemp -d); trap 'rm -rf "$cc"' EXIT; cp small.sh "$cc/clang"; export BLOOD_CC=$cc/clang
    ln -s "$llvm"/{ld.lld,llvm-ar,llvm-profdata} "$cc"
    native --lto full "$@" -o $lib
    # Blood drops LTO without a word when BLOOD_CC isn't quite the clang it knows. Then this makes the same file.
    mkdir out/work/plain; native "$@" -o android/out/work/plain/libhyvel.so
    ! cmp -s out/work/plain/libhyvel.so ../$lib || { echo "STOP: LTO did nothing" >&2; exit 1; }
fi
cp out/speech/lib/*.so out/work/apk/lib/arm64-v8a; cd out/work
"$tools/aapt2" compile --dir ../../res -o res.zip
"$tools/aapt2" link -o full.apk -I "$jar" --manifest AndroidManifest.xml --java gen "${app[@]}" -A assets res.zip
javac -nowarn -Xlint:-options -source 21 -target 21 --system "$(../../system.sh)" -classpath "$jar" -d classes $(find ../../java gen -name '*.java')
"$tools/d8" --release --min-api 31 --lib "$jar" --output apk $(find classes -name '*.class')
(cd apk && zip -q -0 ../full.apk lib/arm64-v8a/* && zip -q ../full.apk classes.dex)
"$tools/zipalign" -f -P 16 4 full.apk "../$name.apk"; cd ../..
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
