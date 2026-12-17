//! The session's language evidence: which languages a committed word
//! belongs to, read from the typing core's models (each word's cost in each
//! language). Built when the load worker publishes the models; immutable,
//! shared with every session; input only does exact lookups.

use crate::typing::Languages;
use crate::typing::word::lookup;

/// A word counts for each language whose cost for it is within this many
/// nats of its cheapest language (about 3.6 times as likely): common
/// English words also occur in the Swedish forum text, rarely, and a word
/// common in both counts for both.
const KNOWN_IN_MARGIN: f64 = 1.3;

/// What a spelling on a word list without counts (English's) costs: about
/// a word just past the model's commonest 100,000.
const UNCOUNTED_COST: f64 = 0.92 + 135.0 * 0.125;

pub struct LanguageEvidence {
    languages: Languages,
}

impl std::fmt::Debug for LanguageEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LanguageEvidence")
            .field("languages", &self.languages())
            .finish()
    }
}

/// Bounded existing-editor evidence, independent of the model's sentence
/// window. Punctuation at word edges is not language evidence; internal
/// code/URL punctuation and incomplete apostrophes remain excluded.
pub(crate) fn context_words(text: &str, caps_lock: bool) -> Vec<&str> {
    let mut words: Vec<_> = text
        .split_whitespace()
        .rev()
        .take(8)
        .map(|word| {
            word.trim_matches(|c| {
                matches!(
                    c,
                    ',' | ';'
                        | ':'
                        | '.'
                        | '!'
                        | '?'
                        | '"'
                        | '“'
                        | '”'
                        | '«'
                        | '»'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '{'
                        | '}'
                )
            })
        })
        .filter(|word| {
            super::policy::is_wordlike(word)
                && !super::policy::is_protected_with_caps(word, caps_lock)
                && !word.ends_with(['\'', '’'])
        })
        .collect();
    words.reverse();
    words
}

impl LanguageEvidence {
    /// Evidence from the loaded typing models (their weights play no part).
    pub fn new(languages: &Languages) -> LanguageEvidence {
        LanguageEvidence {
            languages: languages.clone(),
        }
    }

    pub fn languages(&self) -> Vec<&str> {
        self.languages.names()
    }

    pub(crate) fn conversions(&self) -> &crate::typing::conversion::Dictionaries {
        &self.languages.conversions
    }

    /// The languages `word` is evidence for: those whose model or word list
    /// has it at a cost within `KNOWN_IN_MARGIN` of the cheapest.
    pub fn known_in(&self, word: &str) -> Vec<String> {
        let lower = lookup(&word.to_lowercase());
        let costs: Vec<(&str, f64)> = self
            .languages
            .models()
            .filter_map(|m| {
                let cost = match m.index(&lower) {
                    Some(i) => Some(m.language_cost(-1, i)),
                    None => m
                        .valid_cost(&lower)
                        .or_else(|| m.valid_literal(&lower).then_some(UNCOUNTED_COST)),
                };
                cost.map(|c| (m.language(), c))
            })
            .collect();
        let best = costs.iter().map(|(_, c)| *c).fold(f64::INFINITY, f64::min);
        costs
            .into_iter()
            .filter(|(_, c)| *c <= best + KNOWN_IN_MARGIN)
            .map(|(l, _)| l.to_string())
            .collect()
    }
}
