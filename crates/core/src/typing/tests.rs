//! The typing core by behaviour, on hex's shipped English model
//! (`android/app/src/main/assets/typing`) and, for the bilingual path, tiny
//! hand-written models. Expectations marked "hex" are hex's own tests
//! (`NeverSuggestTest.kt`, `ElisionSuggestionTest.kt`); its benchmark's
//! critical cases are the typing gate's.

use std::sync::{Arc, OnceLock};

use super::*;
use crate::predict::LangMode;
use unicode_normalization::UnicodeNormalization;

const ASSETS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../android/app/src/main/assets/typing"
);

fn english() -> Arc<TypingModel> {
    static MODEL: OnceLock<Arc<TypingModel>> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            let files = ModelFiles::read_dir(std::path::Path::new(ASSETS), "en").unwrap();
            Arc::new(TypingModel::new("en", files).unwrap())
        })
        .clone()
}

/// hex's benchmark layout: 402 pt portrait, a 39.5 × 56 pitch and its
/// space bar (`Replay.java`, `NeverSuggestTest.layout`).
fn layout() -> KeyGrid {
    let mut centres = Vec::new();
    for (row, letters) in ["qwertyuiop", "asdfghjkl", "zxcvbnm"].iter().enumerate() {
        let n = letters.len() as f64;
        for (i, c) in letters.chars().enumerate() {
            centres.push((
                c,
                KeyPoint {
                    x: 201.0 + (i as f64 - (n - 1.0) / 2.0) * 39.5,
                    y: 66.5 + 56.0 * row as f64,
                },
            ));
        }
    }
    KeyGrid::new(
        centres,
        39.5,
        56.0,
        Some(KeyRect {
            left: 64.76,
            top: 212.0,
            right: 303.1,
            bottom: 257.0,
        }),
    )
}

/// Where hex's tests tap the space bar.
const SPACE: KeyPoint = KeyPoint {
    x: 183.93,
    y: 234.5,
};

/// A text field typed the way the session types it, reduced to what the
/// typing core decides: the word follows its letters, and space or a
/// closing mark puts in the word's correction.
struct Text {
    text: String,
    grid: KeyGrid,
    word: TypingWord,
}

impl Text {
    fn new() -> Text {
        Text::with(Languages::new([english()]))
    }
    fn with(languages: Languages) -> Text {
        Text {
            text: String::new(),
            grid: layout(),
            word: TypingWord::new(languages, Arc::new(UserWords::default())),
        }
    }
    /// Whether the word is still what precedes the cursor.
    fn tracks(&self) -> bool {
        let t = self.word.token();
        !t.is_empty() && self.text.ends_with(t)
    }
    fn letter(&mut self, c: char) {
        if !self.tracks() {
            self.word.reset(&self.text);
        }
        if self.tracks() || self.word.starts_word(&self.text) {
            let grid = self.grid.clone();
            let p = grid.centre(c.to_lowercase().next().unwrap()).unwrap();
            self.word.letter(&c.to_string(), p, &grid);
        }
        self.text.push(c);
    }
    /// Space (tapped at `at`) or another mark ends the word.
    fn end(&mut self, mark: char, at: Option<KeyPoint>) {
        if (mark == ' ' || word::ends_word(mark))
            && self.tracks()
            && let Some(fix) = self
                .word
                .finish(mark, at.map(|p| (p, &self.grid)), &|s| s.into())
            && self.text.ends_with(&fix.original)
        {
            self.text.truncate(self.text.len() - fix.original.len());
            self.text.push_str(&fix.replacement);
        }
        self.word.reset("");
        self.text.push(mark);
    }
    /// Types `keys` at the key centres, as hex's tests do; `space_at` moves
    /// the space tap at an index.
    fn type_keys(&mut self, keys: &str, space_at: &[(usize, KeyPoint)]) -> &str {
        for (i, c) in keys.chars().enumerate() {
            match c {
                ' ' => {
                    let at = space_at.iter().find(|(k, _)| *k == i);
                    self.end(' ', Some(at.map_or(SPACE, |(_, p)| *p)));
                }
                c if c.is_alphabetic() => self.letter(c),
                c => self.end(c, None),
            }
        }
        &self.text
    }
    /// The word, afresh, after `before`.
    fn word_after(&mut self, before: &str) -> &mut TypingWord {
        self.word.forget();
        self.word.reset(before);
        &mut self.word
    }
}

