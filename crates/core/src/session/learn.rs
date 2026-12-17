//! What typing teaches ([`crate::typing::adaptive`]): where letters were
//! tapped in words that stood (adaptive touch), corrections undone (twice
//! undone, no longer made), and a word kept after its correction was undone
//! (it becomes one of your words). Only in ordinary text fields, never
//! private ones. Each type of learning has its own switch under Typing.

use std::sync::{Arc, Mutex, MutexGuard};

use super::Session;
use crate::action::Action;
use crate::effect::Effect;
use crate::predict::personal::VocabOp;
use crate::typing::KeyGrid;
use crate::typing::adaptive::{End, Learning, Plane};

/// Of the text before the cursor right after an undone correction, what
/// the next word must still follow for the word put back to be kept.
const ANCHOR_CHARS: usize = 48;

pub(super) struct Spelling {
    word: String,
    locale: Option<&'static str>,
}

impl Session {
    /// Revoke pending Android writes independently of local learning. Enabling
    /// never reaches back into an earlier composition or correction.
    pub(super) fn cancel_sharing(&mut self) {
        if let Some(c) = self.editor.as_mut().and_then(|e| e.composing.as_mut()) {
            c.share = false;
        }
        if let Some(w) = &mut self.fix_learnable {
            w.locale = None;
        }
        if let Some((w, _)) = &mut self.kept {
            w.locale = None;
        }
    }

    pub(super) fn sharing_allowed(&self) -> bool {
        self.cfg.android_dictionary
            && self.cfg.share_dictionary
            && self.cfg.learn_words
            && self.learning_allowed()
            && self.editor.as_ref().is_some_and(|e| !e.profile.search)
    }

    fn spelling(&self, typed: &str, before: Option<&str>, share: bool) -> Spelling {
        let sentence_capital = before.is_some_and(crate::typing::word::starts_sentence)
            && typed.chars().skip(1).all(|c| !c.is_uppercase());
        let mut c = typed.chars();
        let word: String = match c.next() {
            Some(f) if sentence_capital => f.to_lowercase().chain(c).collect(),
            _ => typed.to_string(),
        };
        let locale = (share
            && self.sharing_allowed()
            && crate::typing::UserWords::valid(&word)
            && word.starts_with(char::is_alphabetic)
            && word.ends_with(char::is_alphabetic)
            && !self.is_suppressed(&word))
        .then(|| {
            self.language_evidence
                .as_ref()?
                .dictionary_locale(&self.language, &word)
        })
        .flatten();
        Spelling { word, locale }
    }

    fn share_spelling(&self, spelling: &Spelling, fx: &mut Vec<Effect>) {
        if let Some(locale) = spelling.locale
            && self.sharing_allowed()
            && !self.is_suppressed(&spelling.word)
        {
            fx.push(Effect::ShareWord {
                word: spelling.word.replace('’', "'"),
                language: locale.into(),
            });
        }
    }

    pub(super) fn share_pick(&self, typed: &str, before: Option<&str>, fx: &mut Vec<Effect>) {
        self.share_spelling(&self.spelling(typed, before, true), fx);
    }

    /// Learn into the process's store (the host's) instead of this
    /// session's own.
    pub fn share_learning(&mut self, learning: Arc<Mutex<Learning>>) {
        self.learning = learning;
    }

    pub(crate) fn learning(&self) -> MutexGuard<'_, Learning> {
        self.learning.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The letters layer as adaptive touch reads taps on it.
    pub(super) fn update_plane(&mut self) {
        let mut seen = Vec::new();
        let mut twice = Vec::new();
        for key in self
            .layers
            .first()
            .into_iter()
            .flat_map(|l| l.rows.iter().flatten())
        {
            if let Action::Text(t) = &key.tap
                && let Some(c) = t.chars().next().filter(|_| t.chars().count() == 1)
            {
                let c = c.to_lowercase().next().unwrap_or(c);
                if seen.contains(&c) {
                    twice.push(c);
                }
                seen.push(c);
            }
        }
        self.typing_plane = match (&self.typing_keys, &self.typing_grid) {
            (Some(keys), Some(grid)) => Plane::new(keys, grid, &twice).map(Arc::new),
            _ => None,
        };
    }

