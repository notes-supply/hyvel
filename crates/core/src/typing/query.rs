//! Hyvel's suggestion request read by the typing core, on the suggestion
//! worker: the session's snapshot of one word (its letters, where each was
//! tapped, the key grid, the text before it, the word a space finished
//! before it) goes in; the strip and what a space or closing mark puts in
//! come out as a [`Prediction`].
//!
//! The session owns everything between requests (the editor, composing,
//! undo, the word a space finished); this reads one request afresh, so a
//! late or superseded request changes nothing.

use std::sync::Arc;

use super::decoder::{KeyGrid, KeyPoint};
use super::user::UserWords;
use super::word::{Correction, TypingWord};
use super::{Languages, weights_for};
use crate::predict::personal::Personal;
use crate::predict::{Candidate, Kind, LangMode, Prediction};

/// The word a space finished, as the session keeps it for the next word
/// (what hex's `TypingWord` remembers): the text before it, the word as
/// typed with one tap per letter on `grid`, what the space did and where
/// it was tapped. It counts only while the text before the next word is
/// still what the space left ([`TypingWord::reset`] checks).
#[derive(Clone, Debug)]
pub struct Finished {
    pub before: String,
    pub typed: String,
    /// One point per letter of `typed` (pixels of `grid`); a letter with no
    /// tap (`NOT_A_COORDINATE`) keeps the word as it reads, without taps.
    pub taps: Vec<(i32, i32)>,
    pub fast: super::adaptive::FastTaps,
    pub grid: Option<Arc<KeyGrid>>,
    pub fix: Option<Correction>,
    pub space: Option<(i32, i32)>,
}

/// One suggestion request.
pub struct Request<'a> {
    /// The word being typed; empty: next words at the cursor.
    pub typed: &'a str,
    /// The text before the word (before the cursor for next words); empty
    /// when unknown.
    pub before: &'a str,
    /// Where each letter of `typed` was tapped (pixels of `grid`).
    pub touches: &'a [(i32, i32)],
    pub fast: super::adaptive::FastTaps,
    pub grid: Option<&'a KeyGrid>,
    /// `grid` with adaptive touch's centres, once they are in use.
    pub personal: Option<Arc<KeyGrid>>,
    pub mode: &'a LangMode,
    /// A space or closing mark may change the text here.
    pub correct: bool,
    /// Corrections the user reverted in this field: the text they restored
    /// (lowercase), never changed again.
    pub rejected: &'a [String],
    pub previous: Option<&'a Finished>,
    /// Next words take a capital (a sentence's start, or shift).
    pub capitalize: bool,
    pub word_packs: &'a [String],
    pub caps_locked: bool,
    pub max_candidates: usize,
}

fn point(p: (i32, i32)) -> Option<KeyPoint> {
    (p.0 >= 0 && p.1 >= 0).then(|| KeyPoint {
        x: f64::from(p.0),
        y: f64::from(p.1),
    })
}

