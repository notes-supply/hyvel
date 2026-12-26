#!/usr/bin/env python3
"""make.py COUNT SEED [KIND]: random logs as a phone could have stored them, each led by a line "%".

KIND: `whole` (as recorded), `old` (versions 1 to 5, without the fields they lacked), `cut` (a file ends anywhere) or
`damaged` (anything wrong anywhere). Without it, some of each. All of the text is made up.
"""
import json
import random
import sys

WORDS = "the teh its fine går hej y3s I'm “ok” 🙂 ß a naïve\\path tab\there".split(" ") + ["två ord", "", "\u0007", "漢字", "é"]
LETTERS = list("abcdefghijklmnopqrstuvwxyz1234567890.,åäö")
REASONS = "external_change guarded_rejection field_changed finish_input config_changed".split()
OUTCOMES = "tap rollover_tap hold repeat modifier popup_pick popup_dismissed popup_closed scrub cancelled no_key stale_geometry activated swipe delete_slide".split()
VIAS = "tap hold rollover repeat popup scrub accessibility toolbar swipe slide word_repeat".split()
KINDS = "typed correction completion prediction shortcut conversion segment swipe script".split()
ORIGINS = "typing candidate emoji clipboard voice gif".split()


class Log:
    def __init__(self, r, version):
        self.r, self.version, self.lines = r, version, []
        self.ms, self.wall, self.elapsed = r.randrange(10**6, 10**9), 1_795_000_000_000 + r.randrange(-10**10, 10**10), r.randrange(10**6, 10**9)
        self.runs = [self.new_run(i) for i in range(r.choice([1, 1, 1, 2, 3]))]

    def new_run(self, i):
        run = dict(name=f"{self.r.getrandbits(48):x}{self.r.choice(['', '.1'])}", seq=0, gesture=0, word=0, strip=0, field=0, open=None, own="", last=None, geometry=None, density=self.r.choice([1.0, 2.625, 3.5]))
        return run

    def f(self, top, places=3):
        v = round(self.r.uniform(-top / 20, top), self.r.choice([0, 1, places, 7]))
        return v + 0.0 if self.r.random() < 0.9 else int(v)  # no -0.0

    def text(self, may=0.15):
        return None if self.r.random() < may else self.r.choice(WORDS)

    def put(self, run, kind, /, **body):
        r = self.r
        self.ms += r.choice([0, 0, 1, 7, 40, 120, 900, 5000, 10**6 if r.random() < 0.05 else 60])
        run["seq"] += 1 if r.random() < 0.985 else r.randrange(2, 9)
        # A loss on the way to storage has no number, and what was edited while a field closed had no time.
        seq = None if kind == "loss" and body.get("stage") == "outbox" else run["seq"]
        self.lines.append(dict(run=run["name"], seq=seq, ms=None if r.random() < 0.03 else self.ms, type=kind, **body))

    def segment(self):
        r = self.r
        self.lines.append(dict(type="segment", schema="hyvel.personal-dataset", schema_version=self.version, epoch=1, created_wall_ms=self.wall + self.ms - self.elapsed, created_elapsed_ms=self.ms,
                               app=dict(version="0.7.25-alpha", version_code=83), device=dict(manufacturer=r.choice(["Synthetic", ""]), model="Demo", android_api=36),
                               display=dict(density=2.5, width_px=r.choice([1028, 2200]), height_px=2200)))

    def context(self, run):
        r = self.r
        if r.random() < 0.7:
            run["field"] += 1
            run["own"], run["open"] = "", None
        body = dict(field=run["field"], editor_kind="text", multiline=r.random() < 0.5, enter_action=r.random() < 0.3, language=r.choice(["auto", "en", "sv"]), content_profile="prose",
                    window_profile=r.choice(["narrow", "wide"]), config_id="cb56adfa1a4e863f")
        if self.version >= 6:
            body["settings"] = r.choice([dict(autocorrect=r.random() < 0.7, swipe=True, haptics=r.choice([0, 25]), vibration_style=r.choice(["off", "hyvel"]), learn_words=True), {}, None])
            body["adaptive"] = r.choice([None, dict(on=True, in_use=r.random() < 0.5, labelled=r.randrange(900), fields=3)])
        self.put(run, "context", **body)

    def geometry(self, run):
        r, keys = self.r, []
        w = r.choice([100.0, 101.85, 88.123])
        for row in range(4):
            for col in range(10):
                c = LETTERS[(row * 10 + col) % len(LETTERS)]
                action = r.choice(["backspace", "enter", "shift", "space", "layer:sym", "layer:base", "text:ab"]) if r.random() < 0.12 else "text:" + c
                x, y = round(col * w, 3), round(row * 140.5, 3)
                keys.append(dict(id=row * 256 + col, row=row, col=col, src_row=None if row == 0 else row - 1, src_col=col, action=action, shifted=None, hold=None, label=r.choice([None, "?123"]), alts=["text:%"],
                                 width_units=1.0, rect=[x, y, w, 140.5], hit=[x, y, w, 140.5]))
        run["geometry"] = dict(geometry_id=f"{r.getrandbits(64):016x}", bounds_gen=1, width_px=r.choice([1028, 2208]), height_px=700, density=run["density"], mode="compact", layer_index=0, layer_id=r.choice(["base", "symbols", "sym"]),
                               overlay_above_px=r.choice([0, 252]), key_gap_x_px=13.3, key_gap_y_px=23.3, hit_y_max_px=700.0, config_id="x", keys=keys)
        self.put(run, "geometry", **run["geometry"])

    def gesture(self, run, number, via, outcome=None):
        r, g = self.r, run["geometry"]
        key = r.choice(g["keys"]) if g and r.random() < 0.95 else None
        outcome = outcome or r.choice(OUTCOMES)
        n = r.choice([0, 1, 3, 3, 3, 12]) if outcome != "swipe" else 30
        down = dict(ms=None if r.random() < 0.02 else self.ms, x=self.f(1000), y=self.f(560))
        if key:
            down["x"], down["y"] = key["rect"][0] + self.f(key["rect"][2]), key["rect"][1] + self.f(140)
        some = lambda top: None if r.random() < 0.3 else self.f(top)
        events = ["down"] + ["move"] * max(0, n - 2) + [r.choice(["up", "up", "cancel", "move"])]
        t = sorted(self.f(400, 1) for _ in range(n))
        samples = dict(t_ms=t, x=[down["x"] + self.f(200 if outcome == "swipe" else 6) for _ in t], y=[down["y"] + self.f(200 if outcome == "swipe" else 6) for _ in t])
        for name in "pressure size touch_major touch_minor tool_major tool_minor orientation".split():
            samples[name] = [some(1 if name in ("pressure", "size") else 40) for _ in t]
        samples["tool_type"] = [r.choice([1, None]) for _ in t]
        samples["historical"] = [r.random() < 0.3 for _ in t]
        samples["event"] = events[: len(t)]
        popup = dict(popup=1, opened_ms=None, cells=[[1.0, 2.0, 3.0, 4.0]], items=["text:@", "text:à"], default=0, selections=[dict(ms=1, index=None)], committed=r.choice([None, 0, 1])) if outcome.startswith("popup") else None
        body = dict(gesture=number, source="touch", kind="pointer", field=run["field"], pointer=r.randrange(4), device=r.choice([3, None]), geometry_id=g["geometry_id"] if g else None, layer="base",
                    key=dict(id=key["id"], row=key["row"], col=key["col"], action=key["action"]) if key else None, down=down if r.random() < 0.98 else None,
                    up=dict(ms=self.ms, x=down["x"] + self.f(90), y=down["y"], key=r.choice([key["id"] if key else None, 257, None])) if r.random() < 0.9 else None, concurrent=r.choice([0, 0, 0, 1]), outcome=outcome,
                    phases=[dict(ms=self.ms, phase="alt_pending")], actions=[dict(ms=self.ms, action=key["action"] if key else "text:a", via=via)] if via else [], repeats=0, popup=popup, samples=samples, samples_truncated=0)
        if self.version >= 2 and r.random() < 0.9:
            body["actions_truncated"] = 0
        if r.random() < 0.06:
            body.update(source=r.choice(["accessibility", "toolbar"]), kind=r.choice(["toolbar", "activate_key"]), down=None, up=None)
        self.put(run, "gesture", **body)

    def op(self, run):
        """One edit that follows from the ones before it, most of the time."""
        r, word = self.r, run["open"]
        new = self.version >= 2
        opt = lambda **more: more if new else {}
        say = lambda t: t if r.random() < 0.93 else None
        decoded = lambda: dict(decoded=dict(readings=[dict(text=r.choice(WORDS), cost=self.f(30)) for _ in range(r.randrange(4))], typed_cost=r.choice([None, 14.3175]), typed_known=r.choice([True, False, None]),
                                            known_in=["en"], decode_us=r.choice([None, 1800]))) if self.version >= 6 and r.random() < 0.5 else {}
        choice = r.random()
        if choice < 0.5:
            if not word or r.random() < 0.03:
                run["word"] += 1
                word = run["open"] = dict(id=run["word"], text="")
            c = r.choice(LETTERS)
            word["text"] += c
            return word["id"], dict(op="compose", appended=say(c), composing=say(word["text"]), len=len(word["text"]), engine_touch=r.choice([None, [100, 200]]), **decoded())
        if choice < 0.6 and word:
            gone, word["text"] = word["text"][-1:], word["text"][:-1]
            if not word["text"]:
                run["open"] = None
            return word["id"], dict(op="compose_delete", removed=say(gone), composing=say(word["text"]), len=len(word["text"]))
        if choice < 0.78 and word:
            sep, fixed = r.choice([" ", ". ", "", ","]), r.random() < 0.25
            became = r.choice(WORDS) if fixed else word["text"]
            revised = {}
            if fixed and self.version >= 4 and r.random() < 0.4:
                revised = dict(revised=dict(word=r.choice([run["last"], None]), removed=say(run["own"][-3:]), result=r.choice([None, "it's"])))
            run["own"] += became + sep
            run["last"], run["open"] = word["id"], None
            return word["id"], dict(op="commit", typed=say(word["text"]), committed=say(became), text=say(became + sep), separator=sep, autocorrected=fixed, untouched=r.random() < 0.05, protected=r.random() < 0.1,
                                    **opt(finalized=sep == ""), **revised, **decoded())
        if choice < 0.82 and word:
            picked, kind = r.choice(WORDS), r.choice(KINDS)
            run["own"] += picked + " "
            run["last"], run["open"] = word["id"], None
            return word["id"], dict(op="pick", typed=say(word["text"]), picked=say(picked), kind=kind, index=r.randrange(4), strip=run["strip"], text=say(picked + " "))
        if choice < 0.85 and run["last"]:
            run["word"] += 1
            tail = run["own"].split(" ")[-1]
            run["own"] = run["own"][: len(run["own"]) - len(tail)]
            run["open"] = dict(id=run["word"], text=tail)
            return run["word"], dict(op="adopt", len=len(tail), resumes=r.choice([None, run["last"]]), **opt(text=say(tail)))
        target = r.choice([run["last"], None, run["word"]])
        gone, back = say(run["own"][-r.randrange(1, 6):]), self.text()
        kind = r.choice(["delete"] * 4 + ["insert"] * 3 + "prediction_pick delete_selection revert_autocorrect undo undo redo key key context select_word editor_action".split())
        cut = lambda: run.update(own=run["own"][: len(run["own"]) - len(gone or "")])
        if kind == "delete":
            cut()
            return None, dict(op=kind, utf16=len(gone or "x"), **opt(removed=gone))
        if kind == "insert":
            origin = r.choice(ORIGINS)
            return None, dict(op=kind, origin=origin, text=back, redacted=back is None)
        if kind == "prediction_pick":
            return None, dict(op=kind, picked="the", index=1, strip=run["strip"], text="the ")
        if kind == "revert_autocorrect":
            cut()
            return None, dict(op=kind, target_word=target, restored=back, **opt(removed=gone, inserted=back))
        if kind in ("undo", "redo"):
            cut()
            return None, dict(op=kind, origin=r.choice(["typing", "correction", "candidate", "delete", "composing"]), target_word=target, **opt(removed=gone, inserted=r.choice([back, ""])))
        if kind == "key":
            return None, dict(op=kind, key=r.choice(["del", "enter", "left", "char:c"]), meta=r.choice([0, 0, 2]), **opt(removed=gone))
        if kind == "context":
            return None, dict(op=kind, action=r.choice(["paste", "copy", "cut", "select_all"]))
        return None, dict(op=kind)

    def typing(self, run):
        r = self.r
        run["gesture"] += 1
        number = run["gesture"] if r.random() < 0.95 else r.randrange(1, run["gesture"] + 3)
        if r.random() < 0.08:
            return self.gesture(run, run["gesture"], None)
        swipes = self.version >= 3 and r.random() < 0.08
        if swipes:
            self.gesture(run, number, "swipe", "swipe")
        for _ in range(r.choice([1, 1, 1, 2])):
            word, op = self.op(run)
            self.put(run, "edit", cause=number if r.random() < 0.93 else None, field=run["field"] if r.random() < 0.98 else r.choice([None, run["field"] + 1]), word=word, **op)
        if r.random() < 0.6:
            run["strip"] += r.choice([0, 1, 1])
            items = None if r.random() < 0.1 else [dict(text=self.text(0.03), kind=r.choice(KINDS)) for _ in range(r.randrange(5))]
            self.put(run, "candidates", strip=run["strip"], field=run["field"], word=run["open"]["id"] if run["open"] else None, items=items, autocorrect=r.choice([None, 1, 1, 7]), redacted=items is None)
        if not swipes:
            self.gesture(run, number, r.choice(["tap", "tap", "tap"] + VIAS), r.choice(["tap", "tap", "tap"] + OUTCOMES))

    def make(self, size):
        r = self.r
        self.segment()
        for run in self.runs:
            self.put(run, "run", schema="hyvel.personal-dataset", schema_version=self.version, reason=r.choice(["configured", "session_reset"]), config_id="cb56adfa1a4e863f")
            self.context(run)
            self.geometry(run)
        for _ in range(size):
            run, x = r.choice(self.runs), r.random()
            if x < 0.9:
                self.typing(run)
            elif x < 0.92:
                self.context(run)
            elif x < 0.93:
                self.put(run, "pause")
                run["open"] = None
            elif x < 0.95:
                self.put(run, "invalidate", field=run["field"], words=[run["open"]["id"]] if run["open"] else [], reason=r.choice(REASONS))
                run["open"] = None
            elif x < 0.96:
                self.geometry(run)
            elif x < 0.97:
                self.put(run, "loss", stage=r.choice(["outbox", "staging"]), records=3, gestures=1, edits=1, other=1, first_seq=4, last_seq=6)
            elif x < 0.98:
                self.segment()
            elif self.version >= 2 and x < 0.985:
                self.put(run, "stop", discarded=r.random() < 0.3, unfinished=run["open"]["id"] if run["open"] and r.random() < 0.7 else None)
        return [json.dumps(l, ensure_ascii=False, separators=(",", ":")) for l in self.lines]


