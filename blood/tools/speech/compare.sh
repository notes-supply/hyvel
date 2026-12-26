#!/usr/bin/env bash
# tools/speech/compare.sh MODELS SOUND.wav...: whether libspeech.so hears what Hex's own libraries hear, on an old chip and on one with
# dot products. It links the objects of the libraries into programs that QEMU runs here (`qemu-aarch64`, or QEMU=...), and
# asks both the same. MODELS is a folder of model files: "parakeet*" and "ultra*" are Parakeet's, "small*" are Whisper Small,
# and others another Whisper. `android/speech.sh hex` builds what it compares with.
set -euo pipefail
cd "$(dirname "$0")"; out=$(cd ../../android/out/speech && pwd); work=$out/probe; mkdir -p "$work"; models=$(realpath "$1"); shift
. ../../android/env.sh; ndk=$llvm
# What a static program lacks.
cat > "$work/none.c" <<'C'
int __android_log_write(int p, const char *t, const char *m) { return 0; }
int __android_log_print(int p, const char *t, const char *f, ...) { return 0; }
int dladdr(const void *a, void *i) { return 0; }
void *dlopen(const char *f, int m) { return 0; }
void *dlsym(void *h, const char *n) { return 0; }
int dlclose(void *h) { return 0; }
char *dlerror(void) { return "static"; }
C
"$ndk/clang" --target=aarch64-linux-android31 -w -O2 -c "$work/none.c" -o "$work/none.o"
link() { local to=$1; shift; "$ndk/clang++" --target=aarch64-linux-android31 -static -std=c++17 -O2 -Wl,--gc-sections -o "$work/$to" probe.cpp "$work/none.o" "$@"; }
for kind in "" -dot; do
    w=$out/hex$kind/_deps/whisper_cpp-build t=$out/hex$kind/transcribe_cpp-prefix/src/transcribe_cpp-build
    link "whisper$kind" "$out/hex$kind/CMakeFiles/hexspeech.dir/hexspeech.cpp.o" -Wl,--start-group $(find "$w" -name '*.a') -Wl,--end-group
    link "parakeet$kind" "$out/hex$kind/CMakeFiles/hexenglish.dir/hexenglish.cpp.o" -Wl,--start-group $(find "$t" -name '*.a') -Wl,--end-group
done
one=$out/one; link one $(find "$one/CMakeFiles/speech.dir" -name '*.o') -Wl,--start-group "$one"/{any,dot}.a \
    $(find "$one/_deps" -name '*.a' ! -name 'libggml-cpu.a') -Wl,--end-group
# What each hears goes to said/MODEL.CHIP.hex and .ours.
rm -rf "$work/said"; mkdir "$work/said"; sounds=$(realpath "$@")
hear() { # any|-dot|one CHIP MODEL hex|ours
    local how=whisper; case $(basename "$3") in parakeet* | ultra*) how=parakeet ;; small*) how=small ;; esac
    local program=one engine=whisper; [ $how != parakeet ] || engine=parakeet; [ "$1" = one ] || program=$engine${1#any}
    "${QEMU:-qemu-aarch64}" -cpu "$2" "$work/$program" -- $how "$3" "${LANGUAGES:-en,de,fr}" "${HINTS:-}" $sounds > "$work/said/$(basename "$3").$2.$4" 2> "$work/said/$(basename "$3").$2.$4.time" || echo "FAILED: $*"
}
export -f hear; export work sounds
for model in "$models"/*; do
    printf '%s\n' "any cortex-a53 $model hex" "one cortex-a53 $model ours" "-dot cortex-a76 $model hex" "one cortex-a76 $model ours"
done | xargs -P "${JOBS:-4}" -I{} bash -c 'hear {}'
status=0
for theirs in "$work"/said/*.hex; do
    ours=${theirs%.hex}.ours; name=$(basename "${theirs%.hex}")
    # Whisper's likelihoods, in millionths, are on lines of their own.
    if diff <(grep -vE '^-?[0-9]+: ' "$theirs") <(grep -vE '^-?[0-9]+: ' "$ours") > "$work/said/$name.diff"; then words="the same words"; else words="OTHER WORDS"; status=1; fi
    off=$(paste <(grep -E '^-?[0-9]+: ' "$theirs") <(grep -E '^-?[0-9]+: ' "$ours") | awk '{ for (i = 2; i <= 4; i++) { d = $i - $(i + 4); if (d < 0) d = -d; if (d > most) most = d } } END { print most + 0 }')
    echo "$name: $words for $(grep -c '\.wav$' "$theirs") sounds, likelihoods at most $off millionths apart, seconds $(awk '{ s += $(NF - 1) } END { print s }' "$theirs.time") and $(awk '{ s += $(NF - 1) } END { print s }' "$ours.time")"
done
exit $status
