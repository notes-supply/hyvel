# Personal typing dataset

An opt-in, local recording of how one person types: every touch with its pointer
samples, the exact key geometry it was hit-tested against, what the gesture decided,
the edits it caused, the suggestions shown and picked, and what became of each word.

The intended use: type normally, stop recording, export once, and give the file as it
is to an analyst (a person or an agent) who has nothing else. From the export alone,
they read what was typed and how it was corrected, walk back to the fingers, and find
habits worth fixing in the keyboard, layout, vocabulary or models. The export explains
itself: a guide and a reading view come first, then the raw log they are built from.

This is reconstructable typed content, not anonymous diagnostics.

## Controls and guarantees

**Settings → Typing log** opens the recording controls under **Your data**.

- **Record a typing log** is off by default. Turning it on shows what is recorded
  and asks for confirmation. Turning it off stops at once and keeps what was recorded
  up to then: the run ends with a `stop` record and the worker stores what is queued.
  - A word still being typed in an ordinary field keeps its keystrokes. `stop` names it
    as `unfinished`, and it is never recorded as committed.
  - A touch still down is not recorded, and neither is anything it did; `stop` says so
    (`discarded`). The same goes for a word whose text is not recordable.
  - On the phone, Stop is in Settings, and opening Settings closes the field first. The
    keyboard then commits the word being typed as it stood (`commit` with `finalized`:
    no separator was typed), and recording pauses (no field) before the stop. Either
    way the unfinished text is kept and marked; it never looks like a word ended by a
    separator. This relies on Android finishing input when Settings takes focus, which
    is unverified on a device. Without it, the stop keeps the word as `unfinished`.
- While on, the keyboard shows a record mark at the end of the toolbar; it is
  dimmed where recording is paused. Tapping it opens these controls. Holding it
  pauses recording for 15 minutes (the mark shows a pause sign and says the time
  left); it resumes by itself then, or at once when the paused mark is tapped.
  The pause is the private-field one below (one `pause` record, everything not
  yet released discarded), so nothing typed meanwhile is recorded. It survives
  the session being replaced after an error, not the keyboard process restarting.
- **Export typing log** warns that the file can be read word by word, then writes one
  self-describing file through the system document picker. A cloud destination uploads it; that is the
  user's explicit choice. Nothing is uploaded or shared otherwise. One export runs at a time: no
  picker opens while one runs. An export that does not complete (refused, cleared meanwhile, a
  write or conversion failure) removes the file the picker created, or says to delete it, in a
  "Not exported" dialog; it never leaves an empty or partial file reported as done.
- **Clear recorded data** deletes everything stored and says whether every file was
  deleted. A storage directory that exists but cannot be listed is reported as a
  failure (clear, the stored size and export alike), never read as empty; one that
  does not exist holds nothing. Recording, if on, continues in a new run. An export in progress stops, and
  its incomplete file is removed where the provider allows.
- Neither control waits for storage or an export: the main thread only changes the
  epoch and the session's configuration.

Recorded only in ordinary text fields. Never recorded, failing closed:

- password fields, the app's no-personalized-learning (incognito) request, manual
  private mode;
- terminals and other raw editors, number fields, URI/e-mail/filter/no-suggestion
  fields (they routinely carry secrets the field type does not announce);
- clipboard contents, dictation audio and transcripts, text read from the app
  (context, adopted words, deleted document text);
- the settings preview and the dictation review editor (separate sessions).

Visible word suggestions can include words from Android’s dictionary.
When an Android shortcut matches, Hyvel redacts its phrase from the
suggestion strip and subsequent edits in the log. The keys that triggered
it can still appear. The log does not include a copy of the dictionary.

Becoming private (password field, incognito, private mode) discards everything not yet released: open gestures, the word being
typed and its staged records. Only a `pause` record is written. It carries no reason
and no count. Ids are numbered densely as records leave, so nothing discarded or
unrecorded leaves a gap: `seq`, gesture, word, strip and field ids. A word typed just
before private mode is turned on therefore never leaves the session.

Leaving a private context fails closed too:

- A word that is still being composed when recording resumes is recorded redacted.
  Its text came from where recording was not allowed.
- Undoing or reverting a correction from before the pause names no word and
  restates no text. The same holds across a stop, a clear or a restart: a word is
  resolved only within the recording span it was typed in, and spans are never
  reused.