def damage(r, line):
    """Breaks a line, or only what is in it."""
    how = r.randrange(9)
    if how == 0:
        return line[: r.randrange(len(line) + 1)]
    if how == 1:
        at = r.randrange(len(line) + 1)
        return line[:at] + r.choice(['"', "}", "0", "\u0001", "\\", ",", "\\ud800", " "]) + line[at + r.randrange(3):]
    if how == 2:
        return line + r.choice([" ", "\r", "{}", "x", line])
    if how == 3:
        return r.choice(["", "   ", "null", "[]", "3", '"run"', '{"type":"guide"}', '{"run":"x","type":"from_a_later_build"}', '{"cut":', '{"type":"segment"}'])
    try:
        v = json.loads(line)
    except ValueError:
        return line
    if not isinstance(v, (dict, list)):
        return line
    spots, todo = [], [v]
    while todo:
        x = todo.pop()
        for k in x if isinstance(x, dict) else range(len(x)):
            spots.append((x, k))
            if isinstance(x[k], (dict, list)):
                todo.append(x[k])
    if not spots:
        return line
    x, k = r.choice(spots)
    if how in (4, 5) and isinstance(x, dict):
        del x[k]
    elif how == 6 and isinstance(x, dict):
        x["later"] = dict(a=[1, None])
    elif how == 7 and isinstance(x, list) and x:
        x.pop()
    else:
        x[k] = r.choice([None, 0, -1, 1.5, 2**31, 2**32, 2**53 + 1, 2**64 - 1, 2**64, 1e300, "", "word", True, [], {}, [1, 2]])
    return json.dumps(v, ensure_ascii=False, separators=(",", ":"))


