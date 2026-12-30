#include <jni.h>
#include <string.h>
#include <unistd.h>
#define TINY(name) JNIEXPORT JNICALL Java_supply_notes_hyvel_Tiny_##name

static int there(JNIEnv *env, jstring file, const char *what) {
    const char *path = (*env)->GetStringUTFChars(env, file, 0);
    int is = !access(path, R_OK) && strstr(path, what);
    (*env)->ReleaseStringUTFChars(env, file, path);
    return is;
}

static jbyteArray says(JNIEnv *env, const char *words, int n) {
    jbyteArray out = (*env)->NewByteArray(env, n);
    (*env)->SetByteArrayRegion(env, out, 0, n, (const jbyte *) words);
    return out;
}

static char wanted[128];
static jsize packs;
jlong TINY(load)(JNIEnv *env, jclass c, jstring voice, jstring tongues, jobjectArray all, jint threads) {
    const char *named[] = {"/tinyasr-sv-", "/tinyasr-en-"};
    packs = (*env)->GetArrayLength(env, all);
    for (jsize i = 0; i < packs; i++) if (i > 1 || !there(env, (*env)->GetObjectArrayElement(env, all, i), named[i])) return 0;
    return there(env, voice, "/tinyasr-speech-") && there(env, tongues, "/tinyasr-tongue-");
}
void TINY(free)(JNIEnv *env, jclass c, jlong handle) {}
void TINY(abort)(JNIEnv *env, jclass c, jlong job) {}
jbyteArray TINY(decode)(JNIEnv *env, jclass c, jlong handle, jshortArray pcm, jstring languages, jstring hints, jlong job) { return says(env, "Hello at once.", 14); }
jboolean TINY(begin)(JNIEnv *env, jclass c, jlong handle, jstring languages, jstring hints) {
    const char *l = (*env)->GetStringUTFChars(env, languages, 0);
    strcpy(wanted, "Heard ");
    wanted[6] = '0' + packs;
    strcpy(wanted + 7, " ");
    strncat(wanted, l, 100);
    (*env)->ReleaseStringUTFChars(env, languages, l);
    return JNI_TRUE;
}
jbyteArray TINY(feed)(JNIEnv *env, jclass c, jlong handle, jshortArray sound, jboolean last) { return last ? says(env, wanted, strlen(wanted)) : says(env, "Hello\0from", 10); }
void TINY(leave)(JNIEnv *env, jclass c, jlong handle) {}
