#!/usr/bin/env bash
# tools/speed/arm64.sh [BUILD FLAGS]: how many arm64 instructions `typing` takes for one key, with those flags of
# `blood build`: `arm64.sh --lto thin`, `arm64.sh --lto full`. `arm64.sh rust` counts `run.sh`'s Rust copy instead.
# It needs no phone: qemu runs the program, linked statically with Android's own C library. QEMU is `qemu-aarch64` with
# plugins, QEMU_H the folder of its `qemu-plugin.h`. Counts are exact and repeat; they say nothing about time.
# API=31 compiles for Android 31, which `blood build` can't yet.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); root=$(cd "$here/../../.." && pwd); out=$root/target/speed-run/arm64; mkdir -p "$out/cc"
. "$here/../../android/env.sh"; ndk=$llvm
# What a static program lacks, and nothing here uses.
cat > "$out/none.c" <<'C'
char *dlerror(void) { return "static"; }
void *dlsym(void *h, const char *s) { return 0; }
void *dlopen(const char *f, int m) { return 0; }
int dlclose(void *h) { return 0; }
int dladdr(const void *a, void *i) { return 0; }
int __android_log_write(int p, const char *t, const char *m) { return 0; }
int __android_log_print(int p, const char *t, const char *f, ...) { return 0; }
C
"$ndk/clang" --target=aarch64-linux-android31 -O2 -c "$out/none.c" -o "$out/none.o"
cat > "$out/count.c" <<'C'
#include <inttypes.h>
#include <stdio.h>
#include "qemu-plugin.h"
QEMU_PLUGIN_EXPORT int qemu_plugin_version = QEMU_PLUGIN_VERSION;
static qemu_plugin_u64 count;
static void block(struct qemu_plugin_tb *tb, void *u) {
    qemu_plugin_register_vcpu_tb_exec_inline_per_vcpu(tb, QEMU_PLUGIN_INLINE_ADD_U64, count, qemu_plugin_tb_n_insns(tb));
}
static void done(void *p) { fprintf(stderr, "count %" PRIu64 "\n", qemu_plugin_u64_sum(count)); }
QEMU_PLUGIN_EXPORT int qemu_plugin_install(qemu_plugin_id_t id, const qemu_info_t *info, int argc, char **argv) {
    count = qemu_plugin_scoreboard_u64(qemu_plugin_scoreboard_new(sizeof(uint64_t)));
    qemu_plugin_register_vcpu_tb_trans_cb(id, block, 0); qemu_plugin_register_atexit_cb(id, done, 0);
    return 0;
}
C
clang -shared -fPIC -O2 -I"${QEMU_H:-/usr/include}" $(pkg-config --cflags glib-2.0) "$out/count.c" -o "$out/count.so"
# The linker. It must be called clang, or `blood build` silently leaves link-time optimisation out.
cat > "$out/cc/clang" <<C
#!/usr/bin/env bash
a=(); for x in "\$@"; do a+=("\${x/android28/android${API:-28}}"); done
case " \$* " in *" -c "*|*" -shared "*|*" -E "*) exec "$ndk/clang" \$MORE "\${a[@]}" ;; esac
b=(-static "$out/none.o"); for x in "\${a[@]}"; do case \$x in -pie|-static-pie|-fPIE|-Wl,-pie|-Wl,-Bdynamic|-ldl|-llog) ;; *) b+=("\$x") ;; esac; done
exec "$ndk/clang" \$MORE "\${b[@]}"
C
chmod +x "$out/cc/clang"; for t in ld.lld llvm-ar llvm-profdata; do ln -sf "$ndk/$t" "$out/cc/$t"; done
if [ "${1:-}" = rust ]; then
    export MORE=--target=aarch64-linux-android31 CARGO_TARGET_DIR=$out/build CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$out/cc/clang RUSTFLAGS="-C relocation-model=static ${RUSTFLAGS:-}"
    (cd "$out/../new" && flock "${CARGO_LOCK:-$out/cargo.lock}" env CARGO_BUILD_JOBS=6 cargo build -q --release --locked --offline -p hyvel-core --bin rival --target aarch64-linux-android)
    cp "$out/build/aarch64-linux-android/release/rival" "$out/speed"
else
    (cd "$root/blood" && BLOOD_CC=$out/cc/clang BLOOD_JOBS=4 blood build speed.main --target android-arm64 --symbols "$@" -o "$out/speed" >/dev/null)
fi
# One round more, less one round: what loading takes falls out.
run() { "${QEMU:-qemu-aarch64}" -plugin "$out/count.so" "$out/speed" "$root/android/app/src/main/assets/typing" en,sv warm 60 "$1" "$root"/target/parity/{en,sv}.tsv 2>&1 >"$out/lines" | sed -n 's/^count //p'; }
one=$(run 1); two=$(run 2); echo "${*:-default flags}: $(( (two - one) / $(wc -l < "$out/lines") )) arm64 instructions for one key"
