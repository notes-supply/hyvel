# How to read this Hyvel typing export

This file records one person typing with the Hyvel keyboard on their phone. They turned recording on, typed and then exported this file. It holds typed text that can be read back word by word, so keep it private. Hyvel does not upload the log.

Visible suggestions can include words from Android’s personal dictionary. When a shortcut matches, the log can include its keys but omits the saved phrase from the strip and the edit. If the person chose to share new spellings with Android, other keyboards can read the words they kept over corrections.

## Layout of the file (JSON lines)

1. `export`: when it was exported, by which app version, and storage losses (`store_losses`).
2. `guide`: this text, one line per record.
3. `reading`: a summary of the reading view (passages, words, runs, missing records).
4. The reading view: per passage, a `passage` line and then a `steps` line.
5. The raw log the view is built from. Each storage segment is a `segment` line (device, display and clock anchor) followed by recorder records. The record types are `run`, `context`, `pause`, `geometry`, `gesture`, `edit`, `candidates`, `invalidate`, `loss` and `stop`.
6. `end`: the number of lines before it. If this line is missing or the count is wrong, the file is truncated.

The reading view is derived only from the records in this file. It adds no text that is not in them and never guesses what was meant. Every step names the `seq` of its record (records share `run` and `seq`), so any claim can be checked against the raw log.

## Start with the passages

A passage is one stretch of one text field that the keyboard followed without a gap.

- `typed`: the keys as pressed, in order, with spaces, punctuation and case.
  - `⌫` is one backspace.
  - `«…»` is text placed by picking a suggestion from the strip.
  - `￼` stands for text that was not recorded.
  - Mistakes erased before they reached the field are here too.
