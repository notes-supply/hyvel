#!/usr/bin/env python3
"""broken.py: breaks one rule of the typing log at a time, in a copy, and says whether the random test with marks notices.
It fails if any break goes unnoticed. Names after it pick rules: `broken.py paused clear`."""
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
BLOOD = os.path.dirname(os.path.dirname(HERE))
COPY = os.path.join(BLOOD, "tools/out/broken/blood")

# What is broken: the file, what it says and what it says then.
RULES = {
    "private mode": ("keyboard/log.blood", " && !k.field.is_private()", ""),
    "an app that wants no learning": ("edit/field.blood", "f.hidden || f.place.private || ", "f.hidden || "),
    "kinds of field": ("keyboard/log.blood", "k.field.place.kind.is_prose() && ", ""),
    "number fields": ("keyboard/log.blood", "k.field.place.kind.is_prose()", "(k.field.place.kind.is_prose() || k.field.place.kind == .Number)"),
    "what is searched for": ("keyboard/log.blood", " && !k.shelf.takes_typing()", ""),
    "the open word, on the way to a password": ("keyboard/keyboard.blood", "    k.field.leave()\n    k.pass_edits()\n", "    k.field.leave()\n    k.pass_edits()\n    k.log_left()\n"),
    "what waits, once it is private": ("dataset/log.blood", "        g.here = .None\n        g.forget()\n", "        g.here = .None\n"),
    "a word begun out of sight": ("dataset/log.blood", "else if writing { let _ = begin_word(mut g, false) }", "else if writing { let _ = begin_word(mut g, true) }"),
    "text before the cursor, after a while in private": ("dataset/log.blood", "    g.count = g.sure\n    lose_text(mut g)\n    g.edits.clear()\n}", "    g.count = g.sure\n}"),
    "paused": ("dataset/log.blood", "if g.run == \"\" || g.paused.is_some() {", "if g.run == \"\" {"),
    "clear, on its way": ("dataset/log.blood", "    g.leaving = []\n    g.weight = 0\n", ""),
    "clear, taken but not stored": ("dataset/store.blood", "if batch.epoch != s.epoch || ", "if "),
    "clear, what waits": ("dataset/log.blood", "    let old = std.mem.replace(mut g, Log { run: run.clone(), epoch })\n", "    g.release()\n    let old = std.mem.replace(mut g, Log { run: run.clone(), epoch })\n"),
    "clear, the files": ("dataset/store.blood", "for name in all { if name != CLEARING {", "for name in all { if name == LOSSES {"),
    "a paste": ("dataset/text.blood", "let keep = from is .Typing | .Emoji", "let keep = from != .Voice"),
    "dictation": ("dataset/text.blood", "let keep = from is .Typing | .Emoji", "let keep = from != .Clipboard"),
    "a word the app had": ("dataset/text.blood", "let ours = last || g.owns(word)", "let ours = true"),
    "deleting what the app had": ("dataset/text.blood", "removed: kept(ours, text) })\n            g.lose(text)", "removed: kept(true, text) })\n            g.lose(text)"),
    "undo of what the app had": ("dataset/text.blood", "let inserted = kept(put == \"\" || e.kept, put)", "let inserted = kept(true, put)"),
    "what undo takes out": ("dataset/text.blood", "let removed = kept(gone == \"\" || g.owns(gone), gone)", "let removed = kept(true, gone)"),
    "the strip for a word the app had": ("dataset/text.blood", "if g.word is .Some(w) { !w.seen } else", "if g.word is .Some(w) { false && !w.seen } else"),
    "what a person wrote in the settings": ("config/store.blood", "if all { r.kind is .Text { .. } || r.key == .Discard }", "if all { r.key == .Discard }"),
    "gaps that tell": ("dataset/log.blood", "    g.count = g.sure\n    lose_text(mut g)", "    lose_text(mut g)"),
}


def main():
    pick = sys.argv[1:]
    shutil.rmtree(os.path.dirname(COPY), ignore_errors=True)
    shutil.copytree(BLOOD, COPY, ignore=shutil.ignore_patterns("out", "target"))
    os.symlink(os.path.join(os.path.dirname(BLOOD), "android"), os.path.join(os.path.dirname(COPY), "android"))
    missed = noticed = 0
    for rule, (name, was, then) in RULES.items():
        if pick and not any(p in rule for p in pick):
            continue
        path = os.path.join(COPY, name)
        text = open(path).read()
        assert text.count(was) == 1, f"{rule}: {name} has this {text.count(was)} times"
        open(path, "w").write(text.replace(was, then))
        run = subprocess.run(["blood", "test", "keyboard", "-k", "marks never", "--seeds", "40"], cwd=COPY, capture_output=True, text=True, env={**os.environ, "BLOOD_JOBS": "4"})
        out = run.stdout + run.stderr
        open(path, "w").write(text)
        cases = re.search(r"fail cases=(\d+)", out)
        said = re.search(r"((a record|a file, [^,]*,|an export) has a mark: .*|\S+ (comes after|has \d+ gestures).*)", out)
        if "passed=1" in out or not cases:
            missed += 1
            print(f"MISSED  {rule}: {'the test passed' if 'passed=1' in out else out[-600:]}", flush=True)
        else:
            noticed += 1
            print(f"noticed {rule}: after {cases[1]} of 40 cases, {said[1][:150] if said else "an assertion: " + (re.search(r"marks_tests.blood:\d+", out) or ["?"])[0]}", flush=True)
    # Said only by a run that got to its end.
    print(f"{noticed} rules broken and noticed, {missed} missed, of {len(RULES)}")
    return 1 if missed or not noticed else 0


if __name__ == "__main__":
    sys.exit(main())
