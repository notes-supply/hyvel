// Two builds of ggml's kernels lie in this library, under names of their own (CMakeLists.txt). These are all that the
// engines call them by, and here the chip decides: dot products of small numbers take a fifth of the instructions.
#include <sys/auxv.h>
#include <asm/hwcap.h>
#include <cstddef>
#include <jni.h>
#include "ggml-cpu.h"

static bool dot() {
    constexpr unsigned long all = HWCAP_ASIMDDP | HWCAP_FPHP | HWCAP_ASIMDHP;
    static const bool has = (getauxval(AT_HWCAP) & all) == all;
    return has;
}

#define PICK(type, name, params, args) \
    extern "C" type name##_any params; \
    extern "C" type name##_dot params; \
    extern "C" type name params { return dot() ? name##_dot args : name##_any args; }

PICK(ggml_backend_reg_t, ggml_backend_cpu_reg, (void), ())
PICK(ggml_threadpool_t, ggml_threadpool_new, (ggml_threadpool_params * p), (p))
PICK(void, ggml_threadpool_free, (ggml_threadpool_t p), (p))
PICK(void, ggml_threadpool_pause, (ggml_threadpool_t p), (p))

// Parakeet's ggml came with faster ways to multiply matrices, and Whisper's without: with them it chose other words on the
// better chips. So each keeps what it had. `Speech.java` lets one of them compute at a time. The kernels ask here.
extern "C" int parakeet_computes = 0;

extern "C" jbyteArray Java_parakeet_decode(JNIEnv *, jobject, jlong, jshortArray, jint, jobjectArray, jlong);
extern "C" JNIEXPORT jbyteArray JNICALL Java_ly_anoma_hex_speech_Parakeet_decode(JNIEnv *env, jobject self, jlong model, jshortArray sound, jint count, jobjectArray words, jlong job) {
    parakeet_computes = 1;
    jbyteArray said = Java_parakeet_decode(env, self, model, sound, count, words, job);
    parakeet_computes = 0;
    return said;
}

// Only the message of a program that ends by an exception nobody caught would spell names out. That takes 125 kB.
extern "C" char *__cxa_demangle(const char *, char *, size_t *, int *status) {
    if (status) *status = -1;
    return nullptr;
}