fn typed(keys: &str) -> String {
    Text::new().type_keys(keys, &[]).to_string()
}

/// The bottom edge of the space bar's top, under a letter: a space tapped
/// for that letter (hex `edge`).
fn edge(letter: char) -> KeyPoint {
    KeyPoint {
        x: layout().centre(letter).unwrap().x,
        y: 207.5,
    }
}

#[test]
fn common_slips_and_missing_apostrophes_are_fixed() {
    assert_eq!(typed("teh "), "the ");
    assert_eq!(typed("dont "), "don't ");
    assert_eq!(typed("Dont "), "Don't ");
    assert_eq!(typed("i think "), "I think ");
    // hex: contractions with no word of their own.
    for (t, fixed) in [
        ("itd ", "it'd "),
        ("thatll ", "that'll "),
        ("shant ", "shan't "),
    ] {
        assert_eq!(typed(t), fixed);
    }
}

#[test]
fn words_typed_on_their_keys_are_kept() {
    for sentence in [
        "the quick brown fox jumps over the lazy dog ",
        "we stood united in china ",
        "please send me the report by friday ",
    ] {
        let want = sentence.replace("friday", "Friday");
        assert_eq!(typed(sentence), want);
    }
}

#[test]
fn a_known_word_with_a_regular_ending_is_kept() {
    for word in ["keyboards ", "rebased ", "committed ", "autocorrects "] {
        assert_eq!(typed(word), word, "{word}");
    }
}

#[test]
fn the_words_around_decide_contractions_and_sound_alikes() {
    // hex wordsTheContextDecides (the decoder on).
    for (keys, want) in [
        ("id like to go ", "I'd like to go "),
        ("the id in this ", "the id in this "),
        ("its a nice day ", "it's a nice day "),
        ("i think its broken ", "I think it's broken "),
        ("the dog wagged its tail ", "the dog wagged its tail "),
        ("well see ", "we'll see "),
        ("well done ", "well done "),
        ("your welcome ", "you're welcome "),
        ("they lost there keys ", "they lost their keys "),
        ("more then that ", "more than that "),
        ("youre mother loves you ", "your mother loves you "),
    ] {
        assert_eq!(typed(keys), want, "{keys}");
    }
}

#[test]
fn a_finished_word_is_revised_when_the_next_word_shows_it() {
    // "its" alone stays; the next word revises it, the fix taking both words.
    let mut f = Text::new();
    assert_eq!(f.type_keys("its ", &[]), "its ");
    assert_eq!(f.type_keys("fine ", &[]), "it's fine ");
    // Not once the text before changed: the next word starts elsewhere.
    let mut f = Text::new();
    f.type_keys("its ", &[]);
    f.text.push_str("x ");
    assert_eq!(f.type_keys("fine ", &[]), "its x fine ");
}

#[test]
fn a_missed_space_is_split() {
    // hex: a bottom-row tap above the space bar splits the words.
    let mut e = Text::new();
    for letter in "bnvc".chars() {
        for dy in [0.0, -8.0, 10.0] {
            let word = e.word_after("is this ");
            for c in "of".chars() {
                tap(word, c, 0.0);
            }
            tap(word, letter, dy);
            for c in "the".chars() {
                tap(word, c, 0.0);
            }
            assert_eq!(
                word.replacement().as_deref(),
                Some("of the"),
                "{letter} {dy}"
            );
        }
    }
    assert_eq!(typed("iwant "), "I want ");
    assert_eq!(typed("lookat "), "look at ");
    assert_eq!(typed("seeyoutomorrow "), "see you tomorrow ");
    // A real word on the bottom row stays one word.
    for t in ["number", "cabin", "seven", "become"] {
        let word = e.word_after("is this ");
        for c in t.chars() {
            tap(word, c, 0.0);
        }
        assert_eq!(word.replacement(), None, "{t}");
    }
}

