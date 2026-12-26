#!/usr/bin/env python3
"""Generate the third-party notices: the full texts of the app up to 0.7
(android/app/src/main/assets/licenses/NOTICES.txt) and the repository's
inventory (THIRD_PARTY_NOTICES.md), from the same crate list. The texts in
the APK are blood/android/notices.py's, which takes from the first what is
still in it.

Sources:
- every crate linked into libkeyboardcore.so for Android (normal
  dependencies of hyvel-android, resolved by `cargo metadata` for
  aarch64-linux-android; the x86_64 build resolves the same set) with the
  licence/notice files the crate itself ships, grouped by identical text;
- data: the typing models, hold-menu characters and emoji, with the notices
  kept in licenses/.

Usage: tools/licenses/gen.py [--check]   (--check fails if either file is stale)
"""
import hashlib
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "android/app/src/main/assets/licenses/NOTICES.txt")
INVENTORY = os.path.join(ROOT, "THIRD_PARTY_NOTICES.md")
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)([-_.].*)?$", re.I)


def metadata(target):
    out = subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        cwd=ROOT,
    )
    return json.loads(out)


def linked_packages(meta, root_name):
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = next(p["id"] for p in meta["packages"] if p["name"] == root_name)
    seen, stack = set(), [root]
    while stack:
        pid = stack.pop()
        if pid in seen:
            continue
        seen.add(pid)
        for dep in nodes[pid]["deps"]:
            dp = pkgs[dep["pkg"]]
            # Proc macros run at build time and are not linked (nor is
            # anything only they depend on).
            if any("proc-macro" in t["kind"] for t in dp["targets"]):
                continue
            if any(k["kind"] is None for k in dep["dep_kinds"]):
                stack.append(dep["pkg"])
    return [pkgs[i] for i in seen]


