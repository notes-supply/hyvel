//! Typing core ported from hex's Android keyboard (<https://github.com/anomalyco/hex>
//! at b174c41f, MIT, Copyright (c) 2026 Christopher Langton and the hex
//! authors; `licenses/hex-MIT.txt`), made bilingual. The session's
//! suggestion worker reads each word with it ([`query`]).
//!
//! - [`model`]: HXTM v3 models and their sidecars (`TypingModel.kt`,
//!   `Capitals.kt`, `NeverSuggest.kt`).
//! - [`decoder`]: the touch Gaussian, beam search, margins, missed-space
//!   splits and joins (`SpatialDecoder.kt`).
//! - [`word`]: the word being typed and the one a space just finished:
//!   corrections, retroactive revisions and joins, the strip, next words
//!   (`TypingWord.kt`, `ContextWords.kt`, `EnglishFixes.kt`).
//! - [`query`]: one suggestion request of Hyvel's session, read on the
//!   worker.
//! - [`adaptive`]: what typing teaches: your own key centres and the
//!   corrections you undo (`AdaptiveTouch*.kt`).
//!
//! Automatic mode reads each word against all participating models. Each language has a weight (from Hyvel's language
//! evidence, [`weights_for`]); its penalty is `ln(max weight / weight)`
//! nats, added to every word's language-model cost in that language before
//! hex's language-model weight (1.5 English, 1.25 others) multiplies it. The
//! likeliest language pays nothing, so a single language decodes exactly as
//! hex does, and a language of weight 0 takes no part.

pub mod adaptive;
pub(crate) mod conversion;
pub mod decoder;
mod english;
mod kana;
pub mod model;
pub mod orthography;
mod pinyin;
pub mod profiles;
pub mod query;
mod regional;
mod romaji;
pub mod swipe;
mod user;
pub mod word;

use std::sync::Arc;

pub use decoder::{Decision, KeyGrid, KeyPoint, KeyRect, Reading};
pub use model::{ModelFiles, TypingModel};
pub use user::UserWords;
pub use word::{Correction, Kind, Suggestion, TypingWord};

use crate::predict::LangMode;

/// Whether a period after `word` ends an abbreviation ("etc", "e.g"),
/// which a period never corrects.
pub fn is_abbreviation(word: &str) -> bool {
    english::is_abbreviation(&word.to_lowercase())
}

/// Longest word the decoder reads.
pub const MAX_LENGTH: usize = 32;

/// A key as the typing core reads taps against it: the character it types
/// (lowercase; 32 for the space bar, negative for other keys) and its
/// rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: i32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The coordinate of a letter typed without a tap.
pub const NOT_A_COORDINATE: i32 = -1;

/// Bits of evidence at full confidence in automatic mode, as the current
/// predictor's `weights::LANG_BIAS`.
const AUTO_BIAS_BITS: f64 = 2.0;

/// Only selected languages participate. Evidence costs the less likely
/// language up to two bits, without suppressing a change of language.
pub fn weights_for(mode: &LangMode) -> Vec<(&'static str, f64)> {
    match mode {
        LangMode::Single(code) => vec![(profiles::model(code).unwrap_or(code), 1.0)],
        LangMode::Auto(group) => {
            let best = group.iter().map(|m| m.confidence).fold(0.0, f32::max);
            let k = AUTO_BIAS_BITS * std::f64::consts::LN_2;
            group
                .iter()
                .map(|m| (m.model, (-k * f64::from(best - m.confidence)).exp()))
                .collect()
        }
    }
}

pub use profiles::language;

/// The original pair used by the bilingual benchmark and offline tools.
pub fn load_dir(dir: &std::path::Path) -> Result<Languages, String> {
    load_selected(
        dir,
        [
            "en",
            if dir.join("sv.hextm").exists() {
                "sv"
            } else {
                ""
            },
        ],
    )
}

/// Android only keeps the user's selected models resident.
pub fn load_selected<'a>(
    dir: &std::path::Path,
    codes: impl IntoIterator<Item = &'a str>,
) -> Result<Languages, String> {
    let mut models = Vec::new();
    let mut conversions = conversion::Dictionaries::default();
    for code in codes.into_iter().filter(|c| !c.is_empty()) {
        let profile = profiles::lookup(code).ok_or("Unknown typing language")?;
        let Some(lang) = profile.model else {
            conversions.load(dir, code)?;
            continue;
        };
        if models
            .iter()
            .any(|m: &Arc<TypingModel>| m.language() == lang)
        {
            continue;
        }
        let files = ModelFiles::read_dir(dir, lang)?;
        models.push(Arc::new(TypingModel::new(lang, files)?));
    }
    Ok(Languages {
        conversions,
        ..Languages::new(models)
    })
}

/// Keep the model indices stable for the lifetime of a word. Recompute
/// the ranking only when weights change, never for individual candidates.
#[derive(Clone, Default)]
pub struct Languages {
    list: Vec<Arc<TypingModel>>,
    order: Vec<(usize, f64)>,
    pub(crate) conversions: conversion::Dictionaries,
}

impl Languages {
    /// Each model starts equally likely, in the supplied order.
    pub fn new(models: impl IntoIterator<Item = Arc<TypingModel>>) -> Languages {
        let list: Vec<_> = models.into_iter().collect();
        Self {
            order: (0..list.len()).map(|i| (i, 0.0)).collect(),
            list,
            conversions: conversion::Dictionaries::default(),
        }
    }

    /// The word reader builds tap scores per model. Keep a single-keyboard
    /// request just as small when other keyboards are on the globe.
    fn for_request(&self, weights: &[(&str, f64)]) -> Self {
        let mut selected = Self::new(
            weights
                .iter()
                .filter_map(|(name, _)| self.list.iter().find(|m| m.language() == *name).cloned()),
        );
        selected.weigh(weights);
        selected
    }

    /// Drop inactive and not-yet-loaded models. Ties follow globe order,
    /// even when the user has reordered an existing set of dictionaries.
    pub fn weigh(&mut self, weights: &[(&str, f64)]) {
        self.order.clear();
        for &(name, weight) in weights {
            if weight > 0.0
                && weight.is_finite()
                && let Some(i) = self.list.iter().position(|m| m.language() == name)
                && !self.order.iter().any(|&(j, _)| j == i)
            {
                self.order.push((i, weight));
            }
        }
        self.order.sort_by(|a, b| b.1.total_cmp(&a.1));
        if let Some(&(_, best)) = self.order.first() {
            for (_, weight) in &mut self.order {
                *weight = (best / *weight).ln();
            }
        }
    }

    /// The loaded languages' names, in load order.
    pub fn names(&self) -> Vec<&str> {
        self.models().map(TypingModel::language).collect()
    }

    /// Every loaded model, in load order, whatever its weight.
    pub fn models(&self) -> impl Iterator<Item = &TypingModel> {
        self.list.iter().map(AsRef::as_ref)
    }

    /// Likeliest first, with each model's index and penalty in nats.
    pub(crate) fn active(&self) -> impl Iterator<Item = (usize, &TypingModel, f64)> {
        self.order
            .iter()
            .map(|&(i, penalty)| (i, &*self.list[i], penalty))
    }
}

#[cfg(test)]
mod tests;