/// `request` read against `languages`, with the user's own words (`user`)
/// and vocabulary choices (`personal`: suppressed words never appear, a
/// never-corrected word is never changed).
pub fn read(
    languages: &Languages,
    user: Arc<UserWords>,
    personal: &Personal,
    r: &Request,
) -> Prediction {
    let weights = weights_for(r.mode);
    let loaded = languages.names();
    // Languages the mode reads that have no model yet (during a change): their words are kept as typed.
    let missing: Vec<&str> = weights
        .iter()
        .filter(|(l, w)| *w > 0.0 && !loaded.contains(l))
        .map(|(l, _)| *l)
        .collect();
    let max_of = |set: &[&str]| {
        weights
            .iter()
            .filter(|(l, _)| set.contains(l))
            .map(|(_, w)| *w)
            .fold(0.0, f64::max)
    };
    let (max_loaded, max_missing) = (max_of(&loaded), max_of(&missing));
    // The mode favours a language whose model isn't loaded: its word is
    // likelier than any reading in the loaded ones, so none is applied.
    let elsewhere = max_missing > max_loaded;
    let langs = languages.for_request(&weights);
    let mut word = TypingWord::new(langs, user.clone());
    word.personal = r.personal.clone();
    // Suppressed under either apostrophe, any word of a reading.
    let suppressed = |text: &str| {
        text.split(' ').any(|w| {
            let lower = w.to_lowercase();
            personal.is_suppressed(&lower)
                || personal.is_suppressed(&lower.replace('\u{2019}', "'"))
                || personal.is_suppressed(&lower.replace('\'', "\u{2019}"))
        })
    };
    // A form the user prefers is shown for the word ("Don’t").
    let preferred = |text: String| personal.display(&text).unwrap_or(text);
    if r.typed.is_empty() {
        let candidates = word
            .predictions(r.before, Some(r.capitalize))
            .into_iter()
            .filter(|w| !suppressed(w))
            .take(r.max_candidates)
            .map(|text| Candidate {
                text: preferred(text),
                kind: Kind::Prediction,
                score: 0.0,
                cost: 0.0,
            })
            .collect();
        let mut p = Prediction {
            typed: String::new(),
            typed_known: false,
            candidates,
            autocorrect: None,
            known_in: Vec::new(),
            fix: None,
            decoded: None,
        };
        super::regional::localize(&mut p, r, personal, &user);
        return p;
    }
    if let Some(p) = r.previous
        && (r.rejected.is_empty() || !r.rejected.contains(&p.typed.to_lowercase()))
    {
        // Only a space near the letter row can join two words. Otherwise
        // revising the previous word needs its spelling alone.
        let space = p.space.and_then(point);
        let grid = p
            .grid
            .as_deref()
            .filter(|g| space.is_some_and(|s| g.row_cost(s.x, s.y) <= super::decoder::MERGE_REACH));
        let taps: Option<Vec<_>> = grid.and_then(|_| p.taps.iter().map(|&t| point(t)).collect());
        word.fast = p.fast;
        word.finished(
            &p.before,
            &p.typed,
            taps.as_deref().zip(grid),
            p.fix.as_ref(),
            space,
        );
    }
    word.reset(r.before);
    word.fast = r.fast;
    // A letter without a tap in a word whose other letters have one was
    // picked from a hold menu (å ä ö é): it is certain, and the rest are
    // still read. A word with no tap at all is read as typed.
    let tapped = r.touches.iter().any(|&t| point(t).is_some());
    for (i, c) in r.typed.chars().enumerate() {
        let mut buf = [0; 4];
        let text = c.encode_utf8(&mut buf);
        match (r.touches.get(i).copied().and_then(point), r.grid) {
            (Some(at), Some(grid)) => word.letter(text, at, grid),
            (None, Some(grid)) if tapped && c.is_alphabetic() => word.picked(text, grid),
            _ => word.explicit(text),
        }
    }
    // A word that doesn't start after a space or opening mark (a path, a
    // handle) is shown as typed and never changed (hex's `starts_word`).
    let reads = word.starts_word(r.before);
    let correct = r.correct && reads && !elsewhere;
    let packs = crate::packs::matches(r.word_packs, r.typed, r.before, personal);
    word.pack = packs.spelling;
    let mut p = if reads {
        word.prediction(correct, r.max_candidates)
    } else {
        Prediction {
            typed: r.typed.to_string(),
            typed_known: word.knows(r.typed),
            candidates: vec![Candidate {
                text: r.typed.to_string(),
                kind: Kind::Typed,
                score: 0.0,
                cost: 0.0,
            }],
            autocorrect: None,
            known_in: Vec::new(),
            fix: None,
            decoded: None,
        }
    };
    let fix = correct
        .then(|| word.correction())
        .flatten()
        .filter(|f| allowed(f, r, personal, &suppressed));
    let shown = p.autocorrect.map(|i| p.candidates[i].text.clone());
    p.candidates
        .retain(|c| c.kind == Kind::Typed || !suppressed(&c.text));
    for c in p.candidates.iter_mut().filter(|c| c.kind != Kind::Typed) {
        if Some(&c.text) != shown.as_ref() {
            c.text = preferred(std::mem::take(&mut c.text));
        }
    }
    // The strip marks what space puts in when it changes this word alone.
    p.autocorrect = fix
        .as_ref()
        .filter(|f| f.original == r.typed && shown.as_deref() == Some(f.replacement.as_str()))
        .and_then(|f| p.candidates.iter().position(|c| c.text == f.replacement));
    p.fix = fix;
    if reads {
        super::regional::localize(&mut p, r, personal, &user);
    }
    packs.offer(&mut p, r.caps_locked, personal, |s| word.familiar(s));
    p
}

/// Whether the session may apply `fix`: nothing in it suppressed, no
/// never-corrected word changed, and not a correction the user reverted.
fn allowed(
    fix: &Correction,
    r: &Request,
    personal: &Personal,
    suppressed: &dyn Fn(&str) -> bool,
) -> bool {
    let lower = |s: &str| s.to_lowercase().replace('\u{2019}', "'");
    let original = lower(&fix.original);
    if r.rejected
        .iter()
        .any(|x| lower(x) == original || lower(x) == lower(r.typed))
    {
        return false;
    }
    let new: Vec<String> = fix.replacement.split(' ').map(lower).collect();
    if fix
        .replacement
        .split(' ')
        .any(|w| suppressed(w) && !original.split(' ').any(|o| o == lower(w)))
    {
        return false;
    }
    !original
        .split(' ')
        .any(|w| personal.never_corrects(w) && !new.iter().any(|n| *n == w))
}
