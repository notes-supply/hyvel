// The doors between Java and Blood. Bytes cross in direct buffers, so nothing is copied twice.
#define _DEFAULT_SOURCE
#include <android/log.h>
#include <jni.h>
#ifdef __ANDROID__
#include <android/api-level.h>
#include <android/bitmap.h>
#include <android/hardware_buffer_jni.h>
#include <malloc.h>
#endif
#include <stdint.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/utsname.h>
#include <unistd.h>
#include "speech/dot.h"

int32_t blood_last_trap_code(void);
const char *blood_last_trap_msg(void);
uint64_t hyvel_open(void);
uint64_t hyvel_settings(void);
void hyvel_close(uint64_t host);
void hyvel_tell(uint64_t host, uint32_t what, int64_t a, int64_t b, uint64_t ms, const uint8_t *text, size_t len);
bool hyvel_touch(uint64_t host, uint32_t finger, uint32_t phase, float x, float y, uint64_t ms);
bool hyvel_ponder(uint64_t host, uint64_t ms);
float hyvel_fit(uint64_t host, float width, float height);
uint64_t hyvel_orders(uint64_t host, uint64_t now, uint8_t *out, size_t cap);
uint64_t hyvel_draw(uint64_t host, uint64_t ms, uint8_t *out, size_t cap);
uint64_t hyvel_marks(uint64_t host, uint32_t layer, uint8_t *out, size_t cap);
uint64_t hyvel_nodes(uint64_t host, uint64_t ms, uint8_t *out, size_t cap);
uint64_t hyvel_stage(uint64_t app, uint64_t keys, uint64_t ms, uint8_t *out, size_t cap);
uint64_t hyvel_words(uint64_t app, uint8_t *out, size_t cap);
uint64_t hyvel_place(uint64_t app, uint8_t *out, size_t cap);
uint64_t hyvel_ogg(const uint8_t *packets, size_t size, uint64_t samples, uint8_t *out, size_t cap);
uint64_t hyvel_imported(const uint8_t *file, size_t size, const uint8_t *digest, size_t length, uint8_t *out, size_t cap);
uint32_t hyvel_ink(uint64_t host, uint32_t which);
uint64_t hyvel_models(void);
bool hyvel_learn(uint64_t models, const uint8_t *file, size_t size, const uint8_t *path, size_t len);
uint64_t hyvel_unpack(const uint8_t *file, size_t size, uint8_t *out, size_t cap);
uint64_t hyvel_carried(const uint8_t *settings, size_t len, uint8_t *out, size_t cap);
uint64_t hyvel_wanted(const uint8_t *settings, size_t len, uint8_t *out, size_t cap);
uint64_t hyvel_suggestions(const uint8_t *what, size_t len);
uint64_t hyvel_spend(const uint8_t *what, size_t len, uint8_t *out, size_t cap);
void hyvel_equip(uint64_t host, uint64_t models, uint64_t ms);
void hyvel_stock(uint64_t host, int32_t source, uint64_t start, uint64_t size, const uint8_t *drawn, size_t count, const uint8_t *recents, size_t len, uint64_t ms);
void hyvel_glyphs(uint64_t host, const uint8_t *drawn, size_t count);
void hyvel_convert(uint64_t host, const uint8_t *dictionary, size_t size, uint64_t ms);
uint64_t hyvel_take(uint64_t host);
void hyvel_feel(uint64_t host, const float *how, size_t len);
uint64_t hyvel_store(const uint8_t *dir, size_t len, uint64_t epoch);
void hyvel_keep(uint64_t store, uint64_t batch, uint64_t epoch, uint64_t room, int64_t wall, int64_t elapsed, const uint8_t *about, size_t len);
bool hyvel_clear(uint64_t store, uint64_t epoch);
uint64_t hyvel_look(uint64_t store, bool on, uint64_t room, uint8_t *out, size_t cap);
uint64_t hyvel_export(uint64_t store, bool hex, int64_t wall, int64_t elapsed, int64_t offset, const uint8_t *text, size_t len);
uint32_t hyvel_step(uint64_t trip, int32_t to, uint64_t epoch);
uint64_t hyvel_end(uint64_t trip, uint64_t epoch, uint32_t left, uint8_t *out, size_t cap);

// Blood picks kernel layouts by uname, which an emulator's ARM translation answers with x86_64 (blood#3381).
#ifdef __aarch64__
int uname(struct utsname *out) {
    int bad = (int)syscall(__NR_uname, out);
    if (!bad) strcpy(out->machine, "aarch64");
    return bad;
}
#endif

