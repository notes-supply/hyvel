# The text field

The app owns the text. We hold what we last knew of it, and every edit that removes text names that text, so Android
refuses the edit if we were wrong. That one rule replaces most of the old code.

## The facts

| Fact | Why it can't be derived |
|---|---|
| `place`, `rules`, `words`, `phrases` | What the app, the settings and the person say. |
| `before`, `known`, `after`, `at`, `selected` | The text around the cursor, and whether the app tells us its text. |
| `word`, `draft` | The word being written: its taps, its keys, and the app's text it began as. |
| `answer`, `asked`, `shown` | What the engine said, whether it was asked about this text yet, and the last strip. |
| `done`, `undone` | Our own edits, for undo, redo and taking back a correction. |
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

## What isn't here, on purpose

The keyboard before this one kept two copies of the text. With one, there are no request ids or late answers, no guard to roll a risky
edit back, no list of what each side has seen, and no flags to clear the strip: the engine answers at once, the strip is a function of
that answer, and after a refusal we forget the text and read it again.
