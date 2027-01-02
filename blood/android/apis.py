#!/usr/bin/env python3
"""android/apis.py API-VERSIONS < what dexdump -d says: whether the app asks an Android for what that one hasn't.

javac sees the newest Android and d8 changes only some of what is newer than the oldest one we run on, so a call to `Stream.toList` builds, passes
every test and ends the app on Android 12. What is asked behind a look at `SDK_INT` stands in GUARDED, by who asks.
"""
import re
import sys
from xml.etree import ElementTree

OLDEST = 31
GUARDED = {
    "Haptics.vibrate": {"VibrationAttributes.createForUsage", "Vibrator.vibrate"},
    "KeyboardService.hold": {"Dialog.getOnBackInvokedDispatcher", "OnBackInvokedDispatcher.registerOnBackInvokedCallback", "OnBackInvokedDispatcher.unregisterOnBackInvokedCallback"},
    "SettingsActivity$Pull.onBackProgressed": {"BackEvent.getProgress", "BackEvent.getSwipeEdge"},
    "SettingsActivity.backs": {"Activity.getOnBackInvokedDispatcher", "OnBackInvokedDispatcher.registerOnBackInvokedCallback", "OnBackInvokedDispatcher.unregisterOnBackInvokedCallback"},
    "Surface.beat": {"View.setRequestedFrameRate"},
    "Times.say": {"Display.hasArrSupport"},
}


def number(since):
    return int((since or "1").split(".")[0])


android = {c.get("name"): c for c in ElementTree.parse(sys.argv[1]).getroot().iter("class")}
ours, asks, cls, member = {}, set(), None, None
# Strings in it are not quite UTF-8.
for line in open(0, errors="replace"):
    if m := re.match(r"\s+Class descriptor\s*: 'L(.*);'", line):
        cls = m[1]
        ours[cls] = []
    elif m := re.match(r"\s+(?:Superclass\s*: |#\d+\s+: )'L(.*);'$", line):
        ours[cls].append(m[1])
    elif m := re.match(r"\s+name\s*: '(.*)'", line):
        member = m[1]
    elif "|" in line and (m := re.search(r"L([\w/$]+);\.([\w<>$]+):(\(\S*)?", line)):
        asks.add((cls, member, m[1], m[2] + (m[3] or "")))


def since(of, what):
    """The Android that brought `what` of the class `of`, and who has it. None when nobody has."""
    if of in ours:
        found = [f for f in (since(up, what) for up in ours[of]) if f]
        return min(found, default=None)
    if of not in android:
        return None
    here, found = number(android[of].get("since")), []
    for m in android[of]:
        if m.tag in ("method", "field") and m.get("name") == what:
            found.append((max(here, number(m.get("since"))), of))
        elif m.tag in ("extends", "implements") and (up := since(m.get("name"), what)):
            found.append((max(here, up[0]), up[1]))
    return min(found, default=None)


wrong, used = [], set()
for cls, member, of, what in sorted(asks):
    found = since(of, what)
    if not found and of in ours:
        continue
    if found and found[0] <= OLDEST:
        continue
    who = f"{cls.split('/')[-1]}.{member}"
    name = f"{(found[1] if found else of).split('/')[-1]}.{what.split('(')[0]}"
    if name in GUARDED.get(who, ()):
        used.add((who, name))
    else:
        wrong.append(f"{who} asks for {name}, which " + (f"came with API {found[0]}" if found else "no Android has"))
wrong += [f"GUARDED has {who} with {name}, which it doesn't ask for" for who, names in GUARDED.items() for name in sorted(names) if (who, name) not in used]
if not asks:
    wrong.append("nothing was read")
if wrong:
    sys.exit("\n".join(wrong))