/// Every call of Blood goes through this, which hands on what it answered. A trap has already unwound; what is left can't be
/// trusted, so say why and stop.
static uint64_t sound(uint64_t answer) {
    if (blood_last_trap_code()) __android_log_assert(NULL, "Hyvel", "%s", blood_last_trap_msg());
    return answer;
}

/// Where a direct buffer is, and how large. Null is an empty one.
static uint8_t *at(JNIEnv *e, jobject buffer) { return buffer ? (*e)->GetDirectBufferAddress(e, buffer) : NULL; }
static size_t size(JNIEnv *e, jobject buffer) { return buffer ? (size_t)(*e)->GetDirectBufferCapacity(e, buffer) : 0; }

/// What a Java array holds, until the function that asked for it returns: `[[gnu::cleanup(let_go)]]` sees to that.
typedef struct { JNIEnv *e; jbyteArray from; uint8_t *at; size_t size; } Bytes;
static Bytes bytes(JNIEnv *e, jbyteArray from) {
    return (Bytes){e, from, (uint8_t *)(*e)->GetByteArrayElements(e, from, NULL), (size_t)(*e)->GetArrayLength(e, from)};
}
static void let_go(Bytes *b) { (*b->e)->ReleaseByteArrayElements(b->e, b->from, (jbyte *)b->at, JNI_ABORT); }

static jlong open_(JNIEnv *, jclass) { return sound(hyvel_open()); }
static jlong settings(JNIEnv *, jclass) { return sound(hyvel_settings()); }
static void close_(JNIEnv *, jclass, jlong host) { hyvel_close(host); sound(0); }

static void tell(JNIEnv *e, jclass, jlong host, jint what, jlong a, jlong b, jlong ms, jbyteArray text) {
    [[gnu::cleanup(let_go)]] Bytes t = bytes(e, text);
    hyvel_tell(host, what, a, b, ms, t.at, t.size);
    sound(0);
}

static jboolean touch(JNIEnv *, jclass, jlong host, jint finger, jint phase, jfloat x, jfloat y, jlong ms) {
    return sound(hyvel_touch(host, finger, phase, x, y, ms));
}
static jboolean ponder(JNIEnv *, jclass, jlong host, jlong ms) { return sound(hyvel_ponder(host, ms)); }
static jint orders(JNIEnv *e, jclass, jlong host, jlong now, jobject out) { return sound(hyvel_orders(host, now, at(e, out), size(e, out))); }
static jint draw(JNIEnv *e, jclass, jlong host, jlong ms, jobject out) { return sound(hyvel_draw(host, ms, at(e, out), size(e, out))); }
static jint marks(JNIEnv *e, jclass, jlong host, jint layer, jobject out) { return sound(hyvel_marks(host, layer, at(e, out), size(e, out))); }
static jint nodes(JNIEnv *e, jclass, jlong host, jlong ms, jobject out) { return sound(hyvel_nodes(host, ms, at(e, out), size(e, out))); }

static jfloat fit(JNIEnv *, jclass, jlong host, jfloat width, jfloat height) {
    jfloat tall = hyvel_fit(host, width, height);
    sound(0);
    return tall;
}

static jobject print(JNIEnv *e, jclass, jobject paper) {
    jobject out = nullptr;
#ifdef __ANDROID__
    AndroidBitmapInfo is;
    AHardwareBuffer *b;
    void *from, *to;
    if (AndroidBitmap_getInfo(e, paper, &is) || AndroidBitmap_lockPixels(e, paper, &from)) return out;
    AHardwareBuffer_Desc d = {is.width, is.height, 1, AHARDWAREBUFFER_FORMAT_R8G8B8A8_UNORM, AHARDWAREBUFFER_USAGE_CPU_WRITE_RARELY | AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE};
    if (!AHardwareBuffer_allocate(&d, &b)) {
        AHardwareBuffer_describe(b, &d);
        if (!AHardwareBuffer_lock(b, AHARDWAREBUFFER_USAGE_CPU_WRITE_RARELY, -1, nullptr, &to)) {
            for (size_t y = 0; y < is.height; y++) memcpy((char *)to + 4 * y * d.stride, (char *)from + y * is.stride, 4 * is.width);
            memset(from, 0, is.height * is.stride);
            if (!AHardwareBuffer_unlock(b, nullptr)) out = AHardwareBuffer_toHardwareBuffer(e, b);
        }
        AHardwareBuffer_release(b);
    }
    AndroidBitmap_unlockPixels(e, paper);
#endif
    return out;
}

static jint ink(JNIEnv *, jclass, jlong host, jint which) { return sound(hyvel_ink(host, which)); }

