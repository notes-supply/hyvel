// Calls the speech engines as `Speech.java` does, through their JNI functions and a stand-in for Java:
//     [THREADS=4] probe -- whisper|small|parakeet MODEL LANGUAGES HINTS SOUND.wav...
// It prints what they hear, and for Whisper how likely it thought each of several LANGUAGES, in millionths.
#include <jni.h>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>
#include <thread>
#include <vector>

#define WHISPER(type, name, ...) extern "C" __attribute__((weak)) type Java_ly_anoma_hex_speech_Whisper_##name(JNIEnv *, jobject, __VA_ARGS__)
#define PARAKEET(type, name, ...) extern "C" __attribute__((weak)) type Java_ly_anoma_hex_speech_Parakeet_##name(JNIEnv *, jobject, __VA_ARGS__)
WHISPER(jlong, load, jobject, jstring);
WHISPER(jboolean, threadPool, jlong, jint, jlong);
WHISPER(jbyteArray, decode, jlong, jboolean, jshortArray, jint, jint, jstring, jboolean, jstring, jlong, jobject);
extern "C" __attribute__((weak)) jlongArray Java_ly_anoma_hex_speech_Whisper_language(JNIEnv *, jobject);
PARAKEET(jlong, load, jstring, jint);
PARAKEET(jbyteArray, decode, jlong, jshortArray, jint, jobjectArray, jlong);

// Java's text, and its arrays of numbers and of text, as far as the engines look into them.
struct Text : _jstring { std::string s; };
struct Shorts : _jshortArray { std::vector<jshort> v; };
struct Bytes : _jbyteArray { std::string v; };
struct Longs : _jlongArray { std::vector<jlong> v; };
struct Texts : _jobjectArray { std::vector<Text *> v; };
static std::map<jarray, jsize> lengths;

static JNINativeInterface java() {
    JNINativeInterface j{};
    j.GetStringUTFChars = [](JNIEnv *, jstring s, jboolean *) { return static_cast<Text *>(s)->s.c_str(); };
    j.ReleaseStringUTFChars = [](JNIEnv *, jstring, const char *) {};
    j.ExceptionCheck = [](JNIEnv *) -> jboolean { return false; };
    j.DeleteLocalRef = [](JNIEnv *, jobject) {};
    j.GetArrayLength = [](JNIEnv *, jarray a) { return lengths[a]; };
    j.GetShortArrayRegion = [](JNIEnv *, jshortArray a, jsize at, jsize n, jshort *to) { memcpy(to, &static_cast<Shorts *>(a)->v[at], 2 * n); };
    j.GetObjectArrayElement = [](JNIEnv *, jobjectArray a, jsize i) -> jobject { return static_cast<Texts *>(a)->v[i]; };
    j.NewByteArray = [](JNIEnv *, jsize n) -> jbyteArray { auto b = new Bytes; b->v.resize(n); return b; };
    j.SetByteArrayRegion = [](JNIEnv *, jbyteArray a, jsize at, jsize n, const jbyte *from) { memcpy(&static_cast<Bytes *>(a)->v[at], from, n); };
    j.NewLongArray = [](JNIEnv *, jsize n) -> jlongArray { auto b = new Longs; b->v.resize(n); return b; };
    j.SetLongArrayRegion = [](JNIEnv *, jlongArray a, jsize at, jsize n, const jlong *from) { memcpy(&static_cast<Longs *>(a)->v[at], from, 8 * n); };
    return j;
}

int main(int count, char **args) {
    // Some builds of QEMU keep a program's name to themselves.
    while (count && strcmp(*args, "--")) ++args, --count;
    if (count < 6) return 2;
    static const JNINativeInterface all = java();
    JNIEnv env{&all};
    const std::string how = args[1];
    const bool parakeet = how == "parakeet";
    const int threads = getenv("THREADS") ? atoi(getenv("THREADS")) : 4;
    Text file, languages, hints;
    file.s = args[2], languages.s = args[3], hints.s = args[4];
    int bad = 0;
    // Whisper makes no pool of threads on a process's first one.
    std::thread([&] {
        const jlong model = parakeet ? Java_ly_anoma_hex_speech_Parakeet_load(&env, nullptr, &file, threads) : Java_ly_anoma_hex_speech_Whisper_load(&env, nullptr, nullptr, &file);
        if (!model) { puts("no model"); bad = 1; return; }
        if (!parakeet && !Java_ly_anoma_hex_speech_Whisper_threadPool(&env, nullptr, model, threads, 0)) { puts("no pool"); bad = 1; return; }
        for (int i = 5; i < count; ++i) {
            Shorts pcm;
            FILE *f = fopen(args[i], "rb");
            if (!f || fseek(f, 44, SEEK_SET)) { bad = 1; return; }
            jshort some[4096];
            for (size_t n; (n = fread(some, 2, 4096, f)) > 0;) pcm.v.insert(pcm.v.end(), some, some + n);
            fclose(f);
            Texts words;
            if (!hints.s.empty()) words.v.push_back(&hints);
            lengths[&pcm] = pcm.v.size(), lengths[&words] = words.v.size();
            const auto start = std::chrono::steady_clock::now();
            auto said = static_cast<Bytes *>(parakeet ? Java_ly_anoma_hex_speech_Parakeet_decode(&env, nullptr, model, &pcm, pcm.v.size(), &words, i)
                : Java_ly_anoma_hex_speech_Whisper_decode(&env, nullptr, model, how == "small", &pcm, pcm.v.size(), threads, &languages, false, hints.s.empty() ? nullptr : &hints, i, nullptr));
            fprintf(stderr, "%s: %.2f s\n", args[i], std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count());
            printf("%s\n%s\n", strrchr(args[i], '/') + 1, said ? said->v.c_str() : "nothing");
            if (!said) bad = 1;
            if (!parakeet) {
                auto sure = static_cast<Longs *>(Java_ly_anoma_hex_speech_Whisper_language(&env, nullptr));
                printf("%lld: %lld %lld %lld\n", (long long)sure->v[0], (long long)sure->v[2], (long long)sure->v[3], (long long)sure->v[4]);
            }
            puts("");
        }
    }).join();
    return bad;
}