/// The split layout has a space bar on each half: low taps over the
/// right-hand bar are missed spaces too. Three words run together split only
/// when the bar is read (only the first, left, bar used to be).
#[test]
fn a_missed_space_over_either_split_space_bar_is_split() {
    let mut g = layout();
    let bar = g.space[0];
    // A left bar under no letter of the bottom row, and a right one under b and n.
    g.space = vec![
        KeyRect {
            left: 0.0,
            right: 40.0,
            ..bar
        },
        KeyRect {
            left: 220.0,
            right: 330.0,
            ..bar
        },
    ];
    let mut e = Text::new();
    for (keys, want) in [
        ("and|the|dog", "and the dog"),
        ("going|to|be", "going to be"),
    ] {
        let word = e.word_after("so ");
        for c in keys.chars() {
            // '|': n tapped low, over the right-hand bar.
            let (k, dy) = if c == '|' { ('n', 12.0) } else { (c, 0.0) };
            let p = g.centre(k).unwrap();
            word.letter(
                &k.to_string(),
                KeyPoint {
                    x: p.x,
                    y: p.y + dy,
                },
                &g,
            );
        }
        assert_eq!(word.replacement().as_deref(), Some(want), "{keys}");
    }
}

fn tap(word: &mut TypingWord, c: char, dy: f64) {
    let g = layout();
    let p = g.centre(c).unwrap();
    word.letter(
        &c.to_string(),
        KeyPoint {
            x: p.x,
            y: p.y + dy,
        },
        &g,
    );
}

#[test]
fn a_space_tapped_for_a_letter_joins_the_words() {
    // hex aSpaceTappedAtTheBarsEdgeForALetterJoinsTheWords.
    let join = |keys: &str, at: &[(usize, KeyPoint)]| Text::new().type_keys(keys, at).to_string();
    assert_eq!(join("the deli ate ", &[(8, edge('c'))]), "the delicate ");
    assert_eq!(join("so ha ded ", &[(5, edge('n'))]), "so handed ");
    assert_eq!(
        join("deli ate ", &[]),
        "deli ate ",
        "a space inside the bar"
    );
    assert_eq!(
        join("i didnt ", &[(1, edge('b'))]),
        "I didn't ",
        "two words space fixes alone stay two"
    );
}

#[test]
fn closing_marks_correct_as_space_does() {
    for mark in [',', '.', '!', '?', ';', ':', ')', '"'] {
        assert_eq!(
            typed(&format!("see teh{mark} ok ")),
            format!("see the{mark} ok ")
        );
    }
    assert_eq!(typed("a recieve. approx. a, "), "a receive. approx. a, ");
}

#[test]
fn names_take_their_capital() {
    // hex aNameTypedInLowercaseTakesItsCapital.
    assert_eq!(
        typed("see mary on monday in boston "),
        "see Mary on Monday in Boston "
    );
}

#[test]
fn the_strip_shows_what_space_will_do() {
    // hex theStripShowsWhatSpaceWillDo.
    let strip = |text: &mut Text, keys: &str| {
        text.type_keys(keys, &[]);
        text.word.strip(true, true)
    };
    let late = strip(&mut Text::new(), "teh");
    assert_eq!(late[0], Suggestion::new("teh", Kind::Typed));
    assert_eq!(late[1], Suggestion::new("the", Kind::Fix));
    // A capital typed first keeps a word's own internal capitals (hex db22acef).
    let mut text = Text::new();
    text.word = TypingWord::new(
        Languages::new([english()]),
        Arc::new(UserWords::new(["iPhone"])),
    );
    let late = strip(&mut text, "Iphon");
    assert!(late.iter().any(|s| s.text == "iPhone"), "{late:?}");
    let late = strip(&mut Text::new(), "well");
    assert_eq!(late[0], Suggestion::new("well", Kind::Typed));
    assert!(
        late.iter()
            .any(|s| s.text == "we'll" && s.kind == Kind::Word),
        "{late:?}"
    );
    let words = strip(&mut Text::new(), "I would li");
    assert_eq!(
        words
            .iter()
            .find(|s| s.kind != Kind::Typed)
            .map(|s| s.text.as_str()),
        Some("like")
    );
}

#[test]
fn next_words_follow_the_sentence() {
    // hex sentenceStartersAndNextWordsFillAllThreeSlots.
    let e = Text::new();
    for before in ["Done. ", "Really? ", "Hi\n", ""] {
        assert_eq!(
            e.word.predictions(before, None),
            ["I", "The", "I'm"],
            "{before:?}"
        );
    }
    assert_eq!(
        e.word.predictions("Running late, ", None),
        ["I", "but", "and"]
    );
    assert!(e.word.predictions("at 7 ", None).is_empty());
    assert_eq!(e.word.predictions("say hi ", None).len(), 3);
}

