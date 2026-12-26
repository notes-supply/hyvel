#!/usr/bin/env python3
"""compare.py LOGS OLD NEW: what the two made of each log, sorted by what differs. The order of fields doesn't count."""
import collections
import json
import re
import sys


def split(path):
    return open(path, "rb").read()[2:].split(b"\n%\n")


def parse(line):
    try:
        return json.loads(line)
    except ValueError:
        return line


def differ(a, b, path=""):
    """Where two values differ: the paths, without the numbers of list items."""
    if type(a) is type(b) is dict:
        return [p for k in {**a, **b} for p in ([f"{path}.{k} only in {'old' if k in a else 'new'}"] if (k in a) != (k in b) else differ(a[k], b[k], f"{path}.{k}"))]
    if type(a) is type(b) is list:
        return [f"{path}: {'fewer' if len(a) > len(b) else 'more'} items"] if len(a) != len(b) else [p for x, y in zip(a, b) for p in differ(x, y, path + "[]")]
    # 1 and 1.0 are one number to everyone but this language.
    return [] if a == b else [path]


# What only damage can do, and what comes of it. Nothing that a keyboard ever stored has any of these.
KNOWN = {
    "a number too large for its 32 bits: the old one reads infinity, the new one can't read the record": rb"1e\+300",
    "a touch point with one or three numbers: the old one can't read the record": rb'"engine_touch":\[(\d+(,\d+){2,}|\d*)\]',
    "a kind given as a number: the old one counts to it": rb'"(op|type|outcome|via|source)":\d',
    "a clock at the end of its 64 bits": rb'"created_(wall|elapsed)_ms":18446744073709551615',
    "a clock below 0: the old one can't read it": rb'"created_(wall|elapsed)_ms":-\d',
    "a sequence number at the end of its 64 bits: the old one counts past it to 0": rb'"seq":18446744073709551615',
}



def headless(log):
    """The first line, which says what phone it was, can't be read."""
    first = parse(log.split(b"\n")[0])
    return b"\\ud800" in log.split(b"\n")[0] or not (isinstance(first, dict) and first.get("type") == "segment" and "run" not in first)


logs, old, new = (split(p) for p in sys.argv[1:4])
assert len(logs) == len(old) == len(new), (len(logs), len(old), len(new))
assert sum(map(len, logs)) > 100 * len(logs), "there is nothing in these logs"
same = equal = 0
kinds, examples, known = collections.Counter(), {}, collections.Counter()
for i, (a, b) in enumerate(zip(old, new)):
    if a == b:
        same += 1
        continue
    x, y = [[parse(l) for l in side.split(b"\n")] for side in (a, b)]
    found = set(differ(x, y, "")) if len(x) == len(y) else {"other lines"}
    if len(x) == len(y):
        found = {f"{l.get('type', '#') if isinstance(l, dict) else 'text'}{p}" for l, m in zip(x, y) for p in differ(l, m)}
    if not found:
        equal += 1
        continue
    why = [name for name, pattern in KNOWN.items() if re.search(pattern, logs[i])]
    if not why and headless(logs[i]):
        why = ["the first line is broken: the old one then takes the screen to be 0 wide, and every keyboard for a sideways one"]
    if why:
        known[why[0]] += 1
        continue
    for k in found:
        kinds[k] += 1
        examples.setdefault(k, i)
print(f"{len(logs)} logs: {same} the same to the byte, {equal} the same but for the order of fields or how a number is written, {len(logs) - same - equal} different")
for k, n in known.items():
    print(f"  {n}\t{k}")
print(f"  {len(logs) - same - equal - sum(known.values())}\tUNEXPLAINED")
for k, n in kinds.most_common(40):
    print(f"  {n}\t{k}\t(log {examples[k]})")
sys.exit(1 if kinds else 0)
