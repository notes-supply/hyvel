# Typing models

## Choose your languages

In **Typing**, choose one or two languages. Hyvel supports English,
French, German, Italian, Norwegian Bokmål, Portuguese, Spanish and
Swedish. To use one language, set **Second language** to **None**.

With **Both, automatically**, recent words determine how much weight each
language gets. Tap the globe to cycle through automatic mode and each
language on its own. With one language, the globe opens **Typing**.

Fresh installs use the phone's language plus English. If the phone uses
English or an unsupported language, Hyvel starts with English alone.
Upgrades preserve the existing language pair and starting mode.

## Add vocabulary

Open **Typing → Vocabulary packs** to preview a pack or switch it on.
All five are optional and work offline. The AI and startup packs include
names like Claude Sonnet and shortcuts like WAGMI. The other three cover
development, infrastructure and databases.

Start typing a term, then tap it in the suggestions. You can omit spaces
in a phrase, so `t3c` offers **T3 Code**. Pressing Space keeps the spelling
of a complete pack term. Turning off a pack drops its suggestions without
changing your saved words or your languages.

## How Hyvel loads the models

The APK includes all eight packs in `android/app/src/main/assets/typing/`.
`EngineData` checks each file against `SHA256SUMS` when it unpacks the
files into a versioned directory that Android excludes from backups.
A worker loads only the selected models and publishes them together with
the data for language detection.

Each model uses Hex's HXTM v3 format. It stores sorted lowercase words,
their costs and the costs of selected word pairs. The Rust code in
`crates/core/src/typing` reads these files in place for taps, swipes,
next-word suggestions and language detection.

## Model sources and coverage

The [typing gate](typing-gate.md) measures sentence accuracy for English
and Swedish. The other six languages have smoke tests. Hyvel does not
yet apply Hex's French and Italian elision rules.

[Hex Android at 6019293e](https://github.com/anomalyco/hex/tree/6019293ef704560bc7084c242cd75e63eba5f10b/android/app/src/main/assets/typing)
supplies the `de`, `es`, `fr`, `it`, `nb` and `pt` packs. The models,
validity lists and available capitalisation lists match that revision's
SHA-256 manifest. The starter words come from `TypingWord.kt` at the
same revision. See the [model credits](../licenses/hex/model-credits.txt).

The English and Swedish files have separate sources.

| File | Words | Pairs | Bytes | From |
|---|---:|---:|---:|---|
| `en.hextm` | 100,357 | 370,951 | 3,599,997 | Hex at `b174c41f`, unchanged |
| `en.valid`, `en.capitals`, `en.spellings`, `never-suggest.tsv` | | | 323,701; 236,102; 4,588; 17,077 | Hex at `b174c41f`, unchanged |
| `sv.hextm` | 100,000 | 362,468 | 3,599,997 | built here |
| `sv.valid` | 65,558 | | 1,019,685 | built here |

The English files match Hex's `SHA256SUMS`. Hex omits the shared filter
`never-suggest.tsv` from its manifest. Hyvel uses Hex's copy with SHA-256
`aa8c4d80…7406` for all languages. The notices in `NOTICES.txt` credit
Google Books Ngram v3, SCOWL, the Leipzig Corpora Collection and LDNOOBW.

## The Swedish model

`tools/dictgen/build-typing-models.sh` (after `fetch-data.sh`) runs
`src/bin/hextm.rs` and rewrites `SHA256SUMS`; the build is deterministic.

- **Words:** Hyvel's Swedish list (`dictgen::sv_words`: Språkbanken's
  GP2013, Bloggmix 2017, Familjeliv allmänna nöje and Flashback dator
  statistics, CC BY 4.0, each corpus's share averaged), cleaned as the
  engine dictionary is (alphabet, probable misspellings next to a far
  commoner word), lower-cased, a–z å ä ö é ü with no letter three times in a
  row; the 100,000 commonest, as Hex's English model. Cost: the word's share.
- **Not English:** forum and blog text is full of English (`you`, `dont`,
  `im`, `yes`, `can`). Left in, Swedish claims those words, so English's
  own rules (`dont` → `don't`, `i` → `I`) never fire in automatic mode.
  A word of Hex's English model, or one written without its apostrophe,
  is dropped (from the words, the pairs and `sv.valid`) unless
  LibreOffice's Swedish Hunspell dictionary (`sv_SE`, LGPL-3.0, read at
  build time only with the `spellbook` crate, pinned by digest in
  `fetch-data.sh`) accepts it as written or capitalised: `sin`, `hand`,
  `bra`, `dem`, `the` stay. 14,133 spellings are dropped; `en.valid` is
  not used, as its rare spellings are mostly abbreviations every language
  writes (`pga`, `mkt`).
- **Pairs:** adjacent words of Språkbanken's Familjeliv "Allmänna rubriker –
  Nöje" sentence set (CC BY 4.0, 7,455,729 sentences). `P(b | a)` is the
  pair's count over `a`'s count there; a pair is kept for what it tells over
  the decoder's backoff (0.4 × the model's unigram of `b`), best first, as
  many as fit Hex's 3,600,000-byte budget. Hex's `MIN_PAIR` of 2,000 is for
  Google Books 1980–2019 (hundreds of billions of words); this set has tens
  of millions, so a pair needs 3 sightings, the engine dictionary's minimum.
  1,235,065 pairs were seen that often.
- **Held out:** the typing gate's Swedish sentences are Tatoeba's, which no
  model uses; the 127 Familjeliv sentences that read exactly like one
  of them (short everyday sentences) are skipped as well.
- **`sv.valid`:** the rest of the cleaned list, two letters or more, each
  with its cost in eighths of a nat, as Hex's `build-valid-words.py` writes
  its lists: without a spelling that is a model word with an accent changed
  or left out (`for` beside `för`) or two model words run together whose
  stored pair is ten times as common. Hex reads a listed word at its cost
  instead of an unknown word's 22 nats.

Swedish has no `sv.capitals` or `sv.spellings` file. Both are optional.
Without a capitals list, Swedish names typed in lowercase stay lowercase.

## Format checks

`dictgen::hxtm` (`cargo test --manifest-path tools/dictgen/Cargo.toml --lib`):
`read` checks a file as `TypingModel.kt`'s constructor does (and that words
and each word's pairs are sorted, as its binary searches assume);
`hex_english_model_is_rewritten_byte_for_byte` decodes Hex's `en.hextm` and
lays it out again identical to the last byte; a small model reads back as
written; the shipped `sv.hextm` and `sv.valid` read and hold common words.
`hextm` itself refuses to write a model that does not read back as written.