// ---- Bilingual: tiny hand-written models ----

/// An HXTM v3 model of `words` (spelling, cost in eighths of a nat) and
/// `pairs` (first, second, cost), as hex's `build-typing-model.py` writes it.
fn hxtm(lang: &str, words: &[(&str, u8)], pairs: &[(&str, &str, u8)]) -> Vec<u8> {
    let mut alphabet: Vec<char> = words.iter().flat_map(|(w, _)| w.chars()).collect();
    alphabet.sort();
    alphabet.dedup();
    let code = |c: char| alphabet.iter().position(|&a| a == c).unwrap() + 1;
    let mut sorted: Vec<(Vec<u8>, u8)> = words
        .iter()
        .map(|(w, cost)| (w.chars().map(|c| code(c) as u8).collect(), *cost))
        .collect();
    sorted.sort();
    let index = |w: &str| {
        let codes: Vec<u8> = w.chars().map(|c| code(c) as u8).collect();
        sorted.iter().position(|(c, _)| *c == codes).unwrap() as u32
    };
    let mut rows: Vec<Vec<(u32, u8)>> = vec![Vec::new(); sorted.len()];
    for (a, b, cost) in pairs {
        rows[index(a) as usize].push((index(b), *cost));
    }
    for r in &mut rows {
        r.sort();
    }
    let blob: Vec<u8> = sorted.iter().flat_map(|(c, _)| c.clone()).collect();
    let n_pairs: usize = rows.iter().map(Vec::len).sum();
    let mut out = Vec::new();
    let u32le = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    u32le(&mut out, 0x4d54_5848);
    u32le(&mut out, 3);
    u32le(&mut out, sorted.len() as u32);
    u32le(&mut out, n_pairs as u32);
    u32le(&mut out, blob.len() as u32);
    u32le(&mut out, alphabet.len() as u32);
    let mut l = lang.as_bytes().to_vec();
    l.resize(4, 0);
    out.extend_from_slice(&l);
    for (i, &c) in alphabet.iter().enumerate() {
        // An accented letter's base is its unaccented letter (å -> a).
        let base = std::iter::once(c)
            .nfd()
            .next()
            .and_then(|b| alphabet.iter().position(|&a| a == b))
            .unwrap_or(i);
        u32le(&mut out, c as u32);
        out.push(i as u8 + 1);
        out.push(base as u8 + 1);
        out.extend_from_slice(&[0, 0]);
    }
    let mut at = 0u32;
    for (c, _) in &sorted {
        u32le(&mut out, at);
        at += c.len() as u32;
    }
    u32le(&mut out, at);
    out.extend(sorted.iter().map(|(_, cost)| *cost));
    while out.len() % 4 != 0 {
        out.push(0);
    }
    let mut first = 0u32;
    for r in &rows {
        u32le(&mut out, first);
        first += r.len() as u32;
    }
    u32le(&mut out, first);
    for r in &rows {
        for (second, _) in r {
            u32le(&mut out, *second);
        }
    }
    for r in &rows {
        out.extend(r.iter().map(|(_, cost)| *cost));
    }
    out.extend_from_slice(&blob);
    out
}

fn tiny(lang: &str, words: &[(&str, u8)], pairs: &[(&str, &str, u8)]) -> Arc<TypingModel> {
    let files = ModelFiles {
        model: hxtm(lang, words, pairs),
        valid: None,
        capitals: None,
        spellings: None,
        never_suggest: String::new(),
    };
    Arc::new(TypingModel::new(lang, files).unwrap())
}

/// "fun" in English, "fin" in Swedish, equally common; both lists know a
/// word with each letter typed below.
fn fun_and_fin() -> Languages {
    let en = tiny("en", &[("fun", 40), ("jam", 40), ("the", 20)], &[]);
    let sv = tiny("sv", &[("fin", 40), ("jag", 40), ("och", 20)], &[]);
    Languages::new([en, sv])
}

