# Architecture

```
 Android framework                     Java adapter (android/app)                     Rust (libkeyboardcore.so)
 ─────────────────                     ──────────────────────────                     ─────────────────────────
 InputMethodService callbacks ──────▶ KeyboardService ──call "start_input"─────────▶ Session::start_input
 onUpdateSelection (no IPC) ────────▶ call "update_selection" ─────────────────────▶ Session::update_selection
 read_context effect (external edits) ▶ getSurroundingText (64 UTF-16 each side) ──▶ "provide_context"
 MotionEvent (touch)  ──────────────▶ KeyboardView.onTouchEvent ──motion (whole event, packed) ───────▶ session/input.rs
 Accessibility click / actions ─────▶ KeyboardView.Provider ──"activate_key", "open_alternatives",
                                        "pick_alternative", "close_alternatives", "activate_hold" ──▶ session/input.rs
 Handler timers  ◀──────────────────  EffectDispatcher ◀── JSON effect list ◀──────── Vec<Effect>
 InputConnection  ◀─ one batch edit ─ EffectDispatcher → KeyboardService (Target/Editor)
 Canvas draw + popup ◀── snapshot ◀───────────────────── JSON snapshot ◀──────────── snapshot(): keys, hints, icons, a11y, popup
 Strips (toolbar row, suggestion strip) ◀── status effect (toolbar items) ─────────── Status { toolbar: ToolState, … }
 Toolbar/panels ── "toolbar" / "insert_text" / "pick_candidate" / "clipboard_*" / "voice_*" ▶ same action + editing pipeline
 Settings page (UserSettings) ── ask "settings" (check, fill defaults) / "settings_carry_over" ▶ config::Config
 KeyboardView.onMeasure ── measure (smallest width, orientation, density) ──────────▶ layout::Rows (hex's row table)
 emoji worker ── emojiLoad / emojiFilter (one glyph mask) / ask "emoji_search", "emoji_recent" ▶ emoji (immutable catalogue)
 vocabulary io ── ask "vocab_browse" (query → rows, counts, revision) ────────────────▶ predict::browse over predict::personal
 suggest worker ── compute(request); "ready" on main ──────────────────────────────▶ Predictor::suggest → typing core (models published by "load_typing")
 swipe worker ── compute(swipe, request); "ready" on main ─────────────────────────▶ typing::swipe (hex's decoder over the typing models) → session/swipe.rs
 voice: recorder thread → encrypted journal → dictation worker (SpeechModel JNI or HttpURLConnection) ── "voice_result" (ticketed) ▶ session/voice.rs
 cloud requests only ────────────────────────────────────────────────────────────▶ voiceBody/voiceCleanBody/voiceParse → voice_api
 dictation surface/insertion ◀── dictation projection; voice_insert → "voice_insert_observed" → commit → voice_insert_check → "voice_insert_checked" ▶ session/voice.rs
 io thread ── typing models (assets/typing), personal vocabulary ─────────────────▶ ask "load_typing" / "load_stored_vocab" / read "export_vocab"
 opt-in dataset: MotionPacker (axes, history) ── motion (one call per MotionEvent) ──▶ session/dataset.rs → dataset::Recorder → process Outbox; dataset worker ── datasetDrain ▶ DatasetStore
```

`AndroidDictionary` observes `UserDictionary.Words` for the IME. Its
own worker reads up to 20,000 rows and one million UTF-16 units, highest
frequency first. `prepare_dictionary` builds a per-handle snapshot off
the input thread. The main thread publishes only the current generation.
The session drops stale suggestions on a provider change. It keeps an
active swipe and reissues a pending final read with the same editor
anchor and the new dictionary. The tap and
swipe workers share a lexicon cached by language order and local vocabulary
revision. Exact shortcuts are available synchronously before Space.
An opt-in `share_word` effect waits for the editor batch to succeed and
checks consent again on the worker before adding a new entry.