def data_section():
    lic = os.path.join(ROOT, "licenses")

    def read(name):
        with open(os.path.join(lic, name), encoding="utf-8") as f:
            return f.read().strip()

    return f"""DATA

Typing core (in libkeyboardcore.so)
  The tap and swipe decoders, word lifecycle and model reader are ported
  from Hex (https://github.com/anomalyco/hex, revision b174c41f; bottom-row
  taps over the space bar as missed spaces from 05f2229f, fast-tap
  adaptation from FastTaps.kt at f6c628d5), by
  Christopher Langton and the Hex contributors, MIT licence (below, with
  the English typing model).

Clipboard and autofill
  Clipboard history's rules, the just-copied chip and the autofill chips'
  sizes and layout follow Hex (revision 1ac5167a), MIT licence (below).

Hold-menu characters (in libkeyboardcore.so)
  The character families offered when a key is held, and the symbol pages'
  rows, follow the Android Open Source Project's LatinIME keyboard
  (https://android.googlesource.com/platform/packages/inputmethods/LatinIME,
  revision 127336e9, keyboard text tables and symbol rows), Copyright The
  Android Open Source Project, Apache License 2.0 (text below, with the
  AndroidX libraries), and Hex's letter symbols, symbol holds and keypad
  (MIT, below). Changes: re-entered as Hyvel's own layout data; no LatinIME
  source code is included.

Layouts and symbol shortcuts
  The Colemak and Dvorak rows use AOSP LatinIME at 127336e9 (Apache 2.0).
  The QWERTZ, AZERTY and Spanish arrangements use Hex's KeyboardLetters.kt
  at 6019293e (MIT). Workman by OJ Bucao uses the US Workman alphabet order
  in xkeyboard-config 2.49 (symbols/us, X.Org, https://www.freedesktop.org/wiki/Software/XKeyboardConfig/).
  Additional letter rows and alternatives, and the Hangul, Greek, Czech
  and Slovak composition rules come from Hex at b8c538f8 (KeyboardLetters.kt,
  KeyboardLanguage.swift, HangulComposer.swift, GreekTyping.swift and
  CzechTyping.swift). Copyright (c) 2026 Christopher Langton, MIT (below).
  Hyvel arranges the letters inside its own compact and split frames.

{read("xkeyboard-config.txt")}

Japanese and Simplified Chinese conversion
  The offline Japanese dictionary uses Mozc dictionary_oss at
  a8e9db8d507b46a852ae043b49594e2d2b12a259 (https://github.com/google/mozc).
  Hyvel selects common kana readings, groups grammatical classes and
  quantizes word and connection costs in tools/kana/generate.py.

{read("mozc.txt")}

{read("mozc-dictionary.txt")}

  The Chinese dictionary uses AOSP PinyinIME at
  49aebad1c1cfbbcaa9288ffed5161e79e57c3679 (rawdict_utf16_65105_freq.txt).
  Hyvel filters entries, adds v spellings for ü and packs readings and
  frequency costs in tools/pinyin/generate.py.

{read("pinyinime.txt")}

Local speech and typing models
  From Hex (https://github.com/anomalyco/hex), MIT, by Christopher Langton and
  contributors. Android speech engines, word lists for sentence and clause
  starts, and typing packs de, es, fr, it, nb and pt from 6019293e. English
  and the suggestion filter from b174c41f. Typing files are unchanged.
  Whisper Tiny, Whisper Small and Parakeet are optional downloads.
  Model data credits, sources and licences from Hex follow.

{read("hex/LICENSE.txt")}

{read("hex/model-credits.txt")}

{read("hex/scowl.txt")}

{read("hex/whisper-model.txt")}

{read("hex/whisper.cpp.txt")}

{read("hex/parakeet-model.txt")}

{read("hex/transcribe.cpp.txt")}

{read("hex/libcxx.txt")}

{read("hex/google-books-cc-by-3.0.txt")}

{read("hex/cc-by-4.0.txt")}

{read("hex/cc0-1.0.txt")}

Cactus and Whistle
  Hyvel links the Android arm64 runtime from Cactus 4.2.2, Apache-2.0.
  https://huggingface.co/Cactus-Compute/cactus/tree/7a7cdaecce37d83bea9060a1b8be81daba02c00c/releases/4.2.2/android-arm64
  Whistle is an optional Cactus Compute speech model, Apache-2.0.
  https://huggingface.co/Cactus-Compute/whistle/tree/88cb00eeb8928ddbcd410b491584f938ba030b07

{read("cactus-Apache-2.0.txt")}

Other dictation models
{read("speech-models.txt")}

{read("hex/rla-LICENSE.md")}

{read("hex/rla-README_hunspell_es.txt")}

{read("hex/mpl-1.1.txt")}

Inter typeface (res/font/inter.ttf, the keys' and the suggestion strip's labels)
  Inter 4.1 variable (InterVariable.ttf, https://github.com/rsms/inter/tree/v4.1),
  unmodified, SIL Open Font License 1.1 (below).

{read("inter/OFL.txt")}

Theme palettes (the key colour presets in Theme.java)
  Colour values from Catppuccin, Tokyo Night, Dracula, Nord, Gruvbox,
  Solarized, One Dark, Rosé Pine, Kanagawa and Everforest, each at the
  revision named below, re-entered as Hyvel's preset data and mapped to
  the keyboard's roles. Sources and licences:

{read("themes/NOTICES.txt")}

Swedish typing model (assets/typing/sv.hextm, sv.valid)
  Words and their frequencies: Språkbanken Text (University of
  Gothenburg), corpus word statistics for GP2013, Bloggmix 2017,
  Familjeliv allmänna nöje and Flashback dator,
  https://spraakbanken.gu.se/en/resources, Creative Commons Attribution 4.0
  International (https://creativecommons.org/licenses/by/4.0/). Word
  pairs: Språkbanken Text, "Familjeliv:
  Allmänna rubriker – Nöje" (scrambled sentences),
  https://doi.org/10.23695/v7a6-xe77, Creative Commons Attribution 4.0
  International (https://creativecommons.org/licenses/by/4.0/).
  Changes: lowercased, filtered to Swedish spellings without probable
  misspellings, the 100,000 commonest words and the informative word pairs
  quantized into Hex's HXTM v3 format (tools/dictgen/src/bin/hextm.rs);
  the other listed spellings, with costs, in sv.valid.

Emoji catalogue and search metadata (assets/emoji.tsv)
  Existing Unicode emoji-test snapshot base list (labelled 18.0 by its
  original generator); fully-qualified tone sequences from Unicode 17.0:
  https://www.unicode.org/Public/17.0.0/emoji/emoji-test.txt
  English and Swedish annotation names and keywords from Unicode CLDR 48.2,
  https://github.com/unicode-org/cldr/tree/release-48-2/common/annotations
  and common/annotationsDerived. All under Unicode License v3 (below).
  Changes: preserve existing bases/order, associate tone sequences with
  their bases, extract English/Swedish names and keywords into TSV. No fonts
  included. Source hashes and reproduction: tools/emoji/README.md, gen.py.

{read("Unicode-License-v3.txt")}
"""


