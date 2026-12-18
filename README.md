<p align="center">
  <img src="docs/assets/hyvel.svg" alt="" width="104" height="104">
</p>
<h1 align="center">Hyvel</h1>
<p align="center">An Android keyboard for typing and dictating offline.</p>
<p align="center">
  <a href="https://github.com/notes-supply/hyvel/releases">Download APK</a> ·
  <a href="docs/getting-started.md">Build</a> ·
  <a href="docs/index.md">Docs</a> ·
  <a href="CONTRIBUTING.md">Contribute</a> ·
  <a href="LICENSE">MIT</a>
</p>

Choose [as many keyboards as you use](docs/typing-models.md) in
**Typing → Languages**. Tap the globe to cycle through them, or hold
it to pick one. **Automatic** can read English, Swedish and Spanish
together, so you can type `sorry jag är sen` without switching keyboards.

Convert `nihongo` to 日本語 or `nihao` to 你好, build 한글 one keystroke at
a time, add Greek accents with a tap, or pick UK or US spellings.

Hyvel is in alpha for Android 12 and newer on arm64 and x86-64. The Rust
typing engine runs on your phone. Android handles drawing, touch, audio
and storage.

## Try it

- In **Layout**, choose **Follow typing language** to get local letter rows.
  You can also keep QWERTY, QWERTZ, AZERTY, QWERTY with Ñ, Colemak,
  Workman or Dvorak for Latin letters.
- Unfold your phone to type with both thumbs. For one continuous keyboard,
  turn off **Split on wide screens** in **Layout**. The cover screen stays
  full width.
- Under **Layout**, open [Symbol shortcuts](docs/key-alternatives.md#symbol-shortcuts)
  to put `=>` on a long press of Q. You can also replace a key on either
  symbol page. Hold the new key to type the original symbol.
- Drag across the space bar to move the cursor. Slide left on Backspace
  to select words. Lift to delete them.
- Open **Key feel** to adjust vibration, hold delay and cursor speed.
  To delete one letter at a time, set **Switch to whole words** to
  **Never**. Tap **Try keys** to test your settings.
- Open the [clipboard](docs/clipboard.md) to find recent copies and
  dictations in one list, newest first. Pin a copy to keep it.
- After copying a link, tap **Clean link** to remove known tracking tags
  or **sharing.sh** for a [chat preview](docs/clipboard.md#chat-previews).
  Hold **sharing.sh** to choose code lines or preview languages. Hold
  **Paste** to use the current link again.
- [Edit your personal vocabulary](docs/vocabulary-format.md) or export it
  to another device.
- In **Typing → Manage Android dictionary**, save `on my way` with the
  shortcut `omw`. Type `omw` and press Space. Backspace restores `omw`.
- Open **Vocabulary packs** on the home screen and turn on **My Thumbs
  Are on Strike** for `omw`, `tbf`, `tbh` and `wth`. The pack suggests the
  short spelling. Any Android shortcut you set above still takes priority.
  With **AGI Starter Pack**, type `t3c` and tap **T3 Code** or type `grokb`
  and pick **Grok Build**.
  Move a pack up to see its suggestions first.

## What leaves your phone?

Typing, suggestions, swipe decoding and link cleanup work offline. Hyvel
creates sharing.sh links on your phone. Opening or previewing one
contacts sharing.sh. If you request a translated preview, sharing.sh
can send public preview text to Google Translate when a chat loads it.

Hyvel reads Android’s personal dictionary on your phone. You can turn
this off in **Typing**. **Share new words with Android** is off by default.
If you turn it on, other keyboards can read the new spellings you choose
over corrections. [See how the dictionaries work together](docs/autocorrect.md#android-personal-dictionary).

[Dictation](docs/dictation.md) is off by default. Choose Whisper Tiny,
Whisper Small, English-only Parakeet or, on arm64 phones, Whistle. Import
a model file or download one from Hugging Face. All four keep audio on
your phone, even if transcription fails. If you used the bundled Tiny
model, you can import it from an older Hyvel APK.

Cloud dictation requires separate consent and an API key. Your provider
receives the recording. **Clean up** sends a second request with the
transcript and available details about the app's package name, the
field type and whether you're writing prose or code. Hyvel leaves out
surrounding text.

Update checks contact GitHub for the public release list. They send no
typing, clipboard contents or diagnostic report. **Notify about updates**
is off by default. Hyvel downloads an APK only when you tap **Download**.

Clipboard history and the [typing log](docs/personal-dataset.md) are off
by default. A log export can reconstruct what you typed. Keep it private.
[Report security issues privately](SECURITY.md).

## Install the public alpha

Download the signed APK from [Releases](https://github.com/notes-supply/hyvel/releases).
Open Hyvel, tap **Turn on Hyvel** and enable **Hyvel (dev)** in Android
settings. Return to Hyvel and tap **Choose keyboard**.

Hyvel doesn't require a restart. After a reboot, Hyvel becomes available
once you unlock the phone for the first time.

Open **About** to see your version and build number. For help with a
problem, **View diagnostics → Copy details** copies the build, Android
version, keyboard timings and pack count. You can read it before sharing.

Tap **Check for updates** or turn on **Notify about updates** for a quiet
alert when a new build is available. Android schedules a check about once
a day when connected. The feed includes alpha builds. Before offering a
download, Hyvel verifies the release notice with the signing key of your
installed app. Tap the alert to see the version, size and a link to the
release notes in **About**.

Tap **Download** to save the APK. Hyvel checks the release digest,
package, build and signing certificate. If Android asks, allow updates
from Hyvel, then return to **About**. Tap **Install update** and confirm
in Android. You can still check manually if notifications are blocked.

Public alpha builds update one another. Android cannot install them over
a private or self-built copy signed with another key. Uninstalling clears
your local data.

## Build and install

On Linux x86-64, install [Mise](https://mise.jdx.dev) and follow the
[setup guide](docs/getting-started.md). The Android setup accepts Google's
SDK licences.

```sh
git clone https://github.com/notes-supply/hyvel.git
cd hyvel
mise trust
mise run setup
mise run setup:android
mise run keystore  # Once, for a new local signing identity
mise run android
adb install -r android/app/build/outputs/apk/release/app-release.apk
```

Keep your signing key for updates. Enable **Hyvel (dev)** in Android's
on-screen keyboard settings, then choose it in the keyboard switcher.

## Credits

Hyvel means *woodworking plane* in Swedish. Its [typing engine](docs/typing-models.md)
builds on [Hex](https://github.com/anomalyco/hex). The Swedish model uses
[Språkbanken Text](https://spraakbanken.gu.se) data. The hold menus draw on
[AOSP LatinIME](https://android.googlesource.com/platform/packages/inputmethods/LatinIME).

Hyvel's code uses the [MIT licence](LICENSE). See the [third-party notices](THIRD_PARTY_NOTICES.md)
for the models, dictionaries, font, emoji and software licences.