- Reverting a correction of a redacted word (begun while private, adopted from the
  app, or past the staging bound) names the word but restates none of its text.

Content is staged until no word is open and no open gesture has acted yet. A
finger resting on a key, such as a held Shift, does not hold back the words typed
meanwhile. Cancellations never release before the policy has decided. Staged content
is never released early: past 512 records or about 2 MiB, what is held is discarded,
a `loss` record (stage `staging`, counts only) says so, and the word continues
redacted.

Storage: `noBackupFilesDir/personal-dataset/` (app backup is disabled and data
extraction excludes everything), preferences `hyvel-dataset`. Not in diagnostics,
logs, configuration backups or any network path.

## Pipeline and bounds

| Step | Owner | Bound |
|---|---|---|
| Motion axes and batched history (only while recording) | `MotionPacker` → one `NativeCore.motion` call per `MotionEvent` | 64 samples per pointer per event; older history is counted in `samples_truncated` |
| Policy, gesture assembly, word association, staging | `crates/core/src/dataset` + `session/dataset.rs` | 256 samples and 64 actions per gesture (`samples_truncated`, `actions_truncated`); 512 staged records or about 2 MiB (overflow → `loss`, stage `staging`); 1024 remembered ids per kind |
| Queue to storage (moved, not serialized, on the main thread) | One process `Outbox` in the JNI layer, shared by sessions (a destroyed session's records stay queued) | 16 MiB of estimated record size; overflow → `loss` record |
| Drain, serialize, append (every 5 s, on hide/finish, after detach) | `DatasetRecorder` worker → `DatasetStore` | at most one queued flush, 16 queued tasks; 4 MiB segments cut at line boundaries (a larger record is counted as lost), 256 MiB total, never below 1 GiB of free phone storage; overflow, low phone storage and write errors → counted store losses, and recording continues once there is room |
| Export | its own thread, outside the store lock | one at a time |

Every clear moves to a new **epoch** before the session hears of it. The queue drops
older epochs and the store accepts only the current one: no batch of an earlier epoch
starts being written after a clear, and a clear runs on the worker after any append
already in progress. Accepting an epoch never waits.

Start and stop keep the epoch. A stopped session records nothing more, so what is
still queued after a stop is exactly what was recorded before it, and the stop queues
one final drain.

## Export format (schema `hyvel.personal-dataset`, version 6)

JSON lines, in this order:

1. `export`: `schema`, `schema_version`, `exported_wall_ms`, `exported_elapsed_ms`,
   `app`, `content` (a privacy note), `guide` (points at the next lines),
   `store_losses` {`batches`, `lines`, `bytes`, `write_errors`}, `segments`.
   Store losses count everything not stored: the bound, records larger than a
   segment, and lines a write error interrupted.
2. The reading view (see below): `guide` lines, one `reading` summary, then a
   `passage` and a `steps` line per passage.
3. Per segment, a `segment` line, then the recorder's records stored in it.
   - `segment` carries `epoch`, `created_wall_ms` and `created_elapsed_ms` (one
     instant on both clocks: wall time = anchor + record `ms`), `app`, `device`
     {manufacturer, model, android_api} and `display` {density, density_dpi, xdpi,
     ydpi, width_px, height_px, refresh_hz}.
   - It also lists `input_devices`, each touchscreen's reported axis ranges; `null`
     means the axis is not reported.
4. `end` {`lines`}: the number of lines before it. A mismatch or a missing end line
   means the file is truncated.

Version 2 adds the `stop` record and the `removed`/`inserted`/`text` fields below.
Version 3 adds [swipe typing](swipe-typing.md). A swipe produces a
`gesture` with outcome `swipe` and an action `swipe` via `swipe`. After
release, the decoder's word appears as edits linked to that gesture.

Version 5 adds Backspace gestures. A tap deletes on release and has
outcome `tap`. Sliding left selects whole words. Both the phase and the
outcome are `delete_slide`. Lifting produces a `delete` edit via `slide`
linked to the gesture. Holding Backspace produces character deletions via
`repeat`. If whole-word deletion is enabled, each subsequent word deletion
appears as a `delete` edit via `word_repeat`.

Version 6 adds what the keyboard was set to and what its decoders read:
`settings` and `adaptive` on `context`, and `decoded` on a `commit` and on a
swiped word's `compose` (below). Readers accept versions 1 to 5, whose records
lack those fields.

Recorder records share `run`, `seq` and `ms`:

- `run` identifies one recording lifetime of one keyboard session. A session reset
  continues as `<run>.1`, `<run>.2`, …
- Gesture, word, field and strip ids are unique only within a run; never join across
  runs. They are numbered densely in release order.
- `seq` numbers records in the order they left the session. Content is held back
  until its word is complete, so geometry may precede the keystrokes typed before it.
  A gap is a storage loss.
- `ms` is the session clock (Android `elapsedRealtime`, milliseconds) when it
  happened. It is null when the call carried no time (editor lifecycle).

Coordinates are pixels in the key surface's own coordinate space (the space the core
hit-tests in; hold-menu cells may have negative `y` over the strips).

