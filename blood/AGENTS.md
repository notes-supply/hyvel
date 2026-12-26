# Hyvel

The whole keyboard, in [Blood](https://blood-lang.org) 0.0.23, with Java only where Android offers no other way in. The old
app, Hyvel up to 0.7, is still beside it in Rust and Java (`../crates`, `../android`) and goes soon. Read it for what Hyvel
*did*, never for how it is built: every feature lived there twice, with tickets and versions to keep the copies in step. Here
there is one copy.

## Shape

| Package | Owns |
|---|---|
| `paint` | The draw list and its layers, colours, icons, and how a button shows its state (`face.blood`). Knows nothing about keyboards. |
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
| `shot`, `trial` | Pictures of screens, and what a key and a frame cost for the profiler. Never shipped. |
| `rig`, `replay`, `tools/{compare,parity,logs,speed}` | The old keyboard's answers beside ours. They go when `../crates` goes, all but `rig/models.blood`, which loads the shipped models for every test and tool. Where several people build on one small computer, `CARGO_LOCK=FILE` makes them take turns. |

`pub` is for other packages, a bare name for this one, `priv` for a file, or for a free function that only its package
calls. The compiler checks only the last. A package may only depend on those above it. Every shipped package but `android` has `caps: []`: no files, clock or
network. Time and bytes come in as arguments, so every test runs on the computer.

`keyboard` is a router. An event goes to the one part that owns it, and what that part says becomes calls on the others.
It keeps nothing that a part already knows. If it needs to know the insides of two parts, move the edge between them.
`keyboard/wire.blood` has every number that crosses to Java, in both directions; `Core.java` and `KeyboardService.order`
have the other end.

## Rules

1. **One owner per fact.** If two places hold it, delete one. Derive the rest when it is asked for.
2. **Things happen, then orders go out.** A package's functions take what happened and change its own state. What
   Android must do is a value in a list, checked by tests as that value.
3. **A ticket only where time passes outside.** Files, the network, the microphone and workers answer later; nothing
   else needs one.
4. **States are enums, not flags.** If two booleans can't both be true, they are one enum.
5. **Tables over branches.** Layouts, themes, icons, settings and languages are data.
6. **No translation.** Don't port a Rust function because it exists. Start from what a person sees, then ask what the
   least code is. Drop workarounds for the old split. If you drop something a person could notice, say so.
7. **Short names, whole words, no stutter**: `board.Key`, `edit.Change`, `Field.finish`. A comment says why, or what a
   caller must know. No comment repeats the code. Files stay under about 500 lines.
8. **Test what a person or caller can see**, in `NAME_tests.blood` beside the code. Few and strong: one test that
   drives a real sequence beats ten that check fields.
9. **A button answers for itself.** Nothing is written over the suggestions but dictation. `Shelf.state` says what a tool
   would do, the same function refuses it, and `Shelf.answer` gives a check or a shake, with words for a screen reader. What
   no button can show, such as a file that can't be read, is `Order.Warn`: Android's Toast, once, and a line on its settings page.
10. **A trap ends the keyboard**, so what comes from outside is made safe once, where it comes in: numbers and boxes in
    `android`, sizes and clocks in `keyboard/wire.blood`, files where they are read. Inside, trust it. What an app says of
    its own text is never trusted: `saturating_sub`. The tests tagged `edge` try all of it with nonsense.
11. **A line holds one statement**, and a function one thing that happens. Blood has no formatter yet, so this is by hand.
    Some in `keyboard`, `shelf`, `settings`, `board` and `dictate` still hold more.
12. **A feature of Blood has to earn its place**: a type that can't be made wrong, a check that is no longer written. Contracts
    are checked while running and prove nothing, a budget on a hot function keeps it from being inlined, and a refined type
    doesn't prove an index yet.

13. **A layer is stale when its marks aren't last frame's.** That is all there is to it (`Pen.keep`), so nobody says what changed.
    Blood writes every layer in every frame, which costs microseconds; Android plays only the stale ones and moves the rest, so
    what changes or moves at a time of its own gets a `pen.layer`. Scrolling content is drawn at `Deck.place`, never at `at`.
14. **Nothing moves that nobody sees.** What animates says when it is next due, and nothing once it is still. `Keyboard.appear`
    says whether anyone sees it. What takes longer than a slice of a frame waits for the time between two: `Keyboard.ponder`.

## Working

`mise run setup` and `mise run setup:android` bring everything (`../CONTRIBUTING.md`). `blood` has to be on the PATH: activate mise in your
shell, put `mise exec --` before a command, or install Blood yourself, which then runs the version that `workspace.blood` names.

```sh
blood test PACKAGE            # the loop: under two seconds
blood --all-errors check      # every compiler error at once
tools/check.sh                # types, lints, and the numbers that Blood and Java share
tools/commit.sh MESSAGE       # the only way to commit: that, all tests, an APK and the Android tests (two minutes)
tools/shot.sh buttons-dark    # every state of every button; also -light, -blood, any other theme, and -odd, which nobody would choose
tools/shot.sh menus-light     # twelve hold menus; every sign in them must be in Android's own fonts
tools/shot.sh taps-light dictate-voices-light    # what a tap does to each tool, frame by frame; and the dots for quiet, loud, slow and fast speech
tools/shot.sh SCENE...        # look at a screen: shot/shot.blood, or the whole keyboard: all-typing, all-emoji-light-open
android/build.sh [--dev]      # an app to have beside the real one, in seconds; `private` and `public` are the real one: android/README.md
android/test.sh [CLASS]       # the settings app, and the real service in Android's own text field, on the computer
android/test.sh look SCENE    # pictures of settings pages, as Android draws them: `Look.java` says how to name them. Look at every page after a change to `screen`
tools/speed/run.sh            # how fast `typing` answers, beside the same engine in Rust (six minutes); `arm64.sh` counts the phone's instructions
tools/loc.sh                  # code and test lines per package
tools/font.py                 # makes android/inter.ttf, and checks every character of it against the whole font
tools/speech/compare.sh MODELS SOUND...   # whether libspeech.so hears what the old app heard, on an old chip and a new one (QEMU)
tools/files.sh                # the languages that are fetched, to push, and their rows of `config.FILES`: android/README.md
HYVEL_SEED=500000 HYVEL_ROUNDS=500 android/test.sh FetchTest   # files that break off, are damaged, wrong or no longer wanted

blood test keyboard -k anything --release --seeds 800   # 20,000 random sessions in two and a half minutes
rig/compare.sh 50000 7        # the text field beside the old one's
rig/touch.sh                  # what a key costs, beside the old one's Rust
blood test keyboard -k "every kind" --release --show-output    # each kind of frame and touch: time, allocations, what crosses to Java
tools/compare/run.sh          # the keys and fingers beside the old one's; hold menus and the time to open them differ on purpose
tools/parity/parity.sh        # every answer of `typing` and `convert` beside the old core's (13 minutes, 47 to ask Rust again)
tools/logs/run.sh             # the typing log's reading view and hex's files beside the old ones, from random and damaged logs
tools/logs/typing.sh 5000 7   # what is recorded beside the old keyboard's records of the same typing
blood test keyboard -k marks --release --seeds 500   # secrets everywhere the log may not look: 10,000 sessions
blood test --tag edge --release --seeds 1000   # nonsense from Java, apps and files
blood build trial.tail.main -o tools/out/tail; tools/out/tail full 400 3 ../crates/core/src/tests/data/typing_gate_{en,sv}.tsv | sort -rn | head   # the slowest keys of 800 sentences
blood run --release trial.worst.main -- en,sv 20000 1   # looks for the word that takes longest to read: about a millisecond for two languages
blood test keyboard -k "no more than they did" --show-output   # what a key and a frame allocate and copy; it fails when that grows
blood --json profile trial.keys.main --release --alloc --runs 1 --warmup 0 --limit 400 -- keys 41   # where: `alloc.runtime_sites`; `clone<..>` copies. Or `frames 3000`
tools/logs/broken.py          # breaks each of the log's rules and says whether that test notices (four minutes)
```

`keyboard/stage_tests.blood` is a phone with an app, a clock and a disk; the random test and the scripted sessions play
on it. When the random test fails it names a seed: `blood test keyboard -k anything --seed SEED` tells its story.

Read the compiler's own skill before the first edit:
`share/skill/SKILL.md` and `references/traps.md`, in the folder that `mise where github:anomalyco/blood` prints. Signatures are in
`std.sig` and `pkg.sig` beside it. Blood is newer than anyone's training data; code that looks like Rust is often wrong.

`tools/commit.sh` refuses whatever `blood lint` finds. Fix the cause, or allow it in `blood-lint.json` and say why there. What waits
for someone else goes in `tools/lint-waits.txt`.

## Learned the hard way

- `std.hot` boxes check their type when they are opened, not when they compile: change what a handle holds and search
  for every place that opens it.
- A struct that holds a view can stop the compiler with `invalid_bir (rule 33)`. Hold values or indexes instead.
- `std.f32.min` and `max` are slow in a hot loop; compare instead.
- `let a = xs[i]` copies a struct that holds only numbers, however large. In a hot loop write `let a: view T = xs[i]`.
- `requires`, guards and masks prove an index in range; a refined type (`type Code = u64 where self < 64`) doesn't yet.
- The Android library is linked with thin LTO by default, and the NDK's Clang then leaves small `@inline` functions as
  calls. Use `@inline(always)` on the steps of a hot loop, and `--lto full` for what people install.
- Compile Java against `android/system.sh`, or a method that Android lacks only fails on the phone.
- `cmd | tail` hides a failure. Never chain a commit after a pipe.
- Text from a slice is a view: `.clone()` it where it is kept.
- `if f(x) { y => .. } { .. }` doesn't parse. Bind the result first.
- A closure that captures can only be passed straight to a call, never bound with `let`.
- C symbols are hidden in a `cdylib` unless they are `JNI_OnLoad`. Register the rest from there.
- A view on a `Map` value or a `for` element can't be kept, and `priv fn Type.name` is private to its file: write a bare
  `fn` for a method the rest of the package uses.
- `"$kind"` on an enum prints its type too: `Kind.Switch`.
- `(if a { x.list } else { y.list }).len()` copies the whole list, and so does `for x in if a { .. } else { .. }`. Lend it from a
  function that returns a slice, as `Clips.list`, or bind it first: `let list: view List = if ..`.
- `.get`, `.lookup`, `.keys` and `.filter` clone what they find; `get_view`, `find_index` and a match on it don't.
- `if x is .Some(v)` borrows. `if move x is .Some(v)` and `let .Some(v) = move f() else` own, and then `v` can be changed. To change
  what is in an `Option`, take it out and put it back: `Stream.during` in `dataset/hex.blood`.
- A file format is a type with `@derive(std.Json)`: `flatten`, `rename`, `tag` and `omit_empty` do what a hand would
  (`dataset/hex_lines.blood`). `flatten` takes a struct, not an enum.
- A view into a `const` can't leave a function, a closure can't write to a `mut` parameter of the function around it, and a
  field's default must be a literal or a call.
- `ms - since` traps when the clock runs back, also by 1 ms, and Android has three clocks. Always `saturating_sub`.
- `a ?? b is .Some(x)` reads as `a ?? (b is .Some(x))`. Arguments can't be named, so give two switches their own types.
- For Linux a `cdylib` hides C's `JNI_OnLoad` as well; `android/test.sh` adds it to the version script.
- A closure or a tuple can't be the default of a struct's field, and a struct that holds a closure can't go in a
  `std.hot` box. Keep data there, not functions.
- `for x in xs { if k.board.keys()[k.find(x)].at .. }` was refused as `UseUninit`. The same line in a helper is fine.
- `dbg` disappears with `--release`, and `--seeds` can't go with `--show-output`.
- What a part does to the text it also says as a `dataset.Did`, but only while its `watched` is on. `keyboard/log.blood`
  hands those on, and asks before each time whether the log may listen. Whoever adds a way to put text in a field names
  its source there; text without one counts as pasted and is never kept.
- Android's own text field copies nothing over the clipboard when it is asked to copy with nothing selected.
- Control and Z take back the last step the *app* saw, and our undo was one. So once our steps are used up the app isn't asked.
- After a new file `sync` isn't enough: sync its folder too, or a power cut can take the whole file.
- Give a service every part before Blood is told anything: any `tell` can order something of any part.
- A fold or a turn gives the keyboard a new view. Ask `Keys` for its surface; don't hold on to one.
- `javac` sees Android 16 and people have Android 12: a newer call builds and passes every test, and ends the app there. `android/apis.py`, which
  every built APK goes through, says who asks for what. A call behind a look at `SDK_INT` is named in it.
- Android knows Hyvel by the names in `android/names.txt`. Start those in tests too: a service the manifest doesn't have behaves otherwise.
- Blood drops `--lto` without a word when `BLOOD_CC` is a wrapper, unless that is called `clang` and `ld.lld`, `llvm-ar` and `llvm-profdata`
  lie beside it, outside any package. Compare with a build without it, under the same file name: a library has its own name inside.
- Blood keeps what a compiler made by what is in that compiler's file. A wrapper that reads a setting from elsewhere gets old objects.
- Blood can't make a package or a function small instead of quick. `android/small.sh` does, by the names in its LLVM IR.
- A listening dictation, or one paused a moment ago, moves in every frame, so Robolectric's `idle()` never ends: pause its choreographer, and end the service.
- A view whose bounds change marks its parent, and Android then paints all of that again. Layers are `RenderNode`s for that reason,
  and a view of one pixel asks for the frame. Look at `Drawing` in a trace with `debug.hwui.skia_atrace_enabled` for what is painted.
- Android throws recordings away when the keyboard hides. `RenderNode.hasDisplayList` knows.
- `beginBatchEdit` calls the app. Only an edit may open one, or every frame wakes the app too.
- A finger can lift at an earlier time than its last move, as Android says where a moving finger will be. Never subtract two times.
- Tick, do what that orders, then draw. An order such as a conversion is answered at once, and belongs in the same frame.
- An emulator renders at 60 Hz whatever its screen says: put `defaultRefreshRate` in /data/system/displayconfig/display_port_0.xml.
- `a.field.map_or(..)` on a `mut` parameter moves the field out and is refused. Match on it.
- A package with Android C in it can't run tests on the computer, which is why `android` is alone.
- `tools/commit.sh` commits what lies under `blood/`. Anything else (`licenses`, `third_party`) needs a `git add` of its own before it.
- The settings app outlives its screen: news can come when nobody looks. `SettingsActivity.tell` then still saves what Blood asks to save.
- `AudioRecord.stop`, `Vibrator.vibrate`, `getSystemService(..).get..`, `startActivity` and the clipboard wait for another process, often for
  several frames. What a finger does on its way through `Keys.obey` never waits for one it doesn't need the answer of: another thread does.
- What takes time on the keyboard's thread runs between `Times.begin` and `Times.done`, and `Times.busy` says with what. A hold-up in the
  diagnostics then has a name: "order 24" is `Order.sent`'s in `keyboard/wire.blood`.
- `View.setRequestedFrameRate(120)` is a vote for film at 120 (`FRAME_RATE_COMPATIBILITY_FIXED_SOURCE`), not for speed, and a Fold7 once
  gave a swipe 60 for it, after a minute of dictation at a number of 60. Ask for `REQUESTED_FRAME_RATE_CATEGORY_HIGH` or `_NORMAL`, never a number.
- 0.0.23 asks `uname` which chip it is on; an emulator lies. `bridge.c` answers for it (blood#3381).
- `config.ROWS` is a page's order, its search and the way Back, in one. A new row gets the `words` people would type for it, and
  `settings/search_tests.blood` fails for one that can't be found. What needs another setting first is found too, and says which.
- A row on two pages has the same id and does the same. Ids of rows made in `settings` must differ from page to page otherwise: the search shows
  them side by side.
- `config.FILES` has what the APK hasn't, and the build fails when `pack` makes something else. In the Android tests a phone has its files
  already, unless a test says that it is `bare`.
- While a language in use has no words yet, nothing is corrected: Swedish would become English. `Keyboard.think` sees to that.
- `JobScheduler.schedule` with the number of a job that runs ends that one. `Fetch` looks for more to do before it ends instead.
- A new kind of row is a case in `screen/laid.blood` (where it goes) and one in `screen/draw.blood` (how it looks). `screen/screen_tests.blood` lays
  out every page at five sizes and says what overlaps, is cut off or is too small to hit.
- Blood has no fonts. `screen` lays text out by widths that Android measures word by word (`Letters`), and by Inter's until it has them.
- What a person writes in is Android's own `EditText`, laid over the field that Blood drew: one at a time, `Pages.write`.
- Whatever moves in `screen` goes through `Moves.to`: say where it should be, get where it is. Nothing else keeps a time.
- A settings page that answers for the whole keyboard is tried on the real one when Hyvel is chosen; one with sliders on the keyboard below it
  (`Try`), which shows a slider while it is still held.
