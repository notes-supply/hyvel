# Emoji picker ownership, navigation and repeat work

The old opening path read `emoji.tsv`, threw away its names and called
`Paint.hasGlyph` for every row on the main thread. Its cache belonged to one
`Panels` instance. GridView already recycled cells; full-catalogue inflation
was not the problem.

The picker keeps platform GridView and system fonts. `EmojiCatalog` owns a
process-wide immutable catalogue and one lazy worker: parsing, normalization,
glyph filtering and searching happen there, in Rust (`crates/core/src/emoji.rs`,
0.6.20): the worker hands the asset bytes over once, answers one batched
`Paint.hasGlyph` mask and queries the filtered catalogue by opaque id. Reopening reuses that catalogue.
A picker owns one cancellable request; cancelled queued tasks are removed,
callbacks are weak and cancellation is checked again on UI delivery. A new
query immediately disables the old results while retaining their visible cells
until the replacement arrives. Cancelled requests cannot replace a newer query
or a retired picker. There is no polling,
bitmap cache or query logging. Missing/invalid packaged data produces an error
state, cached until process restart.

## Interaction and editor ownership

- The header always exposes a vector arrow labelled **Back**, **Search emoji**
  and a vector **Delete**. Back returns to the original keyboard in one action
  from browse, category selection, query typing, full results or variants.
  Android Back uses the same exit; it does not first walk through search states
  or dismiss the IME window. The normal keyboard's dismiss action is separate.
- Every visit starts in the first supported category, including when Recents
  has only one item. **Recent** is a dedicated footer action with an explicit
  empty state. The adjacent labelled category control opens a two-column,
  vertically scrollable palette, built once per visit. Active category fill and
  accessibility state make the selection visible without a long clipped row.
- Search opens this keyboard's configured keys below one 48dp result row.
  **Results** or Enter gives the results the full grid; **Show keys** restores
  the same keys and query. **Browse** clears the local query and returns to the
  chosen category. These controls are labelled; Back stays in place throughout.
- Query typing uses a separate private, direct-text native session, the
  existing `KeyboardView` and `EffectDispatcher`, and `LocalInput` as its
  entire editor. No EditText, system keyboard request or app InputConnection
  is involved. Custom actions cannot access clipboard, voice, learning,
  apps or settings from that session. Queries are bounded to 96
  UTF-16 units; an overlong insertion is rejected whole.
- The main Backspace removes the last emoji or character in the app. Hold
  it to repeat. A physical Backspace has the same destination. The query
  and results stay in place. The private session sends only a request to
  delete, with no text or selection. The app session handles the edit.
  A modifier left on in the editing layer cannot turn a picker tap into
  an Alt or Control shortcut that removes a line or word.
- The smaller Backspace by the search field edits just the query, even
  with the keys hidden. It returns from variants before changing results
  and disables itself on an empty query. The clear icon empties the query.
  In browse, the header Backspace edits the app. Physical text and Enter
  stay local to search.
- A cell tap passes its complete sequence to the normal `Origin::Emoji`
  insertion path once. The app's composition, undo and grapheme deletion stay
  with the existing core/editor pipeline. No codepoint-based app deletion was
  added. Toned recents also expose their base's variant chooser.
- A small ▾ marker and the accessible name advertise long-press tone choices.
  The chooser is an inline recycled grid of official Unicode sequences,
  including mixed-tone handshakes/couples. It has no popup window or focus
  transfer. Selecting a variant inserts it and returns to the preceding list
  and scroll position. **Cancel** returns there without inserting; Back exits.
  No sticky-tone preference is written; exact variants can appear in recents.
- Editor start/restart, finish, window hide, private-mode transition, theme/view
  replacement, configuration reload and toolbar mode changes retire local search. Native handles and
  hold/repeat timers are disposed. No query survives into another editor.

The header, footer, category and cell targets are at least 48dp (category rows
include a 4dp gutter). The picker fits within the configured key surface plus
the temporarily reclaimed toolbar/suggestion space. The local search keys use the
configured arrangement and remaining height, including split/one-handed
layouts. Browsing follows the actual key bounds; split grids reserve disabled
centre cells, rounded to the cell width. Navigation stays full-width for narrow
layouts. The normal toolbar preference is untouched and restored on return.
Unrelated candidates and general tools give their space to emoji. Live dictation,
privacy and error/notice rows remain visible; private mode remains reachable.

