# The rig

Checks `edit` against the old Rust session, and against a model of an app's text field.

- `old/` is a program outside the old crates. It drives the old session through its public functions, does to a model
  text field what the Java adapter would, and writes a trace.
- `rig.main` does the same steps with `edit` and compares text, cursor, composing word, strip and learned words.
- Both ask the same canned engine (`words.tsv`), so a difference is never about decoding.
- `rig/compare.sh 50000 7` runs the scripts and 50,000 random sequences from seed 7.

A sequence stops at the first difference in text, cursor or word. `reason` in `replay.blood` names the ones that are meant.

"Part of a word lost" counts a letter or a delete after which something else is gone than one character or whole words of
what the app really has. The old one takes a number of characters, whatever they are. The new one takes only text it
names, so what it counts there is a word it just typed that ended up against other letters.

## Differences

| Difference | Who is right |
|---|---|
| The app changed its text unseen | New. The old one deletes by length, the new one names the text and is refused. |
| The cursor or text moved while reports were on their way | New keeps text. Both guess, so the results differ. |
| The app gives no text | New counts what it typed itself, so double space and swipes' spaces work there. |
| The text is still known after Select word | New. The old one forgets it, and with it undo and the strip. |
| Select word takes a whole run, with accents and apostrophes | New for accents. For Japanese the old one's shorter pick can be better. |
| A letter over a selection starts a word | New. The old one types it without suggestions. |
| Next words are offered sooner, also after a slide or a hidden word | New. |
| No next words while something is selected | New. |
| Forward delete or sending changes what follows the cursor | New. The old one keeps the text from before. |
| What was done can be undone after the app restarts the field | New. |
| A redo with nothing to do keeps the undo steps, and redo works after backspace took a correction back | New. |
| A word that redo or undo brought back can still be revised | Either. |
| A word that ended up against other letters isn't revised with the next one | New. The engine reads the text as it is. |
| Undo opens a whole reading again | New. |
| A swiped word is one piece only right after the swipe | Either. The old one makes it whole again when typing gets back to it. |
| Half a word, written right against letters, isn't learned | New. The old one learns "hte" from "whte" when the two parts were written apart. |
| A word in which private mode was turned on or off isn't learned, nor where it was tapped. The scripts don't try this | New. The old one learns it if private mode is off when it ends. |
| Words of scripts without capitals are learned | New. The old one takes Korean words for acronyms. |
| A word picked as typed counts once the engine says it is new, dictionary words don't | New. |
| A word put back by backspace is kept even after an undo that did nothing | Either. |
| The capital of a sentence comes back when its text is deleted | New. |
| Shift and space in a terminal type a space | New. The old one says there is no word. |
| Strip order: words keep their place only while one is being written | Either. |
