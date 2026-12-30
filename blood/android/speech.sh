#!/usr/bin/env bash
# The speech libraries for the phone, into out/speech: Hex's engines as one (speech/CMakeLists.txt), Cactus's, and TinyASR. Built once, and
# again when something here or in Hex's own build changes. `speech.sh hex` also builds Hex's engines as
# Hex does, each a library of its own and once for each kind of chip, for `tools/speech/compare.sh`.
set -euo pipefail
cd "$(dirname "$0")"; export LC_ALL=C
hex=../../third_party/hex/cpp
key=$(find speech -type f | sort | xargs -d '\n' sha256sum env.sh speech.sh "$hex"/* | sha256sum | cut -d' ' -f1)
if [ "${1:-}" = key ]; then echo "$key"; exit; fi
. ./env.sh; repo=$(cd ../.. && pwd); out=$PWD/out/speech
cmake=$ANDROID_HOME/cmake/3.22.1/bin
# build SOURCE FOLDER TARGETS [FLAG...]
build() {
    # CMake refuses a folder that came from another checkout.
    grep -qs "^CMAKE_HOME_DIRECTORY:INTERNAL=$(realpath "$1")$" "$out/$2/CMakeCache.txt" || rm -rf "${out:?}/$2"
    "$cmake/cmake" -S "$1" -B "$out/$2" -G Ninja -DCMAKE_MAKE_PROGRAM="$cmake/ninja" -DCMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake" -DCMAKE_BUILD_TYPE=Release \
        -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-31 -DANDROID_STL=c++_static -DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON "${@:4}"
    "$cmake/cmake" --build "$out/$2" --parallel "${JOBS:-4}" --target $3
}
export GIT_CEILING_DIRECTORIES=$out
unset CFLAGS CXXFLAGS CPPFLAGS LDFLAGS
if [ "${1:-}" = hex ]; then
    build "$hex" hex "hexspeech hexenglish" -DGGML_CCACHE=OFF; build "$hex" hex-dot "hexspeech hexenglish" -DGGML_CCACHE=OFF -DGGML_CPU_ARM_ARCH=armv8.2-a+dotprod+fp16
fi
one() {
    rm -rf "${out:?}/one"
    build speech one speech "-DCMAKE_C_FLAGS=-ffile-prefix-map=$repo=." "-DCMAKE_CXX_FLAGS=-ffile-prefix-map=$repo=."
    echo "$key" > "$out/one/key"
}
tiny() {
    local revision=c2e03f26442ab2e4b9e14c3919a85eede2f86d84 work=$1/tiny rust android
    read -r rust android < <(mise run -q setup:rust)
    mkdir -p "$work/src/lid"
    awk -v from="https://raw.githubusercontent.com/dkaraush/tinyasr/$revision" -v to="$work" '{ printf "url = %s/%s\noutput = %s/%s\n", from, $2, to, $2 }' speech/tiny/sources.txt |
        curl -fsSL --proto '=https' --retry 2 --connect-timeout 20 --max-time 60 --parallel --config -
    (cd "$work"; sha256sum -c --quiet -) < speech/tiny/sources.txt
    cp speech/tiny/*.rs "$work/src/"; : > "$work/src/lid/ffi.rs"
    (
        cd "$work/src"
        patch -p1 -s -F0 < "$OLDPWD/speech/tiny/laid.patch"
        sed -i -E -f "$OLDPWD/speech/tiny/small.sed" ./*.rs
        sed -i -E 's/^( *)(#\[cold\])$/\1\2 #[optimize(size)]/' {lib,model,vad,zapformer,kernels,lid/mod}.rs
        sed -i -E 's/^( *)((pub(\([a-z]+\))? )?(unsafe )?(extern "C" )?fn .*\{)$/\1#[optimize(size)] \2/' {text,context,session,file,onnx,ffi}.rs
        RUSTC_BOOTSTRAP=1 "$rust/bin/rustc" --edition 2024 --crate-name tiny --crate-type staticlib --target aarch64-linux-android -L "$android/lib/rustlib/aarch64-linux-android/lib" --cfg 'feature="c-api"' -A warnings \
            -C opt-level=3 -C panic=abort -C codegen-units=1 -C lto=fat -C llvm-args='-inline-threshold=5 -enable-machine-outliner=always' -o ../libtiny.a lib.rs
    )
    "$llvm/llvm-objcopy" --remove-section=.eh_frame --remove-section=.rela.eh_frame "$work/libtiny.a"
    "$llvm/aarch64-linux-android31-clang" -std=c17 -Oz -Wall -fPIC -fvisibility=hidden -ffunction-sections -fno-unwind-tables -fno-asynchronous-unwind-tables -shared \
        -Wl,--no-undefined,--exclude-libs,ALL,--gc-sections,--icf=all,--pack-dyn-relocs=android+relr,-soname,libtiny.so,-z,max-page-size=16384,-z,common-page-size=16384,-s \
        speech/tiny/tiny.c "$work/libtiny.a" -lz -lm -o "$1/libtiny.so"
    rm -r "$work"
}
engines() {
    tiny "$1"
    one
    "$llvm/llvm-strip" --strip-all -o "$1/libspeech.so" "$out/one/libspeech.so"

    revision=7a7cdaecce37d83bea9060a1b8be81daba02c00c; cactus=$cache/cactus/$revision/android-arm64; mkdir -p "$cactus"
    while read -r sum file; do
        if [ ! -f "$cactus/$file" ]; then
            curl -fsSL --proto '=https' --retry 2 --connect-timeout 20 --max-time 180 -o "$1/$file" "https://huggingface.co/Cactus-Compute/cactus/resolve/$revision/releases/4.2.2/android-arm64/$file"
            echo "$sum  $1/$file" | sha256sum -c --status -
            mv "$1/$file" "$cactus/$file"
        fi
        echo "$sum  $cactus/$file" | sha256sum --status -c - || { rm "$cactus/$file"; echo "$file isn't what was pinned" >&2; exit 1; }
    done <<END
79d1afac0ae2945590b55253de71a69c4e8ac79bd4e7d5d53bafd4ece36bab1b cactus.h
c46f6455475f7af2c03490ad4f2723f5fe928c90096e1b23aaec4b00493b59ea libcactus.a
END
    # Two thirds of Cactus's library is never reached.
    "$llvm/aarch64-linux-android31-clang++" -std=c++17 -O2 -fPIC -fvisibility=hidden -shared -static-libstdc++ \
        -Wl,--no-undefined,--exclude-libs,ALL,--gc-sections,--icf=all,--pack-dyn-relocs=android+relr,-soname,libwhistle.so,-z,max-page-size=16384,-z,common-page-size=16384,-s \
        -I"$cactus" speech/whistle.cpp "$cactus/libcactus.a" -o "$1/libwhistle.so"
}
dir=$cache/speech/$key
cached "$dir" engines
if [ "${1:-}" = hex ] && [ "$(cat "$out/one/key" 2>/dev/null)" != "$key" ]; then one; fi
rm -rf "$out/lib"; mkdir -p "$out/lib"
cp "$dir"/lib{speech,whistle,tiny}.so "$out/lib/"
