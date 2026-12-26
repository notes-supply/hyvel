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
into the app. Private and public builds get full LTO; the build stops if Blood dropped it. There is only arm64: Blood 0.0.23 has no Android
target for x86-64.

The SDK, the NDK and Java are the versions of `mise run setup:android` and `mise.toml`, whatever else a shell has (`env.sh`). `test.sh`
runs with the jars of `jars.txt`, each by its SHA-256, which `jars.sh` fetches once into `~/.cache/hyvel/jars` (380 MB).

## Names that must never change

`names.txt` has them. The Java is in `supply.notes.hyvel`. What a phone remembers is called `supply.notes.devkeyboard`: two empty
classes (the keyboard and the update job, because Android has no alias for a service) and two aliases (settings and Clean link).

## What it weighs

`check.sh` has a budget for each part of the APK, which is about 7.4 MB in all. In bytes, from before all languages but English and the GIFs
moved out of it (below):

| | Before | Now | How |
|---|---|---|---|
| Eight typing languages | 15,240,000 | 7,026,000 | `press/`: each to the byte again when it is opened |
| Japanese and Chinese | 9,142,000 | 1,385,000 | `press/`: unpacked once, 6.8 and 2.3 MB, by who types them |
| Hex's speech engines | 8,063,000 | 2,000,000 | `speech/`: one library, one ggml, two builds of its kernels |
| Whistle | 2,369,000 | 611,000 | linked without what it never calls |
| `libhyvel.so` | 4,369,000 | 3,387,000 | `small.sh`: what no key waits for is made small instead of quick |
| Inter | 880,000 | 293,000 | `tools/font.py`: the one weight that is shown, with every letter |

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

A few versions later `Moving.java`, its calls in `Vault` and `Errands`,
`MovingTest.java` and `moving/` can go.

What that app learned of typing, `no_backup/typing-learning`, is read by `typing/moving.blood` and stored as `typing-touch`; then
it goes. `moving/typing-learning` is one that it wrote.

`moving/updater.sh` asks the updaters inside older builds, from their tags, whether they take the APK that `build.sh private` made.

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
write an offline vocabulary, use some emoji, turn on Notify about updates, get Whisper Tiny, dictate once, begin another and pause it.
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
| `parakeet` | 135 MB | 7.6 / 15.0 / 9.6 | | | 0.014 | 0.2 GB |
| `kb` | 175 MB | | 9.8 / 5.9 / 9.0 | | 0.16 | 0.35 GB |
| `kb-base` | 55 MB | | 11.5 / 9.2 / 14.7 | | 0.06 | 0.16 GB |
| `small` | 264 MB | 8.7 / 18.2 / 11.8 | 25.1 / 30.7 / 37.9 | 12.2 | 0.15 | 0.4 GB |
| `whistle` | 17 MB | 14.1 / 23.5 / 22.8 | | 21.5 | | |
| `base` | 82 MB | 13.5 / 22.9 / 19.0 | 46.1 / 57.8 / 61.7 | 22.4 | 0.07 | 0.18 GB |
| `whisper`, no longer offered | 190 MB | 8.7 / 18.0 / 12.5 | 26.4 / 31.5 / 38.7 | | 0.15 | 0.4 GB |
| `tiny`, no longer offered | 32 MB | 16.3 / 23.3 / 33.0 | 65.1 / 77.5 / 88.1 | 36.1 | 0.03 | 0.12 GB |

The recordings: FLEURS (CC BY 4.0), AMI (CC BY 4.0), Klang Dialects (CC BY 4.0), noise from DEMAND (CC BY 4.0); 1,100 of them, 2.9 hours.
Whisper that must find the language itself makes many more mistakes and takes twice as long, so a new phone tells it what its person types.

Pianissimo hears English too, but drops sentences of it. So what it writes in English, or not at all, is heard again by Parakeet:
`dictate.english` tells them apart, and was wrong for 7 of 1,000 recordings.

`speech.sh` builds Whisper's and Parakeet's engines as one library with one ggml (`speech/CMakeLists.txt`), whose kernels are in it twice. With
dot products, which most phones since 2019 have, a matrix takes 0.55 instead of 3.1 million instructions (Q8_0), 0.96 instead of 3.7 (Q4_K).
Whisper's Q5 files gain a tenth only, which is why `small` and `base` are Q8_0. `tools/speech/compare.sh` asks this library and
Hex's own (`speech.sh hex`) the same, on a simulated old chip and a new one. Five models (`tiny`, `base`, `kb-base`, `parakeet`, `ultra`) gave
the same words and the same likelihoods to the millionth for nine recordings in eight languages. That isn't a matter of course: with the matrix
kernels that Parakeet's ggml turns on, Whisper chose other words on new chips, so `speech/pick.cpp` keeps those to Parakeet.
It takes as long as those, to a hundredth.