    /// Adaptive touch's centres for the next request, once in use.
    pub(super) fn personal_grid(&self) -> Option<Arc<KeyGrid>> {
        let (plane, grid) = (self.typing_plane.as_ref()?, self.typing_grid.as_ref()?);
        self.cfg
            .learn_touch
            .then(|| self.learning().touch.personal(plane, grid))
            .flatten()
    }

    /// A word ended (a separator, a pick): `typed` with its taps, after
    /// `before`. It may confirm a word kept after an undo, and teaches
    /// adaptive touch once the next word shows it stood.
    pub(super) fn word_ended(
        &mut self,
        typed: &str,
        touches: &[(i32, i32)],
        end: Option<End>,
        before: Option<&str>,
        fx: &mut Vec<Effect>,
    ) {
        if let Some((spelling, anchor)) = self.kept.take()
            && before.is_some_and(|b| b.ends_with(&anchor))
            && self.cfg.learn_words
            && self.learning_allowed()
        {
            self.share_spelling(&spelling, fx);
            self.push_vocab_op(VocabOp::Accept {
                word: spelling.word,
            });
            self.schedule_persist(fx);
        }
        let plane = self.typing_plane.clone();
        let mut l = self.learning();
        match (end, before, plane) {
            (Some(end), Some(before), Some(plane))
                if self.cfg.learn_touch && self.learning_allowed() =>
            {
                if l.touch.finish(&plane, typed, touches, end, before) {
                    l.save_changed();
                }
            }
            _ => l.touch.forget(),
        }
    }

    /// Delete took the letter at `index` of the word being typed.
    pub(super) fn letter_erased(
        &mut self,
        index: usize,
        letter: Option<&str>,
        at: Option<(i32, i32)>,
    ) {
        let mut l = self.learning();
        match letter
            .and_then(|t| t.chars().next())
            .filter(|c| c.is_alphabetic())
        {
            Some(c) => {
                let at = at.filter(|p| p.0 >= 0 && p.1 >= 0);
                let c = c.to_lowercase().next().unwrap_or(c);
                l.touch
                    .erased(index, c, at.map(|p| (f64::from(p.0), f64::from(p.1))));
            }
            None => l.touch.forget(),
        }
    }

    /// The last correction made, of `typed` (one word, typed after
    /// `before`), may teach its word if it is undone and the word kept.
    pub(super) fn correction_made(
        &mut self,
        typed: &str,
        learnable: bool,
        before: Option<&str>,
        share: bool,
    ) {
        self.fix_learnable = learnable.then(|| self.spelling(typed, before, share));
    }

    /// The correction of `typed` that put in `inserted` (with its
    /// separator) was undone: the pair counts toward blocking, adaptive
    /// touch takes what was typed as meant, and the word put back is kept if
    /// the next word ends with nothing changed before it.
    pub(super) fn correction_undone(&mut self, typed: &str, inserted: &str, speed: f32) {
        let learns = self.cfg.learn_words && self.learning_allowed();
        let learnable = self.fix_learnable.take();
        {
            let mut l = self.learning();
            l.touch.undone();
            let replacement = inserted.trim_end_matches(|c: char| !c.is_alphanumeric());
            if learns {
                l.rejections.undone(typed, replacement);
            }
            let tuned = self.fast_taps_allowed() && l.tune(typed, replacement, -speed);
            if learns || tuned {
                l.save();
            }
        }
        let anchor = self
            .editor
            .as_ref()
            .and_then(|e| e.before.as_deref())
            .map(|b| {
                let skip = b.chars().count().saturating_sub(ANCHOR_CHARS);
                b.chars().skip(skip).collect::<String>()
            });
        self.kept = learnable
            .filter(|w| learns && w.word.to_lowercase() == typed.to_lowercase())
            .zip(anchor);
    }

    /// A fix undone twice is no longer made.
    pub(super) fn fix_blocked(&self, original: &str, replacement: &str) -> bool {
        self.cfg.learn_words && self.learning().rejections.blocks(original, replacement)
    }
}