// The settings app's.

static jint stage(JNIEnv *e, jclass, jlong app, jlong keys, jlong ms, jobject out) { return sound(hyvel_stage(app, keys, ms, at(e, out), size(e, out))); }
static jint words(JNIEnv *e, jclass, jlong app, jobject out) { return sound(hyvel_words(app, at(e, out), size(e, out))); }

static jboolean quick(JNIEnv *, jclass) { return dot(); }

static jint place(JNIEnv *e, jclass, jlong app, jobject out) { return sound(hyvel_place(app, at(e, out), size(e, out))); }

static jint ogg(JNIEnv *e, jclass, jbyteArray packets, jint samples, jobject out) {
    [[gnu::cleanup(let_go)]] Bytes p = bytes(e, packets);
    return sound(hyvel_ogg(p.at, p.size, samples, at(e, out), size(e, out)));
}
static jint imported(JNIEnv *e, jclass, jobject file, jbyteArray digest, jobject out) {
    [[gnu::cleanup(let_go)]] Bytes sum = bytes(e, digest);
    return sound(hyvel_imported(at(e, file), size(e, file), sum.at, sum.size, at(e, out), size(e, out)));
}

// The typing models, dictionaries and emoji. All but `equip`, `convert`, `glyphs` and `stock` run on threads of their own.

static void trim(JNIEnv *, jclass) {
#ifdef __ANDROID__
    mallopt(android_get_device_api_level() >= 34 ? M_PURGE_ALL : M_PURGE, 0);
#endif
}

static jlong models(JNIEnv *, jclass) { return sound(hyvel_models()); }
static jboolean learn(JNIEnv *e, jclass, jlong box, jobject file, jbyteArray path) {
    [[gnu::cleanup(let_go)]] Bytes p = bytes(e, path);
    uint8_t *start = at(e, file);
    size_t n = size(e, file), offset = (uintptr_t)start % sysconf(_SC_PAGESIZE);
    bool ok = sound(hyvel_learn(box, start, n, p.at, p.size));
    if (n) madvise((void *)((uintptr_t)start - offset), n + offset, MADV_DONTNEED);
    return ok;
}
static jint unpack(JNIEnv *e, jclass, jobject file, jobject out) { return sound(hyvel_unpack(at(e, file), size(e, file), at(e, out), size(e, out))); }
static void equip(JNIEnv *, jclass, jlong host, jlong box, jlong ms) { hyvel_equip(host, box, ms); sound(0); }
/// `dictionary` is a file that stays mapped, or null.
static void convert(JNIEnv *e, jclass, jlong host, jobject dictionary, jlong ms) { hyvel_convert(host, at(e, dictionary), size(e, dictionary), ms); sound(0); }

static jint carried(JNIEnv *e, jclass, jbyteArray settings, jobject out) {
    [[gnu::cleanup(let_go)]] Bytes s = bytes(e, settings);
    return sound(hyvel_carried(s.at, s.size, at(e, out), size(e, out)));
}
static jint wanted(JNIEnv *e, jclass, jbyteArray settings, jobject out) {
    [[gnu::cleanup(let_go)]] Bytes s = bytes(e, settings);
    return sound(hyvel_wanted(s.at, s.size, at(e, out), size(e, out)));
}
static jint suggestions(JNIEnv *e, jclass, jbyteArray what) {
    [[gnu::cleanup(let_go)]] Bytes s = bytes(e, what);
    return sound(hyvel_suggestions(s.at, s.size));
}

static jint spend(JNIEnv *e, jclass, jbyteArray what, jobject out) {
    [[gnu::cleanup(let_go)]] Bytes s = bytes(e, what);
    return sound(hyvel_spend(s.at, s.size, at(e, out), size(e, out)));
}

static void stock(JNIEnv *e, jclass, jlong host, jint source, jlong start, jlong size, jbyteArray drawn, jbyteArray recents, jlong ms) {
    [[gnu::cleanup(let_go)]] Bytes d = bytes(e, drawn), r = bytes(e, recents);
    hyvel_stock(host, source, start, size, d.at, d.size, r.at, r.size, ms);
    sound(0);
}

static void glyphs(JNIEnv *e, jclass, jlong host, jbyteArray drawn) {
    [[gnu::cleanup(let_go)]] Bytes d = bytes(e, drawn);
    hyvel_glyphs(host, d.at, d.size);
    sound(0);
}

// The typing log. `Core.java` says which thread may use which.

static jlong take(JNIEnv *, jclass, jlong host) { return sound(hyvel_take(host)); }

