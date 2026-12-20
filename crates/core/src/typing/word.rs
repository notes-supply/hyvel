//! The word being typed and the one a space just finished: what space or a
//! closing mark puts in, the strip, next words, and the retroactive fixes a
//! finished word gets once the next word shows what it was.
//!
//! Ported from hex (<https://github.com/anomalyco/hex>, b174c41f,
//! `android/app/src/main/java/ly/anoma/hex/typing/TypingWord.kt`), MIT,
//! Copyright (c) 2026 Christopher Langton and the hex authors. See
//! `licenses/hex-MIT.txt`. Bilingual: every rule runs over the active
//! languages (`Languages`); English's own rules (context words, its fixes,
//! shorthand, "i" -> "I") apply when English claims the word: English's
//! model gives it the cheapest reading among the languages that have it,
//! or no language has it. Left out: hex's elisions (French and Italian),
//! text-replacement shortcuts, swipe casing, emoji and the stand-in mode.

use std::sync::Arc;

use super::decoder::{self, Decision, Input, KeyGrid, KeyPoint, Reader, Tap, same_word};
use super::english;
use super::model::TypingModel;
use super::user::UserWords;
use super::{Languages, MAX_LENGTH};
use crate::packs::Spelling;

/// One slot of the strip (hex `Suggestion`; its emoji slot is left out).
/// `Typed` keeps what was typed as typed; `Fix` is what space will put in
/// its place (shown highlighted); `Word` a completion or another reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Typed,
    Fix,
    Word,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub text: String,
    pub kind: Kind,
}

impl Suggestion {
    pub fn new(text: impl Into<String>, kind: Kind) -> Suggestion {
        Suggestion {
            text: text.into(),
            kind,
        }
    }
}

/// What a space or closing mark does to the text before the cursor:
/// `original`, which that text ends with, becomes `replacement`; the space
/// or mark goes in after it. `original` may hold the word before too
/// ("its fine" -> "it's fine", "deli ate" -> "delicate").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    pub original: String,
    pub replacement: String,
}

/// The word a space finished, as it reads and as typed, with its taps and
/// its space tap, while the next word may still revise or join it; `anchor`
/// is the text before the cursor right after its space.
#[derive(Clone)]
struct Finished {
    text: String,
    typed: String,
    taps: Option<Vec<Vec<Tap>>>,
    space: Option<Vec<Tap>>,
    reach: f64,
    anchor: String,
}

/// The current word, and the one a space just finished while the next is
/// typed (hex `TypingWord`).
pub struct TypingWord {
    langs: Languages,
    user: Arc<UserWords>,
    /// Spatial autocorrect: taps are read where they landed. Off, only the
    /// rule-based fixes apply.
    pub spatial: bool,
    /// Suggest swear words (slurs are never offered).
    pub swears: bool,
    /// Auto-capitalisation: off, nothing adds a capital that wasn't typed.
    pub adds_capitals: bool,
    /// Adaptive touch's key centres ([`super::adaptive`]): taps are read on
    /// them, and on the drawn keys too, which decide which of its
    /// corrections space may make, and every join.
    pub personal: Option<Arc<KeyGrid>>,
    pub(super) fast: super::adaptive::FastTaps,
    pub(super) pack: Spelling,
    token: String,
    literal_only: bool,
    /// Per language (in `langs` order), one tap per letter.
    taps: Vec<Vec<Tap>>,
    /// The same taps read on the drawn keys.
    drawn: Vec<Vec<Tap>>,
    personalized: bool,
    decision: Option<Decision>,
    before: String,
    previous_text: Option<String>,
    sentence_start: bool,
    pending: Option<Finished>,
    finished: Option<Finished>,
}

impl TypingWord {
    pub fn new(langs: Languages, user: Arc<UserWords>) -> TypingWord {
        let n = langs.list.len();
        TypingWord {
            langs,
            user,
            spatial: true,
            swears: false,
            adds_capitals: true,
            personal: None,
            fast: Default::default(),
            pack: Spelling::Absent,
            token: String::new(),
            literal_only: false,
            taps: vec![Vec::new(); n],
            drawn: vec![Vec::new(); n],
            personalized: false,
            decision: None,
            before: String::new(),
            previous_text: None,
            sentence_start: true,
            pending: None,
            finished: None,
        }
    }

    pub fn token(&self) -> &str {
        &self.token
    }
    /// New language weights (from the session's language evidence): the
    /// word is read again with them.
    pub fn set_weights(&mut self, weights: &[(&str, f64)]) {
        self.langs.weigh(weights);
        self.decision = None;
    }

    fn readers(&self) -> Vec<(usize, Reader<'_>)> {
        self.langs
            .active()
            .map(|(i, model, penalty)| (i, Reader::new(model, penalty, self.swears)))
            .collect()
    }

    /// Starts a word after `before`. The word a space just finished stays
    /// revisable only when `before` is still the text it left; an empty
    /// `before` keeps it for the next call.
    pub fn reset(&mut self, before: &str) {
        self.pack = Spelling::Absent;
        self.token.clear();
        self.clear_taps();
        self.personalized = false;
        self.decision = None;
        self.literal_only = false;
        self.before = before.to_string();
        self.previous_text = Some(previous_word(before)).filter(|p| !p.is_empty());
        self.sentence_start = starts_sentence(before);
        self.finished = None;
        if before.is_empty() {
            return;
        }
        self.finished = self.pending.take().filter(|p| same_text(before, &p.anchor));
    }

    /// Forgets the word and the one a space finished (a new field).
    pub fn forget(&mut self) {
        self.reset("");
        self.pending = None;
    }

