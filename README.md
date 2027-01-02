<p align="center">
  <img src="docs/assets/hyvel.svg" alt="" width="96" height="96">
</p>
<h1 align="center">Hyvel</h1>
<p align="center">An Android keyboard written in <a href="https://blood-lang.org">Blood</a>.<br>Type, swipe and dictate offline.</p>
<p align="center">
  <a href="https://github.com/notes-supply/hyvel/releases">Download APK</a> ·
  <a href="CONTRIBUTING.md">Build from source</a> ·
  <a href="SECURITY.md">Report a security issue</a>
</p>

## Get started

Install the latest signed APK on a phone with Android 12 or later and an
arm64 chip. Open Hyvel, tap **Turn on Hyvel**, enable **Hyvel (dev)** in
Android settings, then return and tap **Switch to Hyvel**.

Open **About** for the build number, diagnostics and **Check for updates**.
**Notify about updates** checks GitHub every few hours, including prereleases.
You choose when to download and install. Keep your existing installation to
preserve your data. Android requires the same signing key for upgrades.

## Try it

- **Languages** lets you switch with the globe or use several together, such as
  English, Spanish and Swedish. Hold the globe to pick a keyboard. There are
  23 languages: eight have suggestions, corrections and swiping, and Japanese
  and Chinese are converted as you type.
- Drag Space to move the cursor. Slide left on Backspace to select words
  and lift to delete. Adjust the keyboard in **Look** and **Sound and touch**.
- In **Words → Vocabulary packs**, turn on **My Thumbs Are on Strike** for
  `omw`, `tbf`, `tbh` and `wth`. Move your favourite packs up.
  To expand `omw` to `on my way` instead, add the shortcut under
  **Words → Manage Android’s dictionary**.
- Copy a link and tap **Clean link** or **sharing.sh** beside the suggestions,
  or on the link in the clipboard. If the link is in your message already, put
  the cursor behind or in it and tap the same button there. Hold
  **sharing.sh** to choose code lines or preview languages.
- The clipboard has what you copied, what you pinned and what you dictated
  on pages of their own.
- Undo, Redo and other tools sit above suggestions. To save a row, turn on
  **Toolbar → Compact toolbar**. Tap the arrow for tools and type to bring
  suggestions back.
- Tap the microphone to dictate, then the same spot to finish. Tap the
  waveform to pause. With **Parakeet Unified** (English) or **Whistle**, your
  words appear in place of the tools as you speak, unless the toolbar is
  compact. List names it gets wrong under **Dictation → Names and
  words**. The words you saved for typing count too.
- Turn on **GIF search** in **Toolbar** and tap **GIF** in the tools. Search
  the offline reactions or switch to GIPHY. Tap a result to preview it,
  then insert it. In apps that only accept text, use Android’s share sheet
  or insert a GIPHY link.

## Privacy

Typing and link formatting run on your phone. Opening a sharing.sh link
or loading its preview contacts sharing.sh. Translated previews can send
public preview text to Google Translate.

English is in the app. The words of any other language, and the offline
reactions, are downloaded from this repository once you choose them.

Hyvel reads Android’s personal dictionary locally. Turn this off in
**Words**. Sharing new words with Android is a separate opt-in that
makes those words available to other keyboards.

Dictation starts off. In **Dictation**, choose a model and Hyvel downloads
and checks it, from Hugging Face. You can also use your own Whisper GGML
file (Tiny, Base or Small, up to 512 MiB). Offline audio and vocabulary stay
on the device. Cloud dictation requires consent and an API key from OpenAI,
OpenCode, ElevenLabs, Groq, Mistral, Grok, Deepgram or any service that works
like OpenAI’s. Each key is kept apart and only sent to its provider, which
Hyvel then asks what models it has. What your dictations cost is counted on the
phone. Hyvel connects
to the provider when you start speaking, and sends the audio once you
finish. Only with GPT Live Transcribe, which asks first, does your voice leave
while you speak. Saved words and uncommon words near the cursor each have
their own switch for sharing with the provider. Optional
cloud cleanup also sends the transcript, app package and field details. It
omits the surrounding sentences.

Hyvel keeps the last 20 dictations encrypted on your phone, including what was heard,
what was written and the corrections the keyboard saw. You can keep 30 days or
keep them until you delete them, and no audio goes into the history. In **Dictation →
Improve with an agent**, share a file, let a computer read over USB debugging or
ask your provider to suggest spellings you review before saving.

GIF search is off by default and hidden in private fields.
Official builds include Hyvel’s Android key for the GIPHY tab. If you saved
your own key, clear it in **Toolbar** to switch to Hyvel’s shared quota.
Builds without an app key let you add a [personal key](https://developers.giphy.com/dashboard/).
Only submitting a search in that tab sends the query to GIPHY. When an app
opens a GIPHY GIF you share, Hyvel fetches the image from GIPHY. This needs
an internet connection. Hyvel keeps no
search history or saved copies of GIPHY images.

Clipboard history starts off. Choose when to clear copies and where to use them.
Pins and copies kept longer than an hour are encrypted on this phone.
Sensitive copies stay in memory for at most an hour if you choose to keep them.

Update alerts and typing logs start off. Update checks
send no typing or clipboard data. Keep exports private. A typing log can
reconstruct what you typed.

## Written in Blood

Everything Hyvel decides, it decides in [Blood](https://blood-lang.org): its layouts,
touches, suggestions, swiping, dictation, panels and settings, and how all of them
are drawn. Java only passes on what Android says and does what it is told, where
Android offers no other way in. The speech models run on their own engines in C++.

The code is in [`blood/`](blood/AGENTS.md), and [four commands](CONTRIBUTING.md) build
it on Linux.

It builds on [Hex](https://github.com/anomalyco/hex),
[Språkbanken Text](https://spraakbanken.gu.se) and
[AOSP LatinIME](https://android.googlesource.com/platform/packages/inputmethods/LatinIME).
See the [MIT licence](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).
