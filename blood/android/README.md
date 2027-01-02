# Hyvel's Android app

`android/build.sh` makes three APKs, and `android/check.sh` holds each to what phones, CI and the updater take:

| | Application id | Signed by | File in `android/out` |
|---|---|---|---|
| beside | `supply.notes.hyvel.spike` | a test key | `hyvel.apk` |
| private | `supply.notes.devkeyboard.dev` | the key in `HYVEL_SIGNING_PROPERTIES` or `../.signing`, or a test key | `hyvel-VERSION-BUILD.apk` |
| public | `supply.notes.devkeyboard.dev` | nobody yet | `app-release-unsigned.apk` |

"Beside" is an app of its own, to try things in without touching the Hyvel you type with. Its id is from its first days and stays, since
an installed one must keep updating. So does the test key, `android/out/test.ks`, which the first build makes: keep it.

Version and build are in `AndroidManifest.xml`, where the maintainer's release script reads them too. `HYVEL_GIPHY_API_KEY` goes
into the app. Private and public builds get full LTO; the build stops if Blood dropped it. There is only arm64: Blood has no Android
target for x86-64.

The SDK, the NDK and Java are the versions of `mise run setup:android` and `mise.toml`, whatever else a shell has (`env.sh`). Rust, for
`libtiny.so` alone, is `setup:rust` in `mise.toml`: `speech.sh` gets it (115 MB) when it has to build, and never when its libraries are cached. `test.sh`
runs with the jars of `jars.txt`, each by its SHA-256, which `jars.sh` fetches once into `~/.cache/hyvel/jars` (380 MB).

## Names that must never change

`names.txt` has them. The Java is in `supply.notes.hyvel`. What a phone remembers is called `supply.notes.devkeyboard`: two empty
classes (the keyboard and the update job, because Android has no alias for a service) and two aliases (settings and Clean link).

## What it weighs

`check.sh` has a budget for each part of the APK, which is about 7.7 MB in all. What keeps it there: `press/` packs words and dictionaries by what
is known of them, `speech/` is one library with one ggml, and `small.sh` makes what no key waits for small instead of quick.
In trap reports, `small.sh` leaves out the common `.blood` extension and the `.blood/pkgs/` prefix of dependencies.
For example, `settings/home:133` means line 133 of `settings/home.blood`.

## What is fetched

Only English is in the APK. The words of the other languages, the dictionaries of Japanese and Chinese and the 24 reactions are rows of
`config.FILES`: a name, a size, a SHA-256 and an address in this repository, at a commit. `Config.files` says which a person's settings need.
`Fetch.java` gets those that aren't in `no_backup/fetched`, as a job that Android runs once there is a network. It looks whenever the
keyboard starts, the settings are saved, or a file turns out to be damaged. The keyboard reads the words again when more are here.

| | |
|---|---|
| The line breaks, or the phone is full | What is here stays. Android runs the job again after 30 seconds, then a minute, and so on up to five hours |
| It isn't the file that was promised | It is thrown away, and got again when the person presses Try again or the keyboard starts anew |
| A language is taken off | Its file goes at the keyboard's next start |

When a language's words change, or how they are pressed, the build stops. Then:

```sh
tools/files.sh                 # android/out/files/languages, and the rows for config/files.blood
```

Put that folder as `files/languages` in a commit that stays (a branch or tag of its own, never rewritten), push it, and write the commit into
`WORDS` in `config/files.blood`. An older Hyvel goes on fetching from the commit it knows. `build.sh private` and `public` refuse to build
while there is no commit.

## Moving in

`Moving.java` takes over what Hyvel up to 0.7 sealed, before anything opens the vault: API keys, clips, dictations, their draft and
vocabulary. Its test runs over a folder that the last of those wrote (`moving/old-app.zip`, by `moving/fill.sh` at the tag
`v0.8.0-alpha`), killed after each of its writes.
The rest is used where it lies:

| What | Where |
|---|---|
| Settings, words, the copy before an import, speech models | `files/settings.json`, `files/personal-vocab.json`, `no_backup/` |
| Recent emoji | preferences `hyvel-ui`: `recent_emoji` |
| Updates: whether to look, the last offer and look | preferences `hyvel-updates`: `alerts`, `offer`, `notes`, `checked`, `installed`, `seen` |
| The typing log: its switch and its files | preferences `hyvel-dataset`: `enabled` and `epoch` (1 when missing); `no_backup/personal-dataset/` |

What that app learned of typing, `no_backup/typing-learning`, is read by `typing/moving.blood` and stored as `typing-touch`; then
it goes. `moving/typing-learning` is one that it wrote.