## Owner map (keyboard and settings)

One owner per step, in the order data flows:

| Step | Owner | What it owns |
|---|---|---|
| Settings | `crates/core/src/config.rs` | The few settings a person changes, with serde defaults (unknown keys ignored, no versions or migrations), the dictation options' checks, and the one-time carry-over from the old configuration file. Everything else is a constant where it is used. |
| Toolbar | `crates/core/src/toolbar.rs` | The fixed row of tools and each one's presentation (`ToolItem`: badge, spoken, active, dimmed). |
| Built-in layouts | `crates/core/src/layouts.rs` | Letters, symbols, more symbols, text editing and the keypad as data, sharing base's frame; hold menus; the optional number row, the split arrangement and Japanese kana with a Latin toggle. |
| Geometry | `crates/core/src/layout.rs` | hex's rows by smallest screen width (and the size step), key rectangles (compact rows centred; split halves of square thumb cells at the outer edges), hit-testing (gaps and margins reach the nearest key; half a key of the split middle), hold-menu geometry and selection (`popup_geometry`, `popup_select`). |
| Interaction | `crates/core/src/session/input.rs` | The one gesture owner: pointer phases (pending, space's cursor drag, swipe, delete slide, repeat, modifier, directional kana flicks, hold menu before/after opening), the repeat and popup timers, rollover, cancellation, and the accessibility equivalents (`activate_key`, `activate_hold`, `open_alternatives`, `pick_alternative`, `close_alternatives`). |
| Actions and editing | `crates/core/src/session/mod.rs` (`perform`), `session/editing.rs` | What an action does; every text change as a transaction. |
| Presentation | `crates/core/src/snapshot.rs` | Keys (rectangle, label, icon token, hint, spoken label, style, accessibility actions) and the open hold menu (id, cells, selection). Rectangles are the ones Rust hit-tests. |
| Drawing and accessibility | `KeyboardView` | Draws the snapshot with `Theme` and `Icons`; forwards raw pointer events; exposes keys and open-menu entries as virtual accessibility nodes. No hit-testing or gesture logic of its own. |
| Strips | `Strips` | Toolbar row from `Status.toolbar` with the typing-log mark at its end (tap: its controls; hold: `dataset_hold`), suggestion strip (candidates, voice state, mic); fixed heights, so notices never move the keys. |
| Effects → editor | `EffectDispatcher` | Decodes the effect list and routes each effect to a `Target` (every capability a default no-op): `KeyboardService` (InputConnection in one batch edit, timers, panels, voice) or a `LocalKeyboard` (its own text, timers, haptics). Also the effect tables the golden test checks, key codes and the timer helper. |
| JNI boundary | `crates/android/src/lib.rs` (`vocab.rs`: the shared predictor, vocabulary and models) | Conversion only; panic containment (below). Few, coarse calls: every session command is one JSON object (`NativeCore.call(handle, op, name, value, …)` → `Command`, answered by the effect list) and every question one more (`NativeCore.ask`/`read` → `Query`); only touch (`motion`), drawing, the worker lanes (`compute`), byte streams, the emoji load and mask, the dictation coordinator and the persisting vocabulary import have entries of their own. Rust tests check that every Java `native` is exported and every op the Java side names is one the library decodes. |
| Settings page | `SettingsActivity`, `UserSettings`, `ConfigStore`, `DatasetPage`, `Ui` | One screen builds the selected section on demand and keeps the index alongside it on wide displays. The keyboard can open Dictation, Clipboard or Typing log directly. The test field allows corrections and requests no personalized learning, which also excludes it from recording. Rust checks each change before storage in `settings.json`. The keyboard reloads it on the next field. `ConfigStore` carries the old `config.toml` over once. `VocabActivity` edits your words. |
| Personal dataset | `crates/core/src/dataset` (schema, recorder, outbox), `session/dataset.rs` (policy and hooks) | Opt-in recording at the owners above: gesture phases and samples, the geometry hit-tested, edits with their cause and word, strips shown and picked. Fails closed (private, password, unsupported fields; staged records discarded on transitions), redacts app/clipboard/dictation text, bounded at every stage. Java captures motion axes (`MotionPacker`), stores and exports (`DatasetRecorder`, `DatasetStore`, `DatasetPage`). The export's guide and reading view come from `dataset::reading`, fed the stored segments through JNI (`datasetReading*`). See [personal-dataset.md](personal-dataset.md). |

## Ownership

| Concern | Owner | Notes |
|---|---|---|
| Editor document | the app | The core keeps a bounded mirror (≤64 UTF-16 units each side), replaced by every observation. |
| Input state, modifiers, layers, hold menus, timers' meaning | Rust `Session` (`session/input.rs` for gestures) | Timers are tokens; Java only schedules/cancels them. |
| Editing policy (compose vs commit, backspace, word selection, chords) | Rust | Emitted as typed `Effect`s with UTF-16 offsets (`text::Utf16`). |
| Layout geometry and hit-testing | Rust `layout` | One `Vec<KeyGeom>` used for drawing, hit-testing and accessibility bounds; carries a bounds generation. Hold-menu cells likewise. |
| Settings | Rust `config` | The settings page stores the validated configuration. The ordered `languages` list drives the globe. `typing_modes` supplies the same automatic group for Settings and the globe menu. |
| `InputConnection`, `EditorInfo`, lifecycle, threads | Java | Applies effects inside one `beginBatchEdit`/`endBatchEdit` per call. |
| Drawing, text rendering, haptics, insets | Java | Canvas + Paint on a single custom `View`; no idle keyboard render loop. The dictation dot field (`DotScopeView`) asks for vsync frames only while shown and moving. Colours, sizes and icons come from `Theme` (one preset, resolved once per theme change, for keyboard, strips, panels, the dot field and settings) and `Icons`. |
| Accessibility tree | Java, from Rust data | Virtual node per key and per open-menu entry; labels, states and custom actions (`Alternatives: …`, `hold`) from the snapshot; activation goes back through the `activate_key` / `pick_alternative` commands. |
| Suggestions and corrections | Rust `typing` (multilingual, based on Hex's typing core), read per request by `typing::query` on the suggestion worker | The session owns the word lifecycle: when a fix applies (space, closing mark; never Enter), the word a space finished (sent with the next request for a revision or join), undo. See [auto-correct](autocorrect.md). |
| Personal vocabulary, language evidence | Rust `predict` (process-wide predictor; the language evidence reads the typing models) | Personal words reach the typing core (taps and swipes) as its user words; the session's language evidence is each committed word's cost in each typing model (`predict::language`), published with the models. Learning ops drained after each session call. |
| Editing transactions, undo | Rust `session/editing.rs` | One pipeline for typing, corrections, picks, voice, clipboard, emoji. |
| Dictation | Rust `session/voice.rs`, `voice_api.rs` | The session tracks one draft, its settings, destination, deadlines and current ticket. It saves each transcript before insertion and keeps the draft until the editor confirms the edit. Java handles the microphone, encrypted storage and editor checks. `VoiceClient` runs `SpeechModel` locally or sends a cloud request that `voice_api` builds and parses. See [dictation](dictation.md) for the classes and lifecycle. |
| Clipboard, paste, passwords | Rust `session/clipboard.rs` | What a copy may become (never sensitive, Hyvel's own, or made in a private or password field): opt-in history (recent in memory, pinned saved by the host) and the just-copied chip. Paste is the editor's own; only a raw editor gets Hyvel's (`Effect::Paste`). Java reads the clipboard (`onClipChanged`), seals pinned clips (`PinnedClips`), routes raw paste, lays out Android's autofill chips and offers the password manager in password fields (`PasswordManager`); `ClipboardPanel` renders the panel. See [clipboard](clipboard.md). |
| Emoji catalogue, search, recents order | Rust `emoji.rs` (immutable `Arc` catalogues by opaque id) | Java reads the asset bytes once, answers one `Paint.hasGlyph` mask, keeps `hyvel-ui/recent_emoji` I/O, the emoji worker and the picker. |
| Clean links | Rust `links.rs` | `LinkActivity` asks `clean_link` for direct and preview URLs, line selections and ordered translations. Only a tap on Copy in a URL field reads that address. The session derives link actions on copy or pin restore. Typing hides the original clipboard label while keeping the shortcut's ID and two-minute deadline. A saved action checks the chosen history or pin ID. Holding Paste checks the live Android clip and field generation without adding history. All three use clipboard redaction. On an explicit edit, `preview_link` passes the validated source URL to our own activity so it can retain raw paths and file viewing options. |
| Vocabulary browser | Rust `predict/browse.rs` over the authoritative `Personal` | Search, overlapping counts, filter, order and learning frequency with the vocabulary revision; `VocabActivity` queries on io, applies only the newest request and never an older revision, and keeps list/scroll state and file I/O. |
| Panels, strips, settings page | Java standard widgets | Built from Rust data (`ToolItem`s, candidates, clips). |

## Single editing path

Every edit — touch, hold-menu pick, accessibility activation, candidate pick,
dictation — leaves Rust as `Effect`s, is decoded by `EffectDispatcher`
and applied by `KeyboardService` as its `Target`/`Editor`. There is no other
code that calls `InputConnection` editing methods.

Android reports the Enter action separately from whether the field can
wrap. `EditorPolicy` respects `IME_FLAG_NO_ENTER_ACTION` and resolves custom
action IDs. The session finishes the word as typed. The service ends the
batch before delivering the action to the same field. Without an action,
single-line editors get an Enter key event. Only multiline documents get
literal line breaks. A Search icon identifies a search action.

The IME measures the incoming keyboard width before laying out its rows.
Wide screens default to split. Layout settings save the preference in
`wide_layout`. The session reports the effective split state so the toolbar
can keep its two groups of actions near the edges.

## Session lifecycle and cancellation

- `startInput`/`finishInput` bump a *generation*; pending suggestion results
  for the old field are dropped.
- `cancel_all` runs on `ACTION_CANCEL`, `onFinishInputView`, `onWindowHidden`,
  every `setBounds` (rotation, fold/unfold, multi-window resize) and editor
  changes. It releases held modifiers to their prior latch, closes an open hold menu and cancels hold/repeat/popup timers
  without performing any tap.
- Hold menus (`session/input.rs`): a key with `alts` waits the hold delay (a setting, 300 ms);
  releasing earlier types the key. Once open, movement
  selects, release commits exactly the selected entry (the default if the
  finger did not move; nothing if it slid off the menu). A second key going
  down closes the menu untyped and then acts normally. Each menu has an id;
  a pick naming a closed or replaced menu is ignored, and a finger-owned
  menu cannot be picked through the accessibility call.
- Touches carry the bounds generation they were hit-tested against; touches
  against stale geometry are dropped.
- `onUpdateSelection` observations are matched against a queue of states the
  core expects after its own edits. Anything else is an external change: the
  composing region is abandoned (`finishComposingText`), never edited remotely.

## Async subsystems

| Subsystem | Threads | Cancellation | Failure behaviour |
|---|---|---|---|
| Hold/repeat/popup timers | main `Handler` | token cancel; all cancelled by `cancel_all` | stale tokens ignored by the session |
| Android updates | The About page and the opt-in Android job share one serial worker in `Updates`. | An active request owns its completion. Only a resumed About page that requested installation can open the system installer. | A failed check keeps the last offer. A damaged download is discarded. The keyboard never starts update requests. |
| Settings reload | main thread at `onStartInputView` | n/a | unreadable or rejected settings → the defaults |
| Suggestions | one worker, latest request only; the typing models are an immutable snapshot published by the load worker | request ticket + composing text check; a fix reaching the word before also needs the text before the cursor to end with both words, and is applied as one guarded replacement | no suggestions / no auto-correct until the result arrives or while the models are not loaded; typing never waits |
| Swipe decoding | its own worker (`hyvel-swipe`), latest request only; reads the published typing models, nothing built ahead | request ticket + field, cursor and composing text at release; cancellation drops the swipe | a late or empty result types nothing (`stale_swipes`); typing never waits ([swipe typing](swipe-typing.md)) |
| Typing models and vocabulary | One I/O thread loads personal vocabulary first. It verifies the packaged files against `SHA256SUMS` and publishes the selected models with their language data. | None | If verification fails, typing continues without suggestions, swipes or language detection. Hyvel logs and skips an unreadable vocabulary file. |
| Voice recording | recorder thread per recording | one process-wide semaphore from before the microphone opens until the end is saved; a cancel halts a blocked read and the thread releases the input exactly once; a recording cancelled while waiting never opens the mic | ends as stopped, limit, silenced or failed; the journal keeps what was captured |
| Voice request | One I/O thread handles storage. One worker handles local and cloud requests. | The main thread opens a `Call` for each ticket. Cancellation stops pending work or interrupts the active request. Session timers enforce deadlines. | Hyvel reports the error and waits for the user to retry. The session ignores stale results. |

## Native lifetimes, locking and time

- Java holds opaque ids for sessions; the JNI layer keeps them in a
  registry of `Arc`s. Workers (prediction, swipe decoding)
  hold their own reference for the whole call, so `destroy` on the main
  thread never frees state in use; calls with a destroyed id are no-ops.
- The main thread never waits for the predictor: vocabulary
  updates are queued and applied at once only if the lock is free, otherwise
  by the prediction worker before its next query (order preserved).
- Panics are caught at every JNI entry. A panic retires the session: the
  handle's poisoned lock is repaired with `Session::reset_from` (a fresh
  session on the same validated configuration; its token counter continues
  past the old one, so old timers and async results never match; parked
  prediction results are dropped). A panicking session call returns
  `session_reset` and one notice; a lock poisoned elsewhere is repaired on
  its next use and reported once, on the next session call. The host then
  cancels its timers and voice work, clears strips and panels, redraws in
  full and reports bounds and the editor again.
- All times given to the session come from one clock (`elapsedRealtime`,
  via `SessionClock`); input-event uptimes are converted.

## Rendering

`KeyboardView` draws only in `onDraw` after `invalidate()`; there is no animation
or frame loop. An open hold menu is drawn from the snapshot's `popup` cells
and may overlay the strips above the keys (`overlayAbove`); it never changes
the keyboard window's size. Measured on 0.2.x: 0 frames in 8 s of idle
keyboard.

## Glossary

- **Effect** — typed instruction from the core to the adapter (`crates/core/src/effect.rs`).
- **Snapshot** — bounded presentation state: key ids, rects, labels, icon tokens, hints, spoken labels, styles, and the open hold menu.
- **Bounds generation** — counter bumped on every geometry change; stale touches are dropped.
- **Generation** — counter bumped when the editor or composition changes; stale async results are dropped.
- **Latch** — modifier state: off, one-shot, locked.
- **Transaction** — one keyboard edit with what it inserted and what undo restores; replayed only if the editor still shows it.
- **Instance** — one editor (field) session; voice results are bound to it.
- **Fix** — what a space or closing mark puts in place of the typed word (`typing::Correction`); it may also change the word before (a revision, `its fine` → `it's fine`) or join the two.
- **Finished word** — the word the last space committed, with its taps and the space's, kept by the session while the text before the cursor is what that space left.
- **Hold menu** — a key's `alts`, opened by holding it (or the `Alternatives` accessibility action); see [key-alternatives.md](key-alternatives.md).
