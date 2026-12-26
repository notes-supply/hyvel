#!/usr/bin/env bash
# tools/check.sh: what can be said of the source without running it. `commit.sh` and CI ask it.
set -euo pipefail
cd "$(dirname "$0")/.."
blood check
# Lint: fix what it finds, or allow it in blood-lint.json and say why there. `lint-waits.txt` has what waits for someone else.
found=$( (blood --json lint 2>/dev/null || [ $? = 1 ]) | python3 -I -c 'import json, sys
for f in json.load(sys.stdin)["findings"]: print(f["rule"], f["def_name"])')
new=$(sort -u <<<"$found" | grep -vxFf tools/lint-waits.txt | grep . || true)
[ -z "$new" ] || { blood lint 2>&1 | grep -F "$(cut -d" " -f2- <<<"$new")" | tail -20; echo "STOP: blood lint has something new" >&2; exit 1; }
# Two orders with one number: Java does the first, whatever Blood meant.
for wire in keyboard/wire.blood dictate/wire.blood settings/orders.blood; do
    twice=$(sed -n '/fn Order.sent(/,/^}/p' $wire | grep -oE '(=> |  )\([1-9][0-9]*, [^,]*,' | tr -d ' ' | sort | uniq -d | tr '\n' ' ')
    [ -z "$twice" ] || { echo "STOP: $wire has two orders $twice" >&2; exit 1; }
done
# What Java tells has numbers too: each of its own, and one that Blood takes.
core=android/java/supply/notes/hyvel/Core.java
told=$(sed -n '/What `tell` can say/,/;/p' $core | grep -oE '= [0-9]+' | tr -d '= ' | sort)
taken=$(sed -n '/fn Keyboard.told(/,/^}/p' keyboard/wire.blood | grep -oE '^        [0-9]+( \| [0-9]+)* =>' | grep -oE '[0-9]+' | sort)
[ -z "$(uniq -d <<<"$told")$(uniq -d <<<"$taken")" ] && [ "$told" = "$taken" ] || { echo "STOP: Core.java tells, and keyboard/wire.blood takes:" >&2; diff <(echo "$told") <(echo "$taken") >&2; exit 1; }