A few versions later all of it can go: `Moving.java` with its calls in `Vault` and `Errands`, `MovingTest.java`, `moving/`, and
`typing/moving.blood` with its calls in `touch.blood` and `Touch.refuses`.

`moving/updater.sh` asks the updaters inside older builds, from their tags, whether they take the APK that `build.sh private` made.

## Update downloads

The job and the settings page keep GitHub’s ETag and feed together in the cache. A 304 runs the same check on those bytes again.
The signature covers the final APK. The updater chooses whichever needs fewer bytes to finish, the patch or the APK.
A missing or damaged patch, a different base or a result that fails the signed size or digest check leads to the ordinary APK download.
A broken connection or a full phone leaves the partial download for the next tap.

`scripts/patches.py` writes two big-endian 32-bit offsets and the base APK’s SHA-256 (32 zero bytes for `full.patch`).
Three zlib streams start at byte 40 and the two offsets, respectively. The first gives triples of big-endian 32-bit integers.
For each triple, seek to the first number in the installed APK, add the second number of bytes from the changes stream
to the corresponding APK bytes modulo 256, then copy the third number of bytes from the literal stream.
`Patch.java` reads these streams together and writes a bounded block at a time.

## Trying the update on an emulator

The last release before 0.8 as people have it, but signed with the test key.

```sh
cd blood; android/build.sh private                       # without HYVEL_SIGNING_PROPERTIES and ../.signing
. android/env.sh; old=android/out/hyvel-0.7.71-alpha-131.apk
curl -fLo "$old" "https://github.com/notes-supply/hyvel/releases/download/v0.7.71-alpha/${old##*/}"
"$tools/apksigner" sign --v1-signing-enabled false --ks android/out/test.ks --ks-pass pass:android "$old"
adb install "$old"
adb shell ime enable supply.notes.devkeyboard.dev/supply.notes.devkeyboard.KeyboardService
adb shell ime set supply.notes.devkeyboard.dev/supply.notes.devkeyboard.KeyboardService
```

Then fill it by hand: change settings, save a word, turn on clipboard history, copy and pin, save a made-up API key and GIPHY key,
write names for dictation, use some emoji, turn on Notify about updates, get Whisper Tiny, dictate once, begin another and pause it.
Note `adb shell dumpsys jobscheduler | grep -A3 UpdateJob`. Then update without touching anything else:

```sh
adb install -r "android/out/hyvel-$version-$build.apk"   # the same build number is allowed; a lower one is not
adb shell settings get secure default_input_method       # still ...devkeyboard.dev/...KeyboardService
adb shell dumpsys jobscheduler | grep -A3 UpdateJob      # still there
adb shell run-as supply.notes.devkeyboard.dev true       # refused: it isn't debuggable
adb logcat -d | grep -iE "hyvel|AndroidRuntime"          # no crash, nothing private
```

Open a field first, before the settings: the paused dictation is offered. Look at the pins and copies, the word, the emoji, GIF search,
the keys "(saved)", the vocabulary, the notification switch and the home screen icon. Restart the emulator and look again. Do it once
more and kill the app as soon as the update is in, a few times in a row: `adb root`, then `adb shell 'kill -9 $(pidof
supply.notes.devkeyboard.dev)'` (an image without Google Play allows that). Not `am force-stop`: it takes the keyboard out of use.
A long paused recording shows how long the move takes with a real Keystore: two for each second of sound.

## The dictation models

`config.MODELS` has them, best first, and `Config.offers` picks from it for a person's languages and phone. Word error rates in percent,
measured on a desktop computer in December 2026 with the engines of `speech.sh`, told the language, 4 threads: read aloud, meetings (English) or
everyday sentences into a phone (Swedish), and one of these in a noisy café or street. "s" is the time for a second of speech there, "own" the
memory beside the mapped file. A phone is slower; what it takes is on its diagnostics page after a dictation.