    /// The word a space finished, for a host that keeps it between requests
    /// instead of this value (Hyvel's session reads each word afresh on a
    /// worker): `typed` after `before`, one tap per letter on `grid` (`None`
    /// when a letter had none: then it is kept as it reads, without taps),
    /// what the space did (`fix`) and where it was tapped. Afterwards
    /// [`TypingWord::reset`] with the text before the next word keeps it
    /// revisable only when that text is still what the space left.
    pub fn finished(
        &mut self,
        before: &str,
        typed: &str,
        taps: Option<(&[KeyPoint], &KeyGrid)>,
        fix: Option<&Correction>,
        space: Option<KeyPoint>,
    ) {
        self.reset(before);
        match taps.filter(|(t, _)| t.len() == typed.chars().count()) {
            Some((points, grid)) => {
                for (c, &p) in typed.chars().zip(points) {
                    self.letter(c.encode_utf8(&mut [0; 4]), p, grid);
                }
            }
            None => self.explicit(typed),
        }
        let grid = taps.map(|(_, g)| g);
        self.remember(fix, space.zip(grid));
    }

    /// A letter tapped at `at` on `grid`.
    pub fn letter(&mut self, text: &str, at: KeyPoint, grid: &KeyGrid) {
        self.token.push_str(text);
        self.decision = None;
        if self.spatial
            && !self.literal_only
            && self.taps.first().is_some_and(|t| t.len() < MAX_LENGTH)
        {
            let own = self.personal.clone();
            for i in 0..self.langs.list.len() {
                let r = Reader::new(&self.langs.list[i], 0.0, self.swears);
                let spread = self.fast.spread(self.drawn[i].len());
                let drawn = r.score(grid, at.x, at.y, spread);
                let tap = own.as_deref().map(|g| r.score(g, at.x, at.y, spread));
                self.taps[i].push(tap.unwrap_or_else(|| drawn.clone()));
                self.drawn[i].push(drawn);
            }
            self.personalized |= own.is_some();
        }
    }

    fn clear_taps(&mut self) {
        for t in self.taps.iter_mut().chain(&mut self.drawn) {
            t.clear();
        }
    }

    /// A letter picked exactly, without a tap to read (a hold menu's å ä ö
    /// é) in a word whose other letters were tapped: it reads as that
    /// letter only, and the tapped letters around it are still read.
    pub fn picked(&mut self, text: &str, grid: &KeyGrid) {
        self.token.push_str(text);
        self.decision = None;
        let c = text.chars().next().unwrap_or(' ');
        if self.spatial
            && !self.literal_only
            && text.chars().count() == 1
            && self.taps.first().is_some_and(|t| t.len() < MAX_LENGTH)
        {
            let lower = c.to_lowercase().next().unwrap_or(c);
            for i in 0..self.langs.list.len() {
                let tap = Reader::new(&self.langs.list[i], 0.0, self.swears).certain(grid, lower);
                self.taps[i].push(tap.clone());
                self.drawn[i].push(tap);
            }
        } else {
            self.clear_taps();
            self.literal_only = true;
        }
    }

    /// Letters with no tap to read (a hold-menu pick, a paste): the word is
    /// then read as typed.
    pub fn explicit(&mut self, text: &str) {
        self.token.push_str(text);
        self.clear_taps();
        self.decision = None;
        self.literal_only = true;
    }

    fn previous_index(&self, model: &TypingModel) -> i32 {
        model.context(self.previous_text.as_deref().unwrap_or(""))
    }

    pub(super) fn familiar(&self, text: &str) -> bool {
        let lower = lookup(&text.to_lowercase());
        self.user.owns(&lower)
            || self.langs.active().any(|(_, model, penalty)| {
                model.index(&lower).is_some_and(|i| {
                    model
                        .unigram_cost(i)
                        .min(model.language_cost(self.previous_index(model), i))
                        + penalty
                        <= decoder::USER_WORD_COST
                })
            })
    }

    fn decision(&mut self) -> Decision {
        if let Some(d) = &self.decision {
            return d.clone();
        }
        let typed = lookup(&self.token.to_lowercase());
        let readers = self.readers();
        let previous: Vec<i32> = readers
            .iter()
            .map(|(_, r)| self.previous_index(r.model))
            .collect();
        let words = decoder::Vocabulary {
            user: &self.user,
            pack_match: self.pack != Spelling::Absent,
        };
        let mut d = decoder::decide(&typed, &inputs(&readers, &self.taps, &previous), words);
        // Adaptive touch's centres rank the readings, but space corrects a
        // word only when the drawn centres would correct it too, and puts in
        // their reading unless yours also clears their margin: never a
        // correction the keyboard wouldn't make without them (hex `guarded`).
        if self.personalized
            && let Some(replace) = d.replace.take()
        {
            let drawn = inputs(&readers, &self.drawn, &previous);
            d.replace = decoder::decide(&typed, &drawn, words).replace.map(|own| {
                if own.to_lowercase() == replace.to_lowercase()
                    || decoder::replaces(&replace, &typed, &drawn, words)
                {
                    replace
                } else {
                    own
                }
            });
        }
        self.decision = Some(d.clone());
        d
    }

    /// The language whose model reads `previous lower` cheapest among those
    /// that have `lower` (the word before is the evidence of which language
    /// this is: "and i" is English, "bor i" Swedish); else the likeliest
    /// language whose word lists know it; `None` when no language knows it.
    fn claimant(&self, lower: &str, previous: Option<&str>) -> Option<&TypingModel> {
        self.claimant_around(lower, previous, None)
    }

