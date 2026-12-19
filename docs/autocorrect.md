# When Hyvel corrects a word

The Rust typing engine in `crates/core/src/typing` builds on
[Hex's keyboard](https://github.com/anomalyco/hex) under the MIT licence.
The suggestion worker scores one word at a time. The session decides
whether to apply the correction. It handles the editor, composing text,
suggestion strip, undo, typing log and swipes.

[Writing style](typing-models.md#choose-a-writing-style) controls sentence
initials and the double-space shortcut independently of auto-correct.
English spelling rules for `I`, apostrophes and contractions still apply
in Casual when corrections are enabled.

## Android personal dictionary

Open **Typing → Manage Android dictionary** to add a word or a shortcut.
**Use words and shortcuts** is on by default. Android’s dictionary is
shared with other enabled keyboards. Hyvel reads it on this device and
refreshes suggestions when Android reports an edit.

- Save `Quivora` for English. Type `quiv` to see `Quivora` as a completion.
  English keyboards share entries across regions. **Automatic** uses all
  the languages it predicts together. An entry for **All languages** also
  works on other keyboards. Your preferred spelling in Hyvel wins.
- Give `on my way` the shortcut `omw`. Tap the phrase or press Space or a
  closing mark to expand it, even with auto-correct off. Try `Omw` for
  `On my way`. Backspace immediately after automatic expansion restores
  the shortcut. Enter, switching fields and moving the cursor leave it
  as typed. Hyvel checks the entire shortcut, including digits and internal
  dots, so `ad2` and `s.o` work and `xomw` stays literal. When Hyvel
  has too little editor context to undo an expansion, it leaves the
  shortcut as typed.
- Search, addresses, private fields and private mode skip the Android
  dictionary. Japanese and Chinese conversion keep their own candidates.
  You can still type when the phone has no dictionary provider.
- To share new spellings, turn on **Learn new words** and **Share new words
  with Android**. Sharing starts off. Pick your typed word instead of a
  correction, or undo a correction and keep the restored word through
  the next word. Hyvel adds an eligible new spelling under the active
  language. Automatic prefers the likeliest keyboard that can spell it.
  Turning off learning or dictionary access also turns off sharing.
- Existing vocabulary, ordinary typing and imports stay in Hyvel.
  **Save in Hyvel**, clearing Hyvel’s vocabulary and removing local words
  leave Android entries alone. Use Android Settings to remove a shared word.

## Where a correction applies (`session/editing.rs`)

- **Space and closing marks** (`, . ; : ! ? ) ] } " ' ”` …) end the word and
  apply its fix. A period after an abbreviation (`etc.`, `vs.`) never does.
- **Never Enter.** A new line, the field's action (search, send, go) or a
  key the app handles takes the word as typed. Cursor keys, a field change
  or an app edit do too.
- **Fields.** Search fields (`IME_ACTION_SEARCH`) and address fields (URL,
  email, postal address, filter or `NO_SUGGESTIONS`) show suggestions
  but never correct. Hyvel skips learning and recording in address fields.
  Password, private and raw fields are as before: no composing in password
  and raw fields; incognito corrects but learns nothing.
- **Tokens.** A code-like token (`/path`, `foo_bar`, `v1.2`), a word whose
  next character continues it (`'`, `_`, `/`, `@`, `#`, a letter or digit),
  a word adopted from the editor and left unchanged, and a word typed while
  the language evidence favours a language without a model are kept.
- **Undo.** A correction is one transaction: the next backspace (or Undo)
  puts back exactly what was typed. A reverted correction is not made again
  in that field.

## What may be replaced (`typing/word.rs`, `typing/decoder.rs`)

The worker builds hex's `TypingWord` from the session's request
(`typing/query.rs`): the letters typed, where each was tapped on the key
grid (`KeyGrid::from_keys`, the base layer as hit-tested), the text before
the word, the language weights and the user's words. A letter with no tap
in a word whose other letters have one (å ä ö é from the hold menu) is
certain: it reads as itself only, and the rest of the word is still read
(hex reads such a word as typed, which left every Swedish word with a held
letter uncorrected). A word with no tap at all is read as typed.

- **Taps and language models.** The decoder models each tap as a Gaussian
  around a key centre. The distance between keys sets the spread. A beam
  search through each active word list allows one edit, a missed space
  and an accent on a base letter. Reading `a` as `å` adds 1 nat to the
  tap cost, the same as reading `a` as `ä`.
  On Space, the best candidate normally has to beat a known spelling by
  6.5 nats. Hex uses 7. The margin is 2 nats for an unknown spelling,
  a change of accent alone or a single-word fix to a listed rare word.
  In automatic mode, `typing::weights_for` uses `second_bias` to weight
  both languages. The decoder adds `ln(max weight / weight)` nats to
  each language's cost. In single-language mode it checks one model.
- **Missed spaces.** Two words run together split at the letter that read
  as a space (no tap: `helloworld`; a bottom-row tap: `ofbthe`), and three
  to six words spelled as typed (`seeyoutomorrow`). A tap on the bottom
  letter row's lower half over the space bar is read as the space the thumb
  missed (hex 05f2229f, a Labs switch there, always on here): the lower it
  lands, the cheaper, several in one word (`thebcatbsat` → `the cat sat`)
  and one ending it (`hellob` → `hello`), each piece of four letters or more
  one slip from a word, a shorter one spelled as typed. Such a reading of a
  spelling nobody knows is taken when it costs 2 nats less than the typed
  spelling, plus 10 (times the language's weight) for each word after the
  first. A word typed on the keys' centres stays one word. A split of a
  spelling no language has is weighed against that spelling in the split's
  own language, as hex's one language weighs it (the cheapest language's
  price, Swedish's, held English splits in automatic mode to 5.5 nats more
  than in English mode); one-word readings keep the cheapest, which their
  margins were measured on.
- **Regular endings.** A typed word that is a known word of a language
  with one of its regular endings (`autocorrect`+s, `rebase`+d,
  `lint`+ing, `kontor`+et; four-letter stems in English, five in Swedish,
  e dropped, consonant doubled, y to i as English spells them) counts as
  known for the known-word margin: 6.5 nats, not 2. The beam search also reads a model
  word with an ending spelled as tapped (`deadlinem` → `deadlinen`),
  costing the dearer of a listed word and its stem plus 4 nats, unless the
  typed word is such a form already.
- **Rules.** English's own rules (`dont` → `don't`, `i` → `I`, contractions
  chosen by the word before) apply when English claims the word: its model
  reads it cheapest after the word before, or no language has it.
- **The word before.** The session keeps the word the last space finished
  (as typed, with its taps and the space's tap) while the text before the
  cursor is what that space left, and sends it with the next word's
  request. When that word ends, its fix may revise the word before through
  English context groups (`its fine` → `it's fine`), make a lone `i` that
  another language claimed `I` when English reads it cheapest with the word
  after it (`i dont` → `I don't`), or join the two when
  the space was a letter tap (`deli ate` → `delicate`). Both words change
  in one guarded replacement (`ReplaceBefore`), recorded as one correction:
  one backspace restores both. The dataset records it as a `commit` with
  `revised` (since schema 4).
- **Its or it's.** In `wow its chaotic`, finishing `chaotic` gives the
  keyboard a reason to read `its` as `it is`. The English model checks
  which words usually follow a verb and which usually follow a possessive.
  When a pair is rare, a related form such as `chaotically` can help.
  The word before matters too. In `the bird broke its wing`, `broke`
  can take an object, so the common pair `broke it` doesn't by itself
  justify an apostrophe. Backspace still restores both words in one tap.
- **A missed contraction.** A space can arrive before the first prediction,
  or a repeated undo can block a fix in isolation. When the following word
  ends with space or a closing mark, the English reader can still turn
  `im going` into `I'm going`. It reads the contraction from the English
  spelling table, then looks for the next word in the model's pairs with
  `am` or `be` for `'m`, `are` or `be` for `'re`, `have` for `'ve` and
  `will` for `'ll`. A pair with the literal spelling vetoes the change.
  This lets `youre back` become `you're back` and leaves `im client` alone.
  The second prediction must
  arrive in time and the editor must still match. A saved word, a vocabulary
  rule or an undo of the first word in this field takes priority.
- **Your words.** Saved and preferred words and the developer vocabulary
  are the core's user words: read from taps as a moderately common word,
  completed first, spelled your way, never corrected into another word.
  Never-corrected words are never changed; suppressed words are never shown
  or put in (any word of a reading). The core's own never-suggest list
  holds slurs and swear words.

### Thread flow of a revision

1. Space on `its`: the main thread commits it with the fix from the last
   worker result, and keeps `its` as the finished word
   (`EditState::finished`: text before, typed letters, taps, key grid, fix,
   space tap).
2. Each letter of `fine`: the request's `SuggestContext` carries the
   finished word; the worker (`Predictor::suggest`) replays it into a fresh
   `TypingWord`, which keeps it only if the text before `fine` is still
   what that space left, reads `fine` and returns the strip and `fix`
   (`its fine` → `it's fine`). The session applies the result only for the
   current ticket and composing text.
3. Space on `fine`: the session checks the text before the cursor still ends
   with `its fine`, commits `fine `, then replaces `its fine ` with
   `it's fine ` in one guarded edit, records one `Correction` transaction
   and one dataset edit, and keeps `fine` as the next finished word.

## The strip

The strip shows up to five choices. Your spelling comes first, followed by
any marked correction that Space will apply. Familiar words and completions
leave at most one spare slot for a pack. More specific prefixes and phrase
endings can use up to three slots in pack order, with exact matches first.
The last slot can keep a matching phrase ending in reach. Equally ranked
suggestions keep their slots when possible as you type or delete letters
(Hex's steady strip). Hex's 100 ms pause before the decoder's
readings is not used: the worker already keeps keys from waiting, and the
strip arrives in one piece. Between words the strip offers next words
(sentence and clause starters, the models' word pairs).

## What it learns (`typing/adaptive.rs`, `session/learn.rs`)

Hyvel ports Hex's adaptive touch and word learning (`AdaptiveTouch*.kt`,
`LearnedWords.kt`, `TypingPreferences.kt`, MIT). In Settings › Typing,
**Learn from my typing** and **Learn new words** start on. Hex Android
offers these under Labs with both off. Learning is disabled in password,
private (incognito, private mode), address, raw and number fields.

- **Forgive fast taps** starts off, like Hex's `FastTaps.kt` (f6c628d5, MIT).
  In eligible text fields with autocorrect on, a tap within 110 ms of the
  last one starts with 20% more leeway in both axes. The effect fades
  linearly to zero at 350 ms. The first tap in a field has no speed.
  Picking a correction increases the allowance, undoing one decreases it.
  The change is up to four percentage points scaled by the word's mean
  speed. The allowance stays between 0 and 80%. Case, accent, apostrophe
  changes and completions give no signal. The keys keep their hit areas.
- **Where you tap (adaptive touch).** A word teaches once it stood: the
  next word ends with the text before it still ending in it. Its taps are
  labels: a word left as typed that a dictionary knows (weight 1; only taps nearest the key that
  typed them, at most 12), a same-length strip pick changing at most two
  letters (2), a word kept over a fix by undoing it or picking it, and a
  letter erased and retyped in place, the erased tap labelled with the
  letter that replaced it when it was a neighbour (3). A word left
  corrected, or with a letter from a hold menu, teaches nothing. Per key, the
  offset is the mean of the newest 600–800 labels, shrunk toward its row's
  (a prior of 20 taps), the row's toward the keyboard's (50) and that
  toward the drawn centre (40); each axis within 0.3 keycap, moving at most
  0.05 per update (every 25 labels from the 100th). Each key plane (the
  letters' exact geometry: folded, unfolded, split, number row) learns
  apart, up to 8 planes and grips. The decoder reads a plane's centres only
  after 400 labels over 3 fields, and only while they fit the last 32
  labels better than the drawn centres (log-likelihood per tap and axis);
  when they stop fitting (another grip) it falls back to the drawn centres
  within a few words, and labels go to a second grip of the plane. A letter
  on two keys (split) is never moved. The keys on screen never move. The
  **guard**: taps are read on both; space corrects only when the drawn
  centres would correct too, and puts in their reading unless yours also
  clears the drawn centres' margin. Joins read the drawn centres.
- **New words.** A word whose correction you undo (backspace or Undo) and
  then keep (the next word ends with nothing before it deleted) becomes one
  of your words, as if saved (`VocabOp::Accept`). A capital only the
  sentence start gave it is dropped. Not a word a dictionary has, one never
  suggested, a code-like token, or one of a revision's two words.
  Hyvel stores these words inside the app. Picking your own spelling in
  the strip protects it for this field. [Android sharing](#android-personal-dictionary)
  is a separate choice.
- **Corrections undone twice.** With **Learn new words** on, two undos
  stop that exact replacement across fields. Hyvel shares this history
  across the selected languages. Hex Android keeps it per language. The strip
  can still offer the correction. A two-word correction counts as its own
  replacement and can be undone and blocked the same way.
- **Kept.** `noBackupFilesDir/typing-learning`, about 23 KB: per-key sums
  and offsets, hashed correction pairs and one optional fast-tap allowance.
  No raw tap times or words are stored here. A guessed pair matches its
  hash, so the file is handled as typed content. It stays out of backups,
  vocabulary and dataset exports, and logs. Hyvel writes it off the main
  thread when a field closes, the keyboard hides, every 400 labels, and
  when a rejection or fast-tap allowance changes. **Clear all personal
  vocabulary** (Settings › Your words) clears it with the vocabulary
  from memory and the phone. You can also remove individual words there.
- Typing a word twice as typed still counts as familiarity (shown in the
  vocabulary; it does not change what is corrected). Word pairs are not
  learned.

## Measured

`tests/autocorrect.rs` (one seed, 0.3-key spread, a fresh field per word;
a name's capital is not another word):

| Case | English | Swedish |
|---|---:|---:|
| Slips of common words (noisy taps), fixed | 84.9% | 91.9% |
| Common words typed right, changed | 0% | 0% |
| Two letters swapped, fixed | 86.9% | 91.2% |
| One letter left out, fixed | 56.4% | 64.2% |
| Real words (written list), typed on their keys, changed | 0 of 99 | |
| Real words (written list), noisy taps, changed to another word | 4.4% | |
| Real words (generated list), noisy taps, changed to another word | 15.6% | |

The LatinIME rule this replaces fixed 79.5% / 54.0% / 44.4% over both
languages and changed 4.2% / 6.2% of real words. The sentence gate
([typing gate](typing-gate.md)) measures whole sentences.

## Parameters

hex's margins and touch spreads, measured on Hyvel's geometry and both
languages (`mise run typing:gate`, one value changed at a time, 2026-12-10;
counts are words changed when typed right, of 2710 / 2225). A number
changes only when error reduction rises without more correct words changed.

| Value (hex's) | Tried | en reduction, changed | sv reduction, changed | Verdict |
|---|---|---:|---:|---|
| Known-word margin (7 nats) | 7 | 79.17%, 5 | 82.47%, 10 | before |
| | **6.5** | **79.76%, 5** | **82.84%, 10** | **taken**: nothing else moves (noisy pass, accents, critical cases, `tests/autocorrect.rs` identical) |
| | 6 | 80.06%, 5 | 83.58%, 10 | real words the dictionaries lack (generated list) changed 13.1% → 13.5% |
| | 5.5 / 5 | 81.05%, 5 / 81.64%, 6 | 83.70%, 10 / 84.20%, 10 | 14.0% real words changed / more changed |
| | 8 / 9 | 78.97%, 4 / 77.99%, 3 | 81.48%, 10 / 80.62%, 9 | fewer fixed |
| Unknown-spelling margin (2) | 1 / 1.5 | 79.37%, 7 | 82.84%, 11 / 82.72%, 10 | more changed |
| | 2.5 / 3 | 78.97%, 5 / 78.78%, 5 | 82.47%, 10 / 82.47%, 9 | fewer fixed |
| Sideways spread (0.29 pitch) | 0.25 / 0.27 | 78.48%, 2 / 78.87%, 4 | 82.59%, 7 / 82.72%, 9 | English fixes fewer |
| | 0.31 / 0.33 | 79.37%, 6 / 79.76%, 6 | 82.47%, 10 | more changed |
| Vertical spread (0.26) | 0.22 / 0.24 | 79.27%, 5 / 79.37%, 5 | 82.59%, 8 / 82.59%, 10 | kept: a word or two, and the gate's own taps are a 0.3-key Gaussian, so a spread fitted to it fits the simulation |
| | 0.28 / 0.30 | 79.27%, 6 / 79.07%, 7 | 82.47%, 11 | more changed |

With 6.5, the learning scenario ([typing gate](typing-gate.md)) reads
en 75.12% → 78.02%, sv 83.28% → 84.28%. Real taps (the personal dataset)
are what to fit the spreads to, not the gate.

## Limits

- Automatic mode with no evidence yet (a new field) weighs the languages
  equally. Swedish then claims a sentence's first `i`; the next word
  decides it (`i dont know` → `I don't know`, `i en stad` stays), so it
  reads `i` until that word's space.
- A real word neither model nor its word list has, typed off-centre, can
  be read as a likelier neighbour (a Swedish genitive: `kunds` tapped as
  `kunxs` → `kunde`, `ögons` → `ögon`); the generated list loses 15.6%, above the LatinIME
  rule's 6.2%. Saving it as your own word stops that.
- Text typed in Caps Lock is never revised and two-letter forms (`IM`) are
  kept.
- A configured word suffix stops revisions of the word before (the text no
  longer ends with both words).
- The language guess in automatic mode counts a committed word for each
  language whose model (or word list) has it within 1.3 nats of its
  cheapest (`predict::language`); a word common in both counts for neither.
- Evaluated on synthetic taps, not real fingers.
