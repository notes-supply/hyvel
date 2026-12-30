// Hex's two speech libraries for the computer: they open any file that doesn't begin with "unfit", and always hear the same.
#include <jni.h>
#include <stdio.h>
#include <string.h>
#define HEX(name) JNIEXPORT JNICALL Java_ly_anoma_hex_speech_##name

static jlong opens(JNIEnv *env, jstring file) {
    const char *path = (*env)->GetStringUTFChars(env, file, 0);
    char head[6] = "";
    FILE *f = fopen(path, "rb");
    (*env)->ReleaseStringUTFChars(env, file, path);
    if (!f) return 0;
    fread(head, 1, 5, f);
    fclose(f);
    return strcmp(head, "unfit") ? 1 : 0;
}

static jbyteArray says(JNIEnv *env, const char *words) {
    jbyteArray out = (*env)->NewByteArray(env, strlen(words));
    (*env)->SetByteArrayRegion(env, out, 0, strlen(words), (const jbyte *) words);
    return out;
}

jlong HEX(Parakeet_load)(JNIEnv *env, jobject o, jstring file, jint threads) { return opens(env, file); }
void HEX(Parakeet_free)(JNIEnv *env, jobject o, jlong handle) {}
void HEX(Parakeet_abort)(JNIEnv *env, jobject o, jlong job) {}
jbyteArray HEX(Parakeet_decode)(JNIEnv *env, jobject o, jlong handle, jshortArray pcm, jint count, jobjectArray words, jlong job) { return says(env, "Hello from Parakeet.\n0\t400\tHello"); }
#define OWN(name) JNIEXPORT JNICALL Java_supply_notes_hyvel_Speech_##name
static int fed;
jboolean OWN(begin)(JNIEnv *env, jclass c, jlong handle, jobjectArray words) { fed = 0; return JNI_TRUE; }
jbyteArray OWN(feed)(JNIEnv *env, jclass c, jlong handle, jshortArray sound, jboolean last) {
    fed += (*env)->GetArrayLength(env, sound);
    if (last) return says(env, "Hello from a stream.");
    jbyteArray out = (*env)->NewByteArray(env, 10);
    (*env)->SetByteArrayRegion(env, out, 0, 10, (const jbyte *) "Hello\0from");
    return out;
}
void OWN(leave)(JNIEnv *env, jclass c, jlong handle) {}
jlong HEX(Whisper_load)(JNIEnv *env, jobject o, jobject weights, jstring file) { return opens(env, file); }
void HEX(Whisper_free)(JNIEnv *env, jobject o, jlong handle) {}
void HEX(Whisper_abort)(JNIEnv *env, jobject o, jlong job) {}
jboolean HEX(Whisper_threadPool)(JNIEnv *env, jobject o, jlong handle, jint threads, jlong mask) { return JNI_TRUE; }
jbyteArray HEX(Whisper_decode)(JNIEnv *env, jobject o, jlong handle, jboolean small, jshortArray pcm, jint count, jint threads, jstring language, jboolean translate, jstring prompt, jlong job, jobject progress) { return says(env, " Hello from Whisper."); }
