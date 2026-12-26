#!/usr/bin/env python3
"""type.py COUNT SEED: a script for both keyboards, first what a person would recognise and then COUNT random sequences.
Every step says how long it takes, so both have the same clock. All of the text is made up."""
import random
import sys

SETTINGS = ["{}", "{}", "{}", '{"autocorrect":false}', '{"writing_style":"casual"}', '{"learn_words":false,"writing_style":"sentences"}']


def word(text, r=None):
    """A tap for each character, a little off the middle of its key."""
    off = (lambda: f"{r.uniform(-.22, .22):.3f}\t{r.uniform(-.22, .22):.3f}\t{r.choice([30, 45, 60, 90])}") if r else (lambda: "0.05\t-0.08\t40")
    return [f"tap\t{'space' if c == ' ' else 'backspace' if c == '<' else 'enter' if c == '#' else c}\t{off()}" for c in text]


def swipe(text):
    """One finger through the letters of each word, a letter each 80 ms."""
    return [f"swipe\t{w}\t80" for w in text.split()]


def open_(kind="Text", enter="line", private=0, before="", after=""):
    return f"open\t{kind}\t{enter}\t{private}\t{before}\t{after}"


SCRIPTS = {
    "plain": [open_(), *word("hello world. ")],
    "corrected": [open_(), *word("teh cat ")],
    "corrected and put back": [open_(), *word("teh <"), *word("cat ")],
    "erased and typed again": [open_(), *word("hellp<o wor<<<all ")],
    "a revision of two words": [open_(), *word("its fine ")],
    "a revision put back": [open_(), *word("its fine <"), *word("ok ")],
    "picked": [open_(), *word("keybo"), "pick\tkeyboard", *word("is ")],
    "picked as typed": [open_(), *word("teh"), "pick\tteh", *word("is ")],
    "a next word": [open_(), *word("i am "), "pick\tnot", *word("so ")],
    "undone and redone": [open_(), *word("cat sat "), "tool\tundo", "tool\tundo", "tool\tredo", "tool\tredo", *word("on ")],
    "undone while a word is open": [open_(), *word("cat sa"), "tool\tundo", *word("on ")],
    "a pick undone": [open_(), *word("keybo"), "pick\tkeyboard", "tool\tundo", *word("x ")],
    "back into a word": [open_(), *word("some <<n ")],
    "back over two words": [open_(), *word("one two <<<<<< ")],
    "the app's words": [open_(before="Dear Sam, wor"), *word("ld <<<<<<<< ")],
    "the app's text deleted and undone": [open_(before="secret "), *word("<<"), "tool\tundo", *word("a ")],
    "the cursor moved": [open_(), *word("one two three "), "move\t3\t3", *word("s "), "move\t0\t7", *word("a ")],
    "a selection deleted": [open_(), *word("one two "), "move\t0\t3", *word("<")],
    "the app edits": [open_(), *word("one tw"), "app\t0\t0\tnew ", *word("o ")],
    "enter": [open_(), *word("one#two#")],
    "sent": [open_(enter="act"), *word("one two#"), *word("next ")],
    "held for accents": [open_(), "hold\te\t0\t0\t700", *word("t ")],
    "picked from a hold menu": [open_(), "drag\te\t40\t-50\t600\tup", *word("t ")],
    "a hold menu let go": [open_(), "drag\te\t0\t150\t600\tup", *word("t ")],
    "backspace held": [open_(), *word("one two three four "), "hold\tbackspace\t0\t0\t1200", *word("a ")],
    "words deleted by holding": [open_(), *word("one two three four five "), "hold\tbackspace\t0\t0\t3000", *word("a ")],
    "words deleted by a slide": [open_(), *word("one two three "), "drag\tbackspace\t-100\t0\t40\tup", *word("a ")],
    "a slide back to nothing": [open_(), *word("one two "), "drag\tbackspace\t-45\t0\t40\tup", *word("a ")],
    "the cursor on the space bar": [open_(), *word("one two "), "drag\tspace\t-70\t0\t500\tup", *word("a ")],
    "rolled": [open_(), "roll\to\tn", "roll\te\tspace", *word("so ")],
    "cancelled": [open_(), *word("on"), "drag\te\t0\t10\t30\tcancel", *word("e ")],
    "two fingers rest": [open_(), "roll\tshift\ta", *word("bc ")],
    "capitals": [open_(), "tap\tshift\t0\t0\t40", *word("sam "), "tap\tshift\t0\t0\t40", "tap\tshift\t0\t0\t40", *word("ok ")],
    "an emoji and a paste": [open_(), *word("hi "), "insert\temoji\t🙂", "insert\tclipboard\tpasted text", *word(" a<")],
    "dictated": [open_(), "insert\tvoice\tspoken words", *word(" ok "), "tool\tundo"],
    "private in the middle": [open_(), *word("ab vel"), "tool\tprivate", *word("vet pin "), "tool\tprivate", *word("ok ")],
    "a private word finished": [open_(), "tool\tprivate", *word("te"), "tool\tprivate", *word("h <")],
    "paused": [open_(), *word("ab vel"), "mark\thold", *word("vet "), "mark\ttap", *word("ok ")],
    "paused until it ends": [open_(), *word("ab "), "mark\thold", *word("vet "), "wait\t900000", *word("ok ")],
    "a password": [open_(), *word("ab hun"), open_("Password"), *word("hunter "), open_(), *word("ok ")],
    "every other kind": [x for k in ("Email", "Url", "Terminal") for x in (open_(k), *word("ab "))] + [open_("Number"), "tap\t1\t0\t0\t40", open_(private=1), *word("ab "), open_(), *word("ok ")],
    "left": [open_(), *word("one tw"), "leave", open_(), *word("ok ")],
    "stopped with a word open": [open_(), *word("ab cd"), "log\toff", *word("e "), "log\ts", *word("ok ")],
    "started again": [open_(), *word("teh "), "log\ts", *word("<"), *word("ok ")],
    "a mark after a word": [open_(), *word("hello"), "tap\t.\t0\t0\t40", *word("teh"), "tap\t,\t0\t0\t40", *word(" ok ")],
    "numbers": [open_(), *word("a1 2 "), *word("b2b ")],
    "swedish": [open_(), *word("jag ar har ")],
    "swiped": [open_(), *swipe("hello world"), *word(" and "), *swipe("the"), *word("<"), *swipe("house")],
    "swiped after a word and written on": [open_(), *word("teh"), *swipe("work"), *word("s ok ")],
    "swiped and picked again": [open_(), *swipe("hello"), "pick\thello", *swipe("well"), "tool\tundo", *word("a ")],
    "swiped in private": [open_(), *swipe("hello"), "tool\tprivate", *swipe("world"), "tool\tprivate", *swipe("there"), open_("Password"), *swipe("house"), open_(), *word("ok ")],
    "a swipe called off": [open_(), *word("so "), "swipe\thello\t80\tcancel", *word("ok ")],
    "spaces": [open_(), *word("one"), "tap\tspace\t0\t0\t40", "tap\tspace\t0\t0\t40", *word("two ")],
}

