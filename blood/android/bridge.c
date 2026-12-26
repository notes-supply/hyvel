// The doors between Java and Blood. Bytes cross in direct buffers, so nothing is copied twice.
#include <android/log.h>
#include <jni.h>
#include <stdint.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/utsname.h>
#include <unistd.h>

int32_t blood_last_trap_code(void);
const char *blood_last_trap_msg(void);
uint64_t hyvel_open(void);
void hyvel_close(uint64_t host);
void hyvel_tell(uint64_t host, uint32_t what, int64_t a, int64_t b, uint64_t ms, const uint8_t *text, size_t len);
bool hyvel_touch(uint64_t host, uint32_t finger, uint32_t phase, float x, float y, uint64_t ms);
bool hyvel_ponder(uint64_t host, uint64_t ms);
uint64_t hyvel_orders(uint64_t host, uint64_t now, uint8_t *out, size_t cap);
uint64_t hyvel_nodes(uint64_t host, uint64_t ms, uint8_t *out, size_t cap);
uint32_t hyvel_ink(uint64_t host, uint32_t which);
uint64_t hyvel_draw(uint64_t host, uint64_t ms, uint8_t *out, size_t cap);
uint64_t hyvel_marks(uint64_t host, uint32_t layer, uint8_t *out, size_t cap);
float hyvel_fit(uint64_t host, float width, float height);
uint64_t hyvel_models(void);
uint64_t hyvel_read(const uint8_t *file, size_t size);
bool hyvel_learn(uint64_t models, uint64_t language);
uint64_t hyvel_unpack(const uint8_t *file, size_t size, uint8_t *out, size_t cap);
uint64_t hyvel_wanted(const uint8_t *settings, size_t len, uint8_t *out, size_t cap);
void hyvel_equip(uint64_t host, uint64_t models, uint64_t ms);
uint64_t hyvel_emoji(const uint8_t *drawn, size_t count, const uint8_t *table, size_t size);
void hyvel_stock(uint64_t host, uint64_t emoji, const uint8_t *recents, size_t len, uint64_t ms);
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
uint64_t hyvel_settings(void);
void hyvel_told(uint64_t app, uint32_t what, uint64_t n, uint64_t ms, const uint8_t *text, size_t len);
uint64_t hyvel_asks(uint64_t app, uint8_t *out, size_t cap);
uint64_t hyvel_stage(uint64_t app, uint64_t keys, uint64_t ms, uint8_t *out, size_t cap);
uint64_t hyvel_words(uint64_t app, uint8_t *out, size_t cap);
void hyvel_felt(uint64_t app, uint32_t finger, uint32_t phase, float x, float y, uint64_t ms);
uint64_t hyvel_painted(uint64_t app, uint64_t ms, uint8_t *out, size_t cap);
uint64_t hyvel_strokes(uint64_t app, uint32_t layer, uint8_t *out, size_t cap);
uint64_t hyvel_names(uint64_t app, uint8_t *out, size_t cap);
uint64_t hyvel_place(uint64_t app, uint8_t *out, size_t cap);
uint64_t hyvel_imported(const uint8_t *file, size_t size, const uint8_t *digest, size_t length, uint8_t *out, size_t cap);

// Blood 0.0.23 picks kernel layouts by uname, which an emulator's ARM translation answers with x86_64 (blood#3381).
#ifdef __aarch64__
int uname(struct utsname *out) {
    int bad = (int)syscall(__NR_uname, out);
    if (!bad) strcpy(out->machine, "aarch64");
    return bad;
}
#endif

// A trap has already unwound; what is left can't be trusted, so say why and stop.
static void sound(void) {
    if (blood_last_trap_code()) __android_log_assert(NULL, "Hyvel", "%s", blood_last_trap_msg());
}

static void close_(JNIEnv *e, jclass c, jlong host) { (void)e, (void)c; hyvel_close((uint64_t)host); sound(); }

static jlong open_(JNIEnv *e, jclass c) { (void)e, (void)c; jlong host = (jlong)hyvel_open(); sound(); return host; }

static void tell(JNIEnv *e, jclass c, jlong host, jint what, jlong a, jlong b, jlong ms, jbyteArray text) {
    (void)c;
    jbyte *at = text ? (*e)->GetByteArrayElements(e, text, NULL) : NULL;
    hyvel_tell((uint64_t)host, (uint32_t)what, a, b, (uint64_t)ms, (const uint8_t *)at, at ? (size_t)(*e)->GetArrayLength(e, text) : 0);
    if (at) (*e)->ReleaseByteArrayElements(e, text, at, JNI_ABORT);
    sound();
}