| `type` | Meaning and fields |
|---|---|
| `run` | Recording started (`reason`: `configured`) or continues after an internal reset (`session_reset`). `schema`, `schema_version`, `config_id` (content id of the canonical settings JSON). |
| `context` | Recording (re)started in a field, or its context changed (window or content profile, language, configuration). Everything up to the next `context` or `pause` belongs to it. Fields: `field`, `editor_kind`, `multiline`, `enter_action`, `language`, `content_profile`, `window_profile`, `config_id`; version 6: `settings` (the canonical settings `config_id` names, without dictation's `endpoint` and `cleanup_prompt`) and `adaptive` {`on`, `in_use`, `labelled`, `fields`}: adaptive touch for the letters shown when it began (counts only). |
| `pause` | Recording stopped being allowed. No other fields. |
| `geometry` | The exact geometry the core drew and hit-tested, described once per run. `geometry_id` is a content id: the same layout at the same size has the same id in every run. Fields: `bounds_gen`, `width_px`, `height_px`, `density`, `mode`, `layer_index`, `layer_id`, `overlay_above_px`, `key_gap_x/y_px` (drawing only), `hit_y_max_px`, `config_id`. Each of the `keys` has `id`, `row`, `col`, `src_row`, `src_col`, `action` (configuration token), `shifted`, `hold`, `label`, `alts`, `width_units`, `rect` (drawn cell [x,y,w,h]) and `hit` (touch rectangle). |
| `gesture` | One finger from down to release, or one non-touch activation. `gesture`, `source` (`touch`, `accessibility`, `toolbar`), `kind`, `field`, `pointer`, `device`, `geometry_id`, `layer`, `key` (hit key: id, row, col, tap action in the shift state of the moment), `down` {ms,x,y}, `up` {ms,x,y,key under it}, `concurrent` (other pointers down), `outcome`, `phases` [{ms, phase}], `actions` [{ms, action, via}], `actions_truncated`, `repeats`, `popup` (hold menu: cells, entry actions, default, selection trace, committed entry), `samples`, `samples_truncated` (beyond the gesture bound, or history the host left out). Misses (`no_key`, `stale_geometry`) are followed to their release like any touch and type nothing. A swipe (`outcome` `swipe`, phase `swiping`) types nothing itself: its word follows as edits whose `cause` is it; a finger that went down while another swiped reads `cancelled`. |
| `edit` | One decision of the editing pipeline: `cause` (the gesture), `field`, `word`, `op` with its fields (below). |
| `candidates` | A suggestion strip as shown: `strip`, `field`, `word`, `items` [{text, kind}], `autocorrect`. `items` is null and `redacted` true when the strip showed an adopted app word. |
| `invalidate` | Associations end here: `reason` (`external_change`, `guarded_rejection`, `field_changed`, `finish_input`, `config_changed`), `words` (open words that never reached a final form). |
| `loss` | Records dropped before storage: `stage` (`outbox`: the queue to storage was full; `staging`: an open word's held-back records passed the staging bound and were discarded, never released, so no `seq`), `records`, `gestures`, `edits`, `other`, `first_seq`, `last_seq`. |
| `stop` | Recording was turned off explicitly. Everything before it is stored. `unfinished`: the word still being typed, whose keystrokes are the records before it and which was never committed. `discarded`: something held was not recorded, either a touch still down (with any edit it made and what followed) or a word whose text is not recordable. While paused nothing is held: `discarded` is false and `unfinished` null. |

**Outcomes**:

- `tap`: released as the key's tap.
- `rollover_tap`: typed because another key went down first.
- `hold`, `repeat` (`repeats` extra firings), `modifier`.
- `popup_pick`, `popup_dismissed` (released off the menu), `popup_closed` (closed
  untyped by another key, a cancellation or a layer change).
- `scrub` (space cursor drag), `cancelled` (also Delete slid 32 dp left
  without selecting a word: it typed nothing).
- `delete_slide` (version 5): a slide left from Delete selected whole words;
  the lift deleted them (nothing when slid back to none).
- `no_key`: touched no key. Kept as a miss.
- `stale_geometry`: hit-tested by the host against an outdated geometry and dropped.
- `activated`: accessibility or toolbar activation.

**Via** (why an action ran): `tap`, `hold`, `rollover`, `repeat`, `popup`, `scrub`,
`accessibility`, `toolbar`, `swipe`, `slide` (a delete slide's words) and
`word_repeat` (a held Delete removing a whole word, version 5).

**Samples** are column arrays:

| Column | Meaning and unit |
|---|---|
| `t_ms` | Relative to down; batched history may be negative. |
| `x`, `y` | Position (px). |
| `pressure`, `size` | As the device reports them. |
| `touch_major`, `touch_minor` | Contact ellipse axes (px). |
| `tool_major`, `tool_minor` | Tool ellipse axes (px). |
| `orientation` | Radians. |
| `tool_type` | Android `TOOL_TYPE_*`. |
| `historical` | The sample is batched history. |
| `event` | `down`, `move`, `up`, `cancel` or `other`. |

`null` means the device does not report the axis. A value is never substituted.

**Edit ops**:

| `op` | Meaning |
|---|---|
| `compose` | A keystroke appended to the composing word: `appended`, `composing`, `len`, `engine_touch` (the point the typing core received; the name is kept for readers of older exports). An empty `appended` means the keyboard reopened the remaining reading after a partial conversion or its undo or redo. The reading view calls this `resume_conversion`. A swiped word's (version 6) has `decoded`: the swipe decoder's readings below. |
| `compose_delete` | Backspace inside the word: `removed`, `composing`, `len`. |
| `adopt` | A word already in the editor became the composing word (`len`). Its text is not recorded unless this keyboard typed it. `resumes` names the word when it is the one committed last in this field with nothing external since. `text` is given whenever it is the end of text this keyboard typed and recorded there, for example after backspacing over `3s` in a committed `y3s`. |
| `commit` | The word was committed: `typed`, `committed` (the word after auto-correction, without suffix or separator), `text` (everything committed), `separator`, `autocorrected`, `untouched`, `protected` (code-like token), `finalized` (version 2: no separator was typed; the field closing, a cursor key, enter or an editor switch ended it), `revised` (version 4, only when present: the auto-correction also changed the word committed just before, as one edit: `word` that word's id, `removed` the committed text taken out before this word when this keyboard typed and recorded it, `result` what that word became, null when it was joined into this one or not recorded). `decoded` (version 6, when the typing core's reading of exactly this word arrived first): `readings` [{text, cost}] (at most four likelier readings, nats), `typed_cost`, `typed_known`, `known_in`, `decode_us` (the worker's time, on the phone only). Left out for a redacted word. |
| `pick` | A strip entry replaced the composing word: `typed`, `picked`, `kind`, `index`, `strip`, `text`. The text fields are null for an adopted word. |
| `prediction_pick` | A next-word prediction was inserted: `picked`, `index`, `strip`, `text`. |
| `insert` | Text inserted outside a word: `origin` (`typing`, `emoji`, `clipboard`, `voice`). `text` is null and `redacted` true for the last two. |
| `delete` | Committed text deleted: `utf16`, and `removed` when it was text this keyboard typed and recorded (null for the app's text). |
| `delete_selection` | A selection was deleted. |
| `revert_autocorrect` | `target_word`, `restored`; `removed` and `inserted` (the corrected text taken out, the typed text put back). |
| `undo`, `redo` | `origin`, `target_word`, `removed`, `inserted`. Origin `composing` means the word being typed was discarded; `removed` is then its text. |
| `key` | A key event to the editor: `key`, `meta`. For a backspace sent as a key event (the app gives no text), `removed` is given as for `delete`. |
| `context` | `select_all`, `cut`, `copy` or `paste`; content never recorded. |
| `select_word`, `editor_action` | No other fields. |

Text fields are null whenever the text came from the app rather than from this
keyboard. `removed` and `inserted` follow one rule. The recorder keeps the text just
before the cursor that it typed and recorded in this span and field, with nothing
unseen since (bounded, cleared by any invalidation, pause, field change, redaction or
discard). A deletion or undo names text only when it is exactly the end of that text,
so restating it reveals nothing new. Undo and redo restore text only when the
transaction carries proof (`Recorded`) that it was recorded in the span still current.
Every pause, stop, clear and restart begins a new span, so an older transaction, or
the inverse an undo made before the boundary, restates nothing after it. The editor
undo itself still works. Next-word prediction strips are recorded as shown. They are model output
conditioned on the words before the cursor, never that text itself.

## Reading view (in every export)

`hyvel_core::dataset::reading` folds the stored records into passages as the export is
written. Android feeds it every segment through JNI, then writes its lines before the
segments, so the stored segments are read twice. It uses only those records: it adds
no text that is not in them and never guesses intent. The `guide` lines are
`crates/core/src/dataset/guide.md`, the reader's reference for every field. Keep it
current with this section.

- A **passage** is a stretch of one field the keyboard followed without a gap. It ends
  at an invalidation (external change, field change, finish, configuration, guarded
  rejection), a pause, a stop, a loss record, a `seq` gap, or the end of the export.
- `passage` lines:
  - `typed`: keys as pressed, with `⌫` for a backspace, `«…»` for a strip pick and
    `￼` for unrecorded text.
  - `text`: what the keyboard's own edits left.
  - `unfinished`.
  - `words`: keys, typed, result, `how`, resumes and `erased_after_commit`, gestures.
  - `begins` / `ends`.
  - Wall and uptime times.
- `steps` lines: every step in time order.
  - `by`: `finger`, `keyboard` or `app`.
  - Each step carries its gesture's finger evidence: hit key, layer, down point,
    offset from the key centre in key sizes, nearest other key and gap, emitted
    actions with their `via`, popup, sample count.
- Bounds: 400 000 steps and gestures, 4 MiB per line. Beyond them the view says
  `truncated`; the log below it is complete.

## Labels are not intent

Observed hit keys and output are what happened, not what was meant. Corrections and
final text are evidence with provenance, not ground truth:

- An unnoticed typo looks like `as_typed`.
- A retype after backspace may be a change of mind.
- An auto-correction may itself be wrong. The user reverting it is recorded as
  `revert_autocorrect`.

Words that an external change, an undo, a field change or the end of the recording
cut short have no label, including keystrokes erased and retyped inside them. A redo
restores the label the word had before its undo.

## Export for hex

**Export for hex** (same page, same warning, the same stored records) writes one zip
for [hex](https://github.com/anomalyco/hex)'s tools, converted in the core
(`dataset/hex.rs`, `dataset/card.rs`) as the exporter thread feeds it the segments:

- `typing-logs/yyyy-MM-dd.ndjson`: iPhone Hex's typing logs, schema 1
  (`ios/docs/typing-logs.md` in hex), one file per local day at the phone's UTC offset
  when exported. A day met again after the clock moved back gets `-2`.
- `typing-replay-scorecard.json`: hex's zero-text scorecard (`TypingReplayScorecard`,
  schema 1) computed over those lines: counts, correction buckets, swipe ranks and
  decode times, per-key Welford offsets with hex's floor of 5 samples. No text.
- `hex-words.hexwords`: the personal vocabulary's words as `hex.words` version 1 terms,
  most used first, cleaned and limited as `docs/specs/hex-words.md` says (500 terms, 64
  characters, no hidden characters); what a reader would skip is left out and counted
  in the completion message. No replacements: Hyvel has none.

Every stored schema version converts (records are read by their type, not their
version). A stored line it cannot read (one a crash cut, or a record of a shape it
does not know) is left out and counted (`unreadable` in the summary, and in the
completion message); the rest converts. A converter failure fails the export.

How records become typing-log lines:

| Hyvel | hex |
|---|---|
| time | `t` = segment `created_wall_ms` + (`ms` − `created_elapsed_ms`), `mt` = `ms`; untimed records take the last time known |
| `context` (a new field) | `session_end` (`field_changed`) and `session_start`: `session` 12 hex digits per field shown, `traits` from the field profile, `settings` with hex's names where Hyvel has the setting and all of Hyvel's under `hyvel` (`adaptiveTouchHitTest` false: keys never move) |
| `pause`, `stop` | `session_end` (`disappear`, `disabled`); a pause then `skipped` with reason `not_recorded` (no reason is recorded) |
| `geometry` | `layout`: `hash` = the `geometry_id`, keys as `{id, label, row, frame, hitFrame}` in points (px ÷ density, y shifted down by `overlay_above_px` to the strip's top), in full the first time a day's file meets it |
| `gesture` samples | `touch` `began`, `moved` (2 pt and 8 ms apart), `ended`/`cancelled`; `r` = half `touch_major`; `force` only when the gesture's pressure varies; `key` the key it went down on; `under` the key under the release when it differs. A swipe adds `ui` `swipe_start`, and `swipe_end` with its word: `readings` (score = −cost), `topScore`, `margin`, `chosenRank` 1 (or `miss`) and `ms` |
| `compose`, `compose_delete` | `insert` (`src` `key`, `accent`, `swipe`, `conversion`), `delete` |
| `commit` | the separator as `insert`; an auto-correction as `autocorrect` with `from`/`to` (both words for a revision), `editDist`, `keyDist` (key widths between the changed letters), `fromInDict`, `toInDict`, `decode_us` |
| `pick`, `prediction_pick` | `suggestion` with the strip shown |
| `delete` | `delete` (`key`, `repeat`), `delete_word` (`repeat_word`, `slide`); `deletedCount` (UTF-16 units) when the text was the app's |
| `revert_autocorrect`, `undo`, `redo` | `autocorrect_undo` (`src` `backspace`), `undo`, `redo` |
| `insert` | `insert`; clipboard as `paste` and dictation as `dictation`, both without text |
| `candidates` | `candidates` when the strip changed (`literal`, `primary` with `auto`, `secondary`) |
| `loss` | a gap in the session's `seq` |

Never in it, as in the Hyvel export: the app's text (no `context` lines), clipboard
contents, dictation text, password and other excluded fields. The touch lines are
written before the edits they caused, as hex writes them; Hyvel stores a gesture after
its edits. Limits: `chosenRank` is the decoder's first reading at the time (a later
pick from the strip is its own `suggestion`), and `keyDist` is given only for words of
the same length.

## Demonstration export

`mise run dataset:demo <out.jsonl>` builds the host native library and runs
`DatasetDemoExportTest`. That test stores the synthetic demo session's records
(`crates/core/src/tests/agent_log.rs`, regenerated by `protocol:update`) in the real
`DatasetStore`, then exports them through the real JNI reading view. The result is the
file an analyst gets. It also writes `<out>-for-hex.zip` through the real hex
converter, and `tests::agent_log::the_demo_session_exports_for_hex` checks those lines
against hex's documented fields. The session plants repeated adjacent-key slips, corrected in
different ways, beside the same letters typed on purpose. It also includes a password
field that must not appear, an unfinished word, a miss and a stop. Its test harness
answers context reads like an Android editor (`Doc`), so backspacing into a word
behaves as on a phone.

## Fixtures and tests

The fixtures are explicit synthetic scripts, never personal typing.

`tests::dataset` drives a real session through scripted sequences, one test per
rule: fields that never record, private mode failing closed, redaction of
clipboard, dictation and the app's text, undo restating text only within its
recording span, and bounds with counted losses. The demo session
(`tests::agent_log`) is the broad test of joins and provenance.

The demo session's records (`tests::agent_log`) are the JVM demo export's input.
Regenerate them after a format change with `mise run protocol:update` (Rust first,
then the JVM tests; the effect-protocol golden is refreshed the same way).

## Limitations (version 1)

- A token or held key past the staging bound loses its records so far (counted) and
  stays unlabelled.
- Up to the last flush interval (5 s) of released records can be lost if the process
  is killed. No record indicates this. A stop keeps them.
- Accessibility activations have no coordinates; TalkBack hover positions are not
  recorded.
- The app package, field input type and the text around the cursor are not recorded.
- Words adopted from the app's text stay unlabelled.
- Device facts come from Android's reported motion ranges. A device that reports an
  axis with a constant value cannot be told apart here; check the value spread.
