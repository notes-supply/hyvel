#!/usr/bin/env python3
"""ask.py keys|fingers|speed: questions for both keyboards. ask.py diff OLD NEW: where their answers differ."""
import random, re, sys

# width px, density, smallest width, sideways, room above: every width and height in the old core's tests.
SCREENS = [(320, 1, 320, 0, 96), (840, 2.625, 320, 0, 96), (375, 1, 375, 0, 96), (984, 2.625, 375, 0, 96), (360, 2.5, 360, 0, 0), (411, 1, 411, 0, 96),
           (1079, 2.625, 411, 0, 96), (411, 1, 411, 0, 0), (1028, 2.5, 411, 0, 100), (1028, 2.5, 411, 0, 0), (590, 1, 411, 1, 96), (1549, 2.625, 411, 1, 96), (2520, 2.625, 411, 1, 96),
           (1575, 2.625, 600, 0, 96), (1969, 2.625, 750, 0, 96), (2184, 2.625, 750, 1, 96), (840, 1, 840, 0, 96), (2100, 2.5, 840, 0, 96),
           (1800, 2, 900, 0, 0), (2250, 2.5, 900, 0, 96), (1000, 2.5, 400, 0, 96), (2000, 2.5, 800, 0, 96), (2076, 2.4, 865, 0, 96), (840, 2.4, 350, 0, 96), (1802, 2.5, 343, 0, 96)]
LANGUAGES = "en sv en-GB es de fr fr-CA fr-CH it nb pt ar zh cs nl el hu ja ko pl ro ru sr-Latn sk tr uk".split()
ARRANGEMENTS = "qwerty qwertz azerty spanish colemak workman dvorak".split()

def ask(what, screen, lang="en", arrangement="qwerty", numbers=1, split=1, kana=0, height=100, field="text", shift=0, own=0, menus=1):
    px, d, small, sideways, above = screen
    print(what, lang, arrangement, numbers, split, kana, height, px, d, small, sideways, above, field, shift, own, menus)

def keys():
    phone, fold = SCREENS[6], SCREENS[14]
    for screen in SCREENS:
        for numbers in (0, 1):
            for split in (0, 1):
                for height in (75, 92, 97, 100, 111, 125): ask("keys", screen, numbers=numbers, split=split, height=height)
            for a in ARRANGEMENTS: ask("keys", screen, arrangement=a, numbers=numbers, own=1)
            ask("keys", screen, "ja", kana=1, numbers=numbers)
    for lang in LANGUAGES:
        for screen in (phone, fold):
            for numbers in (0, 1):
                for a in ("auto", "qwerty"):
                    for shift in (0, 1, 2): ask("keys", screen, lang, a, numbers, shift=shift, own=int(shift == 1))
    for field in ("email", "url", "search", "raw"):
        for shift in (0, 1, 2): ask("keys", phone, field=field, shift=shift)

def fingers():
    """Tangled typing: up to three fingers that land, drift, wait and lift anywhere, on every page."""
    r = random.Random(20261225)
    for game in range(400):
        w, h = r.choice([(411, 300), (411, 300), (840, 262)])
        ask("play", (w, 1, w, 0, 96), field="raw", numbers=1)
        now, down, landed = 1000, {}, {}
        for _ in range(80):
            now += r.choice([5, 30, 60, 120, 210, 320, 450])
            what = r.random()
            if (what < .42 and len(down) < 3) or not down:
                i = next(i for i in range(3) if i not in down)
                # The keys that change the others come up often.
                x, y = r.uniform(0, w), r.uniform(0, h)
                if r.random() < .3: x, y = r.choice([(25, 220), (25, 275), (w - 25, 220), (w * .55, 275), (w * .3, 275)])
                # Two fingers on one Shift: the old core forgets the first. Not worth copying.
                if x < 80 and 140 < y < 230 and any(a < 80 and 140 < b < 230 for i, (a, b) in landed.items() if i in down): y = 100
                down[i] = landed[i] = (x, y)
                print("down", i, f"{x:.1f} {y:.1f}", now)
            elif what < .65:
                i = r.choice(list(down)); x, y = down[i]
                far = r.choice([4, 12, 20, 40, 90])
                # Not left along the bottom right: Backspace's slide needs a text field, which this isn't.
                x, y = x + r.uniform(-far, far), y + r.uniform(-far, far)
                down[i] = (x, y)
                print("move", i, f"{x:.1f} {y:.1f}", now)
            elif what < .97:
                i = r.choice(list(down)); x, y = down.pop(i)
                print("up", i, f"{x:.1f} {y:.1f}", now)
            elif what < .985: print("wait 0 0 0", now)
            else: down.clear(); print("cancel 0 0 0", now)