static jboolean touch(JNIEnv *e, jclass c, jlong host, jint finger, jint phase, jfloat x, jfloat y, jlong ms) {
    (void)e, (void)c;
    jboolean key = hyvel_touch((uint64_t)host, (uint32_t)finger, (uint32_t)phase, x, y, (uint64_t)ms);
    sound();
    return key;
}

static jboolean ponder(JNIEnv *e, jclass c, jlong host, jlong ms) { (void)e, (void)c; jboolean more = hyvel_ponder((uint64_t)host, (uint64_t)ms); sound(); return more; }

static jint orders(JNIEnv *e, jclass c, jlong host, jlong now, jobject out) {
    (void)c;
    jint n = (jint)hyvel_orders((uint64_t)host, (uint64_t)now, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jfloat fit(JNIEnv *e, jclass c, jlong host, jfloat width, jfloat height) {
    (void)e, (void)c;
    jfloat tall = hyvel_fit((uint64_t)host, width, height);
    sound();
    return tall;
}

static jint draw(JNIEnv *e, jclass c, jlong host, jlong ms, jobject out) {
    (void)c;
    jint n = (jint)hyvel_draw((uint64_t)host, (uint64_t)ms, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint marks(JNIEnv *e, jclass c, jlong host, jint layer, jobject out) {
    (void)c;
    jint n = (jint)hyvel_marks((uint64_t)host, (uint32_t)layer, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint nodes(JNIEnv *e, jclass c, jlong host, jlong ms, jobject out) {
    (void)c;
    jint n = (jint)hyvel_nodes((uint64_t)host, (uint64_t)ms, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jintArray ink(JNIEnv *e, jclass c, jlong host) {
    (void)c;
    jint all[4];
    for (uint32_t i = 0; i < 4; i++) all[i] = (jint)hyvel_ink((uint64_t)host, i);
    sound();
    jintArray out = (*e)->NewIntArray(e, 4);
    if (out) (*e)->SetIntArrayRegion(e, out, 0, 4, all);
    return out;
}

// The typing models and dictionaries. All but `equip` run on threads of their own.

static jlong models(JNIEnv *e, jclass c) { (void)e, (void)c; jlong box = (jlong)hyvel_models(); sound(); return box; }

static jlong read_(JNIEnv *e, jclass c, jobject file) {
    (void)c;
    jlong box = (jlong)hyvel_read((*e)->GetDirectBufferAddress(e, file), (size_t)(*e)->GetDirectBufferCapacity(e, file));
    sound();
    return box;
}

static jboolean learn(JNIEnv *e, jclass c, jlong box, jlong language) { (void)e, (void)c; jboolean ok = hyvel_learn((uint64_t)box, (uint64_t)language); sound(); return ok; }

static jint unpack(JNIEnv *e, jclass c, jobject file, jobject out) {
    (void)c;
    jint n = (jint)hyvel_unpack((*e)->GetDirectBufferAddress(e, file), (size_t)(*e)->GetDirectBufferCapacity(e, file), (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jstring wanted(JNIEnv *e, jclass c, jbyteArray settings) {
    (void)c;
    // Every file there is takes 9 KB.
    char text[1 << 14] = {0};
    jbyte *at = (*e)->GetByteArrayElements(e, settings, NULL);
    uint64_t n = hyvel_wanted((const uint8_t *)at, (size_t)(*e)->GetArrayLength(e, settings), (uint8_t *)text, sizeof text - 1);
    (*e)->ReleaseByteArrayElements(e, settings, at, JNI_ABORT);
    sound();
    if (n >= sizeof text) __android_log_assert(NULL, "Hyvel", "%s", "more files than there is room for");
    return (*e)->NewStringUTF(e, text);
}

static void equip(JNIEnv *e, jclass c, jlong host, jlong box, jlong ms) { (void)e, (void)c; hyvel_equip((uint64_t)host, (uint64_t)box, (uint64_t)ms); sound(); }

// The emoji. The first runs on the thread that read the table.

static jlong emoji(JNIEnv *e, jclass c, jbyteArray drawn, jbyteArray table) {
    (void)c;
    jbyte *a = (*e)->GetByteArrayElements(e, drawn, NULL), *b = (*e)->GetByteArrayElements(e, table, NULL);
    jlong box = (jlong)hyvel_emoji((const uint8_t *)a, (size_t)(*e)->GetArrayLength(e, drawn), (const uint8_t *)b, (size_t)(*e)->GetArrayLength(e, table));
    (*e)->ReleaseByteArrayElements(e, drawn, a, JNI_ABORT);
    (*e)->ReleaseByteArrayElements(e, table, b, JNI_ABORT);
    sound();
    return box;
}

static void stock(JNIEnv *e, jclass c, jlong host, jlong box, jbyteArray recents, jlong ms) {
    (void)c;
    jbyte *at = (*e)->GetByteArrayElements(e, recents, NULL);
    hyvel_stock((uint64_t)host, (uint64_t)box, (const uint8_t *)at, (size_t)(*e)->GetArrayLength(e, recents), (uint64_t)ms);
    (*e)->ReleaseByteArrayElements(e, recents, at, JNI_ABORT);
    sound();
}

// The typing log. `Core.java` says which thread may use which.

static jlong take(JNIEnv *e, jclass c, jlong host) { (void)e, (void)c; jlong batch = (jlong)hyvel_take((uint64_t)host); sound(); return batch; }

static void feel(JNIEnv *e, jclass c, jlong host, jfloatArray how) {
    (void)c;
    float v[10];
    (*e)->GetFloatArrayRegion(e, how, 0, 10, v);
    hyvel_feel((uint64_t)host, v, 10);
    sound();
}

static jlong store(JNIEnv *e, jclass c, jbyteArray dir, jlong epoch) {
    (void)c;
    jbyte *at = (*e)->GetByteArrayElements(e, dir, NULL);
    jlong box = (jlong)hyvel_store((const uint8_t *)at, (size_t)(*e)->GetArrayLength(e, dir), (uint64_t)epoch);
    (*e)->ReleaseByteArrayElements(e, dir, at, JNI_ABORT);
    sound();
    return box;
}

static void keep(JNIEnv *e, jclass c, jlong box, jlong batch, jlong epoch, jlong room, jlong wall, jlong elapsed, jbyteArray about) {
    (void)c;
    jbyte *at = (*e)->GetByteArrayElements(e, about, NULL);
    hyvel_keep((uint64_t)box, (uint64_t)batch, (uint64_t)epoch, (uint64_t)room, wall, elapsed, (const uint8_t *)at, (size_t)(*e)->GetArrayLength(e, about));
    (*e)->ReleaseByteArrayElements(e, about, at, JNI_ABORT);
    sound();
}

static jboolean clear(JNIEnv *e, jclass c, jlong box, jlong epoch) { (void)e, (void)c; jboolean ok = hyvel_clear((uint64_t)box, (uint64_t)epoch); sound(); return ok; }

static jstring look(JNIEnv *e, jclass c, jlong box, jboolean on, jlong room) {
    (void)c;
    char text[512] = {0};
    hyvel_look((uint64_t)box, on, (uint64_t)room, (uint8_t *)text, sizeof text - 1);
    sound();
    return (*e)->NewStringUTF(e, text);
}

static jlong export(JNIEnv *e, jclass c, jlong box, jboolean hex, jlong wall, jlong elapsed, jlong offset, jbyteArray text) {
    (void)c;
    jbyte *at = (*e)->GetByteArrayElements(e, text, NULL);
    jlong trip = (jlong)hyvel_export((uint64_t)box, hex, wall, elapsed, offset, (const uint8_t *)at, (size_t)(*e)->GetArrayLength(e, text));
    (*e)->ReleaseByteArrayElements(e, text, at, JNI_ABORT);
    sound();
    return trip;
}

static jint step(JNIEnv *e, jclass c, jlong trip, jint to, jlong epoch) { (void)e, (void)c; jint left = (jint)hyvel_step((uint64_t)trip, to, (uint64_t)epoch); sound(); return left; }

static jstring end(JNIEnv *e, jclass c, jlong trip, jlong epoch, jint left) {
    (void)c;
    char text[1024] = {0};
    hyvel_end((uint64_t)trip, (uint64_t)epoch, (uint32_t)left, (uint8_t *)text, sizeof text - 1);
    sound();
    return (*e)->NewStringUTF(e, text);
}

// The settings app's.

/** `dictionary` is a file that stays mapped, or null. */
static void convert(JNIEnv *e, jclass c, jlong host, jobject dictionary, jlong ms) {
    (void)c;
    hyvel_convert((uint64_t)host, dictionary ? (*e)->GetDirectBufferAddress(e, dictionary) : NULL, dictionary ? (size_t)(*e)->GetDirectBufferCapacity(e, dictionary) : 0, (uint64_t)ms);
    sound();
}

static jlong settings(JNIEnv *e, jclass c) { (void)e, (void)c; jlong app = (jlong)hyvel_settings(); sound(); return app; }

static void told(JNIEnv *e, jclass c, jlong app, jint what, jlong n, jlong ms, jbyteArray text) {
    (void)c;
    jbyte *at = (*e)->GetByteArrayElements(e, text, NULL);
    hyvel_told((uint64_t)app, (uint32_t)what, (uint64_t)n, (uint64_t)ms, (const uint8_t *)at, (size_t)(*e)->GetArrayLength(e, text));
    (*e)->ReleaseByteArrayElements(e, text, at, JNI_ABORT);
    sound();
}

static jint asks(JNIEnv *e, jclass c, jlong app, jobject out) {
    (void)c;
    jint n = (jint)hyvel_asks((uint64_t)app, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint stage(JNIEnv *e, jclass c, jlong app, jlong keys, jlong ms, jobject out) {
    (void)c;
    jint n = (jint)hyvel_stage((uint64_t)app, (uint64_t)keys, (uint64_t)ms, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint words(JNIEnv *e, jclass c, jlong app, jobject out) {
    (void)c;
    jint n = (jint)hyvel_words((uint64_t)app, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint painted(JNIEnv *e, jclass c, jlong app, jlong ms, jobject out) {
    (void)c;
    jint n = (jint)hyvel_painted((uint64_t)app, (uint64_t)ms, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint strokes(JNIEnv *e, jclass c, jlong app, jint layer, jobject out) {
    (void)c;
    jint n = (jint)hyvel_strokes((uint64_t)app, (uint32_t)layer, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static jint names(JNIEnv *e, jclass c, jlong app, jobject out) {
    (void)c;
    jint n = (jint)hyvel_names((uint64_t)app, (*e)->GetDirectBufferAddress(e, out), (size_t)(*e)->GetDirectBufferCapacity(e, out));
    sound();
    return n;
}

static void felt(JNIEnv *e, jclass c, jlong app, jint finger, jint phase, jfloat x, jfloat y, jlong ms) {
    (void)e, (void)c;
    hyvel_felt((uint64_t)app, (uint32_t)finger, (uint32_t)phase, x, y, (uint64_t)ms);
    sound();
}

static jstring place(JNIEnv *e, jclass c, jlong app) {
    (void)c;
    char name[64] = {0};
    hyvel_place((uint64_t)app, (uint8_t *)name, sizeof name - 1);
    sound();
    return (*e)->NewStringUTF(e, name);
}

static jstring imported(JNIEnv *e, jclass c, jobject file, jstring digest) {
    (void)c;
    char name[128] = {0};
    const char *sum = (*e)->GetStringUTFChars(e, digest, NULL);
    if (!sum) return NULL;
    hyvel_imported((*e)->GetDirectBufferAddress(e, file), (size_t)(*e)->GetDirectBufferCapacity(e, file), (const uint8_t *)sum, strlen(sum), (uint8_t *)name, sizeof name - 1);
    (*e)->ReleaseStringUTFChars(e, digest, sum);
    sound();
    return (*e)->NewStringUTF(e, name);
}

JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)reserved;
    JNIEnv *e = NULL;
    if ((*vm)->GetEnv(vm, (void **)&e, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    jclass core = (*e)->FindClass(e, "supply/notes/hyvel/Core");
    const JNINativeMethod all[] = {
        {"open", "()J", open_},
        {"close", "(J)V", close_},
        {"tell", "(JIJJJ[B)V", tell},
        {"touch", "(JIIFFJ)Z", touch},
        {"ponder", "(JJ)Z", ponder},
        {"orders", "(JJLjava/nio/ByteBuffer;)I", orders},
        {"fit", "(JFF)F", fit},
        {"draw", "(JJLjava/nio/ByteBuffer;)I", draw},
        {"marks", "(JILjava/nio/ByteBuffer;)I", marks},
        {"nodes", "(JJLjava/nio/ByteBuffer;)I", nodes},
        {"ink", "(J)[I", ink},
        {"models", "()J", models},
        {"read", "(Ljava/nio/ByteBuffer;)J", read_},
        {"learn", "(JJ)Z", learn},
        {"unpack", "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I", unpack},
        {"convert", "(JLjava/nio/ByteBuffer;J)V", convert},
        {"wanted", "([B)Ljava/lang/String;", wanted},
        {"equip", "(JJJ)V", equip},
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
        {"settings", "()J", settings},
        {"told", "(JIJJ[B)V", told},
        {"asks", "(JLjava/nio/ByteBuffer;)I", asks},
        {"stage", "(JJJLjava/nio/ByteBuffer;)I", stage},
        {"words", "(JLjava/nio/ByteBuffer;)I", words},
        {"felt", "(JIIFFJ)V", felt},
        {"painted", "(JJLjava/nio/ByteBuffer;)I", painted},
        {"strokes", "(JILjava/nio/ByteBuffer;)I", strokes},
        {"names", "(JLjava/nio/ByteBuffer;)I", names},
        {"place", "(J)Ljava/lang/String;", place},
        {"imported", "(Ljava/nio/ByteBuffer;Ljava/lang/String;)Ljava/lang/String;", imported},
    };
    return core && (*e)->RegisterNatives(e, core, all, sizeof all / sizeof *all) == JNI_OK ? JNI_VERSION_1_6 : JNI_ERR;
}