`EmojiHistory` preserves `hyvel-ui/recent_emoji`, its U+0001 separator, ordering
and 32-item limit (the ordering and limit are Rust's `merge_recent`). Its initial read and coalesced writes use the worker.
Private/sensitive insertion does not mutate even the in-memory history or
schedule a write. A previously authorized ordinary insertion can finish saving
after a private transition; its snapshot cannot include private picks.
Unsupported legacy recent sequences remain stored, although absent from the
glyph-filtered display. Queries and tone preferences are never persisted.

## Repeat-work repair after the delivered 0.6.6 feedback

The reported repeat sluggishness was not explained by the already-cached
catalogue alone. Inspection of the delivered source established these concrete
costs; it did not establish which dominates the phone's frame time:

| Boundary | Delivered 0.6.6 | Repair |
| --- | --- | --- |
| Search input visibility | Recreate/configure a native session when keys reopen; restart again to restore the query | One lazy session per visit; hide/resume cancels holds and disables hidden accessibility without discarding query/config |
| Query changes | Clear grid and notify before worker delivery, notify again after delivery | Keep previous cells disabled while pending; at most one replacement notification for changed delivered results |
| Categories | Recreate the scrolling chip row on selection and each result callback | Retain a labelled palette; switch already-loaded immutable category lists synchronously; selecting the same category keeps the grid/scroll |
| Cell binding | Reset text/style/layout every bind; variants reset text a second time with a span | Initialize cells once; unchanged recycled entry does not call setText or replace layout parameters; draw the variant marker as a vector |
| Status/candidates during emoji | Rebuild toolbar/candidate views, post candidate scroll work | Retain latest slate for return; no candidate/tool rebuild in emoji, unchanged voice/privacy controls retained |
| Emoji sizing and insertion redraw | Fetch native effective settings, desired height and full snapshot for sizing; original keyboard also refreshed its snapshot on a layout redraw | Per-visit effective settings; reuse KeyboardView's parsed geometry/height; deduplicate geometry by bounds/layer/width/gap; defer hidden original-keyboard redraw until return |

The sizing path ran on explicit panel changes, suggestion visibility edges and
layout redraws, not on every status update. This distinction matters: the removed
repeated status work was view construction, while the removed sizing work was
JNI settings/snapshot serialization and parsing. The service still owns original
editor effects; no prediction policy, insertion or deletion algorithm changed.
Returning refreshes the original keyboard if deferred work marked it dirty.
Editor/mode/configuration changes invalidate the visit and its cached settings.

System font shaping and drawing remain platform work when a cell's glyph
changes. There is no bitmap cache, polling, new font or claim that removing these
avoidable calls proves smooth frames on a phone.

## Component and metadata decision

Official AndroidX Emoji2 1.7.0 (released 2026-09-23) offers a mature recycled
picker, recents and variants. Its supported public API has no query/catalogue
filtering or sticky-variant persistence control. The internal sticky provider
writes SharedPreferences synchronously. A recent provider alone cannot meet
this picker's private-mode requirement, and search would still need another
catalogue/grid. A supported small adapter therefore cannot cover the requested
ownership boundaries. Retaining GridView avoids a fork plus AppCompat,
RecyclerView, Emoji2, Kotlin/coroutines and Guava dependencies in this Java UI.
Sources: [release notes](https://developer.android.com/jetpack/androidx/releases/emoji2),
[public API](https://raw.githubusercontent.com/androidx/androidx/androidx-main/emoji2/emoji2-emojipicker/api/current.txt),
[sticky provider](https://raw.githubusercontent.com/androidx/androidx/androidx-main/emoji2/emoji2-emojipicker/src/main/java/androidx/emoji2/emojipicker/StickyVariantProvider.kt),
[build definition](https://raw.githubusercontent.com/androidx/androidx/androidx-main/emoji2/emoji2-emojipicker/build.gradle).

EmojiCompat is optional for the AndroidX picker. Default downloadable fonts
would introduce provider requests; bundled Noto adds over 10 MB. This repair
adds neither. Unsupported platform-font emoji are filtered once off-main.
Sources: [picker guide](https://developer.android.com/develop/ui/views/text-and-emoji/emoji-picker),
[font guidance](https://developer.android.com/develop/ui/views/text-and-emoji/emoji2).

[Metadata provenance and reproduction](../tools/emoji/README.md) documents the
hash-pinned CLDR 48.2 English/Swedish annotations and Unicode 17 variants.
All 1,923 existing bases remain; 2,030 tone variants live outside the default
grid. Swedish names cover 1,911 bases, English CLDR names 1,914; missing names
fall back to the existing English Unicode name. Both languages' keywords are
searched together using accent/case-insensitive AND word prefixes. Exact names
rank first; results cap at 120. There is no fuzzy correction or other-language
claim. The TSV is 962,537 bytes, with no added runtime dependency or font.
Unicode License v3 attribution is included in the packaged notices.

## Phone check

Checked by hand on the phone:

1. Open emoji with one recent saved: see a populated category, no unrelated
   prediction row, and an obvious Back arrow; visit Recent and the category palette.
2. Search `cat`, insert 🐈 and press the main Backspace. Check that the cat
   disappears from the app and `cat` stays in search. Tap the header Backspace
   to get `ca`, switch to Results and delete down to an empty query. Check
   that the app text stays put. Repeat with Show keys and a held Backspace.
3. Hold thumbs up, pick a tone, delete the inserted sequence in browse. From
   browse, typing, results and variants, visible Back/Android Back each return to letters.
4. Repeat in a private editor and the user's split/one-handed layout; confirm
   recents stay unchanged and switching editors removes the query.

These examples are synthetic instructions, not recorded phone evidence. Actual
smoothness, window rendering and TalkBack interaction remain unverified here.
