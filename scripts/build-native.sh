#!/usr/bin/env bash
# Build the Rust JNI library for Android ABIs and stage it where Gradle picks
# it up. Invoked by the Gradle `cargoBuild`
# task before packaging (merge*JniLibFolders / merge*Assets), never by JVM unit
# tests; can also be run by hand.
#   scripts/build-native.sh [release|debug] [abi...]
# NDK: ANDROID_NDK_HOME if set, otherwise the pinned NDK_VERSION under the SDK
# (never "whatever is newest"). Honours CARGO_TARGET_DIR.
set -euo pipefail
cd "$(dirname "$0")/.."

PROFILE=${1:-release}
shift || true
ABIS=("${@:-x86_64 arm64-v8a}")
ABIS=(${ABIS[*]})
MIN_SDK=31

NDK_VERSION=${NDK_VERSION:-28.2.13676358}
SDK=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}
if [[ -n ${ANDROID_NDK_HOME:-} ]]; then
  NDK=$ANDROID_NDK_HOME
else
  NDK="$SDK/ndk/$NDK_VERSION"
  [[ -d $NDK ]] || {
    echo "NDK $NDK_VERSION not found at $NDK (installed: $(ls "$SDK/ndk" 2>/dev/null | tr '\n' ' ')); install it with" \
      "sdkmanager 'ndk;$NDK_VERSION' or set ANDROID_NDK_HOME explicitly" >&2
    exit 1
  }
fi
BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
[[ -x "$BIN/clang" ]] || { echo "NDK clang not found under $NDK" >&2; exit 1; }
# Where Cargo actually writes (CARGO_TARGET_DIR, build.target-dir config, ...).
TARGET_DIR=${CARGO_TARGET_DIR:-$(cargo metadata --format-version 1 --no-deps --offline \
  | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')}

cargo_flags=()
[[ $PROFILE == release ]] && cargo_flags+=(--release)

for abi in "${ABIS[@]}"; do
  case $abi in
    x86_64) triple=x86_64-linux-android ;;
    arm64-v8a) triple=aarch64-linux-android ;;
    *) echo "unsupported ABI $abi" >&2; exit 1 ;;
  esac
  upper=$(echo "$triple" | tr 'a-z-' 'A-Z_')
  export "CARGO_TARGET_${upper}_LINKER=$BIN/${triple}${MIN_SDK}-clang"
  export "CC_${triple//-/_}=$BIN/${triple}${MIN_SDK}-clang"
  export "AR_${triple//-/_}=$BIN/llvm-ar"
  # Cargo links the JNI library outside CMake, so pass Android's page size here too.
  cargo rustc --locked -q "${cargo_flags[@]}" --target "$triple" -p hyvel-android --lib -- \
    -C link-arg=-Wl,-z,max-page-size=16384,-z,common-page-size=16384
  out="android/app/src/main/jniLibs/$abi"
  mkdir -p "$out"
  cp "$TARGET_DIR/$triple/$PROFILE/libkeyboardcore.so" "$out/"
  "$BIN/llvm-strip" --strip-debug "$out/libkeyboardcore.so"
done
echo "native build ok ($PROFILE: ${ABIS[*]}; NDK $(basename "$NDK"); target $TARGET_DIR)"
