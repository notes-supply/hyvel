#!/usr/bin/env python3
"""recorded.py OLD NEW: what the two keyboards' logs say of the same typing, sorted by why they differ. A sequence counts up
to where the texts themselves part (`edit` differs on purpose, see rig/README.md). Ids and `seq` are compared by what they
point at. It fails if anything is unexplained."""
import collections
import json
import sys

IDS = {"seq", "gesture", "word", "strip", "cause", "target_word", "resumes", "words", "geometry_id", "bounds_gen", "config_id"}
WHY = {
    "strip": "the old strip shows something else until its worker answers",
    "strip order": "the same words in another order, or one more: the old strip keeps places of the one before",
    "time": "the old call carried no time",
    "settings": "the settings have other names, and personal ones and the learned touches aren't in it",
    "pixels": "the old keyboard's height is a whole number of pixels: less than one pixel",
    "menu": "the old menu has a number of its own and doesn't say when it opened",
    "chord": "the key that asks the app to undo is recorded, and the text before the cursor isn't known after it",
    "left": "a word only taken up and left as it was is a `commit`, not an `undo` or nothing",
    "forgotten": "what came just before a word was taken up waits with it, and is forgotten with it",
    "cause": "a word taken up is told as that touch's doing; the old one only finds it after asking the app",
    "frame": "a key that repeats does so with the screen's frames, which come 8 ms apart in the test",
    "twice": "the old one hears of the same change in the app twice",
    "closed": "a word that was open when another field began has ended; the old one just stops telling of it",
    "end": "its last word was still open when the script ended, so nothing of it was told yet",
    "unseen": "of a word begun or an edit made before recording did, the new one knows less",
    "nothing": "the old one also calls it a correction when nothing changed",
    "costs": "the touch is a part of a pixel elsewhere, or a word that was there already is not read again",
}


def load(path):
    out, now = collections.OrderedDict(), None
    for line in open(path):
        line = line.rstrip("\n")
        if line.startswith("%seq "):
            now = out.setdefault(line[5:], [])
        else:
            now.append(line)
    return out


def steps(lines):
    return [(int(l.split("\t")[0][6:]), l.split("\t", 1)[1]) for l in lines if l.startswith("%step")]


def records(lines, until):
    """What has no time of its own happened as its step began, or, if it had to wait, right after what is before it."""
    out, step, last = [], 1_000_000, 1_000_000
    for l in lines:
        if l.startswith("%step"):
            step = int(l.split("\t")[0][6:])
        elif l[0] == "{":
            r = json.loads(l)
            r["at"] = last = r["ms"] if r["ms"] is not None else step if r["type"] in ("run", "context", "pause") else last
            if r["at"] < until:
                out.append(r)
    return out


def near(a, b, by):
    return isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and abs(a - b) <= by


def differ(a, b, path=""):
    if type(a) is type(b) is dict:
        return [p for k in {**a, **b} if k not in IDS and k != "at" for p in differ(a.get(k, "-"), b.get(k, "-"), f"{path}.{k}")]
    if type(a) is type(b) is list and len(a) == len(b):
        return [p for x, y in zip(a, b) for p in differ(x, y, path + "[]")]
    return [] if a == b or near(a, b, 1e-3) else [(path, a, b)]


def pairs(p, q, key):
    """Both in order: what is the same thing at the same time, and what only one of them has."""
    i = j = 0
    while i < len(p) or j < len(q):
        r, s = p[i] if i < len(p) else None, q[j] if j < len(q) else None
        if r and s and key(r) == key(s) and near(r["at"], s["at"], 8 if r["ms"] is not None else 1000):
            yield r, s
            i, j = i + 1, j + 1
        # Things of one moment can come in another order.
        elif r and s and near(r["at"], s["at"], 8) and any(key(r) == key(t) and near(r["at"], t["at"], 8) for t in q[j:j + 4]):
            yield None, s
            j += 1
        elif s is None or r and r["at"] <= s["at"]:
            yield r, None
            i += 1
        else:
            yield None, s
            j += 1


