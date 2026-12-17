#!/usr/bin/env bash
# Cactus 4.2.2 has no Android x86_64 build. Only the runtime ships in the APK.
set -euo pipefail
cd "$(dirname "$0")/.."
sdk=${ANDROID_HOME:-"$HOME/Android/Sdk"}
ndk=${ANDROID_NDK_HOME:-"$sdk/ndk/28.2.13676358"}
bin="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
revision=7a7cdaecce37d83bea9060a1b8be81daba02c00c
url="https://huggingface.co/Cactus-Compute/cactus/resolve/$revision/releases/4.2.2/android-arm64"
cache="${XDG_CACHE_HOME:-$HOME/.cache}/hyvel/cactus/$revision/android-arm64"
out=android/app/src/main/jniLibs/arm64-v8a
mkdir -p "$cache" "$out"

verify() { printf '%s  %s\n' "$1" "$2" | sha256sum --status -c -; }
fetch() {
    local file="$cache/$1"
    if [[ -f $file ]] && verify "$2" "$file"; then return; fi
    tmp=$(mktemp "$cache/.download.XXXXXXXX")
    trap 'rm -f -- "$tmp"' EXIT
    curl -fsSL --proto '=https' --retry 2 --connect-timeout 20 --max-time 180 "$url/$1" -o "$tmp"
    verify "$2" "$tmp" || { echo "Cactus $1 checksum mismatch" >&2; exit 1; }
    mv "$tmp" "$file"
    trap - EXIT
}
fetch cactus.h 79d1afac0ae2945590b55253de71a69c4e8ac79bd4e7d5d53bafd4ece36bab1b
fetch libcactus.a c46f6455475f7af2c03490ad4f2723f5fe928c90096e1b23aaec4b00493b59ea

"$bin/aarch64-linux-android31-clang++" -std=c++17 -O2 -fPIC -fvisibility=hidden -shared -static-libstdc++ \
    -Wl,--no-undefined,--exclude-libs,ALL,-soname,libwhistle.so,-z,max-page-size=16384,-z,common-page-size=16384,-s \
    -I"$cache" android/app/src/main/cpp/whistle.cpp "$cache/libcactus.a" -o "$out/libwhistle.so"
