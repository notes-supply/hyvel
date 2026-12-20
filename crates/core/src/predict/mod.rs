//! The process-wide predictor: the personal vocabulary and the user's
//! words as the typing core reads them, and the suggestion worker's one
//! call ([`Predictor::suggest`]). Runs on a worker thread, never on the
//! typing path; results carry the composing text they were computed for
//! and are applied only if still current.

pub mod browse;
pub mod dictionary;
pub mod language;
pub mod personal;
pub mod policy;

use crate::typing::UserWords;
use dictionary::Dictionary;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;

use personal::Personal;

pub const DEV_VOCAB: &str = include_str!("../../data/dev-vocab.txt");

pub use language::LangMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Typed,
    Shortcut,
    Correction,
    Completion,
    /// Ordered with other pack results. Hosts see an ordinary completion.
    #[serde(rename = "completion")]
    Pack,
    /// Same pack and match quality as the preceding visible choice.
    #[serde(rename = "completion")]
    PackTie,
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
    pub(crate) fn primary_correction(&self) -> Option<usize> {
        self.autocorrect.or_else(|| {
            let first = self.candidates.get(1)?;
            (first.kind == Kind::Correction
                && first.text.contains(['\'', '’'])
                && first
                    .text
                    .replace(['\'', '’'], "")
                    .eq_ignore_ascii_case(&self.typed))
            .then_some(1)
        })
    }

    pub(crate) fn is_shortcut(&self) -> bool {
        self.candidates
            .get(1)
            .is_some_and(|c| c.kind == Kind::Shortcut)
    }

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

#[derive(Debug)]
struct CachedWords {
    revision: u64,
    languages: Vec<&'static str>,
    words: Arc<UserWords>,
}

type UserCache = Mutex<Option<CachedWords>>;

#[derive(Default)]
pub struct Predictor {
    pub personal: Personal,
    dev: HashMap<String, String>,
    /// The user's words as the typing core reads them, for one revision of
    /// the personal vocabulary (rebuilt when it changes).
    typing_user: UserCache,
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
            typing_user: UserCache::default(),
        }
    }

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
        models
            .filter(|_| crate::typing::profiles::model(q.mode.layout()).is_some())
            .map_or_else(
                || {
                    let mut p = Prediction::typed_only(&q.typed);
                    let words = q
                        .dictionary
                        .as_deref()
                        .map(|d| self.typing_user_words(&q.mode, Some(d)));
                    if let Some(words) = &words {
                        p.typed_known = words.owns(&q.typed);
                        if q.typed.chars().count() >= 2 {
                            p.candidates.extend(
                                words
                                    .completions(&q.typed)
                                    .into_iter()
                                    .filter(|s| !self.personal.is_suppressed(s))
                                    .take(3)
                                    .map(|s| Candidate {
                                        text: s.into(),
                                        kind: Kind::Completion,
                                        score: 0.0,
                                        cost: 0.0,
                                    }),
                            );
                        }
                    }
                    crate::packs::matches(&q.word_packs, &q.typed, before, &self.personal).offer(
                        &mut p,
                        c.caps_locked,
                        &self.personal,
                        |text| words.as_ref().is_some_and(|w| w.owns(text)),
                    );
                    p
                },
                |models| {
                    crate::typing::query::read(
                        models,
                        self.typing_user_words(&q.mode, q.dictionary.as_deref()),
                        &self.personal,
                        &crate::typing::query::Request {
                            typed: &q.typed,
                            before,
                            touches: &c.touches,
                            fast: c.fast,
                            grid: c.grid.as_deref(),
                            personal: c.personal.clone(),
                            mode: &q.mode,
                            correct: q.allow_autocorrect,
                            rejected: &q.rejected,
                            previous: c.previous.as_deref(),
                            capitalize: c.capitalize,
                            word_packs: &q.word_packs,
                            caps_locked: c.caps_locked,
                            max_candidates: 5,
                        },
                    )
                },
            )
    }

    /// Keep Android's merged lexicon with the snapshot. No global cache or
    /// private session retains its words when the provider changes.
    pub fn typing_user_words(
        &self,
        mode: &LangMode,
        dictionary: Option<&Dictionary>,
    ) -> Arc<UserWords> {
        let revision = self.personal.native_revision();
        let mut cache = dictionary
            .map_or(&self.typing_user, |d| &d.cache)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = &*cache
            && c.revision == revision
            && (dictionary.is_none() || mode.codes().eq(c.languages.iter().copied()))
        {
            return c.words.clone();
        }
        let local = self.personal.preferred.values().map(String::as_str).chain(
            self.personal
                .accepted
                .values()
                .filter(|a| a.has_dictionary_authority())
                .map(|a| a.display.as_str()),
        );
        let system = dictionary.into_iter().flat_map(|d| d.words(mode));
        let predictive =
            dictionary.is_none() || crate::typing::profiles::model(mode.layout()).is_some();
        let dev = self.dev.values().filter(|_| predictive).map(String::as_str);
        let words = Arc::new(UserWords::new(local.chain(system).chain(dev)));
        *cache = Some(CachedWords {
            revision,
            languages: mode.codes().collect(),
            words: words.clone(),
        });
        words
    }
}
