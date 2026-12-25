<p align="center">
  <img src="docs/assets/hyvel.svg" alt="" width="96" height="96">
</p>
<h1 align="center">Hyvel</h1>
<p align="center">Type, swipe and dictate offline on Android.</p>
<p align="center">
  <a href="https://github.com/notes-supply/hyvel/releases">Download APK</a> ·
  <a href="CONTRIBUTING.md">Build from source</a> ·
  <a href="SECURITY.md">Report a security issue</a>
</p>

## Get started

Install the latest signed APK on Android 12 or later (arm64 or x86-64).
Open Hyvel, tap **Turn on Hyvel**, enable **Hyvel (dev)** in Android settings,
then return and tap **Choose keyboard**.

Open **About** for the build number, diagnostics and **Check for updates**.
**Notify about updates** checks GitHub about once a day, including prereleases.
You choose when to download and install. Keep your existing installation to
preserve your data. Android requires the same signing key for upgrades.

## Try it

- **Typing → Languages** lets you switch with the globe or use English,
  Spanish and Swedish together. Hold the globe to pick a keyboard.
- Drag Space to move the cursor. Slide left on Backspace to select words
  and lift to delete. Adjust the keyboard in **Layout** and **Key feel**.
- In **Vocabulary packs**, turn on **My Thumbs Are on Strike** for
  `omw`, `tbf`, `tbh` and `wth`. Move your favourite packs up.
  To expand `omw` to `on my way` instead, add the shortcut under
  **Typing → Manage Android dictionary**.
- Copy a link and tap **Clean link** or **sharing.sh**. Hold **sharing.sh**
  to choose code lines or preview languages.
- Undo, Redo and other tools sit above suggestions. To save a row, turn on
  **Layout → Compact toolbar**. Tap the arrow for tools and type to bring
  suggestions back.
- Tap the microphone to dictate, then the same spot to finish. Tap the
  waveform to pause.
- Turn on **GIF search** in Hyvel and tap **GIF** in the tools. Search the
  offline reactions or switch to GIPHY. Tap a result to preview it,
  then insert it. In apps that only accept text, use Android’s share sheet
  or insert a GIPHY link.

## Privacy

Typing and link formatting run on your phone. Opening a sharing.sh link
or loading its preview contacts sharing.sh. Translated previews can send
public preview text to Google Translate.

Hyvel reads Android’s personal dictionary locally. Turn this off in
**Typing**. Sharing new words with Android is a separate opt-in that
makes those words available to other keyboards.

Dictation starts off. In **Dictation → Import a model**, choose a trusted
Whisper GGML file (Tiny, Base or Small, up to 512 MiB) and select it after
the compatibility check. You can also download a verified model from
Hugging Face. Offline audio and vocabulary stay on the device. Cloud dictation requires
consent and an API key. The provider receives audio. Optional cloud cleanup
also sends the transcript, app package and field details. It omits surrounding
text.

GIF search is off by default and hidden in private fields.
Official builds include Hyvel’s Android key for the GIPHY tab. If you saved
your own key, clear it in **GIF search** to switch to Hyvel’s shared quota.
Builds without an app key let you add a [personal key](https://developers.giphy.com/dashboard/).
Only submitting a search in that tab sends the query to GIPHY. When an app
opens a GIPHY GIF you share, Hyvel fetches the image from GIPHY. This needs
an internet connection. Bundled reactions work offline. Hyvel keeps no
search history or saved copies of GIPHY images.

Clipboard history starts off. Choose when to clear copies and where to use them.
Pins and copies kept longer than an hour are encrypted on this phone.
Sensitive copies stay in memory for at most an hour if you choose to keep them.

Update alerts and typing logs start off. Update checks
send no typing or clipboard data. Keep exports private. A typing log can
reconstruct what you typed.

Hyvel builds on [Hex](https://github.com/anomalyco/hex), [Språkbanken Text](https://spraakbanken.gu.se)
and [AOSP LatinIME](https://android.googlesource.com/platform/packages/inputmethods/LatinIME).
See the [MIT licence](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).