    /// [`TypingWord::claimant`], with the word after `lower` as evidence too
    /// once it is known ("i dont" is English, "i en" Swedish).
    fn claimant_around(
        &self,
        lower: &str,
        previous: Option<&str>,
        next: Option<&str>,
    ) -> Option<&TypingModel> {
        // A word a model lacks costs what its lists say: known or not.
        let outside = |model: &TypingModel, w: &str| if model.known(w) { 15.0 } else { 22.0 };
        let mut best: Option<(&TypingModel, f64)> = None;
        for (_, model, penalty) in self.langs.active() {
            if let Some(w) = model.index(lower) {
                let r = Reader::new(model, penalty, self.swears);
                let (prev, prev_cost, mut words) = match previous.filter(|p| !p.is_empty()) {
                    Some(p) => match model.index(p) {
                        Some(i) => (i as i32, model.language_cost(-1, i), 2),
                        None => (model.context(p), outside(model, p), 2),
                    },
                    None => (-1, 0.0, 1),
                };
                let next_cost = match next.filter(|n| !n.is_empty()) {
                    Some(n) => {
                        words += 1;
                        model
                            .index(n)
                            .map_or_else(|| outside(model, n), |i| model.language_cost(w as i32, i))
                    }
                    None => 0.0,
                };
                let c = r.words_cost(prev_cost + model.language_cost(prev, w) + next_cost, words);
                if best.is_none_or(|b| c < b.1) {
                    best = Some((model, c));
                }
            }
        }
        if let Some((m, _)) = best {
            return Some(m);
        }
        self.langs
            .active()
            .find(|(_, m, _)| m.known(lower))
            .map(|(_, m, _)| m)
    }

    /// English's model when English's own rules apply to `lower`: English
    /// is active and claims the word, or no language does.
    fn english(&self, lower: &str, previous: Option<&str>) -> Option<&TypingModel> {
        let en = self
            .langs
            .active()
            .find(|(_, m, _)| m.language() == "en")
            .map(|(_, m, _)| m)?;
        match self.claimant(lower, previous) {
            Some(m) if m.language() != "en" => None,
            _ => Some(en),
        }
    }

    fn blocked(&self, spelling: &str) -> bool {
        let lower = lookup(&spelling.to_lowercase());
        self.langs.active().any(|(_, m, _)| {
            m.never
                .blocks_spelling(&lower, self.swears, self.previous_index(m))
        }) && !self.user.owns(spelling)
    }

    /// Whether a dictionary has this spelling: a model's words, its word
    /// lists, English shorthand or your own words.
    pub fn knows(&self, spelling: &str) -> bool {
        let s = lookup(&spelling.to_lowercase());
        self.langs
            .active()
            .any(|(_, m, _)| m.index(&s).is_some() || m.known(&s))
            || (english::is_shorthand(&s)
                && self.langs.active().any(|(_, m, _)| m.language() == "en"))
            || self.user.index(&s).is_some()
    }

    fn protected(&self) -> bool {
        self.token.chars().skip(1).any(char::is_uppercase)
            || (english::is_shorthand(&self.token.to_lowercase())
                && self.langs.active().any(|(_, m, _)| m.language() == "en"))
    }

    fn cased(&self, s: &str) -> String {
        if self.token.chars().next().is_some_and(char::is_uppercase) && !internal_capital(s) {
            english::capitalize_first(s)
        } else {
            s.to_string()
        }
    }

    /// `word` with its capital when it is all lowercase and the books
    /// nearly always (95%) write it with one, or its own spelling
    /// ("chatgpt" -> "ChatGPT"), by the language that claims it.
    fn capitalised(&self, word: &str) -> Option<String> {
        if word.chars().count() < 2 || word != word.to_lowercase() {
            return None;
        }
        // The claimant's lists decide when it has them; its capitals list
        // holds every word written with a capital at least half the time, so
        // a word it lacks keeps its lowercase.
        if let Some(m) = self.claimant(word, self.previous_text.as_deref()) {
            if let Some(s) = m.spelling(word) {
                return Some(s);
            }
            if m.has_capitals() {
                return (m.capitals_percent(word) >= 95).then(|| english::capitalize_first(word));
            }
        }
        for (_, m, _) in self.langs.active() {
            if let Some(s) = m.spelling(word) {
                return Some(s);
            }
            let share = m.capitals_percent(word);
            if share >= 0 {
                return (share >= 95).then(|| english::capitalize_first(word));
            }
        }
        None
    }

    // A model word as the strip shows it: English "i" and its contractions
    // with their capital, and a name the books nearly always capitalise.
    fn displayed(&self, word: &str) -> String {
        self.displayed_after(word, self.previous_text.as_deref())
    }

    // A candidate cased as the word was typed, with the capital the strip
    // shows for names.
    fn shown(&self, word: &str) -> String {
        let w = if self.token.chars().next().is_some_and(char::is_uppercase) {
            word.to_string()
        } else {
            self.displayed(word)
        };
        match_case(&self.token, &w)
    }

    // A capitalised word of yours that is also an ordinary lowercase word
    // ("Will", "Bill") stays lowercase when typed so.
    fn ordinary(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        self.langs
            .active()
            .any(|(_, m, _)| m.index(&lower).is_some() && m.capitals_percent(&lower) < 95)
    }
    fn yours(&self, word: &str) -> String {
        if !self.token.chars().next().is_some_and(char::is_uppercase)
            && !word.chars().skip(1).any(char::is_uppercase)
            && self.ordinary(word)
        {
            word.to_lowercase()
        } else {
            match_case(&self.token, word)
        }
    }

