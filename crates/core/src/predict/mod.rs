//! The process-wide predictor: the personal vocabulary and the user's
//! words as the typing core reads them, and the suggestion worker's one
//! call ([`Predictor::suggest`]). Runs on a worker thread, never on the
//! typing path; results carry the composing text they were computed for
//! and are applied only if still current.

pub mod browse;
pub mod language;
pub mod personal;
pub mod policy;

use std::collections::HashMap;

use serde::Serialize;

use personal::Personal;

pub const DEV_VOCAB: &str = include_str!("../../data/dev-vocab.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LangMode {
    Auto(&'static str, &'static str),
    Single(&'static str),
}

impl LangMode {
    pub fn layout(self) -> &'static str {
        match self {
            Self::Auto(first, _) | Self::Single(first) => first,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto(..) => "auto",
            Self::Single(code) => code,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Typed,
    Correction,
    Completion,
    /// A next word, offered with nothing typed.
    Prediction,
    /// Number of bytes consumed from the start of the displayed reading.
    Conversion(usize),
    /// Explicit script choice, such as katakana or the original romaji.
    Script,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Candidate {
    pub text: String,
    pub kind: Kind,
    #[serde(skip)]
    pub score: f32,
    #[serde(skip)]
    pub cost: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Prediction {
    pub typed: String,
    /// A dictionary has the typed word, or it is never suggested: either
    /// way it is never learned.
    pub typed_known: bool,
    pub candidates: Vec<Candidate>,
    /// Index into `candidates` of a correction that may be applied
    /// automatically on the next separator.
    pub autocorrect: Option<usize>,
    /// The languages whose models know the typed word.
    pub known_in: Vec<String>,
    /// What a space or closing mark after the word puts in (the typing
    /// core's `finish`): the word's own fix, or the word before revised or
    /// joined to it (`original` then spans both). `None`: kept as typed.
    #[serde(skip)]
    pub fix: Option<crate::typing::Correction>,
    /// What the typing core read, for the personal dataset.
    #[serde(skip)]
    pub decoded: Option<crate::dataset::Decoded>,
}

impl Prediction {
    /// `typed` with no candidates (nothing to suggest), or nothing at all
    /// for next words.
    pub fn typed_only(typed: &str) -> Prediction {
        Prediction {
            typed: typed.to_string(),
            typed_known: false,
            candidates: if typed.is_empty() {
                Vec::new()
            } else {
                vec![Candidate {
                    text: typed.to_string(),
                    kind: Kind::Typed,
                    score: f32::MAX,
                    cost: 0.0,
                }]
            },
            autocorrect: None,
            known_in: Vec::new(),
            fix: None,
            decoded: None,
        }
    }
}

#[derive(Default)]
pub struct Predictor {
    pub personal: Personal,
    dev: HashMap<String, String>,
    /// The user's words as the typing core reads them, for one revision of
    /// the personal vocabulary (rebuilt when it changes).
    typing_user: std::sync::Mutex<Option<(u64, std::sync::Arc<crate::typing::UserWords>)>>,
}

impl Predictor {
    pub fn new() -> Predictor {
        let dev = DEV_VOCAB
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|w| (w.to_lowercase(), w.to_string()))
            .collect();
        Predictor {
            personal: Personal::new(),
            dev,
            typing_user: std::sync::Mutex::new(None),
        }
    }

    /// The session's suggestion request read by the typing core (the
    /// suggestion worker's one call). Without models (not loaded yet, or
    /// failed): the typed word alone, never a correction.
    pub fn suggest(
        &self,
        models: Option<&crate::typing::Languages>,
        q: &crate::session::SuggestQuery,
    ) -> Prediction {
        let c = &q.extra;
        if let Some(raw) = &c.conversion_keys {
            return models.map_or_else(
                || {
                    crate::typing::conversion::Dictionaries::default().predict(
                        q.mode.layout(),
                        &q.typed,
                        raw,
                    )
                },
                |m| m.conversions.predict(q.mode.layout(), &q.typed, raw),
            );
        }
        let before = c.before.as_deref().unwrap_or("");
        let mut result = models
            .filter(|_| crate::typing::profiles::model(q.mode.layout()).is_some())
            .map_or_else(
                || Prediction::typed_only(&q.typed),
                |models| {
                    crate::typing::query::read(
                        models,
                        self.typing_user_words(),
                        &self.personal,
                        &crate::typing::query::Request {
                            typed: &q.typed,
                            before,
                            touches: &c.touches,
                            fast: c.fast,
                            grid: c.grid.as_deref(),
                            personal: c.personal.clone(),
                            mode: q.mode,
                            second_bias: q.second_bias,
                            correct: q.allow_autocorrect,
                            rejected: &q.rejected,
                            previous: c.previous.as_deref(),
                            capitalize: c.capitalize,
                            max_candidates: 5,
                        },
                    )
                },
            );
        if !q.word_packs.is_empty() && !q.typed.is_empty() {
            crate::packs::offer(&mut result, &q.word_packs, before, &self.personal);
        }
        result
    }

    /// [`Predictor::user_words`] for the typing core (taps and swipes),
    /// cached per revision of the personal vocabulary.
    pub fn typing_user_words(&self) -> std::sync::Arc<crate::typing::UserWords> {
        let revision = self.personal.native_revision();
        let mut cache = self
            .typing_user
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &*cache {
            Some((r, words)) if *r == revision => words.clone(),
            _ => {
                let words = std::sync::Arc::new(crate::typing::UserWords::new(self.user_words()));
                *cache = Some((revision, words.clone()));
                words
            }
        }
    }

    /// Words the user saved or prefers, and the developer vocabulary.
    pub fn user_words(&self) -> Vec<String> {
        self.personal
            .accepted
            .values()
            .filter(|a| a.has_dictionary_authority())
            .map(|a| a.display.clone())
            .chain(self.personal.preferred.values().cloned())
            .chain(self.dev.values().cloned())
            .collect()
    }
}