- `text`: what the keyboard's own edits left in the field, after its deletions, corrections and undos. `￼` marks text that was not recorded. The field's earlier content and anything the app changed are never recorded: `text` is what this keyboard committed, not the whole field.
- `unfinished`: a word still being typed when the passage ended, never committed.
- `words`, one entry per word:
  - `keys`: the keystrokes into it, with `⌫`. A resumed word starts with its earlier text, which is not repeated here.
  - `typed`: the word as composed.
  - `result`: what it became.
  - `how`: as_typed, swiped (the word came from a swipe and was kept as the decoder chose it), autocorrected, revised_by_next / joined_with_next (the next word's auto-correction changed this word too, or made one word of the two: `revised_by` names that word; undoing that correction puts this word back as it was), reverted_to_typed (an auto-correction undone by the next backspace), picked_<kind> (picked_swipe: another word the same swipe could be, picked from the strip), finalized (no separator was typed; the keyboard committed it as it stood because the field closed, a cursor key or enter ended it), erased, undone, abandoned (ended by a cursor move or app change), unfinished (still being typed when recording stopped or the export ended: its keystrokes are kept, it was never committed) or adopted_app_word.
  - `erased_after_commit`: characters of it backspaced after it was committed.
  - `resumes` / `resumed_by` (recorded): backspacing into the word committed last made it the word being typed again, as a new word id.
  - `continues` / `continued_by` (derived by this view, not recorded): the word began from what was left of the word committed just before, after its end was erased. The record (`adopt` with `text`) names that text but not the word.
  - Follow these ids to see a whole change.
  - `gestures`: the touches that typed it.
- `begins` / `ends`: why the stretch started and stopped (see "Gaps" below). `after_<reason>` means it began right after a passage ended for that reason.
- `start` / `end`: UTC wall time. `start_ms` / `end_ms`: phone uptime in ms, the same clock as each record's `ms`.
- `unknown_edits`: steps whose text is not in the records.

## Then the steps

Each step is one thing that happened, in time order.

- `do` says what happened:
  - type, erase (`from`: word or committed)
  - commit, pick_suggestion, pick_prediction
  - revert_autocorrect, undo, redo
  - resume_word, adopt_app_word, insert
  - resume_conversion (the keyboard reopens the editable part of a reading after a partial pick, undo or redo)
  - key, delete_selection, editor_command, select_word, editor_action
  - touch (a touch that changed no text: Shift, a layer switch, a cancelled press), miss (touched no key)
  - swipe_path (a finger swiped across the letter keys; `finger.path_keys` lists the keys its path crossed), swipe (the word the swipe decoder chose for that path, typed after the finger lifted, `by: keyboard`; a space it added before the word is also `by: keyboard`)
  - context (which field and settings), stop
- `by` says whose decision it was:
  - `finger`: the person's touch, observed.
  - `keyboard`: the keyboard's own decision, such as auto-correcting a word when a space or punctuation was typed, or the word a swipe decoder chose.
  - `app`: outside the keyboard; the content is unknown.
- `ch` is the character typed or erased. `typed` / `result` / `text` give a word before and after, and everything the step put in the field. `removed` / `inserted` give what an undo or revert took out and put back; on a `commit` that also changed the word before it, `removed` is the text it took out before the word and `target_word` that earlier word.
- `offered`: the suggestion strip shown when the word ended. `autocorrect_offered`: the entry the keyboard would auto-correct to.
- `protected`: the keyboard treated the word as a code-like token (for example one containing a digit or symbol). Such a word is never auto-corrected or learned.
- `finger` is the touch behind the step, from its `gesture` record:
  - `key`: the key it went down on, as its tap action (`text:r` types r).
  - `layer`: the active layout (base, symbols, …). The same screen position types different things on different layers.
  - `actions`: what the touch emitted, as [action, via]. `via` is tap, hold (long press), popup (hold-menu entry), rollover, repeat, scrub, swipe, slide (the words a slide left from Delete selected, deleted as the finger lifted), word_repeat (a held Delete removing a whole word), accessibility or toolbar. This is the action that actually produced the character.
  - `at`: the down point in pixels of the key surface (x right, y down).
  - `rel`: the down point relative to the key's centre, in key widths and heights. ±0.5 is the key's edge.
  - `nearest_other` / `nearest_gap`: the closest other key and how far the finger was from its touch area, in key widths.
  - `outcome`: how the touch ended (tap, rollover_tap, hold, repeat, modifier, popup_pick, popup_dismissed, popup_closed, scrub, swipe, delete_slide, cancelled, no_key). A finger that went down while another was swiping types nothing and reads `cancelled`.
  - `path_keys` (swipes only): the letters whose keys the path crossed, in order, repeats collapsed. Derived from the samples and the geometry. The decoder's word need not use every key crossed: a path passes keys between the letters it aims at. Backspace types as the finger lifts (`tap`); held, it reads `repeat`, its characters first and, if enabled, then whole words (`word_repeat`); slid left it reads `delete_slide`, and slid 32 dp left without selecting a word it typed nothing (`cancelled`).
  - `samples`: the number of pointer samples kept in the gesture record (time, x, y, pressure, contact size).
  - The full geometry of every key (`rect`, `hit`, `action`, `alts`) is in the `geometry` record named by the gesture's `geometry_id`.

## What the keyboard was set to and what its decoders read

- From build 90, `settings.fast_taps` records whether fast-tap adaptation is enabled. The learned allowance stays on the phone.
- From build 112, `settings.languages` lists the selected keyboards in globe order. `settings.language` is the starting mode and the field's `language` records its active mode. In Automatic, the first selected region for each distinct prediction model participates. Builds 96–111 used `settings.primary` and `settings.secondary`, with an empty second code for a single keyboard.
- `arrangement` is the letter layout. Optional `shortcuts` maps a letter hold (`base:q`) or original symbol (`sym:@`, `sym2:£`) to punctuation. `word_delete_ms` is the earliest switch to whole words, or zero to keep deleting characters.
- From build 97, a held Backspace keeps deleting characters until a word ends at or after `word_delete_ms`. `word_pause_ms` adds time before the first whole word. `word_delete_rate` sets whole words per second.
- From build 100, `settings.wide_layout` is the saved preference (`split` or `full`). Older builds stored `unfolded_split`. Use `geometry.mode` for the layout actually on screen. Narrow windows and cover screens use the full keyboard.
- From build 111, `settings.writing_style` can be `casual` (lowercase sentence suggestions and literal double spaces) or `sentences` (automatic initial capitals). Omitted means Standard. An initial capital can come from the keyboard without a Shift touch.
- Each `context` record has `settings` (keyboard settings excluding dictation's server address and prompt, with empty custom maps omitted) and `adaptive`: whether adaptive touch was on (`on`), read taps on the person's own key centres (`in_use`), and how many labelled taps (`labelled`) from how many fields (`fields`) it had learned for those keys, when the context began.
- A `commit` edit may carry `decoded`: what the typing core read for that exact word. `typed_cost` is the spelling as typed, in nats (lower is likelier); `readings` are up to four likelier readings with their costs; `typed_known` says whether a dictionary had the spelling; `known_in` names the languages that know it; `decode_us` is how long the reading took, when measured. Auto-correction replaces a word only when a reading beats the typed spelling by a margin (about 6.5 nats over a known word, 2 over an unknown one), so a reading close to `typed_cost` explains a near miss.
- A swiped word's `compose` edit carries `decoded` too: the swipe decoder's best readings with their costs. The first is the word typed; a margin between the first two costs is the decoder's confidence.

## Observations, decisions and inferences

- Observed: where each finger went down and up, the key and layer it hit, what that key emitted, every backspace, what the keyboard offered, what it changed and what was committed.
- The keyboard's decisions are labelled `by: keyboard`. Picking a suggestion is the person's choice of the keyboard's offer.
- Nothing records intent.
  - A touch at a key's edge next to another key is evidence, not proof, of aiming at the neighbour.
  - A swiped word is the decoder's best guess for the path. When the strip offered others (`offered`) and none was picked, the guess was kept, which may or may not be what was meant.
  - A word left unchanged may be a deliberate spelling or an unnoticed slip.
  - A retype after backspace may be a change of mind.
  - Undoing an auto-correction, or keeping a word the keyboard would change, suggests the original was meant.
  - Say which of your conclusions are inferences.
- Field ids, word ids and gesture ids are unique only within a `run`. Never join them across runs.

## Gaps and limits: absence is not evidence

- Never recorded:
  - password fields, incognito or private mode, terminals, and number, URL, e-mail and filter fields;
  - clipboard contents, voice dictation, GIF queries, images and inserted GIF links;
  - text read from the app (what the field held before, a word the keyboard took up from it).
  - A passage always begins after unknown text.
- `ends` / `begins` reasons:
  - external_change: the cursor moved or the app changed the text.
  - field_changed, finish_input (the field closed), config_changed.
  - recording_paused: recording was not allowed for a while (a private or excluded field, or the user paused it from the keyboard for 15 minutes). Nothing about that time is recorded, including the word being typed when it began.
  - recording_stopped: recording was turned off. Everything typed before it is stored, including a word still being typed: the `stop` step names it, and it is `unfinished`, not committed. A touch still down at that moment is not recorded, nor anything it did, and the `stop` step says so.
  - On the phone, Stop is in Settings. Opening Settings closes the field first, so the word being typed is usually `finalized` there; the passage then ends `recording_paused` (no field), and the stop follows.
  - records_missing: a gap in `seq` (a storage loss). records_lost: a `loss` record.
  - guarded_rejection: an edit could not be verified against the app's text.
  - export_ended.
- If the app was killed, up to 5 seconds before that may be missing with no marker.
- A swipe's gesture is recorded when the finger lifts, before its word. The first swipe after recording starts can therefore sit alone in a passage whose field is unknown, just before the field's passage that holds its word.
- The `reading` line lists every run with its `seq` range and gaps. The `export` line counts storage losses.

## Useful questions

- Group words where `typed` differs from `result`, or where `keys` contains `⌫`, by the pair (typed → result). For each pair, note how it was fixed:
  - by the person: erase and retype, resume_word, revert, undo;
  - by the keyboard: autocorrected;
  - by accepting an offer: picked_*.
- Compare each mistyped character's `finger` (`rel`, `nearest_other`, `layer`, `actions`) with the same letters typed on purpose and kept.
- Look for words the keyboard offered or changed that the person rejected (vocabulary).
- Look for keys whose touches land off-centre in one direction (layout).
- Look for repeated backspace runs, timing between keys, and suggestions picked or ignored (models).