def crate_section(packages):
    groups = {}  # text hash -> (text, [crate lines])
    order = []
    missing = []
    for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
        d = os.path.dirname(p["manifest_path"])
        # sharing-links ships its MIT text at the root of its Git workspace.
        if p["name"] == "sharing-links":
            d = os.path.dirname(d)
        files = sorted(f for f in os.listdir(d) if LICENSE_FILE.match(f) and os.path.isfile(os.path.join(d, f)))
        line = f"{p['name']} {p['version']} ({p.get('license') or 'see file'})"
        if not files:
            authors = ", ".join(p.get("authors") or []) or "the crate authors"
            missing.append(f"{line}, {authors}; used under Apache-2.0" if "Apache-2.0" in (p.get("license") or "")
                           else f"{line}, {authors}")
            continue
        for f in files:
            with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                text = fh.read().strip()
            h = hashlib.sha256(text.encode()).hexdigest()
            if h not in groups:
                groups[h] = (text, [])
                order.append(h)
            groups[h][1].append(f"{line} — {f}")
    parts = ["RUST CRATES LINKED INTO libkeyboardcore.so\n"]
    for h in order:
        text, crates = groups[h]
        parts.append("-" * 72)
        parts.append("Applies to:\n" + "\n".join("  " + c for c in crates) + "\n")
        parts.append(text + "\n")
    if missing:
        parts.append("-" * 72)
        parts.append(
            "Crates whose published package ships no licence file; the licence is\n"
            "declared in Cargo.toml (the Apache-2.0 text appears above; no NOTICE file\n"
            "is published for these crates):\n" + "\n".join("  " + m for m in missing) + "\n"
        )
    return "\n".join(parts), len(packages)


def main():
    ours = {"hyvel-android", "hyvel-core"}
    pkgs = [p for p in linked_packages(metadata("aarch64-linux-android"), "hyvel-android") if p["name"] not in ours]
    other = {p["id"] for p in linked_packages(metadata("x86_64-linux-android"), "hyvel-android") if p["name"] not in ours}
    if other != {p["id"] for p in pkgs}:
        sys.exit("x86_64 and arm64 dependency sets differ; extend gen.py")
    crates, n = crate_section(pkgs)
    text = (
        "Hyvel — third-party notices\n\n"
        "Hyvel's own code is MIT licensed, Copyright (c) 2026 Jonatan Jonasson and\n"
        "Hyvel contributors (LICENSE in the source repository). This file lists\n"
        f"the data and the {n} third-party Rust crates shipped in this APK, with the\n"
        "copyright and licence texts they require, and AndroidX\n"
        "autofill/scrolling libraries and their JVM dependencies.\n\n"
        "Powered by GIPHY attribution mark provided by GIPHY for its API.\n"
        "https://developers.giphy.com/docs/api/#attribution\n\n"
        "Offline reactions, resized and re-encoded as looping GIFs for Hyvel\n"
        "Animated Noto Emoji © Google, CC BY 4.0, https://creativecommons.org/licenses/by/4.0/\n"
        "https://googlefonts.github.io/noto-emoji-files/\n\n"
        + "=" * 72 + "\n" + data_section()
        + "\n" + "=" * 72 + "\nANDROIDX AUTOFILL AND SCROLLING / JVM DEPENDENCIES\n\n"
        + open(os.path.join(ROOT, "licenses/androidx/SOURCES.txt"), encoding="utf-8").read()
        + "\n".join(open(os.path.join(ROOT, "licenses/androidx", name), encoding="utf-8").read()
                    for name in ("LICENSE.txt", "Kotlin-LICENSE.txt", "Coroutines-LICENSE.txt",
                                 "JetBrains-annotations-LICENSE.txt", "Guava-LICENSE.txt"))
        + "\n" + "=" * 72 + "\n" + crates
    )
    outputs = {OUT: text, INVENTORY: inventory(pkgs)}
    if "--check" in sys.argv:
        for path, content in outputs.items():
            with open(path, encoding="utf-8") as f:
                if f.read() != content:
                    sys.exit(f"{path} is stale: run tools/licenses/gen.py")
        print(f"up to date ({n} crates)")
        return
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    for path, content in outputs.items():
        with open(path, "w", encoding="utf-8") as f:
            f.write(content)
        print(f"wrote {os.path.relpath(path, ROOT)}: {len(content)} bytes")
    print(f"{n} crates")