def speed(): ask("speed", SCREENS[6], field="raw")

def on_the_edge(key, cell, question):
    """The menu's key is a whole number of cells from the screen's edge. Whether one more column fits there is then down
    to rounding in the old core, which answers differently for the same keyboard at another density."""
    width = float(question.split()[7]) / float(question.split()[8])
    x, w = key[0] + key[2] / 2 - cell[2] / 2, cell[2]
    return any(abs(room - round(room)) < 2e-4 for room in ((x - 1.9) / w, (width - 1.9 - x - w) / w))

def diff(old, new):
    old, new = open(old).read().split("\n"), open(new).read().split("\n")
    count, worst, far, cells, edge, wrong, question, at = 0, 0, 0, 0, 0, [], "", None
    for a, b in zip(old, new):
        if a.startswith("# "):
            question = a[2:]
            if a != b: sys.exit(f"out of step at {a!r} / {b!r}")
            continue
        kind = a.split(" ")[0]
        # Renamed on purpose.
        a = a.replace("Layer num", "Number pad")
        count += 1
        x, y = a, b
        if kind in ("key", "cell"):
            p, q = [float(n) for n in a.split("¦")[0].split()[1:]], [float(n) for n in b.split("¦")[0].split()[1:]]
            density = float(question.split()[8])
            off = max(abs(m - n) * density for m, n in zip(p, q))
            if kind == "key": at = p
            elif off > .5 and on_the_edge(at, p, question): edge += 1; off = 0
            worst = max(worst, off)
            far += off > .5
            x, y = a.split("¦")[1:], b.split("¦")[1:]
            if kind == "cell": x = x[2:]; cells += 1
            else:
                for f in (x, y):
                    if f[2].startswith("Space"): f[2] = re.sub(r"^Space, [^,]+(, \d languages)?", "Space", f[2]); f[0] = f[0] if f[0] in ("空白", "ABC") else ""
            if off > .5: wrong.append((question, a, b))
        elif kind == "page":
            p, q = a.split(), b.split()
            if any(abs(float(p[i]) - float(q[i])) * float(question.split()[8]) > .5 for i in (3, 4)): wrong.append((question, a, b))
            x, y = p[:2], q[:2]
        elif kind == "height": x, y = 0, int(a.split()[1]) != int(b.split()[1])
        elif kind == "did":
            split = lambda s: (sorted(t for t in s.split(" page ")[0].split() if t[0] == "H"), [t for t in s.split(" page ")[0].split() if t[0] != "H"], s.split(" page ")[1])
            x, y = split(a), split(b)
        if x != y: wrong.append((question, a, b))
    print(f"{count} answers, {cells} of them menu cells. Largest distance {worst:.4f} px, {far} over half a pixel. "
          f"{edge} cells are on the other side for the old core's rounding (`on_the_edge`). {len(wrong)} differences.")
    for w in wrong[:int(sys.argv[4]) if len(sys.argv) > 4 else 12]: print("\n".join(("", *w)))
    sys.exit(len(old) != len(new) or bool(wrong))

{"keys": keys, "fingers": fingers, "speed": speed, "diff": lambda: diff(*sys.argv[2:4])}[sys.argv[1]]()
