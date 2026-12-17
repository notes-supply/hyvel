//! The user's own words as a lexicon the decoder reads taps and swipes as.
//!
//! Ported from hex (<https://github.com/anomalyco/hex>, b174c41f,
//! `android/app/src/main/java/ly/anoma/hex/typing/PersonalWords.kt`), MIT,
//! Copyright (c) 2026 Christopher Langton and the hex authors. See
//! `licenses/hex-MIT.txt`. hex encodes the words per model; here they are
//! kept by letter and read through each model's alphabet, whose codes are
//! ordered by Unicode scalar, so one sorted list serves every language.

use std::collections::HashMap;

use super::model::{Lexicon, TypingModel};

/// Your words, spelled your way: never corrected into another word, read
/// from taps as a moderately common word (`USER_WORD_COST`), completed in
/// the strip and capitalised as you wrote them ("github" -> "GitHub").
#[derive(Clone, Debug, Default)]
pub struct UserWords {
    /// Lowercase letters, sorted by scalar.
    letters: Vec<Vec<char>>,
    texts: Vec<String>,
    lookup: HashMap<String, usize>,
}

/// Longest word the decoder reads (hex `TypingWord.MAX_LENGTH`).
const MAX_LENGTH: usize = 32;

impl UserWords {
    pub(crate) fn valid(word: &str) -> bool {
        (2..=MAX_LENGTH).contains(&word.chars().count())
            && word
                .chars()
                .all(|c| c.is_alphabetic() || matches!(c, '\'' | '’'))
    }

    pub fn new<S: AsRef<str>>(words: impl IntoIterator<Item = S>) -> UserWords {
        let mut by_lower: Vec<(Vec<char>, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for word in words {
            let word = word.as_ref();
            let lower = word.to_lowercase().replace('\u{2019}', "'");
            if !Self::valid(&lower) {
                continue;
            }
            if seen.insert(lower.clone()) {
                by_lower.push((lower.chars().collect(), word.to_string()));
            }
        }
        by_lower.sort();
        let lookup = by_lower
            .iter()
            .enumerate()
            .map(|(i, (l, _))| (l.iter().collect(), i))
            .collect();
        let (letters, texts) = by_lower.into_iter().unzip();
        UserWords {
            letters,
            texts,
            lookup,
        }
    }

    pub fn size(&self) -> usize {
        self.letters.len()
    }
    /// Your word with these letters (any case).
    pub fn index(&self, spelling: &str) -> Option<usize> {
        self.lookup
            .get(&spelling.to_lowercase().replace('\u{2019}', "'"))
            .copied()
    }
    /// Your spelling of a word, capitals and all.
    pub fn text(&self, word: usize) -> &str {
        &self.texts[word]
    }
    /// Whether `spelling` is one of your words, in any case.
    pub fn owns(&self, spelling: &str) -> bool {
        self.index(spelling).is_some()
    }
    /// Your words that start with `prefix` and are longer, shortest first.
    pub fn completions(&self, prefix: &str) -> Vec<&str> {
        let lower: Vec<char> = prefix
            .to_lowercase()
            .replace('\u{2019}', "'")
            .chars()
            .collect();
        // The lexicon is sorted. Skip the prefix itself and stop at
        // the first non-match, even with thousands of personal words.
        let start = self.letters.partition_point(|l| *l <= lower);
        let mut out: Vec<&str> = self.letters[start..]
            .iter()
            .take_while(|l| l.starts_with(&lower))
            .zip(&self.texts[start..])
            .map(|(_, text)| text.as_str())
            .collect();
        out.sort_by_key(|t| t.chars().count());
        out
    }
    /// These words read through `model`'s letter codes.
    pub(crate) fn lexicon<'a>(&'a self, model: &'a TypingModel) -> UserLexicon<'a> {
        UserLexicon { words: self, model }
    }
}

pub(crate) struct UserLexicon<'a> {
    words: &'a UserWords,
    model: &'a TypingModel,
}

impl Lexicon for UserLexicon<'_> {
    fn size(&self) -> usize {
        self.words.size()
    }
    fn length(&self, word: usize) -> usize {
        self.words.letters[word].len()
    }
    fn child(&self, lo: usize, hi: usize, depth: usize, code: usize) -> Option<(usize, usize)> {
        let c = Some(self.model.character(code));
        // Words that end at `depth` sort first (`None` < `Some`).
        let letters = &self.words.letters;
        let start = lo + letters[lo..hi].partition_point(|w| w.get(depth).copied() < c);
        let end = start + letters[start..hi].partition_point(|w| w.get(depth).copied() == c);
        (start < end).then_some((start, end))
    }
}