def words(r):
    """A person's words, as Hyvel keeps them."""
    out = {}
    for _ in range(r.choice([5, 200, 700])):
        w = "".join(r.choice("abcdeABCåÅé'-.1ςσ\u200b\u00ad漢字€") for _ in range(r.randrange(1, 9)))
        out[w.lower()] = dict(display=w, count=r.randrange(3, 8), origin=r.choice(["saved", "learned"]))
    return json.dumps(dict(version=2, accepted=out, preferred={}, never_correct=[], suppressed=[], pending={}))


def main():
    if sys.argv[1] == "words":
        return print(words(random.Random(int(sys.argv[2]))))
    count, seed = int(sys.argv[1]), int(sys.argv[2])
    out = sys.stdout
    for i in range(count):
        r = random.Random(seed * 1_000_003 + i)
        kind = sys.argv[3] if len(sys.argv) > 3 else ["whole", "old", "cut", "damaged"][i % 4]
        lines = Log(r, r.randrange(1, 6) if kind == "old" or kind != "whole" and r.random() < 0.4 else 6).make(r.choice([5, 30, 60]))
        if kind == "cut":
            # A crash cuts the last line of a segment.
            starts = [n for n, l in enumerate(lines) if n and l.startswith('{"type":"segment"')] + [len(lines)]
            for n in starts:
                if r.random() < 0.7:
                    lines[n - 1] = lines[n - 1][: r.randrange(len(lines[n - 1]))]
        if kind == "damaged":
            for _ in range(r.randrange(1, 12)):
                n = r.randrange(len(lines))
                lines[n] = damage(r, lines[n])
        text = "\n".join(lines)
        out.buffer.write(("%\n" + text + "\n").encode("utf-8", "surrogatepass") if text else b"%\n\n")


main()
