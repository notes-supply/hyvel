#include <jni.h>
#include <cstdint>
#include <cstring>
#include <memory>
#include <vector>
#include "cactus.h"

extern "C" JNIEXPORT jboolean JNICALL
Java_supply_notes_hyvel_Speech_ready(JNIEnv* env, jclass, jobject model) {
    auto weights = static_cast<const unsigned char*>(env->GetDirectBufferAddress(model));
    auto size = env->GetDirectBufferCapacity(model);
    try {
        cactus_set_threads(4);
        return weights && size > 0 && cactus_load(weights, size) >= 0;
    } catch (...) {
        return false;
    }
}

// One recording per isolated process, all of it or a part at a time. The buffers are read-only mappings.
extern "C" JNIEXPORT jbyteArray JNICALL
Java_supply_notes_hyvel_Speech_whistle(JNIEnv* env, jclass, jobject audio, jstring language, jbyteArray keywords, jboolean live) {
    auto pcm = audio ? static_cast<const int16_t*>(env->GetDirectBufferAddress(audio)) : nullptr;
    auto bytes = pcm ? env->GetDirectBufferCapacity(audio) : 0;
    if (bytes < 0 || bytes % 2 || bytes > 2 * 16000 * 120 || (!live && !bytes)) return nullptr;

    try {
        std::vector<float> samples(bytes / 2);
        for (size_t i = 0; i < samples.size(); ++i) samples[i] = pcm[i] / 32768.0f;

        // Upstream reserves 4096 bytes per second for the JSON response.
        std::vector<char> json(4096 * 120);
        auto release = [&](const char* s) { env->ReleaseStringUTFChars(language, s); };
        std::unique_ptr<const char, decltype(release)> hint(
                language ? env->GetStringUTFChars(language, nullptr) : nullptr, release);
        if (language && !hint) return nullptr;
        jsize length = keywords ? env->GetArrayLength(keywords) : 0;
        std::vector<char> terms(length + 1);
        if (length) {
            env->GetByteArrayRegion(keywords, 0, length, reinterpret_cast<jbyte*>(terms.data()));
            if (env->ExceptionCheck()) return nullptr;
        }
        const char* known = length ? terms.data() : nullptr;
        int status = !live ? cactus_transcribe(samples.data(), samples.size(), hint.get(), known, 0, json.data(), json.size())
            : bytes ? cactus_stream_transcribe_process(samples.data(), samples.size(), hint.get(), known, json.data(), json.size())
            : cactus_stream_transcribe_stop(json.data(), json.size());
        auto len = strnlen(json.data(), json.size());
        if (status < 0 || len == json.size()) return nullptr;
        jbyteArray result = env->NewByteArray(len);
        if (result) env->SetByteArrayRegion(result, 0, len, reinterpret_cast<const jbyte*>(json.data()));
        return result;
    } catch (...) {
        return nullptr;
    }
}
