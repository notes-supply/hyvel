#!/usr/bin/env bash
# The speech libraries for the phone, into out/speech: Hex's engines as one (speech/CMakeLists.txt), and Cactus's. Built once, and
# again when something here or in Hex's own build changes. They come from the pinned sources of the old app's scripts/build-speech.sh
# and scripts/build-whistle.sh. `speech.sh old` also builds Hex's as the old app had them, for `tools/speech/compare.sh`.
set -euo pipefail
cd "$(dirname "$0")"; . ./env.sh; repo=$(cd ../.. && pwd); out=$PWD/out/speech; hex=$repo/third_party/hex/cpp; now=$(cat env.sh speech.sh speech/* "$hex"/* | sha256sum)
cmake=$ANDROID_HOME/cmake/3.22.1/bin
# build SOURCE FOLDER TARGETS [FLAG...]
build() {
    # CMake refuses a folder that came from another checkout.
    grep -qs "^CMAKE_HOME_DIRECTORY:INTERNAL=$(realpath "$1")$" "$out/$2/CMakeCache.txt" || rm -rf "${out:?}/$2"
    "$cmake/cmake" -S "$1" -B "$out/$2" -G Ninja -DCMAKE_MAKE_PROGRAM="$cmake/ninja" -DCMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake" -DCMAKE_BUILD_TYPE=Release \
        -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-31 -DANDROID_STL=c++_static -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON "${@:4}"
    "$cmake/cmake" --build "$out/$2" --parallel "${JOBS:-4}" --target $3
}
if [ "${1:-}" = old ]; then
    build "$hex" hex "hexspeech hexenglish" -DGGML_CCACHE=OFF; build "$hex" hex-dot "hexspeech hexenglish" -DGGML_CCACHE=OFF -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16
fi
[ "$(cat "$out/done" 2>/dev/null)" != "$now" ] || exit 0; rm -rf "$out/done" "$out/lib"; mkdir -p "$out/lib"
build speech one speech; "$llvm/llvm-strip" --strip-all -o "$out/lib/libspeech.so" "$out/one/libspeech.so"

revision=7a7cdaecce37d83bea9060a1b8be81daba02c00c; cactus=$cache/cactus/$revision/android-arm64; mkdir -p "$cactus"
while read -r sum file; do
    [ -f "$cactus/$file" ] || curl -fsSL --proto '=https' --retry 2 --connect-timeout 20 --max-time 180 -o "$cactus/$file" "https://huggingface.co/Cactus-Compute/cactus/resolve/$revision/releases/4.2.2/android-arm64/$file"
    echo "$sum  $cactus/$file" | sha256sum --status -c - || { rm "$cactus/$file"; echo "$file isn't what was pinned" >&2; exit 1; }
done <<END
79d1afac0ae2945590b55253de71a69c4e8ac79bd4e7d5d53bafd4ece36bab1b cactus.h
c46f6455475f7af2c03490ad4f2723f5fe928c90096e1b23aaec4b00493b59ea libcactus.a
END
# The same source as the old app's, under the name that Speech.java calls. Two thirds of Cactus's library is never reached.
"$llvm/aarch64-linux-android31-clang++" -std=c++17 -O2 -fPIC -fvisibility=hidden -shared -static-libstdc++ -DJava_supply_notes_devkeyboard_Whistle_decode=Java_supply_notes_hyvel_Speech_whistle \
    -Wl,--no-undefined,--exclude-libs,ALL,--gc-sections,--icf=all,--pack-dyn-relocs=android+relr,-soname,libwhistle.so,-z,max-page-size=16384,-z,common-page-size=16384,-s \
    -I"$cactus" "$repo/android/app/src/main/cpp/whistle.cpp" "$cactus/libcactus.a" -o "$out/lib/libwhistle.so"
echo "$now" > "$out/done"
