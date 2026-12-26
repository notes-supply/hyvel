"""android/notices.py: prints the notices of everything in the APK, and of what it fetches from Hyvel's repository.

What Hyvel is made of besides code is what the old app was made of, so that part is its own file, which
tools/licenses/gen.py writes. The Rust crates and AndroidX aren't in here. Blood's runtime and library are, with whatever they
came from: the toolchain that built the app brings those texts."""
import re
import shutil
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[2]
before = (root / "android/app/src/main/assets/licenses/NOTICES.txt").read_text()
version = subprocess.check_output(["blood", "--version"], text=True).split()[1]
# A `blood` of another version runs the one that the workspace names, from here. mise has only the right one.
blood = Path.home() / f".blood/toolchains/v{version}"
if not blood.is_dir():
    blood = Path(shutil.which("blood")).resolve().parent


def cut(text, start, end):
    """From the only `start` up to the `end` after it."""
    if text.count(start) != 1:
        sys.exit(f"{text.count(start)} times in the notices, not once: {start!r}")
    at = text.index(start)
    return text[at:text.index(end, at)]


def swap(text, pairs):
    for old, new in pairs:
        if old not in text:
            sys.exit(f"not in the notices any more: {old!r}")
        text = text.replace(old, new)
    return text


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
head = cut(before, "Hyvel — third-party notices", line)
head = swap(head, [(cut(head, "This file lists", "\n\nPowered by"), "This file lists\nwhat this APK, and the words and GIFs it fetches, have from others, with the\ncopyright and licence texts they require.")])
data = swap(cut(before, "DATA\n\nTyping core", line + "ANDROIDX"), [
    ("libkeyboardcore.so", "libhyvel.so"),
    ("(text below, with the\n  AndroidX libraries)", "(text below, with\n  Cactus and Whistle)"),
    ("the full text is with the AndroidX libraries: licenses/androidx/LICENSE.txt in the\nsource, the AndroidX section of the app's notices)", "the full text is above, with Cactus and Whistle)"),
    ("(res/font/inter.ttf, the keys' and the suggestion strip's labels)", "(fonts/inter.ttf, the headings of the settings)"),
    ("  unmodified, SIL Open", "  at weight 600 only and without letterforms that text doesn't get by itself, SIL Open"), ("Theme.java", "the theme table"),
    ("Typing files are unchanged.\n  Whisper Tiny, Whisper Small and Parakeet are optional downloads.", "Their words and\n  numbers are unchanged, in a smaller format of Hyvel's own. Whisper and\n  Parakeet are optional downloads."),
    ("(assets/typing/sv.hextm, sv.valid)", "(sv.pressed, fetched)"),
    ("Hex for Android builds it into libhexenglish.so for Faster English dictation (Labs), with two\nchanges: ggml's crash backtrace stays in process, and only the Parakeet model family is registered.",
     "It is in libspeech.so with these changes: ggml's crash backtrace stays in process, only the\nParakeet model family is registered, and operations that no model here uses are left out of ggml, which whisper.cpp shares.")])
links = re.search(r"-{72}\nApplies to:\n  sharing-links [^\n]*\n\n(.*?)\n-{72}", before, re.S)
if not links:
    sys.exit("no sharing-links in the notices")
print(head + line + data + line + "SHARING.SH LINKS\n\nCleaning links and making previews follows sharing-links\n(https://github.com/notes-supply/sharing-is-caring).\n\n" + links[1]
      + line + f"BLOOD\n\nHyvel is written in Blood {version} (https://blood-lang.org). Parts of its runtime and\nlibrary are in libhyvel.so. Its own notices follow, for all that could be among them.\n\n"
      + "\n\n".join(text.strip() for text in ((blood / "LICENSE").read_text(), linked((blood / "THIRD-PARTY-NOTICES.md").read_text()), (blood / "UNICODE-LICENSE.txt").read_text())))
