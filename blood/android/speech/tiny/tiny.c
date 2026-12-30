#include <jni.h>
#include <fcntl.h>
#include <pthread.h>
#include <setjmp.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <time.h>
#include <unistd.h>

typedef struct Tiny Tiny;
Tiny *tiny_load(const char *voice, const char *tongues, const char *const *packs, size_t n, size_t threads);
void tiny_free(Tiny *);
bool tiny_decode(Tiny *, const int16_t *sound, size_t n, const char *languages, const char *hints, int64_t job);
bool tiny_begin(Tiny *, const char *languages, const char *hints);
bool tiny_feed(Tiny *, const int16_t *sound, size_t n, bool last);
void tiny_leave(Tiny *);
const char *tiny_said(const Tiny *, size_t *n);
void tiny_broke(void);

static _Thread_local jmp_buf *out;

_Noreturn void tiny_fail(void) {
    if (out) _longjmp(*out, 1);
    abort();
}

static int64_t nanos(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

double tiny_now(void) { return nanos() / 1e9; }

const uint8_t *tiny_map(const char *path, size_t *n) {
    int f = open(path, O_RDONLY | O_CLOEXEC);
    struct stat s;
    void *at = MAP_FAILED;
    if (f >= 0 && !fstat(f, &s) && s.st_size > 0) at = mmap(NULL, *n = (size_t) s.st_size, PROT_READ, MAP_PRIVATE, f, 0);
    if (f >= 0) close(f);
    return at == MAP_FAILED ? NULL : at;
}

void tiny_unmap(const uint8_t *at, size_t n) { munmap((void *) at, n); }

void tiny_drop(const char *path) { unlink(path); }

static bool put(int f, const uint8_t *from, size_t n) {
    for (ssize_t some; n; from += some, n -= (size_t) some) if ((some = write(f, from, n)) <= 0) return false;
    return true;
}

void tiny_keep(const char *path, size_t was, const uint8_t head[64], const uint8_t *file, size_t n) {
    char part[1024];
    struct stat s;
    struct statvfs room;
    if (snprintf(part, sizeof part, "%s.ready.part", path) >= (int) sizeof part) return;
    if (stat(path, &s) || (size_t) s.st_size != was || statvfs(path, &room) || room.f_bavail * (uint64_t) room.f_frsize < n + (64 << 20)) return;
    int f = open(part, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (f < 0) return;
    bool whole = put(f, head, 64) && put(f, file, n) && !fsync(f);
    if (close(f) || !whole || access(path, F_OK) || rename(part, path)) unlink(part);
}

static _Atomic int64_t stopped = INT64_MIN;

bool tiny_stopped(int64_t job) { return atomic_load(&stopped) == job; }

typedef void (*Task)(const void *with, size_t i);

#define MOST 8
#define SPIN 50000

static struct {
    pthread_mutex_t lock;
    pthread_cond_t wake, done;
    pthread_t threads[MOST];
    int count, handles;
    bool open, quit;
    _Atomic unsigned job;
    _Atomic int busy, asleep;
    _Atomic size_t next;
    _Atomic bool failed;
    Task task;
    const void *with;
    size_t n;
} crew = {.lock = PTHREAD_MUTEX_INITIALIZER, .wake = PTHREAD_COND_INITIALIZER, .done = PTHREAD_COND_INITIALIZER};

static void rest(void) {
#ifdef __aarch64__
    __asm__ volatile("isb");
#else
    __builtin_ia32_pause();
#endif
}

static void work(void) {
    jmp_buf here, *was = out;
    if (_setjmp(here)) {
        atomic_store(&crew.failed, true);
        atomic_store(&crew.next, crew.n);
    } else {
        out = &here;
        for (size_t i; !atomic_load(&crew.failed) && (i = atomic_fetch_add(&crew.next, 1)) < crew.n;) crew.task(crew.with, i);
    }
    out = was;
}

static void *worker(void *seen_) {
    unsigned seen = (unsigned) (uintptr_t) seen_;
    for (;;) {
        for (int64_t until = nanos() + SPIN; atomic_load(&crew.job) == seen && nanos() < until;) for (int i = 0; i < 16; i++) rest();
        pthread_mutex_lock(&crew.lock);
        while (!crew.quit && !(crew.open && crew.job != seen)) {
            crew.asleep++;
            pthread_cond_wait(&crew.wake, &crew.lock);
            crew.asleep--;
        }
        if (crew.quit) break;
        seen = crew.job;
        crew.busy++;
        pthread_mutex_unlock(&crew.lock);
        work();
        pthread_mutex_lock(&crew.lock);
        if (--crew.busy == 0) pthread_cond_signal(&crew.done);
        pthread_mutex_unlock(&crew.lock);
    }
    pthread_mutex_unlock(&crew.lock);
    return NULL;
}

void tiny_share(size_t n, Task task, const void *with) {
    pthread_mutex_lock(&crew.lock);
    crew.task = task;
    crew.with = with;
    crew.n = n;
    crew.next = 0;
    crew.failed = false;
    crew.open = true;
    crew.job++;
    bool wake = crew.asleep > 0;
    pthread_mutex_unlock(&crew.lock);
    if (wake) pthread_cond_broadcast(&crew.wake);
    work();
    pthread_mutex_lock(&crew.lock);
    crew.open = false;
    pthread_mutex_unlock(&crew.lock);
    for (int64_t until = nanos() + SPIN; crew.busy && nanos() < until;) for (int i = 0; i < 16; i++) rest();
    pthread_mutex_lock(&crew.lock);
    while (crew.busy) pthread_cond_wait(&crew.done, &crew.lock);
    pthread_mutex_unlock(&crew.lock);
    if (crew.failed) tiny_fail();
}

static void gather(int threads) {
    crew.handles++;
    crew.quit = false;
    while (crew.count < threads - 1 && !pthread_create(&crew.threads[crew.count], NULL, worker, (void *) (uintptr_t) crew.job)) crew.count++;
}

static void dismiss(void) {
    if (--crew.handles) return;
    pthread_mutex_lock(&crew.lock);
    crew.quit = true;
    pthread_mutex_unlock(&crew.lock);
    pthread_cond_broadcast(&crew.wake);
    while (crew.count) pthread_join(crew.threads[--crew.count], NULL);
}

#define SAFELY(what) ({ \
    jmp_buf here; \
    bool fine = false; \
    if (!_setjmp(here)) { out = &here; what; fine = true; } \
    out = NULL; \
    if (!fine) tiny_broke(); \
    fine; })

