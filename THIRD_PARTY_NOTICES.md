# Third-party notices

Hyvel's own code is MIT licensed ([LICENSE](LICENSE)). This file lists the
third-party code and data in this repository, in the APK and in what the app
fetches from here, where each comes from and its licence. The licence and
notice texts are in [`licenses/`](licenses). Those of everything the APK ships
are in the app under About › Licences and sources, put together by
[`blood/android/notices.py`](blood/android/notices.py). Whoever adds something
of someone else's adds it to both.

## Shipped

### Code and layout data

| Component | Source | Licence |
|---|---|---|
| Parts of the runtime and library of Blood, in `libhyvel.so` | [Blood](https://github.com/anomalyco/blood) at the version that the app names under Licences and sources, Anomaly, with the packages `toml` and `zip` ([`blood/package.lock`](blood/package.lock)) and what they come from in turn | MIT ([`blood/LICENSE`](https://github.com/anomalyco/blood/blob/dev/LICENSE)) and [its own notices](https://github.com/anomalyco/blood/blob/dev/THIRD-PARTY-NOTICES.md); the build puts both in the app |
| Tap and swipe decoders, word lifecycle, model reader (`blood/typing`) | After [hex](https://github.com/anomalyco/hex) at `b174c41f` (Android `typing/`, `keyboard/`; bottom-row taps over the space bar as missed spaces from `05f2229f`, fast-tap adaptation from `FastTaps.kt` at `f6c628d5`), Christopher Langton and the hex contributors | MIT ([`licenses/hex/LICENSE.txt`](licenses/hex/LICENSE.txt)) |
| Hold-menu character families, symbol-page rows, hold-menu arrangement (`blood/board`) | [AOSP LatinIME](https://android.googlesource.com/platform/packages/inputmethods/LatinIME) at `127336e9` (keyboard text tables, symbol rows, `MoreKeysKeyboard`), re-entered as data; hex's `LetterFeedback.kt`, `KeyboardLetters.kt`, `KeyPads.kt` | Apache-2.0; MIT |
| Clipboard history rules, the just-copied chip, the autofill chips' layout (`blood/shelf`) | After [hex](https://github.com/anomalyco/hex) at `1ac5167a` (Android `keyboard/ClipboardHistory.kt`, `JustCopied.kt`, `InlineAutofill.kt`, `HexKeyboard.kt`) | MIT ([`licenses/hex/LICENSE.txt`](licenses/hex/LICENSE.txt)) |
| Dictation dot scope (`blood/dictate/scope.blood`) and the key colour presets (`blood/paint/palettes.blood`) | After [hex](https://github.com/anomalyco/hex) at `b174c41f` (iOS `HEXShared/DotScope.swift`, `DotScopeShader.metal`; Android `keyboard/KeyColors.kt`) | MIT ([`licenses/hex/LICENSE.txt`](licenses/hex/LICENSE.txt)) |
| Reading links, and which of them sharing.sh previews: its packages `links` and `words` ([`blood/package.lock`](blood/package.lock)) | [sharing-is-caring](https://github.com/notes-supply/sharing-is-caring) | MIT ([`licenses/sharing-links.txt`](licenses/sharing-links.txt)) |
| Theme presets' colours (`blood/paint/palettes.blood`): Catppuccin, Tokyo Night, Dracula, Nord, Gruvbox, Solarized, One Dark, Rosé Pine, Kanagawa, Everforest, Blood | Each project's official palette at a pinned revision (URLs and commits in [`licenses/themes/NOTICES.txt`](licenses/themes/NOTICES.txt) and beside the presets), re-entered as data | MIT; Tokyo Night Apache-2.0 ([`licenses/themes/NOTICES.txt`](licenses/themes/NOTICES.txt), its text in [`licenses/cactus-Apache-2.0.txt`](licenses/cactus-Apache-2.0.txt)) |

### Data

All of it is in [`data/`](data) but for the speech weights. English is in the APK. The other languages, the dictionaries
and the GIFs are fetched from this repository once someone chooses them. Words and dictionaries are the same as below, in
Hyvel's own format (`blood/press`).

| Asset | Source | Licence |
|---|---|---|
| Powered by GIPHY mark `blood/android/res/drawable-nodpi/giphy.png` | [Official attribution marks](https://media.giphy.com/giphy-attribution-marks.zip) | [GIPHY attribution](https://developers.giphy.com/docs/api/#attribution), for use with GIPHY results only |
| Offline GIFs `data/gifs`, resized and re-encoded | [Animated Noto Emoji](https://googlefonts.github.io/noto-emoji-files/?view=docs) © Google | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Additional letter layouts and composition | AOSP LatinIME at 127336e9, Hex at 6019293e and [b8c538f8](https://github.com/anomalyco/hex/tree/b8c538f81349583cc2b8ccc72a35692011a74c99/ios/HEXShared/FullKeyboard), and OJ Bucao’s Workman order from [xkeyboard-config 2.49](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config) | Apache-2.0, MIT and [X.Org notices](licenses/xkeyboard-config.txt) |
| Simplified Chinese Pinyin `data/typing/zh.pinyin` | [AOSP PinyinIME data at 49aebad1](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/49aebad1c1cfbbcaa9288ffed5161e79e57c3679/jni/data/), [selection and conversion](tools/pinyin/generate.py) | [Apache-2.0](licenses/pinyinime.txt) |
| Japanese kana and kanji `data/typing/ja.kana` | [Mozc dictionary_oss at a8e9db8d](https://github.com/google/mozc/tree/a8e9db8d507b46a852ae043b49594e2d2b12a259/src/data/dictionary_oss), [selection and conversion](tools/kana/generate.py) | [BSD](licenses/mozc.txt) and [IPAdic and Okinawa notices](licenses/mozc-dictionary.txt) |
| On-device dictation | [Hex Android JNI](third_party/hex/README.md) at 6019293e, whisper.cpp at d1be6fde, transcribe.cpp at 60bed89d, libc++ | MIT and Apache-2.0 with LLVM exceptions, [notices](licenses/hex) |
| Dictation spacing, key height and regional symbols | Adapted from [Hex Android](https://github.com/anomalyco/hex/tree/9e2ee8d3d7816fb97402c30141458cf2fdbb977d/android) at 9e2ee8d3, c67051ea, 4b69d8bc, d845e1a7 and 35c05ddb | [MIT](licenses/hex/LICENSE.txt) |
| Cactus | [Android arm64 runtime 4.2.2](https://huggingface.co/Cactus-Compute/cactus/tree/7a7cdaecce37d83bea9060a1b8be81daba02c00c/releases/4.2.2/android-arm64) and optional [Whistle](https://huggingface.co/Cactus-Compute/whistle/tree/88cb00eeb8928ddbcd410b491584f938ba030b07) model | [Apache 2.0](licenses/cactus-Apache-2.0.txt) |
| TinyASR | [Recognizer and language identification at c2e03f26](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84), built with [Hyvel’s own threads and interface](blood/android/speech/tiny). Its models, trained on [YODAS v3](https://huggingface.co/datasets/espnet/yodas3), and [Silero VAD](https://github.com/snakers4/silero-vad) | Apache 2.0, [CC BY 3.0 and MIT](licenses/speech-models.txt), [Silero’s notice](licenses/silero-vad.txt) |
| Speech weights, offered up to 0.7 | Whisper Tiny and Small Q5_1 by OpenAI and Gerganov. NVIDIA Parakeet TDT-CTC 110M Q8_0, which still is | [MIT](licenses/hex/whisper-model.txt), [CC BY 4.0](licenses/hex/parakeet-model.txt) |
| Speech weights, optional |  Whisper Small and Base Q8_0, Moondream Parakeet Ultra, NVIDIA Parakeet Unified and Klang Pianissimo Q4_K_M, KBLab KB-Whisper Small and Base Q5_0 | [MIT, CC BY 4.0, NVIDIA Open Model License and Apache 2.0](licenses/speech-models.txt), [NVIDIA’s terms](licenses/nvidia-open-model-license.txt) |
| German, Spanish, French, Italian, Norwegian Bokmål and Portuguese packs and common starter words | [Hex at 6019293e](https://github.com/anomalyco/hex/tree/6019293ef704560bc7084c242cd75e63eba5f10b/android/app/src/main/assets/typing). [Data sources and changes](licenses/hex/model-credits.txt) | MIT, CC BY 3.0, CC BY 4.0, CC0. Spanish spellings filtered with [RLA-ES](licenses/hex/rla-LICENSE.md) under [MPL 1.1](licenses/hex/mpl-1.1.txt) |
| English typing model and sidecars: `data/typing/en.hextm`, `en.valid`, `en.capitals`, `en.spellings` | Copied unchanged from hex at `b174c41f` (SHA-256 in `data/typing/SHA256SUMS`). hex's data: Google Books Ngram v3 counts 1980–2019; SCOWL 2020.12.07 (sizes through 70); Leipzig Corpora Collection English news 2023–2025 | hex: MIT. Ngram: CC BY 3.0. SCOWL: permissive notice ([`licenses/hex/scowl.txt`](licenses/hex/scowl.txt)). Leipzig: CC BY 4.0 |
| Suggestion filter `data/typing/never-suggest.tsv` | hex at `b174c41f`, curated by hex from LDNOOBW `5faf2ba4` | hex: MIT; LDNOOBW: CC BY 4.0 |
| Swedish typing model `data/typing/sv.hextm`, validity list `sv.valid` | Built by [`tools/dictgen` at `v0.8.0-alpha`](https://github.com/notes-supply/hyvel/tree/v0.8.0-alpha/tools/dictgen) from Språkbanken Text corpus word statistics (GP2013, Bloggmix 2017, Familjeliv allmänna nöje, Flashback dator) and Familjeliv word pairs ([doi:10.23695/v7a6-xe77](https://doi.org/10.23695/v7a6-xe77)) | CC BY 4.0 |
| Emoji catalogue `data/emoji.tsv` | Unicode `emoji-test.txt` (bases; Unicode 17 tone variants), CLDR 48.2 English and Swedish annotations. Reproduction: [`tools/emoji/README.md`](tools/emoji/README.md) | Unicode License v3 ([`licenses/Unicode-License-v3.txt`](licenses/Unicode-License-v3.txt)) |
| Vocabulary packs, dictation cleanup prompt, `data/vocabulary-format.txt`, icons and drawables | Written for Hyvel | MIT (Hyvel) |

Hex used [unmodified RLA-ES source dictionaries](https://github.com/LibreOffice/dictionaries/tree/762abe74008b94b2ff06db6f4024b59a8254c467/es) to filter Spanish spellings. Hyvel ships the resulting model and lists.

## In the repository only (not shipped)

| Item | Source | Licence |
|---|---|---|
| Typing-gate sentences `blood/trial/gate/{en,sv}.tsv` | [Tatoeba](https://tatoeba.org), 400 English and 400 Swedish sentences; id and contributor on each row | CC BY 2.0 FR |
| Common words `blood/trial/gate/common-{en,sv}.txt` | English: SymSpell's frequency list (counts from Google Books Ngram); Swedish: Språkbanken Text word statistics | SymSpell: MIT; Ngram: CC BY 3.0; Språkbanken: CC BY 4.0 |
| Inflections `blood/trial/gate/unlisted.tsv` | Words that LibreOffice's `en_US` and `sv_SE` Hunspell dictionaries accept and SymSpell's / FrequencyWords' lists lack | Hunspell dictionaries: `en_US` SCOWL-derived (permissive), `sv_SE` LGPL-3.0; a list of 600 words used only as test input |
| Robolectric 4.16.1, Android 15 made ready for it, JUnit and what they need, fetched to run the tests | [`blood/android/jars.txt`](blood/android/jars.txt), from Maven Central and Google | MIT, Apache-2.0, EPL-1.0, BSD, Unicode and others, as each says |
| What the Swedish typing model was built from and with (not here) | Språkbanken Text, LibreOffice `en_US`/`sv_SE` Hunspell; `spellbook` crate | as listed in [its script](https://github.com/notes-supply/hyvel/blob/v0.8.0-alpha/tools/dictgen/fetch-data.sh); `sv_SE` LGPL-3.0 and `spellbook` MPL-2.0 run at build time only |