| `id` | File | English | Swedish | German | s | Own memory |
|---|---|---|---|---|---|---|
| `pianissimo` with `parakeet` | 621 MB | 7.6 / 16.0 / 9.6 | 7.4 / 5.3 / 7.7 | | 0.05, English 0.07 | 0.6 GB |
| `ultra` | 486 MB | 6.2 / 9.8 / 7.4 | 15.0 / 21.9 / 26.5 | 6.0 | 0.05 | 0.5 GB |
| `unified` | 477 MB | see below | | | 0.04, live 0.2 | |
| `parakeet` | 135 MB | 7.6 / 15.0 / 9.6 | | | 0.014 | 0.2 GB |
| `kb` | 175 MB | | 9.8 / 5.9 / 9.0 | | 0.16 | 0.35 GB |
| `kb-base` | 55 MB | | 11.5 / 9.2 / 14.7 | | 0.06 | 0.16 GB |
| `tinyasr-…` | 38 to 78 MB | see below | see below | see below | 0.04, live 0.3; English 0.02, live 0.1 | 0.07 GB, a second pack 0.05 |
| `small` | 264 MB | 8.7 / 18.2 / 11.8 | 25.1 / 30.7 / 37.9 | 12.2 | 0.15 | 0.4 GB |
| `whistle` | 17 MB | 14.1 / 23.5 / 22.8 | | 21.5 | | |
| `base` | 82 MB | 13.5 / 22.9 / 19.0 | 46.1 / 57.8 / 61.7 | 22.4 | 0.07 | 0.18 GB |
| `whisper`, no longer offered | 190 MB | 8.7 / 18.0 / 12.5 | 26.4 / 31.5 / 38.7 | | 0.15 | 0.4 GB |
| `tiny`, no longer offered | 32 MB | 16.3 / 23.3 / 33.0 | 65.1 / 77.5 / 88.1 | 36.1 | 0.03 | 0.12 GB |

The recordings: FLEURS (CC BY 4.0), AMI (CC BY 4.0), Klang Dialects (CC BY 4.0), noise from DEMAND (CC BY 4.0); 1,100 of them, 2.9 hours.
Whisper that must find the language itself makes many more mistakes and takes twice as long, so a new phone tells it what its person types.

`unified`, `whistle` and the `tinyasr` packs are `live`: they write while someone speaks (`dictate.Order.Follow`), and what they wrote is the dictation. A recording
that a phone falls too far behind with is read at once when it ends. Word error rates in percent for English read aloud (FLEURS), all on the
same recordings: `unified` 4.8 live and 4.7 at once, `ultra` 5.2 (120 recordings); `whistle` 13.5 live and 14.7 at once (68). `unified` hears
the last 5.6 s again with every second, so live it takes five times as long. After five quiet seconds its stream loses the next
words, so `speech/live.cpp` begins a new one after three without a word, with the last two again. Whistle reads up to half a minute again each time, so it rests as
long as it worked. Neither has been timed on a phone: the diagnostics page says how long each second took.

TinyASR (`Tiny.java`, `speech/tiny`) has a pack for a few languages each, one of them at a time. `config/tinyasr.blood` makes the models of them:
each brings the two files that find speech and its language, and the pack with English if it has none. While someone speaks, its live recognizer
writes what is shown, and beside it the one for whole recordings, at a tenth of the work, writes what is kept. On 60 recordings read
aloud in each language (FLEURS), 2 threads on a desktop computer: Swedish 12.6 at once and at the end, 13.1 for what was last shown;
English 10.9, 10.9 and 11.4. The last words came 0.4 s after the last sound in Swedish and 0.1 s in English (median; at worst 1.1 and 0.4).
It begins with the first language it is told. tinylid changes that once another one is nine times as likely, or after 4 s of speech, and looks a
last time at the end, when everything can be heard again: wrong for none of 120 English and Swedish recordings. Of 24 in each language, with the
right language first, words showed after 1.3 s (Swedish) and 1.6 s (English, median), and none went away again. With the wrong one first, words of the right one showed
after 2.5 and 1.7 s; until then 13 and 14 of the 24 showed words that went away, 62 and 30 in all. Neighbours are harder: among nl, sv, no, da, is, af and en it was wrong at the end for 6 of 60 Swedish recordings, which took the errors from
12.6 to 16.7, and it changed its mind on the way in 10. So it is told the languages that someone types. Names given as hints help: 10 of 26 that it had missed came out right, and 64 names that nobody said changed the errors by less than half a percent.
Every pack was also tried with 10 to 18 recordings read aloud (FLEURS), told the language and English. Percent wrong at the end: German 4, French 10, Spanish 5,
Italian 5, Portuguese 6, Polish 12, Czech 9, Slovak 5, Turkish 9, Arabic 14, Greek 9, Hungarian 14, Romanian 17, Serbian 8, Russian 5, Ukrainian 6,
Norwegian 8, Dutch 14; of the characters, Chinese 9, Japanese 6, Korean 4. No phone has timed it.