def why(path, a, b, known):
    if path.endswith(".ms") and a is None:
        return "time"
    if ".settings" in path or ".adaptive" in path:
        return "settings"
    if ".decoded" in path:
        return "costs"
    if path in (".popup.popup", ".popup.opened_ms"):
        return "menu"
    if near(a, b, 1.0) and any(p in path for p in (".rect", ".hit", ".cells", ".y", ".x", ".engine_touch")):
        return "pixels"
    text = path in (".removed", ".restored", ".text", ".composing", ".typed", ".committed", ".picked", ".inserted", ".revised.result", ".revised.removed")
    if text and b is None and known["chord"]:
        return "chord"
    if text and a is None and known["left"]:
        return "left"
    if path in (".index", ".kind"):
        return "strip order"
    if path in (".untouched", ".inserted") and known["unseen"]:
        return "unseen"
    if path == ".autocorrected" and known["same"]:
        return "nothing"
    if path == ".unfinished" and (a is None) == (b is None):
        return "ids"
    if path in (".unfinished", ".discarded") and (known["left"] or known["chord"]):
        return "left" if known["left"] else "chord"
    if near(a, b, 8) and path.endswith((".ms", ".t_ms[]")) or path == ".repeats" and near(a, b, 1) or path == ".actions" and near(len(a), len(b), 1):
        return "frame"
    return None


def shown(rs):
    """What the strip shows after each time, once it has settled, and how often it changed on the way."""
    out = collections.OrderedDict()
    for r in rs:
        if r["type"] == "candidates":
            out.setdefault(r["at"], []).append((None if r["items"] is None else [(i["text"], i["kind"]) for i in r["items"]], r["autocorrect"] is not None))
    return out


