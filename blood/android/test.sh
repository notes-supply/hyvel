#!/usr/bin/env bash
# The settings app on the computer: the real Java and the real library in Robolectric, which runs Android's own view code.
# `android/test.sh [CLASS]` tests it; `android/test.sh look 'SCENE|SCENE'` draws pages to
# tools/out; `Look.java` says how to name them. `tools/shot.sh` has the keyboard drawn here. Robolectric gives out real file descriptors only with java.io open.
set -euo pipefail
cd "$(dirname "$0")"; . ./env.sh; out=$PWD/out/test; mkdir -p ../tools/out "$out/com/android/tools"
exec 9>"$out/lock"; flock 9
run=$(mktemp -d); trap 'rm -rf "$run"' EXIT
./jars.sh > "$run/classpath" &
jars=$!
inputs() { python3 -I test/inputs.py tests "$version" "$tools" "$jar"; }
before=$(inputs)
read -r native app classes suite <<< "$before"
wait "$jars"
libs=$(<"$run/classpath")

stamp() {
    local key=$1; shift
    { echo "$key"; find "$@" -type f -print0 | sort -z | xargs -0 -r sha256sum; } | sha256sum
}

if ! stamp "$app" "$out"/{app.apk,assets,pressed,gen} 2>/dev/null | cmp -s - "$out/app.sum"; then
    rm -rf "$out"/{assets,pressed,gen}
    ./assets.sh "$out/assets"
    # Robolectric goes no further than 35 here.
    ./app.sh "$out" AndroidManifest.xml 35
    stamp "$app" "$out"/{app.apk,assets,pressed,gen} > "$out/app.sum"
fi
if [[ ${1:-} != shots ]] && ! stamp "$native" "$out"/lib{speech,tiny,hyvel}.so 2>/dev/null | cmp -s - "$out/native.sum"; then
    cat > "$out/cc" <<END
#!/bin/sh
# For Linux, Blood exports only its own functions; Java looks for this one of C's.
for a; do case \$a in --version-script=*) sed -i 's/global:/global: JNI_OnLoad;/' "\${a#*=}";; esac; done
exec clang -I$PWD/test/fake -I$JAVA_HOME/include -I$JAVA_HOME/include/linux -L$out "\$@"
END
    chmod +x "$out/cc"
    for one in log android jnigraphics; do ar rcs "$out/lib$one.a"; done
    for one in speech tiny; do clang -shared -fPIC -Wno-everything -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" "test/fake/$one.c" -o "$out/lib$one.so"; done
    (cd .. && BLOOD_CC=$out/cc blood build android --emit cdylib -o "$out/libhyvel.so")
    stamp "$native" "$out"/lib{speech,tiny,hyvel}.so > "$out/native.sum"
fi
cat > "$out/com/android/tools/test_config.properties" <<END
android_resource_apk=$out/app.apk
android_merged_manifest=$PWD/AndroidManifest.xml
android_merged_assets=$out/assets
android_custom_package=supply.notes.hyvel
END
# Someone to have signed the app, made here for the tests alone.
[ -f "$out/signer.p12" ] || keytool -genkeypair -keystore "$out/signer.p12" -storetype PKCS12 -storepass synthetic -alias a -keyalg RSA -keysize 2048 -validity 10000 -dname CN=synthetic 2>/dev/null
if ! stamp "$classes" "$out"/{gen,classes} 2>/dev/null | cmp -s - "$out/java.sum"; then
    rm -rf "$out/classes"; mkdir "$out/classes"
    mapfile -d '' -t files < <(find java test "$out/gen" -name '*.java' -print0)
    javac -J-XX:TieredStopAtLevel=1 -nowarn -Xlint:-options -source 17 -target 17 -classpath "$jar:$libs" -d "$out/classes" "${files[@]}"
    stamp "$classes" "$out"/{gen,classes} > "$out/java.sum"
fi

if [[ $# == 0 ]]; then
    suite=$( { echo "$suite"; cat "$out"/{app,native,java}.sum; } | sha256sum)
fi
if [[ $# == 0 && ! ${HYVEL_RETEST:-} && -s $out/passed && $(head -n 1 "$out/passed") == "$suite" ]]; then
    echo "OK ($(($(wc -l < "$out/passed") - 1)) tests, cached)"
    exit
fi
[[ $# != 0 ]] || rm -f "$out/passed"
mkdir "$run/phone"
memory=(bwrap --bind / / --dev-bind /dev /dev --tmpfs "$run/phone" --)
"${memory[@]}" true 2>/dev/null || memory=()
export LOOK="${2:-}" LOOK_OUT=$PWD/../tools/out
pids=()
start() {
    local dir=$run/${#pids[@]}
    mkdir "$dir"
    local phone=$dir
    if (( ${#memory[@]} )); then phone=$run/phone; fi
    "${memory[@]}" java -Dnames="$dir/names" -XX:TieredStopAtLevel=1 -XX:ActiveProcessorCount=2 -Xmx512m -Djava.io.tmpdir="$phone" \
        --add-opens java.base/java.io=ALL-UNNAMED -Djava.library.path="$out" -Drobolectric.graphicsMode=NATIVE \
        $offline -classpath "$out/classes:$out:$libs:$jar" Run "$@" > "$dir/log" 2>&1 &
    pids+=("$!")
}

case ${1:-} in
    look) start 0 1 Look ;;
    shots) start 0 1 Shots ;;
    "")
        jobs=$(nproc)
        available=$(awk '/MemAvailable/ {print int($2 / 1400000)}' /proc/meminfo)
        (( jobs <= available )) || jobs=$available
        (( jobs <= 8 )) || jobs=8
        all=() rest=()
        for file in test/supply/notes/hyvel/*Test.java; do
            name=${file##*/}
            all+=("${name%.java}")
            case $name in KeyboardTest.java|FetchTest.java|SettingsTest.java|WatchTest.java) ;; *) rest+=("${name%.java}") ;; esac
        done
        if (( jobs < 4 )); then
            start 0 1 "${all[@]}"
        else
            fetch=$((jobs >= 6 ? 2 : 1))
            keys=$((jobs - 2 - fetch))
            start 0 1 "${rest[@]}"
            for ((i=0; i<fetch; i++)); do start "$i" "$fetch" FetchTest; done
            for ((i=0; i<keys; i++)); do start "$i" "$keys" KeyboardTest; done
            start 0 1 SettingsTest WatchTest
        fi
        ;;
    *) start 0 1 "$1" ;;
esac
failed=0
for i in "${!pids[@]}"; do
    if ! wait "${pids[i]}"; then cat "$run/$i/log" >&2; failed=1; fi
done
(( failed == 0 )) || exit 1
if [[ ${1:-} == look ]]; then grep '\.png$' "$run/0/log"; fi
sort "$run"/*/names > "$run/all"
count=$(wc -l < "$run/all")
if (( count == 1 )); then echo 'OK (1 test)'; else echo "OK ($count tests)"; fi
if [[ $# == 0 ]]; then
    [[ "$before" == "$(inputs)" ]] || { echo "Test inputs changed while running" >&2; exit 1; }
    { echo "$suite"; cat "$run/all"; } > "$out/passed.new"
    mv "$out/passed.new" "$out/passed"
fi