WORDS = "the teh cat dont im its fine were going hello hellowrld recieve so ok a i hel lo it's you and that knwo jag och thats im"
PICKS = "the I and keyboard hello not you know going don't it's".split()


def random_steps(r):
    steps = [open_(before=r.choice(["", "", "", "Dear Sam, ", "path wor"]), enter=r.choice(["line", "line", "act"]))]
    for _ in range(r.randrange(6, 16)):
        roll = r.random()
        if roll < .52:
            w = r.choice(WORDS.split())
            steps += word(w + r.choice([" ", " ", " ", " ", "", ".", ", ", "#"]), r)
        elif roll < .57:
            steps += swipe(r.choice("hello world the there jag och house going".split()))
        elif roll < .62:
            steps += word("<" * r.randrange(1, 5), r)
        elif roll < .70:
            steps.append(f"pick\t{r.choice(PICKS)}")
        elif roll < .77:
            steps.append("tool\tundo")
        elif roll < .80:
            steps.append("tool\tredo")
        elif roll < .83:
            steps.append(f"hold\tbackspace\t0\t0\t{r.choice([500, 900, 1500, 2600])}")
        elif roll < .86:
            steps.append(f"drag\tbackspace\t{-r.choice([60, 90, 130])}\t0\t40\tup")
        elif roll < .88:
            steps.append(f"hold\t{r.choice('eaos')}\t0\t0\t{r.choice([350, 600])}")
        elif roll < .90:
            steps.append(f"roll\t{r.choice('abcdefgh')}\t{r.choice(['i', 'n', 'space', 'o'])}")
        elif roll < .92:
            at = r.randrange(20)
            steps.append(f"move\t{at}\t{at}")
        elif roll < .93:
            steps.append(f"insert\t{r.choice(['emoji', 'clipboard', 'voice'])}\t{r.choice(['🙂', 'pasted', 'two words'])}")
        elif roll < .95:
            steps.append("tool\tprivate")
        elif roll < .97:
            steps += [open_(r.choice(["Text", "Text", "Password", "Email", "Terminal"]))]
        elif roll < .985:
            steps.append(r.choice(["mark\thold", "mark\ttap"]))
        else:
            steps.append(r.choice(["log\toff", f"log\ts{len(steps)}", "leave"]))
    return steps


def main():
    count, seed = int(sys.argv[1]), int(sys.argv[2])
    for name, steps in SCRIPTS.items():
        print(f"seq\t{name}\t{{}}", "log\tr", *steps, sep="\n")
    for i in range(count):
        r = random.Random(seed * 1_000_003 + i)
        print(f"seq\trandom {i}\t{r.choice(SETTINGS)}", "log\tr", *random_steps(r), sep="\n")


main()