#[test]
fn the_same_taps_read_as_the_likelier_language() {
    // f, then the j key (halfway between u and i, a row below), then n: the
    // taps say "fun" and "fin" equally; the language weights decide.
    let read = |weights: &[(&str, f64)]| {
        let mut e = Text::with(fun_and_fin());
        e.word.set_weights(weights);
        e.type_keys("fjn ", &[]).to_string()
    };
    assert_eq!(read(&weights_for(&LangMode::Single("en"))), "fun ");
    assert_eq!(read(&weights_for(&LangMode::Single("sv"))), "fin ");
    assert_eq!(read(&weights_for(&LangMode::bilingual(-1.0))), "fun ");
    assert_eq!(read(&weights_for(&LangMode::bilingual(1.0))), "fin ");
}

#[test]
fn a_word_of_either_language_is_kept_in_mixed_typing() {
    // The real English model with a tiny Swedish one: Swedish words typed on
    // their keys stay, as do English ones, with no evidence either way.
    let sv = tiny(
        "sv",
        &[
            ("jag", 30),
            ("har", 32),
            ("en", 24),
            ("bok", 70),
            ("och", 20),
            ("hej", 60),
            ("tack", 60),
            ("i", 22),
            ("bor", 60),
        ],
        &[
            ("jag", "har", 16),
            ("har", "en", 20),
            ("en", "bok", 50),
            ("jag", "bor", 30),
            ("bor", "i", 8),
        ],
    );
    let mixed = |keys: &str| {
        let mut t = Text::with(Languages::new([english(), sv.clone()]));
        t.word.set_weights(&weights_for(&LangMode::bilingual(0.0)));
        t.type_keys(keys, &[]).to_string()
    };
    assert_eq!(mixed("jag har en bok "), "jag har en bok ");
    assert_eq!(mixed("hej the cat "), "hej the cat ");
    assert_eq!(mixed("tack teh cat "), "tack the cat ");
    // "i" is Swedish after a Swedish word and English after an English one.
    assert_eq!(mixed("jag bor i "), "jag bor i ");
    assert_eq!(mixed("and i think "), "and I think ");
    // With no word before, the word after decides.
    assert_eq!(mixed("i think "), "I think ");
    assert_eq!(mixed("i en bok "), "i en bok ");
}

#[test]
fn a_letter_from_a_hold_menu_keeps_the_rest_of_the_word_readable() {
    let sv = tiny("sv", &[("kärlek", 60), ("kärl", 90)], &[]);
    let mut e = Text::with(Languages::new([sv]));
    let typed = |e: &mut Text, hold: bool| {
        let word = e.word_after("");
        for c in "kärlel".chars() {
            if c == 'ä' && hold {
                word.picked("ä", &layout());
            } else if c == 'ä' {
                word.explicit("ä");
            } else {
                tap(word, c, 0.0);
            }
        }
        word.replacement()
    };
    // ä picked, the slip on k (l) still read; a paste reads as typed.
    assert_eq!(typed(&mut e, true).as_deref(), Some("kärlek"));
    assert_eq!(typed(&mut e, false), None);
}

#[test]
fn a_swedish_accent_left_out_is_put_back_by_the_words_around() {
    let sv = tiny(
        "sv",
        &[
            ("tack", 50),
            ("så", 38),
            ("sa", 56),
            ("mycket", 51),
            ("han", 40),
        ],
        &[("tack", "så", 19), ("han", "sa", 27)],
    );
    let typed = |keys: &str| {
        Text::with(Languages::new([sv.clone()]))
            .type_keys(keys, &[])
            .to_string()
    };
    assert_eq!(typed("tack sa "), "tack så ");
    assert_eq!(typed("han sa "), "han sa ");
}

#[test]
fn slips_are_read_from_where_the_taps_landed() {
    // e tapped on its border with r: the keyboard typed "hrllo".
    let mut e = Text::new();
    let g = layout();
    let word = e.word_after("say ");
    for (c, dx) in [
        ('h', 0.0),
        ('r', -0.45 * 39.5),
        ('l', 0.0),
        ('l', 0.0),
        ('o', 0.0),
    ] {
        let p = g.centre(c).unwrap();
        word.letter(
            &c.to_string(),
            KeyPoint {
                x: p.x + dx,
                y: p.y,
            },
            &g,
        );
    }
    assert_eq!(word.replacement().as_deref(), Some("hello"));
    // Two letters swapped, into a name with its capital (hex).
    assert_eq!(typed("see mray "), "see Mary ");
    // hex aCommonBigramDoesNotSwallowADistinctWellAimedTap.
    let word = e.word_after("I promised ");
    for (c, dx, dy) in [('t', -7.2, 6.6), ('o', 14.5, 12.5), ('m', -10.0, 3.9)] {
        let p = g.centre(c).unwrap();
        word.letter(
            &c.to_string(),
            KeyPoint {
                x: p.x + dx,
                y: p.y + dy,
            },
            &g,
        );
    }
    assert_eq!(word.token(), "tom");
    assert_eq!(word.replacement(), None);
}

