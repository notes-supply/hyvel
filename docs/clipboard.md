# Clipboard, clean links, paste and passwords

One person, one phone: paste what you copied, keep what you pin, and never
let a password or a private field leak into anything Hyvel keeps. The rules
and the history are Rust (`session/clipboard.rs`); Java reads the clipboard,
saves pinned clips and lays out Android's autofill chips. The history rules,
the just-copied chip and the autofill chip sizes follow hex
(`ClipboardHistory.kt`, `JustCopied.kt`, `InlineAutofill.kt` at `1ac5167a`,
MIT).

## Clean links

- **In a browser**, tap the address bar, then **Copy clean link** above
  the keys. Hyvel reads the URL field only when tapped. It can use a
  fully selected address and adds `https://` when the browser shows a
  bare domain such as `m.youtube.com/watch?v=ABC_d3FZ-01`. If the browser
  hides the address or only exposes a search field, use **Share**.
- **In an app or browser**, choose **Share → Clean link** in Android's
  app list. Select the same action on highlighted text where supported.
  Tap **Copy clean link** or its Share icon. Hold the row to read a long
  address in full. Back cancels.
  Only the URL goes to the chosen app. A title can accompany the incoming
  link, but sharing several links together is ambiguous and gets declined.
  If a file link has spaces before a line marker such as `#L5`, Hyvel
  shows both possible destinations. Choose **Use link only** to leave out
  the caption or **Use filename with spaces** to include the full path.
  Encoded spaces (`%20`) need no extra choice.
- **Just copied a URL?** Tap **sharing.sh** beside the original paste chip
  for a chat preview, or **Clean link** when only cleanup is available.
  Start typing your message and the original URL makes room for suggestions.
  The shortcut stays beside them for the rest of the two minutes. You can
  still tap it to paste or hold **sharing.sh** to edit the preview.
- **Shortcut gone?** Hold **Paste** in the toolbar or clipboard panel,
  or choose **Clipboard → ⋯ → Paste via sharing.sh**. This checks the
  current Android clipboard even if history is off. It needs one supported
  URL. A regular tap on Paste still pastes normally.
- **Older link?** With history enabled, hold a link in Recent or Pinned
  or tap its ⋯ menu. Choose **Paste via sharing.sh** or **Paste clean link**
  when available. That action uses the selected entry, even after another
  copy. These actions leave the system clipboard unchanged.

Hyvel removes known campaign and click tags locally. X post share tags,
Reddit's `share_id`, SoundCloud's `si` and YouTube's `si` and `pp` are
site-specific. YouTube Shorts become regular watch links.
Timestamps, playlist positions, fragments and unknown
parameters stay intact. Recognized signed URLs stay unchanged. A link can
still identify you through its path, other parameters or a redirect.

### Chat previews

