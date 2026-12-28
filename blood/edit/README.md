# The text field

The app owns the text. We hold what we last knew of it, and every edit that removes text names that text, so Android
refuses the edit if we were wrong. That one rule replaces most of the old code.

## The facts

| Fact | Why it can't be derived |
|---|---|
| `place`, `rules`, `words`, `phrases` | What the app, the settings and the person say. |
| `before`, `known`, `after`, `ends`, `at`, `selected`, `chosen` | The text around the cursor and what is selected, whether the app tells us its text, and whether we see its end. |
| `word`, `draft` | The word being written: its taps, its keys, and the app's text it began as. |
| `answer`, `asked`, `shown` | What the engine said, whether it was asked about this text yet, and the last strip. |
| `done`, `undone`, `fresh` | Edits, for undo, redo and taking back a correction, and whether the last one was right before this. |
| `past` | What was known before the app did something of its own, until it reads out its text. |
| `mine` | The word that was being written then. An app that only starts its field again has changed nothing, so it is still being written. |
| `theirs`, `again` | Whether the app may have something to undo, or do again, where we have nothing. |
| `trail`, `moved` | Where the app still has to say we are, and who moved the cursor. |
| `kept`, `back`, `lower`, `spaced`, `refusals` | Choices made in this field, and what the app wouldn't do. |

Everything else is asked for when needed: whether a word is protected, whether the next letter is a capital, which
language the text is in, what the strip shows, and which word the last space ended.

## The operations

- The app reports: `enter_field`, `saw` (cursor), `read` (text), `refused`.
- The person acts: `letter`, `space`, `backspace`, `enter`, `pick`, `swipe`, `insert`, `undo`, `redo`, and a few more.
- The engine: `question` says what to read, `reply` takes its answer.

All that change the text end in `changed`, the only place that lengthens the trail. It drops the engine's answer. Taps, choices,
corrections and what ends a sentence are `typing`'s own types and rules.

## Undo

A step says what stands where something else was, and where that is. The last one is always undone first, so each finds the text as it was right after
it was made, wherever the cursor went since: `go_to` puts the cursor back there, and the app refuses if the text isn't what we think.

- A correction and a pick are steps on top of the typed word, which has its own.
- What Backspace took is one step, also when it began inside a word. A selection that something went in over comes back with one tap.
- `is_joined` says which steps one tap covers. It looks only at the last step done and the first undone, so undo and redo stop at the same places.
- What the app does itself, such as its own paste, is a step too, but only if `explain` can be sure: it is at the cursor, all behind that is as it was,
  and a moved cursor can't look the same, not even in an app that shows a part of its text as if it were all. Otherwise, and once a text was sent, our
  steps mean nothing any more, and Control and Z go to the app. To give up is no harm. To change text that nobody touched is.

`rig/undo_tests.blood` has two random tests: one undoes and redoes everything in six languages, tap for tap, and one plays with apps that show little.
Change nothing here without them: `--release --seeds 5000`.

## What a correction taken back means

Backspace right after a correction puts back what was typed. That is only a word the person wants once they write on after it (`Back`, `keep_word`):
most are just on their way through it. Then it stays in this message, and after two messages everywhere. A word nobody knows is one of their own from
then on. A slip never is: "im" where English is typed (`typing.is_slip`), or nobody's word that was read as one of the commonest, such as "yoy" for "you"
(`Languages.is_slip`). It is corrected again in the next message, and only "Never autocorrect" or "Save in Hyvel" leaves it alone for good.

## What isn't here, on purpose

The keyboard before this one kept two copies of the text. With one, there are no request ids or late answers, no guard to roll a risky
edit back, no list of what each side has seen, and no flags to clear the strip: the engine answers at once, the strip is a function of
that answer, and after a refusal we forget the text and read it again.
