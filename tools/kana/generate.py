#!/usr/bin/env python3
"""Regenerate ja.kana offline with python3 tools/kana/generate.py <dictionary_oss>.

Inputs from https://github.com/google/mozc/tree/a8e9db8d507b46a852ae043b49594e2d2b12a259/src/data/dictionary_oss
See its README.txt for the IPADIC and Okinawa dictionary licenses.
"""

import hashlib
import io
import re
import struct
import sys
import zlib
from collections import Counter, defaultdict
from itertools import islice
from pathlib import Path

OUTPUT = Path(__file__).resolve().parents[2] / "android/app/src/main/assets/typing/ja.kana"
HASHES = {
    "connection_single_column.txt": "07aa59453223ecbff74739b5219da7bfdc6a3691a6f8a13a56fc2d4d509432c5",
    "dictionary00.txt": "5b81c3daccdb4cd61606d61f136ed1f553df64ffde3f3ebcb586e389fb298f83",
    "dictionary01.txt": "1cc98c17fb138adacfa380074519923b3509fa6b153eb2bb71ca0889e090c80a",
    "dictionary02.txt": "5541d559213a80dfd63c81b1e6976f20d5321342103cdb1e3b8aeb727fb4f99f",
    "dictionary03.txt": "2f40116c3fc09edea0989f2856f556a34d25f1cc239b56e7243e175c30290a8f",
    "dictionary04.txt": "1b08889c527afc3dad403f89452d1fc60187fed8131eb1101ffadb0ecb82bc9a",
    "dictionary05.txt": "614b4b8246173e68d80bfaae897dfb4990eac3ee9c8bb2eedc3c1f2a3d681d00",
    "dictionary06.txt": "f22dd6184e46e49ec302b42746626af3d4e0ecd269b3b96316e57343af777c34",
    "dictionary07.txt": "d05ecfb3d4e4ae721637dba56ff63057255ebb8e350b0e2996796df9323a5755",
    "dictionary08.txt": "b5446c22b68efed2f8b070abd8b127d352a74c21398e59ab40dbf5b4f8ae8906",
    "dictionary09.txt": "1258bf824c44186917a6501884f336b7c04aad1983e7d7e60573800ef39aa886",
    "id.def": "07a05a268c3783b7e02b36e4aa591555a2dd19a1f3c93891576740761c154f2d",
    "suggestion_filter.txt": "2c8fccb65be739cadfa3524921584e84914c96b9977bd1d42834d79700eaa6b5",
}


def verified(directory, name):
    data = (directory / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != HASHES[name]:
        raise SystemExit(f"Unexpected SHA-256 for {name}")
    return io.BytesIO(data)


def words(directory, tags):
    exclude = set(verified(directory, "suggestion_filter.txt").read().decode().splitlines())
    for number in range(10):
        for line in verified(directory, f"dictionary0{number}.txt"):
            key, left, right, cost, value, *_ = line.decode().rstrip("\n").split("\t")
            left, right, cost = int(left), int(right), int(cost)
            # Keep general vocabulary, including hiragana particles and endings.
            # Proper names have a very long tail and can crowd out common words.
            tag = tags[left]
            cutoff, penalty = 6750, 0
            if tag.startswith("名詞,固有名詞,人名"):
                cutoff, penalty = 3800, 1500
            elif tag.startswith("名詞,固有名詞"):
                cutoff, penalty = 4950, 750
            # A rare, long, unchanged kana entry can swallow the more
            # natural conversion of a shorter expression within it.
            if key == value and len(key) >= 8 and cost > 4500:
                continue
            if cost <= cutoff and value not in exclude and re.fullmatch("[ぁ-ゖー]{1,20}", key):
                yield key, left, right, cost + penalty, value


def generate(directory):
    readings = defaultdict(dict)
    counts = Counter()
    tags = [line.decode().split()[1] for line in verified(directory, "id.def")]
    for key, left, right, cost, value in words(directory, tags):
        entry = left, right, value
        readings[key][entry] = min(cost, readings[key].get(entry, cost))
        # A particle or auxiliary may have its own class with only one entry.
        for pos in (left, right):
            counts[pos] += 10 if tags[pos].startswith(("助詞,", "助動詞,")) else 1

    # Project Mozc's row-major connection table (previous right, next left)
    # onto the most used grammatical classes plus BOS. Quantize costs by 64.
    # Budget 960² bytes for transitions and keep similar classes adjacent.
    selected = sorted(pos for pos, _ in counts.most_common(959))
    ids = {pos: i for i, pos in enumerate([0] + selected)}
    matrix = verified(directory, "connection_single_column.txt")
    size = int(next(matrix))
    joins = bytearray()
    for pos in range(size):
        row = list(islice(matrix, size))
        if pos in ids:
            for b in ids:
                join = int(row[b]) // 64
                # A sentence often starts with a greeting or time expression.
                # Keep enough context weight for a following verb
                # to favour e.g. 機能する over 昨日する.
                if pos == 0 and tags[b].startswith(("名詞,副詞可能,", "感動詞,")):
                    join = max(0, join - 14)
                joins.append(join)

    offsets = bytearray()
    blob = bytearray()
    entries = 0
    for key, row in sorted(readings.items()):
        choices = sorted(
            (cost, ids[left], ids[right], value.encode())
            for (left, right, value), cost in row.items()
            if left in ids and right in ids
        )
        if not choices:
            continue
        offsets += struct.pack("<I", len(blob))
        blob += bytes([len(key)]) + bytes(ord(c) - 0x3040 for c in key)
        for cost, left, right, text in choices[:32]:
            blob += struct.pack("<HHBB", left, right, cost // 64, len(text)) + text
            entries += 1
    count = len(offsets) // 4
    offsets += struct.pack("<I", len(blob))
    data = struct.pack("<4sII", b"KAN1", len(ids), count) + joins + offsets + blob
    OUTPUT.write_bytes(data)
    print(f"{count} readings, {entries} entries, {len(data)} bytes, "
          f"{len(zlib.compress(data))} compressed")
    print(hashlib.sha256(data).hexdigest(), OUTPUT)


if __name__ == "__main__":
    generate(Path(sys.argv[1]))