Choose **Share → Clean link**. For a supported public link, tap **Copy
public preview** or the Share icon in that row. The [sharing.sh](https://sharing.sh/index.md)
URL and the direct link have separate actions. The link you started with
comes first. Tap the code or globe icon to change lines or translations.

You can also **hold the sharing.sh chip** or choose **Preview options…**
from a saved link’s menu. The clipboard header’s ⋯ menu uses the current
copy, even with history off. These actions go straight to editing when
available. Back leaves the clipboard and the app’s text alone.

- **X, Instagram and Bluesky** keep post and media selections.
- **YouTube** keeps the start time, playlist, position and linked comment.
  Hyvel keeps the direct link if the URL has multiple start times, an
  end time, conflicting video IDs or an invalid playlist position.
- **Reddit** keeps the post or a specific comment. **SoundCloud** supports
  public tracks, timestamps and playlists. For Reddit `/r/…/s/…` and
  `on.soundcloud.com` app links, Hyvel puts the short address in the
  preview link. Sharing.sh follows the redirect when someone opens the
  link or a chat loads the preview. Only share public links.
- **Papers and archives** keep versions, PDF pages, sections and review
  links where supported. Paste an arXiv, alphaXiv, PubMed, PubMed Central,
  DOI, bioRxiv, medRxiv, OpenReview or Internet Archive item URL.
- **GitHub and Gists** keep file selections, issue comments, review
  threads and diff anchors. Share a pull request’s **Files changed** URL
  for a diff. On a GitHub file, **Choose lines** sets a start and optional
  end. A selection like `#L4-L8` becomes `?L4-L8` so chat apps can see it.
- **Hugging Face** supports Hub models, datasets, Spaces, papers, blogs, posts
  and other public pages. You can choose lines on file pages. Viewer rows,
  sections and download choices travel with the link.
- **Claude and ChatGPT** support public Claude Artifacts, shared ChatGPT
  conversations and canvases, and published ChatGPT Site homepages.
  Private chat and editor URLs get no preview. A public preview may show
  the title or part of the first answer. A chat app can retain the preview
  even if you stop sharing the original.

On supported links, **Translate preview** offers up to two languages
in selection order. Choose **Original** to remove
translations. Opening the link still goes to the original page. When a
chat requests a translation, sharing.sh may send public preview text to
Google Translate. GitHub and Hugging Face repository previews stay in
the original language.

Hyvel uses [sharing.sh’s Rust parser](https://github.com/notes-supply/sharing-is-caring/tree/ec5845ec343b212f533d8d4c62b4517cab35c170/links)
on the phone, including its language list and file controls. Those rules
arrive in [signed app updates](ci.md#keeping-sharingsh-current). Hyvel
never fetches the content, checks whether it is public
or sends a URL to a shortening service. Unrecognized links and URLs over
the parser’s 4,096-byte limit only get the ordinary cleanup. Opening or
previewing a sharing.sh link contacts that service. Anyone with the link
can identify its target. Share only public content. Copy uses the Android
clipboard and follows the usual history rules. Sharing directly skips
the clipboard.

## Paste

**Paste** (toolbar, the clipboard panel, the text-editing layer, V's hold
menu) is the editor's own paste, `performContextMenuAction(paste)`: the app
reads its clipboard and keeps rich content and its own undo. Hyvel
doesn’t need to read the clip for a plain tap. That includes password fields: it is the same paste as the
field's own menu. Only a raw editor (`TYPE_NULL`, a terminal), which has no
paste of its own, gets Hyvel's: Termux's terminal its Ctrl+Alt+V shortcut
(emulator paste, bracketed-paste aware), any other raw editor the clip as
text, as its typing arrives. The core picks editor or raw
(`Effect::Context` or `Effect::Paste`); Java picks Termux by package.

## What a copy may become

A copy counts only when it is text, not marked
`ClipDescription.EXTRA_IS_SENSITIVE` (password managers mark theirs), not one
of Hyvel's own (a dictation it copied carries
`supply.notes.devkeyboard.extra.OWN_COPY`; it is already a recent
dictation), and not made while a private or password field is open. Java
never reads the text of a sensitive or own clip, nor anything but the first
item's own text. It checks the description again on the clip it receives.
An empty, blocked or unreadable replacement retires the previous shortcut.
Holding Paste or choosing the clipboard header’s sharing.sh action reads
one text item on demand. This read creates no chip or history entry and is
disabled in private or password fields. Opening the panel does no fresh
clipboard read.

- **Clipboard history** (Settings, off by default): the last 20 copies, each
  for an hour, in memory. Hold one in the panel to **pin** it: up to 20
  pinned clips stay until unpinned (an unpinned clip is recent again for an
  hour), and the host keeps them sealed with AES-256-GCM under an Android Keystore key in
  no-backup storage (`PinnedClips`), so no backup, transfer, dataset or
  export carries them. Turning history off deletes every clip, pinned ones
  too.
- **The just-copied chip**: for two minutes after a copy the suggestion row
  offers it (also with history off: then only the current clip, in memory).
  Typing or swiping dismisses ordinary text. For supported links, it keeps
  just **sharing.sh** or **Clean link**. A copied sharing.sh URL also gets
  the compact shortcut when you type. Reusing the shortcut never restarts
  the timer. A plain paste, a replacement copy, clearing the clipboard
  or expiry dismisses the offer. It stays hidden in private and password
  fields.

## The clipboard panel

Its own keyboard mode, like emoji: the toolbar and an empty suggestion row
give it their height (a dictation draft, private mode or a notice keeps the
suggestion row).

The header uses the toolbar's Paste icon. An underline marks the active
tab. Each icon has a 48 dp touch target.

- **Paste** uses the same paste as the toolbar and returns to typing. **Back**
  returns without inserting anything. Password fields show only the paste
  prompt. No field means no paste. In both cases the core sends no
  previews to Android.
- **Recent** mixes copies and completed dictations, newest first. The list
  refreshes while open. A dictation takes its place when the original text
  arrives. Cleanup and editing leave it in place. Copies use the same
  session clock. These times stay in memory. Restored transcripts keep
  their saved order below this session’s activity and show no guessed age.
- Tap a copy to type it or open its menu (also available by holding)
  to **Pin** or **Delete** it. **Pinned** keeps the pins in their own list. Unpin
  returns one to Recent for an hour. The panel opens on Pinned only when
  pins are all that remain. A tap on an expired clip refreshes
  the list and types nothing, even when sleep delayed the chip's timer.
- The header menu offers **Paste via sharing.sh**, **Preview options…** and clipboard settings,
  also with history off. **Clear recent copies** leaves pinned clips and
  dictations alone.
- **Voice** filters a mixed list to [recent dictations](dictation.md).
  The dictation row opens that filter directly. In either view, tap a
  dictation to insert, Copy to copy, or × to dismiss for good. Dictations
  have separate retention and stay hidden in private mode and password
  fields.
- Clips fill one readable column on a phone and two or three on wider
  windows (about 300 dp each, wider with larger text).

Opening runs on the input thread. The core stops each preview at the first
omitted character (after 160 characters or three nonblank lines). The panel
builds the grid only when it has rows to show and reuses the row widgets.
The hidden keyboard waits until it returns to take a fresh snapshot.
The [diagnostic report](performance.md) measures time to the first panel
draw without recording clip contents. Rust computes the optional link
once per copy or pin restore. It sends only the action label alongside
the ordinary preview. Saved pins contain only the original text.

## Password fields

Android's autofill is the password path; Hyvel adds nothing that reads or
keeps a password. In a password field Hyvel composes, suggests, learns and
records nothing (private mode), and keeps no copy made there.

- **Autofill chips**: Hyvel asks Android for inline suggestions and lays out
  what the autofill service (Notes: 1Password) draws, at most six, 30 dp
  tall and 56–240 dp wide, on the theme's key colour with its label colour so
  every theme reads. Pinned chips sit fixed at the row's end; the rest
  scroll. While the dictation row covers the strip no request is made, so
  Android shows its own autofill UI instead.
- **The password manager button**: in a password field without autofill
  chips, the suggestion row offers the password manager by name: the app
  behind Android's chosen autofill service, else 1Password, else *Set up
  autofill* (Android's Passwords, passkeys & accounts). It is not a toolbar
  tool: it shows only where it helps, and the toolbar keeps one slot less.
  Android asks for the unlock itself when the phone is locked.

## Raw bridges

Omalauncher's Linux keyboard bridge advertises text + visible-password +
no-suggestions to suppress corrections, but uses a non-document
`BaseInputConnection`. Hyvel recognizes only that known signature in
`dev.omalauncher` (`EditorPolicy`): the exact input flags,
no-fullscreen/no-extract options and absent document selection. It treats
the bridge as raw: no surrounding text reads, prediction/learning, guessed
cursor offsets or document undo; Paste is the clip as text. This is not an
app-wide password allowlist: other apps and password flag shapes keep their
guards, and the bridge cannot tell Hyvel when the Linux client asks for a
password ([KeyboardSink at eda232c](https://github.com/SimonSchubert/omalauncher/blob/eda232c2c95f2446f587640ad2cc7caa3e381284/app/src/main/kotlin/dev/omalauncher/ui/Keyboard.kt#L166)).

## Tests

`EditorObservationTest` (address windows with missing or partial offsets),
`links.rs` and `tests/data/links.tsv` (link cleanup and preview choices),
`tests/clipboard.rs` (paste routing, what history keeps, pins across clear,
expiry and a restart, chip identity and redaction), JVM `PasswordManagerTest` (which app the
button opens) and `EffectDispatcherTest` (the protocol).
