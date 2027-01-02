# Hyvel

The whole keyboard, in [Blood](https://blood-lang.org), with Java only where Android offers no other way in. What it
has besides code, such as typing models and dictionaries, is in `../data`. Hyvel up to 0.7 is at the tag `v0.7.71-alpha`.

## Shape

| Package | Owns |
|---|---|
| `paint` | The draw list and its layers, colours, icons, how wide words are and where they break (`letters.blood`), words that flow in and scroll (`flow.blood`), how a button shows its state (`face.blood`), and all motion (`motion.blood`). Knows nothing about keyboards. |
| `dataset` | The typing log a person can turn on: what of their typing may be kept, where it lies, the reading view and hex's files. |
| `board` | Layouts, where keys are, what each finger is doing, hold menus. |
| `config` | Every setting and page as one table; reading, writing and what follows from them. |
| `typing` | Reading taps and swipes as words, both Englishes, vocabulary packs. Models in, words out, within the key press. |
| `convert` | Kana and pinyin into Japanese and Chinese, from dictionaries read where they lie. |
| `press` | How words and dictionaries lie in their files: one description of each, which both writes and reads it. |
| `edit` | The text field: what is in it, the word being written, undo, and the person's own words. |
| `shelf` | The toolbar with what each tool can do now (`tools.blood`), the strip, and the clipboard, emoji, GIF and conversion panels. |
| `dictate` | Dictation, from the first tap to text in the field, with its bar. |
| `settings` | The settings app: pages as values, made of rows, and a search that shows those same rows. Says nothing of how they look. |
| `screen` | Those pages on the screen: where each kind of row goes, how it is drawn, moves and is touched, and what a screen reader hears. Knows kinds of rows and nothing about settings. |
| `keyboard` | Joins them. The only package that knows them all. |
| `android` | C, Java and exports. Reports what happens, does what it is told, paints. Decides nothing. |
| `shot`, `trial` | Pictures of screens; how well Hyvel types, and what a key and a frame cost. Never shipped. |
| `rig` | For tests and tools: an app's text field as Android has it, and the shipped models. |
| `tools/pack` | Presses the models and dictionaries of `../data` into the files that the APK has or fetches. |

`pub` is for other packages, a bare name for this one, `priv` for a file, or for a free function that only its package
calls. The compiler checks only the last. A package may only depend on those above it. Every shipped package but `android` has `caps: []`: no files, clock or
network. Time and bytes come in as arguments, so every test runs on the computer.

`keyboard` is a router. An event goes to the one part that owns it, and what that part says becomes calls on the others.
It keeps nothing that a part already knows. If it needs to know the insides of two parts, move the edge between them.
`keyboard/wire.blood` has every number that crosses to Java, in both directions; `Core.java` and `KeyboardService.order`
have the other end.

## Rules

1. **One owner per fact.** If two places hold it, delete one, and derive the rest when it is asked for.
2. **Things happen, then orders go out.** A package's functions take what happened and change its own state. What
   Android must do is a value in a list, and tests check that value.
3. **A ticket only where time passes outside.** Files, the network, the microphone and workers answer later; nothing else does.
4. **States are enums, not flags.** Two booleans that can't both be true are one enum.
5. **Tables over branches.** Layouts, themes, icons, settings and languages are data.
6. **Start from what a person sees**, then look for the least code. If you drop something a person could notice, say so.
7. **Short names, whole words, no stutter**: `board.Key`, `Field.finish`. A line holds one statement, a function one thing that happens,
   a file at most about 500 lines. A comment says why, or what a caller must know, and nothing that the code says.
8. **Test what a person or caller can see**, in `NAME_tests.blood` beside the code. One test that drives a real sequence beats
   ten that check fields.
9. **A button answers for itself.** Only dictation is written over the suggestions. `Shelf.state` says what a tool would do, the same function
   refuses it, and `Shelf.answer` gives a check or a shake. What no button can show, such as a file that can't be read, is `Order.Warn`.
10. **A trap ends the keyboard.** What comes from outside is made safe once, where it comes in: numbers and boxes in `android`, sizes and
    clocks in `keyboard/wire.blood`, files where they are read. Inside, trust it. Never trust what an app says of its own text, and never
    subtract two times: Android has three clocks, and a finger can lift before its last move. `saturating_sub`. Tests tagged `edge` try nonsense.
11. **A layer is stale when its marks aren't last frame's** (`Pen.keep`), so nobody says what changed. What changes or moves at a time of its own
    gets a `pen.layer`: Android plays only the stale ones and moves the rest. Scrolling content is drawn at `Deck.place`, never at `at`.
    Layers in the same room that move alike are one node to Android, and nothing outside that room is painted again.
    Colour emoji cost the most to draw. Java paints four lines of them at once (`Fetch.Paint`, `Gifs.paint`), and they are one picture until the panel closes.
12. **Nothing moves that nobody sees.** What animates says when it is next due, and nothing once it is still. What takes longer than a slice of
    a frame waits for the time between two: `Keyboard.ponder`.
    All motion is a `paint.Glide`: one curve, and three lengths, `QUICK` for what answers a finger, `EASY` for what changes place, `LONG` for what should be
    noticed. It keeps its speed when it is turned around, and a fling is the same curve. What goes, goes at once; what comes is seen from its first
    frame and moves from the side it was asked from (`Glide.come`, `Pen.enter`). Nothing has a
    curve, a length or a clock of its own, except the dots of dictation (`scope.blood`): they show a voice, and move as that does.
13. **A finger never waits for another process.** `AudioRecord.stop`, `Vibrator.vibrate`, `startActivity`, the clipboard and most system services
    take several frames, so another thread calls them.

## Working

[Set up](../CONTRIBUTING.md) first. CI builds with the newest Blood, and no file names a version. After `blood update`, run `blood pkg update` and commit `package.lock`: each Blood refuses the lock of another.

```sh
blood test PACKAGE            # the loop: under two seconds
blood --all-errors check      # every compiler error at once
tools/check.sh                # types, lints, and the numbers that Blood and Java share
tools/commit.sh MESSAGE       # the only way to commit: that, all tests, an APK and the Android tests (half a minute; seconds for documents alone)
mise run version X.Y.Z        # a new version: its number, its build and the start of its notes
mise run ship "TITLE"          # commits, opens the PR, merges once Codex has reviewed it, CI is green and no thread is open, releases, and checks what people get
tools/loc.sh                  # code and test lines per package

tools/shot.sh SCENE...        # look at a screen: shot/shot.blood has them all, such as buttons-dark, menus-light, all-typing
android/build.sh [--dev]      # an app to have beside the real one, in seconds; `private` and `public` are the real one: android/README.md
android/test.sh [CLASS]       # the settings app, and the real service in Android's own text field, on the computer
android/test.sh look SCENE    # settings pages as Android draws them (`Look.java`). Look at every page after a change to `screen`

mise run typing:gate          # how well it types: 800 held-out sentences and 1,200 words, beside trial/gate/baseline.tsv
blood test keyboard -k anything --release --seeds 800         # 20,000 random sessions; a failure names a seed, and --seed tells its story
blood test keyboard -k marks --release --seeds 500            # secrets everywhere the typing log may not look
blood test --tag edge --release --seeds 1000                  # nonsense from Java, apps and files
HYVEL_SEED=500000 HYVEL_ROUNDS=500 android/test.sh FetchTest  # files that break off, are damaged, wrong or no longer wanted
tools/broken.py               # breaks each of the log's rules and says whether that test notices

blood test keyboard -k "costs little" --release --show-output  # what a key and a swipe cost
blood test keyboard -k "every kind" --release --show-output    # each kind of frame and touch: time, allocations, what crosses to Java
blood test keyboard -k "no more than they did" --show-output   # what a key and a frame allocate and copy; it fails when that grows
blood --json profile trial.keys.main --release --alloc --runs 1 --warmup 0 --limit 400 -- keys 41   # where: `alloc.runtime_sites`; or `frames 3000`
blood run --release trial.worst.main -- en,sv 20000 1          # looks for the word that takes longest to read
```

A change to what is corrected, offered or read from a tap shows in the typing gate. Look at the words behind each number in
`tools/out/gate/words.tsv`. When they are better, or as good, copy `summary.tsv` over `trial/gate/baseline.tsv` in the same commit.

What is built and what has passed is kept by a hash of all that went into it, in `~/.cache/hyvel`, `android/out` and Blood's own store, so a new worktree
is quick from its first build. `HYVEL_RETEST=1` runs everything again. A test that reads files is tagged `hosted`, one that measures time `timing`: Blood can't keep their
verdicts, `commit.sh` does. Give a test the narrowest layer that will do, such as `std.sys.SystemFs`, and none if it needs none.

Fix what `blood lint` finds. If something has to stay, allow its rule in `blood-lint.json`, and say why in a comment at the code, with the
rule's name: that file takes no keys of our own.

## Before your first edit

Blood is newer than anyone's training data, and code that looks like Rust is often wrong. Read `SKILL.md` and
`references/traps.md` in `~/.blood/toolchains/vVERSION/share/skill`, for the version that `blood --version` prints. Signatures are in `std.sig` and
`pkg.sig` beside them.
What those don't tell:

- `std.hot` boxes check their type when they are opened, not when they compile. Change what a handle holds, and search for every place that opens it.
- A struct that holds a view can stop the compiler with `invalid_bir (rule 33)`. Hold values or indexes.
- In a hot loop: `let a: view T = xs[i]`, since without the type it copies the struct; comparisons, not `std.f32.min`; `@inline(always)`, since Android's
  Clang leaves small `@inline` functions as calls. A `@budget` keeps a function from being inlined, and a refined type doesn't prove an index.
- `(if a { x.list } else { y.list }).len()` copies the list, and so does `for x in if a { .. } else { .. }`. Bind it first: `let list: view List = if ..`.
- `"$kind"` on an enum prints its type too: `Kind.Switch`.
- A constant can be what a function returns, worked out while Hyvel is built: `PATHS` in `paint/icons.blood`. The lengths of its arrays are written out.

And of Hyvel:

- Whatever puts text in a field says where it came from as a `dataset.Did`, while its `watched` is on. Text without one counts as pasted and is never kept.
- `config.ROWS` is a page's order, its search and the way Back, in one. A new row gets the `words` people would look for. A row on two pages has the
  same id and does the same; other ids must differ between pages, because the search shows them side by side.
- A new kind of row is a case in `screen/laid.blood` (where it goes) and one in `screen/draw.blood` (how it looks). What moves goes through `Moves.to`.
- People have Android 12, and a newer call builds, passes every test and ends the app there. `android/apis.py` says who asks for what;
  a call behind a look at `SDK_INT` is named in it.
