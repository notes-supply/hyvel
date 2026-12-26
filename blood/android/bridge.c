// The doors between Java and Blood. Bytes cross in direct buffers, so nothing is copied twice.
#include <android/log.h>
#include <jni.h>
#include <stdint.h>
#include <string.h>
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
uint64_t hyvel_place(uint64_t app, char *out, size_t cap);
uint64_t hyvel_imported(const uint8_t *file, size_t size, const uint8_t *digest, size_t length, char *out, size_t cap);
uint32_t hyvel_ink(uint64_t host, uint32_t which);
uint64_t hyvel_models(void);
uint64_t hyvel_read(const uint8_t *file, size_t size);
bool hyvel_learn(uint64_t models, uint64_t language);
uint64_t hyvel_unpack(const uint8_t *file, size_t size, uint8_t *out, size_t cap);
uint64_t hyvel_wanted(const uint8_t *settings, size_t len, char *out, size_t cap);
void hyvel_equip(uint64_t host, uint64_t models, uint64_t ms);
uint64_t hyvel_emoji(const uint8_t *drawn, size_t count, const uint8_t *table, size_t size);
void hyvel_stock(uint64_t host, uint64_t emoji, const uint8_t *recents, size_t len, uint64_t ms);
void hyvel_convert(uint64_t host, const uint8_t *dictionary, size_t size, uint64_t ms);
uint64_t hyvel_take(uint64_t host);
void hyvel_feel(uint64_t host, const float *how, size_t len);
uint64_t hyvel_store(const uint8_t *dir, size_t len, uint64_t epoch);
void hyvel_keep(uint64_t store, uint64_t batch, uint64_t epoch, uint64_t room, int64_t wall, int64_t elapsed, const uint8_t *about, size_t len);
bool hyvel_clear(uint64_t store, uint64_t epoch);
uint64_t hyvel_look(uint64_t store, bool on, uint64_t room, char *out, size_t cap);
uint64_t hyvel_export(uint64_t store, bool hex, int64_t wall, int64_t elapsed, int64_t offset, const uint8_t *text, size_t len);
uint32_t hyvel_step(uint64_t trip, int32_t to, uint64_t epoch);
uint64_t hyvel_end(uint64_t trip, uint64_t epoch, uint32_t left, char *out, size_t cap);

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

static jintArray ink(JNIEnv *e, jclass, jlong host) {
    jint all[4];
    for (uint32_t i = 0; i < 4; i++) all[i] = (jint)sound(hyvel_ink(host, i));
    jintArray out = (*e)->NewIntArray(e, 4);
    if (out) (*e)->SetIntArrayRegion(e, out, 0, 4, all);
    return out;
}

// The settings app's.

static jint stage(JNIEnv *e, jclass, jlong app, jlong keys, jlong ms, jobject out) { return sound(hyvel_stage(app, keys, ms, at(e, out), size(e, out))); }
static jint words(JNIEnv *e, jclass, jlong app, jobject out) { return sound(hyvel_words(app, at(e, out), size(e, out))); }

static jboolean quick(JNIEnv *, jclass) { return dot(); }

static jstring place(JNIEnv *e, jclass, jlong app) {
    char name[64] = {0};
    sound(hyvel_place(app, name, sizeof name - 1));
    return (*e)->NewStringUTF(e, name);
}

static jstring imported(JNIEnv *e, jclass, jobject file, jbyteArray digest) {
    char name[128] = {0};
    [[gnu::cleanup(let_go)]] Bytes sum = bytes(e, digest);
    sound(hyvel_imported(at(e, file), size(e, file), sum.at, sum.size, name, sizeof name - 1));
    return (*e)->NewStringUTF(e, name);
}

// The typing models, dictionaries and emoji. All but `equip`, `convert` and `stock` run on threads of their own.