A pack arrives as `.gz`. When it is let go for the first time, `Tiny.free` writes it anew under the same name: unpacked, with its weights in the
order this chip multiplies them, behind 64 bytes with a CRC-32 of all of it (`laid.rs`, `ffi.rs`). From then on it is mapped. That takes 4.5 to 16.4 MB more
than the download (`Model.ready` has the size, and settings take either), and opening it 0.17 to 0.21 billion instructions on a Cortex-A76 (`qemu`) instead of 3.6
to 4.0, and 34 MB of memory instead of 70. One that came as `.gz` opens in 1.1 billion. Nothing is lost in it, so another chip can read it too, only slower.

| | |
|---|---|
| Less than 64 MB would be left, or the folder can't be written | The `.gz` stays and is used |
| Hyvel ends while it writes | The same: the new file has another name until all of it is on the disk |
| It is damaged | Nothing is heard, the file goes, and settings offer to get it again |
| Someone removes the model meanwhile | It doesn't come back |

Its library is 0.38 MB instead of the 0.92 of a plain build, for 0.4 % more instructions (`qemu`, chips with and without `i8mm`): no Rust
`std`, small code for all but the kernels, no unwind tables. `tiny.c` has the threads, and turns a panic into `null`. The sources come one
by one (`sources.txt`), since the archive of the repository is 1.4 GB with its models.

Pianissimo hears English too, but drops sentences of it. So what it writes in English, or not at all, is heard again by Parakeet:
`dictate.english` tells them apart, and was wrong for 7 of 1,000 recordings.

`speech.sh` builds Whisper's and Parakeet's engines as one library with one ggml (`speech/CMakeLists.txt`), whose kernels are in it twice. With
dot products, which most phones since 2019 have, a matrix takes 0.55 instead of 3.1 million instructions (Q8_0), 0.96 instead of 3.7 (Q4_K).
Whisper's Q5 files gain a tenth only, which is why `small` and `base` are Q8_0. `tools/speech/compare.sh` asks this library and
Hex's own (`speech.sh hex`) the same, on a simulated old chip and a new one. Five models (`tiny`, `base`, `kb-base`, `parakeet`, `ultra`) gave
the same words and the same likelihoods to the millionth for nine recordings in eight languages. That isn't a matter of course: with the matrix
kernels that Parakeet's ggml turns on, Whisper chose other words on new chips, so `speech/pick.cpp` keeps those to Parakeet.
It takes as long as those, to a hundredth.

## Checking dictation repairs

On the FLEURS recordings from the December model comparison, the same recognition went through local repair with
the language model for English or Swedish. The names came from the reference, so this measures repair when someone
already knows the names. No one supplied misheard phrases for these runs.

| Recognizer | Clips | Names without repair | Earlier repair | Current repair | Ordinary words changed |
|---|---:|---:|---:|---:|---:|
| Whisper Base, English | 120 | 114/163 | 116/163 | 116/163 | 0/2333 |
| Parakeet, English | 120 | 118/163 | 127/163 | 125/163 | 0/2359 |
| TinyASR, English | 60 | 62/98 | 69/98 | 67/98 | 0/1182 |
| KB-Whisper Base, Swedish | 60 | 16/36 | 23/36 | 20/36 | 0/1297 |
| TinyASR, Swedish | 60 | 24/36 | 26/36 | 25/36 | 0/1254 |

The earlier repair could substitute words the typing models already knew. Sound alone can now supply only a spelling
absent from all loaded models and their word and name lists. With no model, only an explicit “heard as” rule applies.
Repeating the runs with ordinary words and known names in both the vocabulary and the field hints gave the same counts.
The extra English list included Waiting, Casing, Bidding and Peter. The Swedish list included Sander.

The earlier names test takes a capitalized word of at least four characters after a lowercase letter or comma and a space.
Each occurrence counts if its words appear in the same clip, ignoring case and punctuation. The ordinary words counted
here are recognized tokens that also occur in that clip’s reference, excluding the listed names. Zero observed mistakes
in these samples gives no guarantee for a different list of names. An explicit “heard as” rule always wins, even if it
replaces an ordinary word.

From `blood`, run `blood run --release trial.repair.main -- en input.tsv`. Each line holds comma-separated names,
a tab and one recognition. An optional third argument names a vocabulary file for testing exact rules. The desktop
release build took 0.067 ms per 320-word sample with 82 English names over 500 runs. A synthetic sample with 32
phrase repairs in 320 words took 0.074 ms with 64 rules and 0.82 ms with 4,096 rules, averaged over 500 and 100
runs respectively. These timings include building the temporary lookup tables each time. They exclude speech recognition.
