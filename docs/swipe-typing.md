# Swipe typing

Slide one finger across the letters to type a word. **Settings → Typing →
Swipe typing** (`swipe`) is on by default for ordinary text. Swipe stays
off in password, number, URL, email, postal address and filter fields,
in terminals (raw editors), when the app requests no suggestions and
while you hold Ctrl or Alt.

## Behaviour

| Situation | What happens |
|---|---|
| Press a letter and slide half a key | It becomes a swipe: the key stops looking pressed, a trail follows the finger, and the word decoded so far floats above it. |
| Slide less than that, or hold still first | A tap, or the key's hold menu, exactly as without swipe typing. |
| Within 350 ms of a tap | A whole key of travel is needed (fast typing rolls a finger into the next key). |
| Lift | The word is typed as the composing word, after a space when it follows a word or punctuation, in the shift state of the moment (one-shot Shift capitalises it once; caps lock types capitals). |
| The strip | The other words the path may be (`swipe` kind), the typed word first. Picking one replaces the swiped word (and adds a space, `typing.space_after_pick`). |
| Type a letter next | It continues the word, which then has ordinary suggestions. |
| Backspace next | Removes the whole swiped word and the space the swipe added. |
| A second finger while swiping | Types nothing. |
| Cancellation (call, hide, rotation, field change) | Nothing is typed. |
| The decoder answers after the cursor, field or word changed | Nothing is typed (`stats.stale_swipes`). |

## Decoder (`crates/core/src/typing/swipe.rs`)

A Rust port of [hex](https://github.com/anomalyco/hex)'s `SwipeDecoder`
and `SwipeReader` (MIT, `b174c41f`), itself iPhone Hex's decoder after
SHARK2, with hex's parameters. No lexicon is built: each swipe reads the
typing models (`assets/typing`, the ones taps are read with) in place.

- **Words.** The model's words starting on a key near where the finger went
  down (one range of its sorted list per letter), ending on a key near where
  it lifted, with every key within 1.5 key pitches of the path and an ideal
  path (the polyline through their keys) 0.4–1.8 times as long. Repeated
  keys run together (`hello` is h-e-l-o), the apostrophe has no key, and a
  letter without a key goes through its base letter's (`å`, `ä`, `ö` are
  hold-menu entries on the default layout, so `har` and `här` share a
  path). English contractions (`don't`, `I'm`) and your own words are read
  beside the model's.
- **Score** (nats): how near the finger went down and lifted to the first
  and last keys; where the word's ideal path runs against the path (a quick
  point-by-point pass over all, dynamic time warping for the best 80); the
  shape alone; for those 80, how the word's keys account for where the path
  turned and the finger slowed (the session sends each point's time); and
  the model's cost of the word after the word before the cursor.
- **Automatic.** Each selected prediction model decodes the path. Recent
  words in the field affect the model's weight, just as they do for taps
  (`typing::weights_for`). The lowest-cost readings across models reach the
  strip. Suppressed words and never-suggest words stay out.
- **As written.** A reading goes in as it is written mid-sentence: English
  `i` and its contractions with their capital, names the books nearly always
  capitalise (`Monday`), a spelling of its own (`GitHub`), your words your
  way. The session applies Shift or Caps Lock. In **Typing → Writing style
  → Sentence case**, a swipe also starts with a capital at the beginning
  of a sentence, including when the swipe itself supplies the space.
- **Cost.** About 1.4 ms per decode of both languages on the development
  host (optimised test build). Live previews are requested each time the
  path grows by 0.7 key pitches; only the newest request is decoded.

### Accuracy (synthetic swipes, host tests)

Synthetic swipes reach each key within a normal spread of a quarter key
(sloppiness 0.5; 0.3 is tighter), round corners within a third of a key and
are sampled every 12 px, with no times (see `tests/swipe.rs`); they are not
real fingers. Words: the 500 commonest of each typing model that a qwerty
swipe spells over two keys or more. Automatic language mode, no words
before, the evidence leaning a little towards the word's language (±0.3).

| Words | Sloppiness | Top-1 | Top-3 | LatinIME-lexicon decoder (build 76) |
|---|---|---|---|---|
| English | 0.3 | 95.8% | 99.8% | 96.2% / 99.6% |
| English | 0.5 | 93.6% | 99.0% | 92.0% / 98.2% |
| Swedish | 0.3 | 94.4% | 99.6% | 96.4% / 99.8% |
| Swedish | 0.5 | 89.8% | 98.8% | 92.0% / 99.0% |

The misses are mostly paths that are genuinely alike: `to`/`too`, `of`/`off`
(repeats run together), `har`/`här` and `år`/`är` (accents on their base
keys), short words inside longer ones' paths, and a common word of the other
language on the same path (`at`/`att`). The word before resolves some
(`jag` → `har`, `titta` → `här`, `I want` → `to`); the strip offers the
others.

## Threads and ownership

- The session (`session/swipe.rs`) owns the gesture: start, path (bounded to
  512 points, batched history included), live and final requests, typing the
  result, the strip and backspace. Effects: `swipe` (decode request) and
  `swipe_trail` (trail on/off and the live word).
- The host decodes on its own single `hyvel-swipe` thread (never behind
  suggestions): `compute(handle, swipe, request)` reads the query under the
  session lock, decodes without it against the published typing models and
  parks the words; the `ready` command types them on the main thread.
  Without the models a swipe types nothing. JNI: `crates/android/src/lib.rs`.
- The view keeps the first finger's points (a 256-point ring) and draws the
  trail only while the core says a swipe is active: the theme's accent,
  tapering and fading with age over 420 ms, faded out in 200 ms after release.
  Moves carry batched history positions while swipe typing is on (contact
  axes still only while the dataset records).

## Personal dataset

A [typing log](personal-dataset.md) records each swipe as a
gesture with outcome `swipe` (its samples are the path, bounded at 256), its
action `swipe` via `swipe`; the word it produced, and the space before it,
are edits whose cause is that gesture, made when the decoder answered. The
reading view shows a `swipe_path` step (`path_keys`: the keys crossed) and a
`swipe` step `by: keyboard`; the word reads `how: swiped`, or
`picked_swipe` when another reading of the path was picked.

## Limits

- Not tested on a device yet: feel, trail rendering, decode time on a phone.
- One finger, one word per swipe; no phrase gestures, no swipe on the symbol
  layers, no swipe in the settings preview keyboard (it has no swipe worker).
- The decoder's parameters are hex's, tuned on hex's synthetic swipes; it
  has not learned from real swipes. The personal dataset can record them
  for that.
