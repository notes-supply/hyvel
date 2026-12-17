"""Rebuild zh.pinyin with Python 3, using the original AOSP file as argument.

https://android.googlesource.com/platform/packages/inputmethods/PinyinIME/+/49aebad1c1cfbbcaa9288ffed5161e79e57c3679/jni/data/rawdict_utf16_65105_freq.txt
Copyright (c) 2009, The Android Open Source Project. Apache License 2.0.
Hyvel selects flag-zero rows, adds v spellings for lüe/nüe, and re-encodes
the readings and frequencies for lookup in crates/core/src/typing/pinyin.rs.
"""

import hashlib
import math
import sys
from pathlib import Path

source = Path(sys.argv[1]).read_bytes()
if hashlib.sha256(source).hexdigest() != "408700f28a56091fa07f3b849a0f134fbfc71e6b2ae9b3f52973a5b076f599ff":
    sys.exit("Expected AOSP PinyinIME rawdict_utf16_65105_freq.txt at 49aebad1")

rows = []
total = 0
for line in source.decode("utf-16").splitlines():
    word, frequency, flag, *syllables = line.split()
    if flag != "0":
        continue
    count = float(frequency)
    total += count
    widths = "".join(str(len(s)) for s in syllables)
    key = "".join(syllables)
    alias = "".join({"lue": "lve", "nue": "nve"}.get(s, s) for s in syllables)
    for spelling in {key, alias}:
        rows.append((spelling, -count, widths, word))

asset = Path(__file__).resolve().parents[2] / "android/app/src/main/assets/typing/zh.pinyin"
with asset.open("w", encoding="utf-8", newline="\n") as out:
    for key, negative_count, widths, word in sorted(rows):
        cost = round(8 * math.log(total / -negative_count))
        out.write(f"{key}\t{widths}\t{cost}\t{word}\n")