static void feel(JNIEnv *e, jclass, jlong host, jfloatArray how) {
    float v[10];
    (*e)->GetFloatArrayRegion(e, how, 0, 10, v);
    hyvel_feel(host, v, 10);
    sound(0);
}

static jlong store(JNIEnv *e, jclass, jbyteArray dir, jlong epoch) {
    [[gnu::cleanup(let_go)]] Bytes d = bytes(e, dir);
    return sound(hyvel_store(d.at, d.size, epoch));
}

static void keep(JNIEnv *e, jclass, jlong box, jlong batch, jlong epoch, jlong room, jlong wall, jlong elapsed, jbyteArray about) {
    [[gnu::cleanup(let_go)]] Bytes a = bytes(e, about);
    hyvel_keep(box, batch, epoch, room, wall, elapsed, a.at, a.size);
    sound(0);
}

static jboolean clear(JNIEnv *, jclass, jlong box, jlong epoch) { return sound(hyvel_clear(box, epoch)); }

static jint look(JNIEnv *e, jclass, jlong box, jboolean on, jlong room, jobject out) { return sound(hyvel_look(box, on, room, at(e, out), size(e, out))); }

static jlong export(JNIEnv *e, jclass, jlong box, jboolean hex, jlong wall, jlong elapsed, jlong offset, jbyteArray text) {
    [[gnu::cleanup(let_go)]] Bytes t = bytes(e, text);
    return sound(hyvel_export(box, hex, wall, elapsed, offset, t.at, t.size));
}

static jint step(JNIEnv *, jclass, jlong trip, jint to, jlong epoch) { return sound(hyvel_step(trip, to, epoch)); }

static jint end(JNIEnv *e, jclass, jlong trip, jlong epoch, jint left, jobject out) { return sound(hyvel_end(trip, epoch, left, at(e, out), size(e, out))); }

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *) {
    JNIEnv *e = NULL;
    if ((*vm)->GetEnv(vm, (void **)&e, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    jclass core = (*e)->FindClass(e, "supply/notes/hyvel/Core");
    const JNINativeMethod all[] = {
        {"open", "()J", open_},
        {"settings", "()J", settings},
        {"close", "(J)V", close_},
        {"tell", "(JIJJJ[B)V", tell},
        {"touch", "(JIIFFJ)Z", touch},
        {"ponder", "(JJ)Z", ponder},
        {"fit", "(JFF)F", fit},
        {"orders", "(JJLjava/nio/ByteBuffer;)I", orders},
        {"draw", "(JJLjava/nio/ByteBuffer;)I", draw},
        {"marks", "(JILjava/nio/ByteBuffer;)I", marks},
        {"nodes", "(JJLjava/nio/ByteBuffer;)I", nodes},
        {"ink", "(JI)I", ink},
        {"print", "(Landroid/graphics/Bitmap;)Landroid/hardware/HardwareBuffer;", print},
        {"stage", "(JJJLjava/nio/ByteBuffer;)I", stage},
        {"words", "(JLjava/nio/ByteBuffer;)I", words},
        {"quick", "()Z", quick},
        {"place", "(JLjava/nio/ByteBuffer;)I", place},
        {"ogg", "([BILjava/nio/ByteBuffer;)I", ogg},
        {"imported", "(Ljava/nio/ByteBuffer;[BLjava/nio/ByteBuffer;)I", imported},
        {"trim", "()V", trim},
        {"models", "()J", models},
        {"learn", "(JLjava/nio/MappedByteBuffer;[B)Z", learn},
        {"unpack", "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I", unpack},
        {"carried", "([BLjava/nio/ByteBuffer;)I", carried},
        {"wanted", "([BLjava/nio/ByteBuffer;)I", wanted},
        {"suggestions", "([B)I", suggestions},
        {"spend", "([BLjava/nio/ByteBuffer;)I", spend},
        {"equip", "(JJJ)V", equip},
        {"convert", "(JLjava/nio/ByteBuffer;J)V", convert},
        {"stock", "(JIJJ[B[BJ)V", stock},
        {"glyphs", "(J[B)V", glyphs},
        {"take", "(J)J", take},
        {"feel", "(J[F)V", feel},
        {"store", "([BJ)J", store},
        {"keep", "(JJJJJJ[B)V", keep},
        {"clear", "(JJ)Z", clear},
        {"look", "(JZJLjava/nio/ByteBuffer;)I", look},
        {"export", "(JZJJJ[B)J", export},
        {"step", "(JIJ)I", step},
        {"end", "(JJILjava/nio/ByteBuffer;)I", end},
    };
    return core && (*e)->RegisterNatives(e, core, all, sizeof all / sizeof *all) == JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}