static jlong models(JNIEnv *, jclass) { return sound(hyvel_models()); }
static jlong read_(JNIEnv *e, jclass, jobject file) { return sound(hyvel_read(at(e, file), size(e, file))); }
static jboolean learn(JNIEnv *, jclass, jlong box, jlong language) { return sound(hyvel_learn(box, language)); }
static jint unpack(JNIEnv *e, jclass, jobject file, jobject out) { return sound(hyvel_unpack(at(e, file), size(e, file), at(e, out), size(e, out))); }
static void equip(JNIEnv *, jclass, jlong host, jlong box, jlong ms) { hyvel_equip(host, box, ms); sound(0); }
/// `dictionary` is a file that stays mapped, or null.
static void convert(JNIEnv *e, jclass, jlong host, jobject dictionary, jlong ms) { hyvel_convert(host, at(e, dictionary), size(e, dictionary), ms); sound(0); }

static jstring wanted(JNIEnv *e, jclass, jbyteArray settings) {
    // Every file there is takes 9 KB.
    char text[1 << 14] = {0};
    [[gnu::cleanup(let_go)]] Bytes s = bytes(e, settings);
    uint64_t n = sound(hyvel_wanted(s.at, s.size, text, sizeof text - 1));
    if (n >= sizeof text) __android_log_assert(NULL, "Hyvel", "%s", "more files than there is room for");
    return (*e)->NewStringUTF(e, text);
}

static jlong emoji(JNIEnv *e, jclass, jbyteArray drawn, jbyteArray table) {
    [[gnu::cleanup(let_go)]] Bytes d = bytes(e, drawn), t = bytes(e, table);
    return sound(hyvel_emoji(d.at, d.size, t.at, t.size));
}

static void stock(JNIEnv *e, jclass, jlong host, jlong box, jbyteArray recents, jlong ms) {
    [[gnu::cleanup(let_go)]] Bytes r = bytes(e, recents);
    hyvel_stock(host, box, r.at, r.size, ms);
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

static jstring look(JNIEnv *e, jclass, jlong box, jboolean on, jlong room) {
    char text[512] = {0};
    sound(hyvel_look(box, on, room, text, sizeof text - 1));
    return (*e)->NewStringUTF(e, text);
}

static jlong export(JNIEnv *e, jclass, jlong box, jboolean hex, jlong wall, jlong elapsed, jlong offset, jbyteArray text) {
    [[gnu::cleanup(let_go)]] Bytes t = bytes(e, text);
    return sound(hyvel_export(box, hex, wall, elapsed, offset, t.at, t.size));
}

static jint step(JNIEnv *, jclass, jlong trip, jint to, jlong epoch) { return sound(hyvel_step(trip, to, epoch)); }

static jstring end(JNIEnv *e, jclass, jlong trip, jlong epoch, jint left) {
    char text[1024] = {0};
    sound(hyvel_end(trip, epoch, left, text, sizeof text - 1));
    return (*e)->NewStringUTF(e, text);
}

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
        {"ink", "(J)[I", ink},
        {"stage", "(JJJLjava/nio/ByteBuffer;)I", stage},
        {"words", "(JLjava/nio/ByteBuffer;)I", words},
        {"quick", "()Z", quick},
        {"place", "(J)Ljava/lang/String;", place},
        {"imported", "(Ljava/nio/ByteBuffer;[B)Ljava/lang/String;", imported},
        {"models", "()J", models},
        {"read", "(Ljava/nio/ByteBuffer;)J", read_},
        {"learn", "(JJ)Z", learn},
        {"unpack", "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I", unpack},
        {"wanted", "([B)Ljava/lang/String;", wanted},
        {"equip", "(JJJ)V", equip},
        {"convert", "(JLjava/nio/ByteBuffer;J)V", convert},
        {"emoji", "([B[B)J", emoji},
        {"stock", "(JJ[BJ)V", stock},
        {"take", "(J)J", take},
        {"feel", "(J[F)V", feel},
        {"store", "([BJ)J", store},
        {"keep", "(JJJJJJ[B)V", keep},
        {"clear", "(JJ)Z", clear},
        {"look", "(JZJ)Ljava/lang/String;", look},
        {"export", "(JZJJJ[B)J", export},
        {"step", "(JIJ)I", step},
        {"end", "(JJI)Ljava/lang/String;", end},
    };
    return core && (*e)->RegisterNatives(e, core, all, sizeof all / sizeof *all) == JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}
