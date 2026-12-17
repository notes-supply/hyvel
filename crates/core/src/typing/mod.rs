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
//! Bilingual: hex reads one language. Here every word is read against each
//! loaded model at once. Each language has a weight (from Hyvel's language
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
pub fn weights_for(mode: LangMode, second_bias: f32) -> Vec<(&'static str, f64)> {
    let base = |c: &'static str| profiles::model(c).unwrap_or(c);
    match mode {
        LangMode::Single(code) => vec![(base(code), 1.0)],
        LangMode::Auto(first, second) => {
            let b = f64::from(second_bias.clamp(-1.0, 1.0));
            let k = AUTO_BIAS_BITS * std::f64::consts::LN_2;
            vec![
                (base(first), (-k * b.max(0.0)).exp()),
                (base(second), (-k * (-b).max(0.0)).exp()),
            ]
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
pub fn load_selected(dir: &std::path::Path, codes: [&str; 2]) -> Result<Languages, String> {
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

/// One loaded language and its current weight.
#[derive(Clone)]
pub struct Language {
    pub model: Arc<TypingModel>,
    weight: f64,
    penalty: f64,
}

/// The loaded languages with their weights.
#[derive(Clone, Default)]
pub struct Languages {
    list: Vec<Language>,
    pub(crate) conversions: conversion::Dictionaries,
}

impl Languages {
    /// `models`, each with weight 1 until [`Languages::weigh`].
    pub fn new(models: impl IntoIterator<Item = Arc<TypingModel>>) -> Languages {
        let mut l = Languages {
            conversions: conversion::Dictionaries::default(),
            list: models
                .into_iter()
                .map(|model| Language {
                    model,
                    weight: 1.0,
                    penalty: 0.0,
                })
                .collect(),
        };
        l.update_penalties();
        l
    }

    /// Zero unselected languages, including models pending replacement.
    pub fn weigh(&mut self, weights: &[(&str, f64)]) {
        for l in &mut self.list {
            l.weight = weights
                .iter()
                .find(|(name, _)| *name == l.model.language())
                .map_or(0.0, |(_, w)| w.max(0.0));
        }
        self.update_penalties();
    }

    fn update_penalties(&mut self) {
        let max = self.list.iter().map(|l| l.weight).fold(0.0, f64::max);
        for l in &mut self.list {
            l.penalty = if l.weight > 0.0 && max > 0.0 {
                (max / l.weight).ln()
            } else {
                f64::INFINITY
            };
        }
    }

    /// The loaded languages' names, in load order.
    pub fn names(&self) -> Vec<&str> {
        self.list.iter().map(|l| l.model.language()).collect()
    }

    /// Every loaded model, in load order, whatever its weight.
    pub fn models(&self) -> impl Iterator<Item = &TypingModel> {
        self.list.iter().map(|l| &*l.model)
    }

    /// The languages taking part, likeliest first, with their position in
    /// load order and penalty.
    pub(crate) fn active(&self) -> impl Iterator<Item = (usize, &TypingModel, f64)> {
        let mut order: Vec<usize> = (0..self.list.len())
            .filter(|&i| self.list[i].penalty.is_finite())
            .collect();
        order.sort_by(|&a, &b| self.list[a].penalty.total_cmp(&self.list[b].penalty));
        order
            .into_iter()
            .map(|i| (i, &*self.list[i].model, self.list[i].penalty))
    }
}

#[cfg(test)]
mod tests;