    /// What space puts in place of the word alone, or `None`.
    pub fn replacement(&mut self) -> Option<String> {
        let fix = self.with_capitals()?;
        if self.adds_capitals || self.token.chars().any(char::is_uppercase) || self.user.owns(&fix)
        {
            return Some(fix);
        }
        Some(fix.to_lowercase()).filter(|f| *f != self.token)
    }

    fn with_capitals(&mut self) -> Option<String> {
        if self.token.is_empty() {
            return None;
        }
        // Your own word: never corrected into another, and spelled your way.
        if let Some(i) = self.user.index(&lookup(&self.token)) {
            let yours = self.yours(self.user.text(i));
            return Some(yours).filter(|s| *s != self.token);
        }
        if self.pack == Spelling::AsTyped {
            return None;
        }
        // An apostrophe chosen from the hold menu makes the word literal.
        // Keep that exact mark but still capitalise the English pronoun.
        if self.token.starts_with('i') && self.token.contains(['\'', '’']) {
            let word = lookup(&self.token);
            if matches!(
                word.as_str(),
                "i'm" | "i've" | "i'll" | "i'd" | "i'd've" | "i'll've"
            ) && self.english(&word, self.previous_text.as_deref()).is_some()
                && !self.blocked(&self.token)
            {
                return Some(english::capitalize_first(&self.token));
            }
        }
        if self.literal_only || self.blocked(&self.token) {
            return None;
        }
        let lower = lookup(&self.token.to_lowercase());
        let all_caps =
            self.token.chars().count() >= 2 && self.token.chars().all(char::is_uppercase);
        if self.token.chars().skip(1).any(char::is_uppercase) && !all_caps {
            return None;
        }
        let previous = self.previous_text.clone();
        if let Some(en) = self.english(&lower, previous.as_deref()) {
            if english::is_shorthand(&lower) {
                return None;
            }
            // A word the same letters spell with an apostrophe, or one that
            // sounds alike, chosen by the word before when it says so clearly
            // ("yes id" -> "yes I'd", "the id" stays).
            if !all_caps
                && !self.token.contains(['\'', '\u{2019}'])
                && let Some(c) = english::choice(
                    en,
                    &self.token,
                    previous.as_deref(),
                    None,
                    self.sentence_start,
                )
                && !self.blocked(&c)
            {
                return Some(c);
            }
            if let Some(f) = english::fix(&lower).filter(|f| !self.blocked(f)) {
                return if all_caps {
                    (self.token.chars().count() >= 3).then(|| f.to_uppercase())
                } else {
                    Some(self.cased(f))
                };
            }
        }
        if all_caps || !self.spatial {
            return None;
        }
        // A name typed in lowercase takes its capital ("mary" -> "Mary"), and
        // a word with a spelling of its own takes it ("github" -> "GitHub").
        let Some(replace) = self.decision().replace else {
            return if self.pack == Spelling::CaseVariant {
                None
            } else {
                self.capitalised(&self.token)
            };
        };
        let fix = if self.user.owns(&replace) {
            self.yours(&replace)
        } else {
            self.cased(&replace)
        };
        if fix.contains(' ') {
            // A missed space after English "i" ("iwant") gives "I want".
            return Some(
                fix.split(' ')
                    .map(|w| {
                        if w == "i" && self.english("i", previous.as_deref()).is_some() {
                            "I"
                        } else {
                            w
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        // The models are lowercase: a name they correct to takes its capital
        // ("mray" -> "Mary"), a word with a spelling its spelling.
        Some(self.capitalised(&fix).unwrap_or(fix))
    }

    /// What a space (or a closing mark, `ending`) does as it finishes the
    /// word: the word's own fix, the word before revised now that this one
    /// follows ("its fine" -> "it's fine"), or both words joined when the
    /// space between them was tapped for a letter ("deli ate" ->
    /// "delicate"). `None` leaves the text as typed. `space` is where the
    /// space bar was tapped. `commit` spells a replacement as it will go in
    /// (smart quotes), so the word kept for the next word's revision is the
    /// one inserted. Call it once per space or mark, then `reset` with the
    /// text after it.
    pub fn finish(
        &mut self,
        ending: char,
        space: Option<(KeyPoint, &KeyGrid)>,
        commit: &dyn Fn(&str) -> String,
    ) -> Option<Correction> {
        if ending == '.' && english::is_abbreviation(&self.token.to_lowercase()) {
            self.finished = None;
            self.pending = None;
            return None;
        }
        let result = self.correction().map(|c| Correction {
            replacement: commit(&c.replacement),
            ..c
        });
        if ending == ' ' && !self.token.is_empty() {
            self.remember(result.as_ref(), space);
        }
        result
    }

    // The suggestion worker discards this reader after each request. Only
    // a continuing reader needs to remember the result for the next word.
    pub(super) fn correction(&mut self) -> Option<Correction> {
        let word = self.finished.take();
        self.pending = None;
        if self.token.is_empty() {
            return None;
        }
        let n = self.token.chars().count();
        let mut result: Option<Correction> = None;
        if let Some(w) = &word
            && let (Some(word_taps), Some(word_space)) = (&w.taps, &w.space)
            && self.spatial
            && !self.literal_only
            && self.pack == Spelling::Absent
            && self.drawn.first().is_some_and(|t| t.len() == n)
            && ![w.typed.as_str(), self.token.as_str()]
                .iter()
                .any(|s| english::is_shorthand(&s.to_lowercase()) || self.user.owns(s))
        {
            let rest = drop_last_chars(&self.before, w.text.chars().count() + 1);
            let prev = previous_word(rest);
            let first: Vec<char> = w.typed.to_lowercase().chars().collect();
            let second: Vec<char> = self.token.to_lowercase().chars().collect();
            let (first_valid, second_valid) = (self.knows(&w.typed), self.knows(&self.token));
            let merged = self
                .readers()
                .iter()
                .filter_map(|(i, r)| {
                    r.merge(
                        &first,
                        &word_taps[*i],
                        &word_space[*i],
                        w.reach,
                        &second,
                        &self.drawn[*i],
                        r.model.context(&prev),
                        first_valid,
                        second_valid,
                    )
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((merged, _)) = merged {
                result = Some(Correction {
                    original: format!("{} {}", w.text, self.token),
                    replacement: match_case(&w.typed, &merged),
                });
            }
        }
        if result.is_none() {
            let fix = self.replacement();
            let now = fix.clone().unwrap_or_else(|| self.token.clone());
            // A word typed or corrected with an apostrophe is left as it is.
            let revised = word
                .as_ref()
                .filter(|w| !lookup(&w.typed).contains('\''))
                .and_then(|w| self.revision(&w.text, &now));
            if fix.is_some() || revised.is_some() {
                let (original, replacement) = match (&revised, &word) {
                    (Some(r), Some(w)) => {
                        (format!("{} {}", w.text, self.token), format!("{r} {now}"))
                    }
                    _ => (self.token.clone(), now),
                };
                result = Some(Correction {
                    original,
                    replacement,
                });
            }
        }
        result
    }

    // The word before, revised now that `next` follows it: words the context
    // decides; a word typed with its own apostrophe never gets here.
    fn revision(&self, text: &str, next: &str) -> Option<String> {
        // A lone "i" another language claimed as typed is English's "I"
        // once the next word shows it ("i dont know"; "i en stad" stays).
        if text == "i" && self.adds_capitals {
            let rest = drop_last_chars(&self.before, 2);
            let prev = Some(previous_word(rest)).filter(|p| !p.is_empty());
            let next = lookup(&next.split(' ').next().unwrap_or("").to_lowercase());
            return self
                .claimant_around(text, prev.as_deref(), Some(&next))
                .filter(|m| m.language() == "en")
                .map(|_| "I".to_string());
        }
        if text.chars().count() < 2 || self.user.owns(text) {
            return None;
        }
        // The context words know the straight spellings: a word inserted with
        // a smart apostrophe ("it’s") is looked up by the straight one.
        let key = lookup(text);
        // Typed in capitals, left alone; one capital letter is a sentence's start.
        if text == text.to_uppercase() && text != text.to_lowercase() && !key.starts_with("I'") {
            return None;
        }
        let rest = drop_last_chars(&self.before, text.chars().count() + 1);
        let prev = Some(previous_word(rest)).filter(|p| !p.is_empty());
        let en = self.english(&key.to_lowercase(), prev.as_deref())?;
        let next = next.split(' ').next().unwrap_or("").to_lowercase();
        let choice = english::choice(
            en,
            &key,
            prev.as_deref(),
            Some(&next),
            starts_sentence(rest),
        )?;
        if en.never.blocks_spelling(
            &choice.to_lowercase(),
            self.swears,
            en.context(prev.as_deref().unwrap_or("")),
        ) {
            return None;
        }
        if self.adds_capitals || text.chars().next().is_some_and(char::is_uppercase) {
            Some(choice)
        } else {
            Some(choice.to_lowercase()).filter(|c| *c != key)
        }
    }

    // Keeps the word this space finished for the next word's revision or
    // join. After a split or a join it reads other letters than were typed:
    // kept as it reads, without taps.
    fn remember(&mut self, result: Option<&Correction>, space: Option<(KeyPoint, &KeyGrid)>) {
        let full = format!("{}{}", self.before, self.token);
        let after = match result {
            None => format!("{full} "),
            Some(c) => format!(
                "{}{} ",
                drop_last_chars(&full, c.original.chars().count()),
                c.replacement
            ),
        };
        let body = &after[..after.len() - 1];
        let text: String = {
            let mut v: Vec<char> = body
                .chars()
                .rev()
                .take_while(|&c| c.is_alphabetic() || c == '\'' || c == '\u{2019}')
                .collect();
            v.reverse();
            v.into_iter().collect()
        };
        if text.is_empty() {
            return;
        }
        let n = self.token.chars().count();
        let same_letters = text
            .chars()
            .filter(|&c| c != '\'' && c != '\u{2019}')
            .count()
            == n;
        let word_taps = (same_letters
            && self.spatial
            && !self.literal_only
            && self.pack == Spelling::Absent
            && self.drawn.first().is_some_and(|t| t.len() == n))
        .then(|| self.drawn.clone());
        let (space_taps, reach) = match (&word_taps, space) {
            (Some(_), Some((at, grid))) => (
                Some(
                    self.langs
                        .list
                        .iter()
                        .map(|l| Reader::new(l, 0.0, self.swears).score(grid, at.x, at.y, 1.0))
                        .collect(),
                ),
                grid.row_cost(at.x, at.y),
            ),
            _ => (None, f64::INFINITY),
        };
        self.pending = Some(Finished {
            typed: if same_letters {
                self.token.clone()
            } else {
                text.clone()
            },
            text,
            taps: word_taps,
            space: space_taps,
            reach,
            anchor: after,
        });
    }

    /// The strip while a word is typed (hex `TypingWord.strip`): what was
    /// typed (`Typed`), then what space will put in (`Fix`) or the
    /// likeliest candidate, then the runner-up. An unfinished word that space
    /// leaves alone gets three candidates instead. `autocorrect` off: no fix
    /// and no readings, completions only, unless `near_words`: then what
    /// space would put in and the readings are offered as plain words.
    pub fn strip(&mut self, autocorrect: bool, near_words: bool) -> Vec<Suggestion> {
        let len = self.token.chars().count();
        if !(1..=MAX_LENGTH).contains(&len) {
            return Vec::new();
        }
        let typed = Suggestion::new(self.token.clone(), Kind::Typed);
        let fix = if autocorrect {
            self.replacement()
        } else {
            None
        };
        let near = if !autocorrect && near_words {
            self.replacement()
        } else {
            None
        };
        let lower = lookup(&self.token.to_lowercase());
        let show_typed =
            fix.is_some() || near.is_some() || self.blocked(&self.token) || self.knows(&lower);
        let size = if show_typed { 2 } else { 3 };
        let lowered = !self.adds_capitals && !self.token.chars().any(char::is_uppercase);
        let mut pool: Vec<String> = Vec::with_capacity(4);
        let add = |this: &Self, pool: &mut Vec<String>, word: String| {
            let s = if lowered && !this.user.owns(&word) {
                word.to_lowercase()
            } else {
                word
            };
            let s = if this.token.contains('’') && s.contains('\'') && !this.user.owns(&s) {
                s.replace('\'', "’")
            } else {
                s
            };
            if pool.len() < size
                && !same_word(&s, &this.token)
                && !pool.iter().any(|p| same_word(p, &s))
                && !this.blocked(&s)
            {
                pool.push(s);
            }
        };
        if let Some(f) = &fix {
            pool.push(f.clone());
        }
        if let Some(n) = near.clone() {
            add(self, &mut pool, n);
        }
        let previous = self.previous_text.clone();
        if near_words
            && fix.is_none()
            && self.english(&lower, previous.as_deref()).is_some()
            && let Some(s) = english::alternate_spelling(&lower)
        {
            add(self, &mut pool, match_case(&self.token, s));
        }
        // Your own word, completed once two letters match, before the
        // dictionary's.
        let user = self.user.clone();
        let completions = user.completions(&lower);
        if len >= 2
            && let Some(first) = completions.first()
        {
            add(self, &mut pool, self.yours(first));
        }
        let short: Vec<String> = if len <= 3 {
            self.short_completions(&lower)
                .iter()
                .map(|w| self.shown(w))
                .collect()
        } else {
            Vec::new()
        };
        if fix.is_none()
            && let Some(s) = short.iter().find(|s| !pool.iter().any(|p| same_word(p, s)))
        {
            add(self, &mut pool, s.clone());
        }
        let readings = near_words && self.spatial && len >= 2 && !self.protected();
        let reading = |this: &Self, text: &str| {
            if this.user.owns(text) {
                this.yours(text)
            } else {
                this.shown(text)
            }
        };
        if readings && len >= 3 {
            for r in self.decision().readings {
                add(self, &mut pool, reading(self, &r.text));
            }
        }
        for s in short {
            add(self, &mut pool, s);
        }
        for w in completions {
            if pool.len() == size {
                break;
            }
            add(self, &mut pool, self.yours(w));
        }
        if pool.len() < size {
            for w in self.model_completions(&lower) {
                add(self, &mut pool, self.shown(&w));
            }
        }
        if readings && len < 3 {
            for r in self.decision().readings {
                add(self, &mut pool, reading(self, &r.text));
            }
        }
        if pool.is_empty() {
            return vec![typed];
        }
        let first = match fix {
            Some(f) => Suggestion::new(f, Kind::Fix),
            None => Suggestion::new(pool[0].clone(), Kind::Word),
        };
        let words = std::iter::once(first).chain(
            pool.into_iter()
                .skip(1)
                .map(|w| Suggestion::new(w, Kind::Word)),
        );
        if show_typed {
            std::iter::once(typed).chain(words).collect()
        } else {
            words.collect()
        }
    }

    // The likeliest completions of a 1–3 letter word after the word before,
    // over every language (each paying its penalty).
    fn short_completions(&self, lower: &str) -> Vec<String> {
        let mut all: Vec<(String, f64)> = Vec::new();
        for (_, m, penalty) in self.langs.active() {
            for (w, rank) in m.completions_after(lower, self.previous_index(m), self.swears) {
                all.push((m.text(w), rank as f64 + 8.0 * penalty));
            }
        }
        ranked(all, 2)
    }
    // The commonest words starting with `lower`, over every language.
    fn model_completions(&self, lower: &str) -> Vec<String> {
        let mut all: Vec<(String, f64)> = Vec::new();
        for (_, m, penalty) in self.langs.active() {
            for w in m.completions(lower, self.swears, self.previous_index(m)) {
                all.push((m.text(w), m.frequency_cost(w) as f64 + 8.0 * penalty));
            }
        }
        ranked(all, 3)
    }

    /// This word's strip in the shape the session consumes today, for
    /// comparing the two on the quality gate: the typed word first, what
    /// space puts in as the auto-correct candidate, and the languages whose
    /// word lists know the word. It cannot carry a revision of the word
    /// before; that takes [`TypingWord::finish`].
    pub fn prediction(
        &mut self,
        autocorrect: bool,
        max_candidates: usize,
    ) -> crate::predict::Prediction {
        use crate::predict::{Candidate, Kind as PKind, Prediction};
        let lower = lookup(&self.token.to_lowercase());
        let known_in: Vec<String> = self
            .langs
            .active()
            .filter(|(_, m, _)| m.index(&lower).is_some() || m.known(&lower))
            .map(|(_, m, _)| m.language().to_string())
            .collect();
        let candidate = |text: String, kind: PKind| Candidate {
            text,
            kind,
            score: 0.0,
            cost: 0.0,
        };
        let mut candidates = vec![candidate(self.token.clone(), PKind::Typed)];
        let mut fix = None;
        for s in self.strip(autocorrect, true) {
            if s.kind == Kind::Typed || candidates.len() >= max_candidates.max(1) {
                continue;
            }
            let completes = s.text.chars().count() > self.token.chars().count()
                && s.text
                    .to_lowercase()
                    .starts_with(&self.token.to_lowercase());
            if s.kind == Kind::Fix {
                fix = Some(candidates.len());
            }
            let kind = if completes && s.kind != Kind::Fix {
                PKind::Completion
            } else {
                PKind::Correction
            };
            candidates.push(candidate(s.text, kind));
        }
        let d = self.decision();
        let decoded = crate::dataset::Decoded {
            readings: d
                .readings
                .iter()
                .take(4)
                .map(|r| crate::dataset::Scored {
                    text: r.text.clone(),
                    cost: r.cost as f32,
                })
                .collect(),
            typed_cost: d.typed_cost.map(|c| c as f32),
            typed_known: Some(self.knows(&self.token)),
            known_in: known_in.clone(),
            decode_us: None,
        };
        Prediction {
            typed: self.token.clone(),
            // Never learned either way: a word a dictionary has or one never suggested.
            typed_known: self.knows(&self.token) || self.blocked(&self.token),
            candidates,
            autocorrect: fix,
            known_in,
            fix: None,
            decoded: Some(decoded),
        }
    }

    /// Up to three words for the strip between words: at a sentence's start
    /// its common first words, after a comma words that start a clause,
    /// after a word the likeliest next words from the word pairs of every
    /// language with the likeliest language's commonest words filling the
    /// rest; nothing after a handle, path, number or a second space.
    /// `before` is the text before the cursor; a bare word counts as one
    /// just finished. Capitalised as shift would be, by default at a
    /// sentence's start.
    pub fn predictions(&self, before: &str, capitalize: Option<bool>) -> Vec<String> {
        let text = if ends_bare_word(before) {
            format!("{before} ")
        } else {
            before.to_string()
        };
        let Some((_, dominant, _)) = self.langs.active().next() else {
            return Vec::new();
        };
        let lang = dominant.language();
        let words: Vec<String> = if starts_sentence(&text) {
            english::sentence_starters(lang)
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else if !text.ends_with(char::is_whitespace) {
            return Vec::new();
        } else if text[..text.len() - text.chars().last().map_or(0, char::len_utf8)]
            .chars()
            .last()
            .is_some_and(|c| ",;:)\"'\u{201D}\u{2019}\u{2014}".contains(c))
        {
            english::clause_starters(lang)
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            let body = drop_last_chars(&text, 1);
            let Some(finished) = current_token(body) else {
                return Vec::new();
            };
            let previous = lookup(&finished.to_lowercase());
            let mut next: Vec<(String, f64)> = Vec::new();
            for (_, m, penalty) in self.langs.active() {
                let index = m.context(&previous);
                for (w, cost) in m.next_words(index, self.swears) {
                    next.push((m.text(w), cost as f64 + 8.0 * penalty));
                }
            }
            ranked(next, 3)
                .into_iter()
                .chain(english::common_words(lang).iter().map(|s| s.to_string()))
                .filter(|w| {
                    let l = w.to_lowercase();
                    l != previous
                        && !self.langs.active().any(|(_, m, _)| {
                            m.never
                                .blocks_spelling(&l, self.swears, m.context(&previous))
                        })
                })
                .collect()
        };
        let upper = self.adds_capitals && capitalize.unwrap_or_else(|| starts_sentence(&text));
        let mut out: Vec<String> = Vec::with_capacity(3);
        for w in words {
            let shown = if upper {
                english::capitalize_first(&w)
            } else if self.adds_capitals {
                self.displayed_after(&w, None)
            } else {
                w.to_lowercase()
            };
            if !out.iter().any(|o| same_word(o, &shown)) {
                out.push(shown);
            }
            if out.len() == 3 {
                break;
            }
        }
        out
    }

    fn displayed_after(&self, word: &str, previous: Option<&str>) -> String {
        if (word == "i" || word.starts_with("i'")) && self.english(word, previous).is_some() {
            return format!("I{}", &word[1..]);
        }
        self.capitalised(word).unwrap_or_else(|| word.to_string())
    }

    /// Whether a letter typed after `before` starts a word the keyboard
    /// should read: after a space or an opening mark.
    pub fn starts_word(&self, before: &str) -> bool {
        boundary(before.chars().last())
    }
}

fn ranked(mut all: Vec<(String, f64)>, n: usize) -> Vec<String> {
    all.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let mut out: Vec<String> = Vec::with_capacity(n);
    for (w, _) in all {
        if !out.contains(&w) {
            out.push(w);
        }
        if out.len() == n {
            break;
        }
    }
    out
}

/// `text` with a smart apostrophe as the straight one the models store.
fn inputs<'a, 'b>(
    readers: &'b [(usize, Reader<'a>)],
    taps: &'b [Vec<Tap>],
    previous: &[i32],
) -> Vec<Input<'a, 'b>> {
    readers
        .iter()
        .zip(previous)
        .map(|((i, reader), &previous)| Input {
            reader,
            taps: &taps[*i],
            previous,
        })
        .collect()
}

pub(crate) fn lookup(text: &str) -> String {
    text.replace('\u{2019}', "'")
}

pub(crate) fn drop_last_chars(s: &str, n: usize) -> &str {
    let mut end = s.len();
    for (i, (at, _)) in s.char_indices().rev().enumerate() {
        if i == n {
            break;
        }
        end = at;
    }
    if n == 0 { s } else { &s[..end] }
}

/// The word right before the cursor, or `None` inside a handle, path,
/// address or number.
pub fn current_token(before: &str) -> Option<&str> {
    let chars: Vec<(usize, char)> = before.char_indices().collect();
    let mut start = chars.len();
    while start > 0 {
        let c = chars[start - 1].1;
        if c.is_alphabetic()
            || ((c == '\'' || c == '\u{2019}')
                && start < chars.len()
                && start >= 2
                && chars[start - 2].1.is_alphabetic())
        {
            start -= 1;
        } else {
            break;
        }
    }
    if start == chars.len() {
        return None;
    }
    if start > 0 {
        let c = chars[start - 1].1;
        if "@/.#_-:".contains(c) || c.is_numeric() {
            return None;
        }
    }
    let token = &before[chars[start].0..];
    token
        .chars()
        .next()
        .filter(|c| c.is_alphabetic())
        .map(|_| token)
}

/// Marks that close a word and correct it as space does.
pub fn ends_word(c: char) -> bool {
    ",.!?;:)\"\u{201D}".contains(c)
}

/// Whether the next word starts a sentence: the start, a new line, or
/// . ! ? (and closing quotes or brackets) and a space.
pub fn starts_sentence(before: &str) -> bool {
    (before.is_empty() || before.ends_with(char::is_whitespace)) && sentence_break(before, None)
}

/// A swipe can supply the trailing space itself. Automatic Shift also
/// distinguishes an English abbreviation from the end of a sentence.
pub(crate) fn sentence_break(before: &str, mode: Option<&crate::predict::LangMode>) -> bool {
    let rest = before.trim_end_matches(|c: char| c.is_whitespace() && c != '\n');
    if rest.is_empty() || rest.ends_with('\n') {
        return true;
    }
    // French guillemets can have a non-breaking space just inside the quote.
    let rest = rest
        .trim_end_matches(|c: char| "\"')]}”’»›".contains(c) || (c.is_whitespace() && c != '\n'));
    if let Some(prefix) = rest.strip_suffix('.')
        && mode.and_then(super::regional::English::for_mode).is_some()
    {
        return !continues_after_period(prefix);
    }
    rest.ends_with(['.', '!', '?'])
}

pub(crate) fn continues_after_period(prefix: &str) -> bool {
    let word = prefix
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or("")
        .trim_start_matches(|c: char| !c.is_alphabetic());
    // Only a number on this line makes "ms" a duration (250 ms or 250ms).
    if word.eq_ignore_ascii_case("ms")
        && prefix[..prefix.len() - word.len()]
            .trim_end_matches(|c: char| {
                c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
            })
            .ends_with(char::is_numeric)
    {
        return false;
    }
    // Only abbreviations that introduce what comes next. The broader
    // spelling protection list also includes sentence endings like etc.
    const CONTINUES: &[&str] = &[
        "vs", "e.g", "eg", "i.e", "ie", "cf", "fig", "approx", "pp", "vol", "mr", "mrs", "ms",
        "mx", "dr", "prof", "rev", "hon", "sgt", "capt", "lt", "col", "gen",
    ];
    CONTINUES.iter().any(|a| word.eq_ignore_ascii_case(a))
}

/// The word before the cursor, lowercase.
pub fn previous_word(before: &str) -> String {
    let trimmed = before.trim_end();
    let mut v: Vec<char> = trimmed
        .chars()
        .rev()
        .take_while(|&c| c.is_alphabetic() || c == '\'' || c == '\u{2019}')
        .collect();
    v.reverse();
    let s: String = v.into_iter().collect();
    lookup(&s.to_lowercase()).trim_end_matches('\'').to_string()
}

/// A word starts after these (or at the start).
pub fn boundary(c: Option<char>) -> bool {
    c.is_none_or(|c| c.is_whitespace() || "([{\u{201C}\u{2018}\",;!?".contains(c))
}

/// Whether `before` ends in a word with no space after it yet.
pub fn ends_bare_word(before: &str) -> bool {
    before
        .chars()
        .last()
        .is_some_and(|c| c.is_alphabetic() || c == '\'' || c == '\u{2019}')
}

// Hosts give a window of the text: compare its last 64 characters once both
// are that long.
fn same_text(a: &str, b: &str) -> bool {
    let (na, nb) = (a.chars().count(), b.chars().count());
    if na >= 64 && nb >= 64 {
        a.chars().skip(na - 64).eq(b.chars().skip(nb - 64))
    } else {
        a == b
    }
}

/// `target` cased as `typed` was: all capitals, or a capital first letter.
pub(crate) fn match_case(typed: &str, target: &str) -> String {
    if typed.chars().count() >= 2 && typed.chars().all(char::is_uppercase) {
        target.to_uppercase()
    } else if typed.chars().next().is_some_and(char::is_uppercase) && !internal_capital(target) {
        english::capitalize_first(target)
    } else {
        target.to_string()
    }
}

/// A capital after the first letter ("iPhone"): the word keeps its own
/// casing when a capital starts it (hex db22acef).
fn internal_capital(s: &str) -> bool {
    s.chars().skip(1).any(char::is_uppercase)
}
