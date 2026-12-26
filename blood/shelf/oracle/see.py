"""Draws scenes with Hyvel's Inter and colour emoji, which tools/shot.sh can't: see.py SCENE... (needs Arch's chromium; its wrapper may add flags that never let it end)."""
import pathlib, re, struct, subprocess, sys, tempfile
from xml.sax.saxutils import escape
blood = pathlib.Path(__file__).resolve().parents[2]
out = blood / "tools/out"
out.mkdir(exist_ok=True)
table = (blood / "shelf/letters.blood").read_text()
advances = [int(n) for n in re.search(r"WIDTHS: \[u32; 95\] = \[(.*?)\]", table, re.S)[1].replace("\n", " ").split(",") if n.strip()]
def wide(s, size): return sum(advances[ord(c) - 32] if 32 <= ord(c) < 127 else 600 if ord(c) < 0x2E80 else 1000 for c in s) * size / 1000

def svg(data):
    at, clips, body, opened = 0, 0, [], []
    def u():
        nonlocal at; at += 4; return struct.unpack_from("<I", data, at - 4)[0]
    def f():
        nonlocal at; at += 4; return struct.unpack_from("<f", data, at - 4)[0]
    w, h = f(), f()
    ink = lambda c, how="fill": f'{how}="#{c & 0xFFFFFF:06x}" {how}-opacity="{(c >> 24) / 255:.3f}"'
    def rect(): x, y, rw, rh, r = f(), f(), f(), f(), f(); return f'<rect x="{x}" y="{y}" width="{max(rw, 0)}" height="{max(rh, 0)}" rx="{r}"'
    while at < len(data):
        kind = u()
        if kind == 1: c = u(); body.append(f"{rect()} {ink(c)}/>")
        elif kind == 2:
            c, size, room, least, x, y, weight, align, n = u(), f(), f(), f(), f(), f(), u(), u(), u()
            s = data[at:at + n].decode(); at += n + 3 & ~3
            if room and wide(s, size) > room and least: size = max(least, size * room / wide(s, size))
            while room and wide(s, size) > room and len(s) > 1: s = s.rstrip("…")[:-1] + "…"
            body.append(f'<text x="{x}" y="{y + size * .36:.2f}" font-family="Hyvel" font-size="{size}" font-weight="{weight}" text-anchor="{("start", "middle", "end")[align]}" {ink(c)}>{escape(s)}</text>')
        elif kind == 3:
            c, r, n = u(), f(), u()
            for _ in range(n // 2): body.append(f'<circle cx="{f()}" cy="{f()}" r="{r}" {ink(c)}/>')
        elif kind == 4: c, lw, n = u(), f(), u(); body.append(f'<polyline points="{" ".join(str(f()) for _ in range(n))}" fill="none" {ink(c, "stroke")} stroke-width="{lw}" stroke-linecap="round" stroke-linejoin="round"/>')
        elif kind == 5: clips += 1; body.append(f'<clipPath id="c{clips}">{rect()}/></clipPath><g clip-path="url(#c{clips})">')
        elif kind == 6: body.append("</g>")
        else: raise SystemExit(f"mark {kind} at {at}")
    font = f"{blood.parent}/android/app/src/main/res/font/inter.ttf"
    return round(w * 2), round(h * 2), f'<style>@font-face{{font-family:Hyvel;font-weight:100 900;src:url("file://{font}")}}body{{margin:0}}</style><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w * 2}" height="{h * 2}">{"".join(body)}</svg>'

for name in sys.argv[1:]:
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        subprocess.run(["blood", "run", "--dev", "shot", "--", name, f"{tmp}/list"], cwd=blood, check=True)
        w, h, page = svg(pathlib.Path(tmp, "list").read_bytes())
        pathlib.Path(tmp, "page.html").write_text(f'<!doctype html><meta charset="utf-8">{page}')
        subprocess.run(["/usr/lib/chromium/chromium", "--headless", "--disable-gpu", "--no-first-run", "--disable-background-networking", "--hide-scrollbars", "--allow-file-access-from-files",
            f"--user-data-dir={tmp}/profile", f"--window-size={w},{h}", f"--screenshot={out}/{name}.png", f"file://{tmp}/page.html"], check=True, timeout=60, stderr=subprocess.DEVNULL)
    print(out / f"{name}.png")
