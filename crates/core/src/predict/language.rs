//! The session's language evidence: which languages a committed word
//! belongs to, read from the typing core's models (each word's cost in each
//! language). Built when the load worker publishes the models; immutable,
//! shared with every session; input only does exact lookups.

use crate::config::Config;
use crate::typing::word::lookup;
use crate::typing::{Languages, profiles};
use std::sync::Arc;

/// A request takes one immutable snapshot of the mode and its evidence.
/// A field or language change can then reset the session independently.
#[derive(Clone, Debug, PartialEq)]
pub enum LangMode {
    Single(&'static str),
    Auto(Arc<[WeightedLanguage]>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeightedLanguage {
    pub code: &'static str,
    pub model: &'static str,
    pub(crate) confidence: f32,
}

impl LangMode {
    pub(crate) fn codes(&self) -> impl Iterator<Item = &'static str> {
        let rest = match self {
            Self::Auto(group) => &group[1..],
            Self::Single(_) => &[],
        };
        std::iter::once(self.layout()).chain(rest.iter().map(|l| l.code))
    }

    pub fn initial(cfg: &Config) -> Self {
        Self::select(cfg, &cfg.language).unwrap_or_else(|| Self::first(cfg))
    }

    fn first(cfg: &Config) -> Self {
        Self::Single(
            cfg.languages
                .first()
                .and_then(|c| profiles::language(c))
                .unwrap_or("en"),
        )
    }

    pub(crate) fn select(cfg: &Config, name: &str) -> Option<Self> {
        if name == "auto" {
            let group: Vec<_> = cfg
                .automatic_languages()
                .map(|(code, model)| WeightedLanguage {
                    code,
                    model,
                    confidence: 0.0,
                })
                .collect();
            return (group.len() > 1).then(|| Self::Auto(group.into()));
        }
        cfg.languages
            .iter()
            .find(|c| *c == name)
            .and_then(|code| profiles::language(code))
            .map(Self::Single)
    }

    pub(crate) fn next(&self, cfg: &Config) -> Self {
        if let Self::Single(current) = self {
            if let Some(i) = cfg.languages.iter().position(|c| c == current)
                && let Some(code) = cfg.languages.get(i + 1)
                && let Some(code) = profiles::language(code)
            {
                return Self::Single(code);
            }
            if let Some(auto) = Self::select(cfg, "auto") {
                return auto;
            }
        }
        Self::first(cfg)
    }

    pub fn layout(&self) -> &'static str {
        match self {
            Self::Auto(group) => group[0].code,
            Self::Single(code) => code,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Auto(_) => "auto",
            Self::Single(code) => code,
        }
    }

    pub(crate) fn reset_evidence(&mut self) {
        if let Self::Auto(group) = self {
            for entry in Arc::make_mut(group) {
                entry.confidence = 0.0;
            }
        }
    }

    /// Only unambiguous words shift the balance. With two models the
    /// difference follows the original 0.8 × old bias ± 0.2 estimator.
    pub(crate) fn observe(&mut self, known_in: &[String]) {
        if let Self::Auto(group) = self
            && let [known] = known_in
            && group.iter().any(|entry| entry.model == known)
        {
            for entry in Arc::make_mut(group) {
                entry.confidence *= 0.8;
                if entry.model == known {
                    entry.confidence = (entry.confidence + 0.2).min(1.0);
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn bilingual(bias: f32) -> Self {
        let mut mode = Self::initial(&Config::default());
        if let Self::Auto(group) = &mut mode {
            let entries = Arc::make_mut(group);
            entries[0].confidence = (-bias).max(0.0);
            entries[1].confidence = bias.max(0.0);
        }
        mode
    }
}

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
                        | '‹'
                        | '›'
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

    /// An unknown word supplies no evidence of its own. Prefer the most
    /// likely active keyboard that can spell it, breaking ties in globe order.
    pub(crate) fn dictionary_locale(&self, mode: &LangMode, word: &str) -> Option<&'static str> {
        let lower = lookup(&word.to_lowercase());
        let fits = |code: &str| {
            let model = profiles::model(code);
            self.languages
                .models()
                .any(|m| Some(m.language()) == model && lower.chars().all(|c| m.code(c) != 0))
        };
        match mode {
            LangMode::Single(code) => fits(code).then_some(*code),
            LangMode::Auto(group) => group
                .iter()
                .rev()
                .filter(|l| fits(l.code))
                .max_by(|a, b| a.confidence.total_cmp(&b.confidence))
                .map(|l| l.code),
        }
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