def main():
    old, new = load(sys.argv[1]), load(sys.argv[2])
    assert list(old) == list(new) and old
    count, unknown, same, whole, examples = collections.Counter(), collections.Counter(), collections.Counter(), 0, {}

    def odd(what, seq, a, b):
        unknown[what] += 1
        examples.setdefault(what, (seq, a, b))

    for seq in old:
        until = 10 ** 15
        for (at, a), (_, b) in zip(steps(old[seq]), steps(new[seq])):
            if a != b:
                until = last
                break
            last = at
        else:
            whole += 1
        x, y = records(old[seq], until), records(new[seq], until)
        # Backspace takes such a correction back, and from there the two aren't at the same letter any more.
        idle = min((r["at"] for r in x if r.get("op") == "revert_autocorrect" and r["removed"] == r["inserted"] is not None), default=None)
        if idle is not None:
            count["nothing"] += 1
            x, y = ([r for r in side if r["at"] < idle] for side in (x, y))
            until = idle
        known = collections.Counter()
        left = [r["at"] for r in y if r["type"] == "edit" and r["op"] == "commit" and (r["untouched"] or r["typed"] is None) and r["finalized"]]
        chords = [r["at"] for r in y if r["type"] == "edit" and r["op"] == "key" and r["key"] == "char:z"]
        ends = [r["at"] for r in y if r["type"] in ("pause", "stop", "run")] + [until]
        gestures = [{(r["run"], r["gesture"]): r["at"] for r in side if r["type"] == "gesture"} for side in (x, y)]
        for kind in ("run", "context", "geometry", "pause", "stop", "invalidate", "loss", "gesture", "edit"):
            p, q = ([r for r in side if r["type"] == kind] for side in (x, y))
            if kind == "gesture":
                p.sort(key=lambda r: r["at"]); q.sort(key=lambda r: r["at"])
            key = {"gesture": lambda r: (r["kind"], (r["key"] or {}).get("action")), "edit": lambda r: (r["op"], r.get("len"), r.get("key"), r.get("origin")), "invalidate": lambda r: r["reason"]}.get(kind, lambda r: 0)
            for r, s in pairs(p, q, key):
                if r and s:
                    known["chord"], known["left"] = any(c <= s["at"] for c in chords), any(c <= s["at"] for c in left)
                    known["unseen"] = s.get("op") == "commit" and s["typed"] is None or s.get("op") == "undo" and s["origin"] == "composing" and s["removed"] is None
                    known["same"] = s.get("typed") == s.get("committed")
                    found = {why(*d, known) or f"{kind}{d[0]}: {json.dumps(d[1], ensure_ascii=False)[:60]} and {json.dumps(d[2], ensure_ascii=False)[:60]}" for d in differ(r, s)}
                    if kind == "edit" and not near(gestures[0].get((r["run"], r["cause"]), 0), gestures[1].get((s["run"], s["cause"]), 0), 8):
                        found.add("cause" if r["cause"] is None and r["op"] == "adopt" else "edit.cause")
                    found.discard("ids")
                    same[kind] += not found
                    for f in found:
                        if f in WHY:
                            count[f] += 1
                        else:
                            odd(f, seq, r, s)
                elif r:
                    # Until something that forgets, nothing but the word taken up was told of.
                    end = min((e for e in ends if e >= r["at"]), default=0)
                    if (kind == "invalidate" or r.get("op") == "adopt") and any(s["type"] == kind and s.get("op") == r.get("op") and s["at"] == r["at"] for s in y):
                        count["twice"] += 1
                    elif kind == "invalidate" and r["reason"] == "field_changed" and any(s.get("op") == "commit" and s["finalized"] and near(s["at"], r["at"], 1000) for s in y):
                        count["closed"] += 1
                    elif kind == "edit" and r["op"] == "key" and r["key"] == "del" and any((s.get("key") == "del" or s["op"] == "compose_delete") and near(s["at"], r["at"], 60) for s in y if s["type"] == "edit"):
                        count["frame"] += 1
                    elif kind == "edit" and r["op"] == "undo" and r["origin"] == "composing" and r["removed"] == r["inserted"]:
                        count["left"] += 1
                    elif kind == "edit" and r["op"] == "undo" and any(s.get("op") == "undo" and s["at"] == r["at"] and s["removed"] is None for s in y):
                        count["unseen"] += 1
                    elif not any(s["type"] in ("gesture", "edit") and r["at"] <= s["at"] < end for s in y):
                        count["forgotten"] += 1
                    else:
                        odd(f"{kind} {r.get('op', '')} only old", seq, r, None)
                else:
                    if kind == "edit" and s["op"] == "key" and s["key"] == "char:z":
                        count["chord"] += 1
                    elif kind == "edit" and s["op"] == "undo" and s["removed"] is None and any(r.get("op") == "undo" and s["at"] == r["at"] for r in x):
                        count["unseen"] += 1
                    elif kind == "edit" and s["op"] == "commit" and (s["untouched"] or s["typed"] is None):
                        count["left"] += 1
                    elif kind == "edit" and s["op"] == "commit" and s["finalized"] and any(r["type"] == "context" and r["at"] == s["at"] for r in y):
                        count["closed"] += 1
                    elif s["at"] in left or any(t.get("word") == s.get("word") and t["at"] in left for t in y if t["type"] == "edit" and s.get("op") == "adopt" and t["op"] == "commit"):
                        count["left"] += 1
                    elif s["at"] >= max((r["at"] for r in x if r["type"] in ("gesture", "edit")), default=0):
                        count["end"] += 1
                    else:
                        odd(f"{kind} {s.get('op', '')} only new", seq, None, s)
        a, b = shown(x), shown(y)
        count["strip"] += sum(len(v) for v in a.values()) - len(a)
        for at in a:
            if at not in b:
                continue
            u, v = a[at][-1], b[at][-1]
            if u == v:
                same["strip"] += 1
            elif u[0] is None or v[0] is None or not set(u[0][:3]) & set(v[0]):
                if u[0] is None and v[0] is not None and any(c <= at for c in left):
                    count["left"] += 1
                elif v[0] is None and u[0] is not None and any(c <= at for c in chords):
                    count["chord"] += 1
                else:
                    odd("strip", seq, u, v) if (u[0] is None) != (v[0] is None) else count.update(["strip order"])
            else:
                count["strip order"] += 1
    print(f"{len(old)} sequences, {whole} with the same text to the end")
    print("the same in both: " + ", ".join(f"{n} {k}" for k, n in same.most_common()))
    for k, n in count.most_common():
        print(f"  {n}\t{WHY[k]}")
    print(f"  {sum(unknown.values())}\tUNEXPLAINED")
    for k, n in unknown.most_common(30):
        seq, r, s = examples[k]
        cut = lambda v: json.dumps({i: j for i, j in v.items() if i not in ("samples", "settings", "keys", "schema")} if isinstance(v, dict) else v, ensure_ascii=False)[:330]
        print(f"  {n}\t{k}\t({seq})\n\t\told {cut(r)}\n\t\tnew {cut(s)}")
    sys.exit(1 if unknown else 0)


main()
