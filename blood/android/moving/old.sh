#!/usr/bin/env bash
# moving/old.sh FOLDER REF SOURCE...: compiles Hyvel up to 0.7, as it was at a git REF, with these sources beside it, and
# prints the class path to run them with in Robolectric.
set -euo pipefail
cd "$(dirname "$0")"; repo=$(cd ../../.. && pwd); mkdir -p "$1"; out=$(realpath "$1") ref=$2; shift 2; rm -rf "$out"; mkdir -p "$out"/{app,gen,classes,com/android/tools,lib}
. ../env.sh
git -C "$repo" archive "$ref" android/app/src/main | tar -x -C "$out/app" --strip-components=4
"$tools/aapt2" compile --dir "$out/app/res" -o "$out/res.zip" >&2
sed 's/<manifest /&package="supply.notes.devkeyboard.dev" /; s/${applicationId}/supply.notes.devkeyboard.dev/; s/android:name="\./android:name="supply.notes.devkeyboard./' "$out/app/AndroidManifest.xml" > "$out/AndroidManifest.xml"
"$tools/aapt2" link -o "$out/res.apk" -I "$jar" --manifest "$out/AndroidManifest.xml" --java "$out/gen" --custom-package supply.notes.devkeyboard --min-sdk-version 31 --target-sdk-version 35 --version-code 1 --version-name old "$out/res.zip" >&2
echo 'package supply.notes.devkeyboard; final class BuildConfig { static final String GIPHY_API_KEY = ""; static final boolean DEBUG = false; }' > "$out/gen/BuildConfig.java"
printf '%s\n' "android_resource_apk=$out/res.apk" "android_merged_manifest=$out/AndroidManifest.xml" "android_merged_assets=$out/app/assets" android_custom_package=supply.notes.devkeyboard > "$out/com/android/tools/test_config.properties"
# AndroidX, where Gradle keeps it once that app was built on this computer: `./gradlew :app:assembleRelease` in `android/` at the tag.
kept=$HOME/.gradle/caches/modules-2/files-2.1
for aar in androidx.core/core androidx.autofill/autofill androidx.recyclerview/recyclerview androidx.customview/customview; do
    unzip -qo "$(find "$kept/$aar" -name '*.aar' | sort -V | tail -1)" classes.jar -d "$out/lib" && mv "$out/lib/classes.jar" "$out/lib/$(basename $aar).jar"
done
libs=$(../jars.sh):$(find "$kept"/{androidx.annotation,androidx.lifecycle,androidx.collection,org.jetbrains.kotlin} -name '*.jar' ! -name '*-sources.jar' | sort -V | paste -sd:)
path="$out/classes:$out:$(ls "$out"/lib/*.jar | paste -sd:):$libs:$jar"
javac -nowarn -Xlint:-options -source 17 -target 17 -classpath "$jar:$path" -d "$out/classes" $(find "$out/app/java" "$out/gen" -name '*.java') "$@" >&2
echo "$path"
