#!/usr/bin/env python3
"""table.py BINS ROOT ROUNDS NAME...: `run.sh`'s table. The programs take turns, first forwards, then backwards."""
import os, re, subprocess, sys

bins, root, rounds, names = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4:]
MODELS = f"{root}/android/app/src/main/assets/typing"
ASKED = [f"{root}/target/parity/{n}.tsv" for n in ("en", "sv")]
CORE = ["taskset", "-c", os.environ.get("CORE", "7")]

def ask(program, what, every, n=1, files=ASKED, before=CORE):
    done = subprocess.run([*before, program, MODELS, "en,sv", what, str(every), str(n), *files], capture_output=True, text=True)
    return done.stdout, done.stderr

def rows(text): return [tuple(map(int, l.split())) for l in text.splitlines()]
def at(values, share): return sorted(values)[round((len(values) - 1) * share)]

def times(what, every, n, rounds):
    best = {}
    for turn in range(rounds):
        for name in names if turn % 2 == 0 else names[::-1]:
            got = [r[0] / 1000 for r in rows(ask(f"{bins}/{name}.bin", what, every, n)[0])]
            best[name] = [min(a, b) for a, b in zip(best.get(name, got), got)]
    return best

def instructions(name):
    out = ask(f"{bins}/{name}.bin", "warm", 60, before=["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null",
        "--toggle-collect=blood$speed_speed.answer*", "--toggle-collect=answer"])
    return int(re.search(r"Collected : (\d+)", out[1])[1]) / len(rows(out[0]))

warm, cold = times("warm", 10, 3, rounds), times("cold", 300, 1, max(rounds // 2, 2))
print(f"{'µs for one key':16} {'median':>7} {'p99':>7} {'mean':>7} {'cold median':>12} {'cold p99':>9} {'instructions':>13} {'allocations':>12} {'p99':>4} {'wrong':>6}")
for name in names:
    counted = f"{bins}/{name}.bin.count"
    heap = [r[1] for r in rows(ask(counted if os.path.exists(counted) else f"{bins}/{name}.bin", "warm", 10)[0])]
    w, c = warm[name], cold[name]
    asked, wrong = re.match(r"(\d+) asked, (\d+) differ", ask(f"{bins}/{name}.bin", "check", 1)[0]).groups()
    print(f"{name:16} {at(w, .5):7.1f} {at(w, .99):7.1f} {sum(w) / len(w):7.1f} {at(c, .5):12.1f} {at(c, .99):9.1f} {instructions(name):13,.0f} {at(heap, .5):12} {at(heap, .99):4} {wrong:>6}", flush=True)
print(f"of {asked} answers. Blood's \"wrong\" ones are where Rust fixes a word to itself; `tools/parity/parity.sh` tells them apart.")