#[test]
fn near_words_are_offered_without_autocorrect() {
    // hex withAutocorrectOffTheStripStillOffersNearWords.
    let mut e = Text::new();
    let word = e.word_after("");
    for c in "diagnostucs".chars() {
        tap(word, c, 0.0);
    }
    let off = word.strip(false, true);
    assert!(off.iter().all(|s| s.kind != Kind::Fix), "{off:?}");
    let texts: Vec<_> = off.iter().map(|s| s.text.as_str()).collect();
    assert_eq!(texts, ["diagnostucs", "diagnostics"]);
    let quick: Vec<_> = word
        .strip(false, false)
        .into_iter()
        .map(|s| s.text)
        .collect();
    assert_eq!(quick, ["diagnostucs"]);
}

#[test]
fn slurs_are_never_offered_and_swears_only_on_request() {
    // hex spaceAndSpatialSuggestionsFollowLiveOptInButSlursNeverReturn.
    let mut e = Text::new();
    let word = e.word_after("");
    for on in [false, true, false] {
        word.swears = on;
        word.reset("");
        for c in "fukc".chars() {
            tap(word, c, 0.0);
        }
        assert_eq!(word.replacement().as_deref() == Some("fuck"), on);
    }
    for on in [false, true] {
        word.swears = on;
        word.reset("");
        for c in "faggto".chars() {
            tap(word, c, 0.0);
        }
        assert_ne!(word.replacement().as_deref(), Some("faggot"));
        assert!(!word.strip(true, true).iter().any(|s| s.text == "faggot"));
    }
}

#[test]
fn the_word_reads_as_a_prediction_for_the_gate() {
    let mut e = Text::new();
    e.type_keys("teh", &[]);
    let p = e.word.prediction(true, 5);
    assert_eq!(p.typed, "teh");
    assert_eq!(
        p.autocorrect.map(|i| p.candidates[i].text.as_str()),
        Some("the")
    );
    let mut e = Text::new();
    e.type_keys("keyboard", &[]);
    let p = e.word.prediction(true, 5);
    assert!(p.typed_known && p.autocorrect.is_none());
    assert_eq!(p.known_in, ["en"]);
}

#[test]
fn shipped_languages_work_alone_and_in_non_english_pairs() {
    let dir = std::path::Path::new(ASSETS);
    for (code, word) in [
        ("en", "hello"),
        ("sv", "hej"),
        ("de", "heute"),
        ("fr", "bonjour"),
        ("es", "hola"),
        ("it", "ciao"),
        ("pt", "hoje"),
        ("nb", "ikke"),
    ] {
        let models = load_selected(dir, [code, ""]).unwrap();
        assert_eq!(models.names(), [code]);
        assert!(
            models.models().next().unwrap().index(word).is_some(),
            "{code}: {word}"
        );
        let mut t = Text::with(models);
        assert_eq!(
            t.type_keys(&format!("{word} "), &[]).trim().to_lowercase(),
            word
        );
    }
    let mut models = load_selected(dir, ["fr", "de"]).unwrap();
    let evidence = crate::predict::language::LanguageEvidence::new(&models);
    assert_eq!(evidence.known_in("bonjour"), ["fr"]);
    assert_eq!(evidence.known_in("heute"), ["de"]);
    models.weigh(&[("de", 1.0), ("fr", 1.0)]);
    assert_eq!(models.active().next().unwrap().1.language(), "de");
    assert_eq!(models.names(), ["fr", "de"]);
    models.weigh(&weights_for(&LangMode::Single("de")));
    assert_eq!(
        models
            .active()
            .map(|(_, m, _)| m.language())
            .collect::<Vec<_>>(),
        ["de"]
    );
    assert!(load_selected(dir, ["../en", ""]).is_err());
}
