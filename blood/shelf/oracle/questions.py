"""Questions for the oracle: `questions.py links|emoji COUNT SEED`. Links are the parser's own test inputs, bent at random."""
import random, re, sys, pathlib, glob
kind, count, seed = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
r = random.Random(seed)
root = pathlib.Path(__file__).resolve().parents[3]
out = set()
if kind == "emoji":
    rows = [l.split("\t") for l in (root / "android/app/src/main/assets/emoji.tsv").read_text().split("\n") if l and l[0] != "#"]
    odd = ["", " ", "é", "ʼ", "ß", "İ", "ñ", "Å", "½", "٣", "²", "#", "+", "*", "-", "’", "ё", "가", "ế", "é", "‍", "♪", "ø", "ł", "ª"]
    while len(out) < count:
        row = r.choice(rows)
        words = re.split(r"[ |]+", " ".join(row[2:6]))
        pick = [r.choice(words) for _ in range(r.choice([1, 1, 1, 2, 2, 3]))]
        pick = [w[:r.randint(1, len(w))] if w and r.random() < .5 else w for w in pick]
        q = r.choice([" ", " ", "  ", "-"]).join(pick)
        roll = r.random()
        if roll < .1: q = row[1] if r.random() < .6 else row[1].replace("️", "")
        elif roll < .2: q = row[r.choice([3, 4])]
        elif roll < .3: q = q.upper()
        elif roll < .45: i = r.randint(0, len(q)); q = q[:i] + r.choice(odd) + q[i:]
        out.add(q.replace("\t", " ").replace("\n", " "))
else:
    seeds = [l.split("\t")[0] for l in (root / "crates/core/src/tests/data/links.tsv").read_text().split("\n") if l and l[0] != "#"]
    for f in glob.glob(str(pathlib.Path.home() / ".cargo/git/checkouts/sharing-is-caring-*/ec5845e/links/src/*.rs")):
        for s in re.findall(r'"((?:[^"\\\n]|\\.)*)"', open(f).read()):
            for part in s.split(" | "):
                part = part.strip()
                if "/" in part and "{" not in part and " " not in part and "\\" not in part: seeds.append(part)
    seeds = sorted(set(seeds))
    params = ["utm_source=x", "t=85", "t=1m5s", "t=0", "start=9", "si=abc", "list=PLx", "index=3", "index=+4", "lc=Ug.1-_", "v=ABC_d3FZ-01", "s=20", "igsh=q", "img_index=2", "i=0", "i=+3", "plain=1", "L5", "L5-L9", "row=7", "download=true", "section=a.b", "page=8", "noteId=n1", "id=abc", "sig=1", "token=z", "%73ig=1", "UTM_X=1", "share_id=1", "ref_src=1", "", "a=b=c", "x=%zz", "end=4", "secret_token=1", "fbclid=1", "issuecomment-5", "diff-ab1"]
    frags = ["L3", "L3-L8", "L8-L3", "L03", "L3C2-L4C1", "t=5", "t=1:02", "t=1:2", "page=3", "overview", "issuecomment-12", "discussion_r3", "diff-abc1234R1", "file-a-md-L2", "", "a b", "#x", "S2.SS1", "readme"]
    hosts = ["https://", "http://", "HTTPS://", "/", "/sv/", "/sv,es/", "/xx/", "https://sharing.sh/", "https://sharing.sh/sv,es/", "https://sharing.sh/fr/", "", "Look https://", "ftp://"]
    while len(out) < count:
        q = r.choice(seeds)
        for _ in range(r.choice([0, 1, 1, 2, 3])):
            roll = r.random()
            if roll < .3: q = q.split("#")[0] + ("&" if "?" in q else "?") + r.choice(params) + ("#" + q.split("#", 1)[1] if "#" in q else "")
            elif roll < .45: q = q.split("#")[0] + "#" + r.choice(frags)
            elif roll < .65: q = r.choice(hosts) + re.sub(r"^(\w+://|/)", "", q)
            elif roll < .75 and q: i = r.randrange(len(q)); q = q[:i] + q[i + 1:]
            elif roll < .85: i = r.randint(0, len(q)); q = q[:i] + r.choice(list("/.-_%?#&=:@ [](){}~,;+*'|éð‮") + ["%2F", "%20", "..", "//", ":443", ":80", "0", "Z", "www."]) + q[i:]
            elif roll < .92: q = q.swapcase() if r.random() < .3 else q.replace(".com", ".COM", 1)
            else: q = q + r.choice([" Title", "/", "/extra", " #L5", " x#L5", ".pdf", ".md", "v2", "v0"])
        out.add(q.replace("\t", " ").replace("\n", " "))
print("\n".join(sorted(out)))