static const char *chars(JNIEnv *env, jstring s) { return s ? (*env)->GetStringUTFChars(env, s, NULL) : NULL; }

static void release(JNIEnv *env, jstring s, const char *c) { if (c) (*env)->ReleaseStringUTFChars(env, s, c); }

static jshort *sound(JNIEnv *env, jshortArray pcm, jsize *n) {
    *n = pcm ? (*env)->GetArrayLength(env, pcm) : 0;
    jshort *to = malloc(*n * sizeof *to + 1);
    if (to) (*env)->GetShortArrayRegion(env, pcm, 0, *n, to);
    return to;
}

static void forget(jshort *pcm, jsize n) {
    for (volatile jshort *p = pcm; n--;) *p++ = 0;
    free(pcm);
}

static jbyteArray said(JNIEnv *env, Tiny *t) {
    size_t n;
    const char *text = tiny_said(t, &n);
    jbyteArray to = (*env)->NewByteArray(env, (jsize) n);
    if (to) (*env)->SetByteArrayRegion(env, to, 0, (jsize) n, (const jbyte *) text);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    return to;
}

#define JNI(type, name) JNIEXPORT type JNICALL Java_supply_notes_hyvel_Tiny_##name

JNI(jlong, load)(JNIEnv *env, jclass c, jstring voice, jstring tongues, jobjectArray packs, jint threads) {
    jsize n = packs ? (*env)->GetArrayLength(env, packs) : 0;
    if (n < 1 || n > 32) return 0;
    const char *a = chars(env, voice), *b = chars(env, tongues), *paths[32] = {0};
    jstring names[32] = {0};
    bool all = a && b;
    for (jsize i = 0; i < n; i++) all &= (paths[i] = chars(env, names[i] = (*env)->GetObjectArrayElement(env, packs, i))) != NULL;
    Tiny *volatile t = NULL;
    threads = threads < 1 ? 1 : threads > MOST ? MOST : threads;
    if (all) {
        gather(threads);
        SAFELY(t = tiny_load(a, b, paths, n, crew.count + 1));
        if (!t) dismiss();
    }
    for (jsize i = 0; i < n; i++) release(env, names[i], paths[i]);
    release(env, voice, a);
    release(env, tongues, b);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    return (jlong) (intptr_t) t;
}

JNI(void, free)(JNIEnv *env, jclass c, jlong handle) {
    Tiny *t = (Tiny *) (intptr_t) handle;
    if (!t) return;
    SAFELY(tiny_free(t));
    dismiss();
}

JNI(jbyteArray, decode)(JNIEnv *env, jclass c, jlong handle, jshortArray pcm, jstring languages, jstring hints, jlong job) {
    Tiny *t = (Tiny *) (intptr_t) handle;
    if (!t || !pcm) return NULL;
    const char *a = chars(env, languages), *b = chars(env, hints);
    jsize n;
    jshort *s = sound(env, pcm, &n);
    volatile bool ok = false;
    if (a && s) SAFELY(ok = tiny_decode(t, s, n, a, b ? b : "", job));
    if (s) forget(s, n);
    release(env, languages, a);
    release(env, hints, b);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    return ok ? said(env, t) : NULL;
}

JNI(jboolean, begin)(JNIEnv *env, jclass c, jlong handle, jstring languages, jstring hints) {
    Tiny *t = (Tiny *) (intptr_t) handle;
    if (!t) return false;
    const char *a = chars(env, languages), *b = chars(env, hints);
    volatile bool ok = false;
    if (a) SAFELY(ok = tiny_begin(t, a, b ? b : ""));
    release(env, languages, a);
    release(env, hints, b);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    return ok;
}

JNI(jbyteArray, feed)(JNIEnv *env, jclass c, jlong handle, jshortArray pcm, jboolean last) {
    Tiny *t = (Tiny *) (intptr_t) handle;
    if (!t || !pcm) return NULL;
    jsize n;
    jshort *s = sound(env, pcm, &n);
    volatile bool ok = false;
    if (s) {
        SAFELY(ok = tiny_feed(t, s, n, last));
        forget(s, n);
    }
    return ok ? said(env, t) : NULL;
}

JNI(void, leave)(JNIEnv *env, jclass c, jlong handle) {
    Tiny *t = (Tiny *) (intptr_t) handle;
    if (t) SAFELY(tiny_leave(t));
}

JNI(void, abort)(JNIEnv *env, jclass c, jlong job) { atomic_store(&stopped, job); }
