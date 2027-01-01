"""android/notices.py: prints the notices of everything in the APK, and of what it fetches from Hyvel's repository.

The words are here, the licences in `licenses/`. Blood's runtime and library are in the app too, with whatever they came from:
the toolchain that builds the app brings those texts."""
import re
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parents[2]
version = subprocess.check_output(["blood", "--version"], text=True).split()[1]
blood = Path.home() / f".blood/toolchains/v{version}"


def read(name):
    return (root / "licenses" / name).read_text().strip()


def linked(text):
    """Blood's own notices, but for what is only about its tests, tools and packages that Hyvel doesn't use."""
    ours = ("std/", "compiler/", *re.findall(r'path: "(pkg/[^"]+)"', (root / "blood/package.lock").read_text()))
    intro, *parts = re.split(r"(?m)^(?=## )", text)
    gone = []
    for part in parts:
        paths, files = re.findall(r"(?:std|compiler|pkg|bench)/[\w./-]*", part), re.findall(r"[\w./-]+\.blood", part)
        if paths and (not any(p.startswith(ours) for p in paths) or files and all(f.endswith("_tests.blood") for f in files)):
            gone.append(part)
    names = [re.match(r"## ([^\s(]+)", part)[1] for part in gone]
    # The text of a licence that only one of those has says so in its heading.
    return intro + "".join(p for p in parts if p not in gone and not any(f"({n})" in p.split("\n")[0] for n in names))



line = "\n" + "=" * 72 + "\n"
head = f"""Hyvel — third-party notices

Hyvel's own code is MIT licensed, Copyright (c) 2026 Jonatan Jonasson and
Hyvel contributors (LICENSE in the source repository). This file lists
what this APK, and the words and GIFs it fetches, have from others, with the
copyright and licence texts they require.

Powered by GIPHY attribution mark provided by GIPHY for its API.
https://developers.giphy.com/docs/api/#attribution

Offline reactions, resized and re-encoded as looping GIFs for Hyvel
Animated Noto Emoji © Google, CC BY 4.0, https://creativecommons.org/licenses/by/4.0/
https://googlefonts.github.io/noto-emoji-files/
"""
data = f"""DATA

Typing core (in libhyvel.so)
  The tap and swipe decoders, word lifecycle and model reader are ported
  from Hex (https://github.com/anomalyco/hex, revision b174c41f; bottom-row
  taps over the space bar as missed spaces from 05f2229f, fast-tap
  adaptation from FastTaps.kt at f6c628d5), by
  Christopher Langton and the Hex contributors, MIT licence (below, with
  the English typing model).

Clipboard and autofill
  Clipboard history's rules, the just-copied chip and the autofill chips'
  sizes and layout follow Hex (revision 1ac5167a), MIT licence (below).

Hold-menu characters (in libhyvel.so)
  The character families offered when a key is held, and the symbol pages'
  rows, follow the Android Open Source Project's LatinIME keyboard
  (https://android.googlesource.com/platform/packages/inputmethods/LatinIME,
  revision 127336e9, keyboard text tables and symbol rows), Copyright The
  Android Open Source Project, Apache License 2.0 (text below, with
  Cactus and Whistle), and Hex's letter symbols, symbol holds and keypad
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
  and the suggestion filter from b174c41f. Their words and
  numbers are unchanged, in a smaller format of Hyvel's own. Whisper and
  Parakeet are optional downloads.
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

TinyASR
  Hyvel builds the recognizer and language identification of TinyASR
  (https://github.com/dkaraush/tinyasr, revision c2e03f26), Apache-2.0
  (text above). Changes: its C interface, threads, buffers, memory and
  panics are Hyvel's own (blood/android/speech/tiny), paragraphs are left
  out, and what isn't a kernel is compiled for size. Parts of Rust's core
  and alloc libraries 1.99.1 are in it (https://github.com/rust-lang/rust),
  Apache-2.0 or MIT.

Other dictation models
{read("speech-models.txt")}

{read("silero-vad.txt")}

{read("nvidia-open-model-license.txt")}

{read("hex/rla-LICENSE.md")}

{read("hex/rla-README_hunspell_es.txt")}

{read("hex/mpl-1.1.txt")}

Theme palettes (the key colour presets in the theme table)
  Colour values from Catppuccin, Tokyo Night, Dracula, Nord, Gruvbox,
  Solarized, One Dark, Rosé Pine, Kanagawa and Everforest, each at the
  revision named below, re-entered as Hyvel's preset data and mapped to
  the keyboard's roles. Sources and licences:

{read("themes/NOTICES.txt")}

Swedish typing model (sv.pressed, fetched)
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
  quantized into Hex's HXTM v3 format (tools/dictgen in the
  source at tag v0.8.0-alpha);
  the other listed spellings, with costs, in sv.valid.

Emoji catalogue and search metadata (assets/emoji.bin)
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
links = f"""SHARING.SH LINKS

Links are read by the packages links and words of sharing.sh
(https://github.com/notes-supply/sharing-is-caring).

{read("sharing-links.txt")}
"""
blood_too = f"""BLOOD

Hyvel is written in Blood {version} (https://blood-lang.org). Parts of its runtime and
library are in libhyvel.so. Its own notices follow, for all that could be among them.

""" + "\n\n".join(text.strip() for text in ((blood / "LICENSE").read_text(), linked((blood / "THIRD-PARTY-NOTICES.md").read_text()), (blood / "UNICODE-LICENSE.txt").read_text()))
print(line.join([head, data, links, blood_too]))
