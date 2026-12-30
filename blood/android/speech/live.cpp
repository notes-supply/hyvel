#include <jni.h>
#include <algorithm>
#include <string>
#include <vector>
#include "transcribe.h"
#include "transcribe/parakeet.h"

extern "C" int parakeet_computes;

namespace {
struct Computes {
    Computes() { parakeet_computes = 1; }
    ~Computes() { parakeet_computes = 0; }
};

constexpr size_t STEP = 16640, STILL = 3 * STEP, AGAIN = 2 * STEP;

struct Live {
    std::vector<std::string> terms;
    std::string before, now;
    std::vector<float> heard;
    size_t still = 0, fed = 0;
} live;

bool start(transcribe_session *session) {
    std::vector<const char *> words;
    for (const auto &term : live.terms) words.push_back(term.c_str());
    transcribe_run_params run;
    transcribe_run_params_init(&run);
    run.vocabulary = words.empty() ? nullptr : words.data();
    run.n_vocabulary = static_cast<int32_t>(words.size());
    transcribe_parakeet_buffered_stream_ext steps;
    transcribe_parakeet_buffered_stream_ext_init(&steps);
    transcribe_stream_params stream;
    transcribe_stream_params_init(&stream);
    stream.family = &steps.ext;
    transcribe_stream_reset(session);
    return transcribe_stream_begin(session, &run, &stream) == TRANSCRIBE_OK;
}

std::string joined(const std::string &text) { return live.before.empty() || text.empty() ? live.before + text : live.before + " " + text; }

bool hear(transcribe_session *session, const float *pcm, size_t n) {
    if (transcribe_stream_feed(session, pcm, static_cast<int>(n), nullptr) != TRANSCRIBE_OK) return false;
    transcribe_stream_text text;
    transcribe_stream_text_init(&text);
    if (transcribe_stream_get_text(session, &text) != TRANSCRIBE_OK) return false;
    std::string now = std::string(text.committed_text ? text.committed_text : "") + (text.tentative_text ? text.tentative_text : "");
    live.fed += n;
    live.still = now == live.now ? live.still + n : 0;
    live.now = now;
    return true;
}

bool end(transcribe_session *session, size_t until, std::string &stands) {
    if (transcribe_stream_finalize(session, nullptr) != TRANSCRIBE_OK) return false;
    for (int i = 0, n = transcribe_n_tokens(session); i < n; ++i) {
        transcribe_token token;
        transcribe_token_init(&token);
        if (transcribe_get_token(session, i, &token) != TRANSCRIBE_OK || !token.text) return false;
        if (token.t0_ms * 16 >= static_cast<int64_t>(until)) break;
        stands += token.text;
    }
    stands.erase(0, stands.find_first_not_of(' '));
    return true;
}

bool follow(transcribe_session *session, const float *pcm, size_t n) {
    if (!hear(session, pcm, n)) return false;
    live.heard.insert(live.heard.end(), pcm, pcm + n);
    if (live.heard.size() > AGAIN) live.heard.erase(live.heard.begin(), live.heard.end() - AGAIN);
    if (live.now.empty() || live.still < STILL) return true;
    std::string stands;
    if (!end(session, live.fed - AGAIN, stands)) return false;
    live.before = joined(stands);
    live.now.clear();
    live.fed = 0;
    live.still = 0;
    return start(session) && hear(session, live.heard.data(), live.heard.size());
}
}

extern "C" JNIEXPORT jboolean JNICALL
Java_supply_notes_hyvel_Speech_begin(JNIEnv *env, jclass, jlong handle, jobjectArray vocabulary) {
    try {
        auto session = reinterpret_cast<transcribe_session *>(handle);
        if (!session || !transcribe_model_accepts_ext_kind(transcribe_get_model(session), TRANSCRIBE_EXT_SLOT_STREAM, TRANSCRIBE_EXT_KIND_PARAKEET_BUFFERED_STREAM)) return false;
        live = {};
        for (jsize i = 0, n = env->GetArrayLength(vocabulary); i < n; ++i) {
            auto term = static_cast<jstring>(env->GetObjectArrayElement(vocabulary, i));
            const char *chars = term ? env->GetStringUTFChars(term, nullptr) : nullptr;
            if (!chars) return false;
            live.terms.emplace_back(chars);
            env->ReleaseStringUTFChars(term, chars);
            env->DeleteLocalRef(term);
        }
        Computes now;
        return start(session);
    } catch (...) {
        return false;
    }
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_supply_notes_hyvel_Speech_feed(JNIEnv *env, jclass, jlong handle, jshortArray sound, jboolean last) {
    try {
        auto session = reinterpret_cast<transcribe_session *>(handle);
        const jsize n = env->GetArrayLength(sound);
        std::vector<jshort> steps(n);
        env->GetShortArrayRegion(sound, 0, n, steps.data());
        if (!session || env->ExceptionCheck()) return nullptr;
        std::vector<float> pcm(n);
        for (jsize i = 0; i < n; ++i) pcm[i] = steps[i] / 32768.0f;
        Computes now;
        for (size_t at = 0; at < pcm.size(); at += STEP) if (!follow(session, &pcm[at], std::min(STEP, pcm.size() - at))) return nullptr;
        if (last && transcribe_stream_finalize(session, nullptr) != TRANSCRIBE_OK) return nullptr;
        std::string said = joined(last ? transcribe_full_text(session) : live.now);
        if (!last) said += '\0';
        jbyteArray out = env->NewByteArray(static_cast<jsize>(said.size()));
        if (out) env->SetByteArrayRegion(out, 0, static_cast<jsize>(said.size()), reinterpret_cast<const jbyte *>(said.data()));
        return out;
    } catch (...) {
        return nullptr;
    }
}

extern "C" JNIEXPORT void JNICALL
Java_supply_notes_hyvel_Speech_leave(JNIEnv *, jclass, jlong handle) {
    transcribe_stream_reset(reinterpret_cast<transcribe_session *>(handle));
    live = {};
}
