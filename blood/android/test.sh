#!/usr/bin/env bash
# The settings app on the computer: the real Java and the real library in Robolectric, which runs Android's own view code.
# `android/test.sh [CLASS]` tests it; `android/test.sh look 'SCENE|SCENE'` draws pages to
# tools/out; `Look.java` says how to name them. Robolectric gives out real file descriptors only with java.io open.
set -euo pipefail
cd "$(dirname "$0")"; . ./env.sh; out=$PWD/out/test; mkdir -p ../tools/out "$out"/{gen,classes,com/android/tools}; ./assets.sh "$out/assets"
libs=$(./jars.sh)
cat > "$out/cc" <<END
#!/bin/sh
# For Linux, Blood exports only its own functions; Java looks for this one of C's.
for a; do case \$a in --version-script=*) sed -i 's/global:/global: JNI_OnLoad;/' "\${a#*=}";; esac; done
exec clang -I$PWD/test/fake -I$JAVA_HOME/include -I$JAVA_HOME/include/linux -L$out "\$@"
END
chmod +x "$out/cc"
ar rcs "$out/liblog.a"
clang -shared -fPIC -Wno-everything -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" test/fake/speech.c -o "$out/libspeech.so"
(cd .. && BLOOD_CC=$out/cc blood build android --emit cdylib --dev -o "$out/libhyvel.so")
"$tools/aapt2" compile --dir res -o "$out/res.zip"
# Robolectric goes no further than 35 here.
read -ra app < <(./app.sh "$out/gen" | sed 's/-sdk-version 36/-sdk-version 35/')
"$tools/aapt2" link -o "$out/res.apk" -I "$jar" --manifest AndroidManifest.xml --java "$out/gen" "${app[@]}" -A "$out/assets" "$out/res.zip"
cat > "$out/com/android/tools/test_config.properties" <<END
android_resource_apk=$out/res.apk
android_merged_manifest=$PWD/AndroidManifest.xml
android_merged_assets=$out/assets
android_custom_package=supply.notes.hyvel
END
# Someone to have signed the app, made here for the tests alone.
[ -f "$out/signer.p12" ] || keytool -genkeypair -keystore "$out/signer.p12" -storetype PKCS12 -storepass synthetic -alias a -keyalg RSA -keysize 2048 -validity 10000 -dname CN=synthetic 2>/dev/null
javac -nowarn -Xlint:-options -source 17 -target 17 -classpath "$jar:$libs" -d "$out/classes" $(find java test "$out/gen" -name '*.java')
classes=$(cd test && ls supply/notes/hyvel/${1:-*Test}.java 2>/dev/null | sed 's/\.java$//; s|/|.|g' || true); [ "${1:-}" = look ] && classes=supply.notes.hyvel.Look
LOOK="${2:-}" LOOK_OUT=$PWD/../tools/out java -XX:MaxRAMPercentage=12 --add-opens java.base/java.io=ALL-UNNAMED -Djava.library.path="$out" -Drobolectric.graphicsMode=NATIVE \
    $offline -classpath "$out/classes:$out:$libs:$jar" \
    org.junit.runner.JUnitCore $classes 2>&1 | grep -v '^WARNING'