def inventory(packages):
    """THIRD_PARTY_NOTICES.md: every third-party component in the repository
    and the APK, its source and licence, and where its full text lives."""
    rows = "\n".join(
        f"| {p['name']} | {p['version']} | {p.get('license') or 'see its licence file'} |"
        for p in sorted(packages, key=lambda p: (p["name"], p["version"]))
    )
    java = [
        line.strip()
        for line in open(os.path.join(ROOT, "licenses/androidx/SOURCES.txt"), encoding="utf-8")
        if re.match(r"^[a-z0-9.\-]+:[a-z0-9.\-]+:[0-9.]+$", line.strip())
    ]
    java_rows = "\n".join(f"| `{c}` | Apache-2.0 |" for c in java)
    return f"""<!-- Generated by tools/licenses/gen.py; edit that script, then run it. -->
# Third-party notices

Hyvel's own code is MIT licensed ([LICENSE](LICENSE)). This file lists the
third-party code and data in this repository, in the APK and in what the app
fetches from here, where each comes from and its licence. The licence and
notice texts are in [`licenses/`](licenses). Those of everything the APK ships
are in the app under About › Licences and sources, put together by
[`blood/android/notices.py`](blood/android/notices.py).
`tools/licenses/gen.py --check` (part of `mise run host`) fails when this file
is stale.

## Shipped

### Code and layout data

| Component | Source | Licence |
|---|---|---|
| Parts of the runtime and library of Blood 0.0.23, in `libhyvel.so` | [Blood](https://github.com/anomalyco/blood) at `v0.0.23`, Anomaly, with the packages `toml` and `zip` ([`blood/package.lock`](blood/package.lock)) and what they come from in turn | MIT ([`blood/LICENSE`](https://github.com/anomalyco/blood/blob/v0.0.23/LICENSE)) and [its own notices](https://github.com/anomalyco/blood/blob/v0.0.23/THIRD-PARTY-NOTICES.md); the build puts both in the app |
| Tap and swipe decoders, word lifecycle, model reader (`blood/typing`) | After [hex](https://github.com/anomalyco/hex) at `b174c41f` (Android `typing/`, `keyboard/`; bottom-row taps over the space bar as missed spaces from `05f2229f`, fast-tap adaptation from `FastTaps.kt` at `f6c628d5`), Christopher Langton and the hex contributors | MIT ([`licenses/hex/LICENSE.txt`](licenses/hex/LICENSE.txt)) |
| Hold-menu character families, symbol-page rows, hold-menu arrangement (`blood/board`) | [AOSP LatinIME](https://android.googlesource.com/platform/packages/inputmethods/LatinIME) at `127336e9` (keyboard text tables, symbol rows, `MoreKeysKeyboard`), re-entered as data; hex's `LetterFeedback.kt`, `KeyboardLetters.kt`, `KeyPads.kt` | Apache-2.0; MIT |
| Clipboard history rules, the just-copied chip, the autofill chips' layout (`blood/shelf`) | After [hex](https://github.com/anomalyco/hex) at `1ac5167a` (Android `keyboard/ClipboardHistory.kt`, `JustCopied.kt`, `InlineAutofill.kt`, `HexKeyboard.kt`) | MIT ([`licenses/hex/LICENSE.txt`](licenses/hex/LICENSE.txt)) |
| Dictation dot scope (`blood/dictate/scope.blood`) and the key colour presets (`blood/paint/palettes.blood`) | After [hex](https://github.com/anomalyco/hex) at `b174c41f` (iOS `HEXShared/DotScope.swift`, `DotScopeShader.metal`; Android `keyboard/KeyColors.kt`) | MIT ([`licenses/hex/LICENSE.txt`](licenses/hex/LICENSE.txt)) |
| Cleaning links and the previews of sharing.sh (`blood/shelf/links.blood`, `previews.blood`) | After [sharing-links](https://github.com/notes-supply/sharing-is-caring) | MIT |
| Theme presets' colours (`blood/paint/palettes.blood`): Catppuccin, Tokyo Night, Dracula, Nord, Gruvbox, Solarized, One Dark, Rosé Pine, Kanagawa, Everforest, Blood | Each project's official palette at a pinned revision (URLs and commits in [`licenses/themes/NOTICES.txt`](licenses/themes/NOTICES.txt) and beside the presets), re-entered as data | MIT; Tokyo Night Apache-2.0 ([`licenses/themes/NOTICES.txt`](licenses/themes/NOTICES.txt)) |

### Data

English is in the APK. The other languages, the dictionaries and the GIFs are fetched from this repository once
someone chooses them. Words and dictionaries are the same as below, in Hyvel's own format (`blood/press`).

| Asset | Source | Licence |
|---|---|---|
| Powered by GIPHY mark | [Official attribution marks](https://media.giphy.com/giphy-attribution-marks.zip) | [GIPHY attribution](https://developers.giphy.com/docs/api/#attribution), for use with GIPHY results only |
| Offline GIFs, resized and re-encoded | [Animated Noto Emoji](https://googlefonts.github.io/noto-emoji-files/?view=docs) © Google | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Additional letter layouts and composition | AOSP LatinIME at 127336e9, Hex at 6019293e and [b8c538f8](https://github.com/anomalyco/hex/tree/b8c538f81349583cc2b8ccc72a35692011a74c99/ios/HEXShared/FullKeyboard), and OJ Bucao’s Workman order from [xkeyboard-config 2.49](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config) | Apache-2.0, MIT and [X.Org notices](licenses/xkeyboard-config.txt) |
| Simplified Chinese Pinyin | [AOSP PinyinIME data at 49aebad1](https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/49aebad1c1cfbbcaa9288ffed5161e79e57c3679/jni/data/), [selection and conversion](tools/pinyin/generate.py) | [Apache-2.0](licenses/pinyinime.txt) |
| Japanese kana and kanji | [Mozc dictionary_oss at a8e9db8d](https://github.com/google/mozc/tree/a8e9db8d507b46a852ae043b49594e2d2b12a259/src/data/dictionary_oss), [selection and conversion](tools/kana/generate.py) | [BSD](licenses/mozc.txt) and [IPAdic and Okinawa notices](licenses/mozc-dictionary.txt) |
| On-device dictation | [Hex Android JNI](third_party/hex/README.md) at 6019293e, whisper.cpp at d1be6fde, transcribe.cpp at 60bed89d, libc++ | MIT and Apache-2.0 with LLVM exceptions, [notices](licenses/hex) |
| Dictation spacing, key height and regional symbols | Adapted from [Hex Android](https://github.com/anomalyco/hex/tree/9e2ee8d3d7816fb97402c30141458cf2fdbb977d/android) at 9e2ee8d3, c67051ea, 4b69d8bc, d845e1a7 and 35c05ddb | [MIT](licenses/hex/LICENSE.txt) |
| Cactus | [Android arm64 runtime 4.2.2](https://huggingface.co/Cactus-Compute/cactus/tree/7a7cdaecce37d83bea9060a1b8be81daba02c00c/releases/4.2.2/android-arm64) and optional [Whistle](https://huggingface.co/Cactus-Compute/whistle/tree/88cb00eeb8928ddbcd410b491584f938ba030b07) model | [Apache 2.0](licenses/cactus-Apache-2.0.txt) |
| Speech weights, offered up to 0.7 | Whisper Tiny and Small Q5_1 by OpenAI and Gerganov. NVIDIA Parakeet TDT-CTC 110M Q8_0, which still is | [MIT](licenses/hex/whisper-model.txt), [CC BY 4.0](licenses/hex/parakeet-model.txt) |
| Speech weights, optional |  Whisper Small and Base Q8_0, Moondream Parakeet Ultra and Klang Pianissimo Q4_K_M, KBLab KB-Whisper Small and Base Q5_0 | [MIT, CC BY 4.0 and Apache 2.0](licenses/speech-models.txt) |
| German, Spanish, French, Italian, Norwegian Bokmål and Portuguese packs and common starter words | [Hex at 6019293e](https://github.com/anomalyco/hex/tree/6019293ef704560bc7084c242cd75e63eba5f10b/android/app/src/main/assets/typing). [Data sources and changes](licenses/hex/model-credits.txt) | MIT, CC BY 3.0, CC BY 4.0, CC0. Spanish spellings filtered with [RLA-ES](licenses/hex/rla-LICENSE.md) under [MPL 1.1](licenses/hex/mpl-1.1.txt) |
| English typing model and sidecars: `assets/typing/en.hextm`, `en.valid`, `en.capitals`, `en.spellings` | Copied unchanged from hex at `b174c41f` (SHA-256 in `assets/typing/SHA256SUMS`). hex's data: Google Books Ngram v3 counts 1980–2019; SCOWL 2020.12.07 (sizes through 70); Leipzig Corpora Collection English news 2023–2025 | hex: MIT. Ngram: CC BY 3.0. SCOWL: permissive notice ([`licenses/hex/scowl.txt`](licenses/hex/scowl.txt)). Leipzig: CC BY 4.0 |
| Suggestion filter `assets/typing/never-suggest.tsv` | hex at `b174c41f`, curated by hex from LDNOOBW `5faf2ba4` | hex: MIT; LDNOOBW: CC BY 4.0 |
| Swedish typing model `assets/typing/sv.hextm`, validity list `sv.valid` | Built by `tools/dictgen` from Språkbanken Text corpus word statistics (GP2013, Bloggmix 2017, Familjeliv allmänna nöje, Flashback dator) and Familjeliv word pairs ([doi:10.23695/v7a6-xe77](https://doi.org/10.23695/v7a6-xe77)) | CC BY 4.0 |
| Emoji catalogue `assets/emoji.tsv` | Unicode `emoji-test.txt` (bases; Unicode 17 tone variants), CLDR 48.2 English and Swedish annotations. Reproduction: [`tools/emoji/README.md`](tools/emoji/README.md) | Unicode License v3 ([`licenses/Unicode-License-v3.txt`](licenses/Unicode-License-v3.txt)) |
| Inter 4.1 `blood/android/inter.ttf` | [rsms/inter](https://github.com/rsms/inter) `v4.1`, weight 600 only and without letterforms that text doesn't get by itself ([`blood/tools/font.py`](blood/tools/font.py)) | SIL OFL 1.1 ([`licenses/inter/OFL.txt`](licenses/inter/OFL.txt)) |
| Vocabulary packs, dictation cleanup prompt, `assets/vocabulary-format.txt`, icons and drawables | Written for Hyvel | MIT (Hyvel) |

Hex used [unmodified RLA-ES source dictionaries](https://github.com/LibreOffice/dictionaries/tree/762abe74008b94b2ff06db6f4024b59a8254c467/es) to filter Spanish spellings. Hyvel ships the resulting model and lists.

## In the repository only (not shipped)

| Item | Source | Licence |
|---|---|---|
| Typing-gate sentences `crates/core/src/tests/data/typing_gate_{{en,sv}}.tsv` | [Tatoeba](https://tatoeba.org), 400 English and 400 Swedish sentences; id and contributor on each row | CC BY 2.0 FR |
| Common words `crates/core/src/tests/data/common-words-{{en,sv}}.txt` | English: SymSpell's frequency list (counts from Google Books Ngram); Swedish: Språkbanken Text word statistics | SymSpell: MIT; Ngram: CC BY 3.0; Språkbanken: CC BY 4.0 |
| Inflections `crates/core/src/tests/data/valid_oov.tsv` | Words that LibreOffice's `en_US` and `sv_SE` Hunspell dictionaries accept and SymSpell's / FrequencyWords' lists lack | Hunspell dictionaries: `en_US` SCOWL-derived (permissive), `sv_SE` LGPL-3.0; a list of 600 words used only as test input |
| Robolectric 4.16.1, Android 15 made ready for it, JUnit and what they need, fetched to run the tests | [`blood/android/jars.txt`](blood/android/jars.txt), from Maven Central and Google | MIT, Apache-2.0, EPL-1.0, BSD, Unicode and others, as each says |
| Gradle wrapper `android/gradle/wrapper/gradle-wrapper.jar`, `android/gradlew*` | [Gradle](https://github.com/gradle/gradle) 8.14.3 | Apache-2.0 |
| Model-build inputs fetched by `tools/dictgen/fetch-data.sh` (not committed) | Språkbanken Text, LibreOffice `en_US`/`sv_SE` Hunspell; `spellbook` crate | as listed in the script; `sv_SE` LGPL-3.0 and `spellbook` MPL-2.0 run at build time only |

### The app up to 0.7: Rust crates linked into `libkeyboardcore.so`

The normal, non-proc-macro dependency closure of `hyvel-android` for
`aarch64-linux-android` (x86_64 resolves the same set). `cargo deny check
licenses` (in `mise run host`) holds the whole Rust graph to a
permissive allowlist.

| Crate | Version | Licence |
|---|---|---|
{rows}

### The app up to 0.7: Java libraries

| Artifact | Licence |
|---|---|
{java_rows}
"""


if __name__ == "__main__":
    main()
