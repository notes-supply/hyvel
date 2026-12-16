//! The spatial decoder: a Gaussian touch model with pitch-relative spreads,
//! a beam search over the model's sorted word list with one edit, and the
//! decision whether space replaces the typed word (margins 6.5/2 nats), split
//! a missed space or join two words.
//!
//! Ported from hex (<https://github.com/anomalyco/hex>, b174c41f,
//! `android/app/src/main/java/ly/anoma/hex/typing/SpatialDecoder.kt`), MIT,
//! Copyright (c) 2026 Christopher Langton and the hex authors. See
//! `licenses/hex-MIT.txt`. Bottom-row taps over the space bar read as
//! missed spaces are hex 05f2229f's (a Labs switch there, always on here).
//! hex's numbers are kept but the known-word margin
//! (`KNOWN_MARGIN`). What differs: hex decodes
//! one language; here `decide` takes every active language with its
//! penalty (see `typing::Languages`) and reads the taps against each, so a
//! word is decoded against English and Swedish at once.

use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;

use super::model::{Lexicon, TypingModel};
use super::user::UserWords;

const EDIT_COST: f64 = 7.0;
/// What a reading must beat a known word by, in nats: hex's 7 lowered to
/// 6.5 on Hyvel's gate (docs/autocorrect.md, "Parameters").
const KNOWN_MARGIN: f64 = 6.5;
const MAX_TAP_COST: f64 = 9.0;
/// An accented letter typed as its base letter's key (é from e).
const ACCENT_COST: f64 = 1.0;
const SPACE_TAP_WEIGHT: f64 = 0.25;
/// Bottom-row taps over the space bar read as missed spaces (hex 05f2229f):
/// how many taps a word may read as spaces at most, how much cheaper than
/// the spelling as typed its words must be, and what each word after the
/// first may add (several words' language costs add up past an unknown
/// spelling's).
const BAR_CANDIDATES: usize = 8;
const BAR_MARGIN: f64 = 2.0;
const BAR_WORD: f64 = 10.0;
/// How steeply a tap's cost as a space falls the lower it lands; what the
/// tap ending a word costs as an extra tap before its space; the commonest
/// a two-letter word between such taps must be.
const BAR_WEIGHT: f64 = 3.0;
const TRAILING_SPACE_COST: f64 = 2.0;
const SHORT_WORD_FREQUENCY: i32 = 60;
/// A space tap reads as a letter only within about the bar's top fifth.
pub(super) const MERGE_REACH: f64 = 3.0;
/// One of your own words scores as a moderately common one (about the
/// 10,000th word).
pub(crate) const USER_WORD_COST: f64 = 11.0;
/// What the model charges a spelling it lacks but a word list knows, and
/// one nobody knows, in nats.
const KNOWN_COST: f64 = 15.0;
const UNKNOWN_COST: f64 = 22.0;

/// A point in the keyboard's coordinates (pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyPoint {
    pub x: f64,
    pub y: f64,
}

/// A key's rectangle in the same coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyRect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl KeyRect {
    fn centre_y(&self) -> f64 {
        (self.top + self.bottom) / 2.0
    }
}

/// The letter keys' centres and pitches (hex `KeyGrid`). `space` is the
/// space bar's keycap, or `None` when unknown: then a tap on the bottom
/// letter row is never read as a missed space. `bottom_y` stays the drawn
/// bottom row's when per-key offsets move the centres ([`KeyGrid::shifted`]).
#[derive(Clone, Debug)]
pub struct KeyGrid {
    pub centres: Vec<(char, KeyPoint)>,
    pub pitch_x: f64,
    pub pitch_y: f64,
    /// The space bar, or each half's in the split layout (`bar_under`
    /// picks the one under a tap).
    pub space: Vec<KeyRect>,
    pub bottom_y: f64,
}

impl KeyGrid {
    pub fn new(
        centres: Vec<(char, KeyPoint)>,
        pitch_x: f64,
        pitch_y: f64,
        space: Option<KeyRect>,
    ) -> KeyGrid {
        let bottom_y = centres
            .iter()
            .map(|(_, p)| p.y)
            .fold(f64::NEG_INFINITY, f64::max);
        KeyGrid {
            centres,
            pitch_x,
            pitch_y,
            space: space.into_iter().collect(),
            bottom_y,
        }
    }

    /// The grid of Hyvel's key geometry: each single-letter key's centre
    /// (lowercase), the median horizontal pitch between neighbours in a row
    /// and the median distance between rows, and the space bar (code 32).
    /// `None` without at least two rows of letters.
    pub fn from_keys(keys: &[super::Key]) -> Option<KeyGrid> {
        let centre = |k: &super::Key| KeyPoint {
            x: k.x as f64 + k.w as f64 / 2.0,
            y: k.y as f64 + k.h as f64 / 2.0,
        };
        let mut centres: Vec<(char, KeyPoint)> = Vec::new();
        for k in keys {
            let Some(c) = u32::try_from(k.code).ok().and_then(char::from_u32) else {
                continue;
            };
            if c.is_alphabetic() {
                centres.push((c, centre(k)));
            }
        }
        let mut rows: Vec<f64> = Vec::new();
        for (_, p) in &centres {
            if !rows.iter().any(|y| (y - p.y).abs() < 1.0) {
                rows.push(p.y);
            }
        }
        rows.sort_by(f64::total_cmp);
        if rows.len() < 2 {
            return None;
        }
        let mut gaps_x = Vec::new();
        for &row in &rows {
            let mut xs: Vec<f64> = centres
                .iter()
                .filter(|(_, p)| (p.y - row).abs() < 1.0)
                .map(|(_, p)| p.x)
                .collect();
            xs.sort_by(f64::total_cmp);
            gaps_x.extend(xs.windows(2).map(|w| w[1] - w[0]));
        }
        let mut gaps_y: Vec<f64> = rows.windows(2).map(|w| w[1] - w[0]).collect();
        let median = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied()
        };
        let pitch_x = median(&mut gaps_x)?;
        let pitch_y = median(&mut gaps_y)?;
        let mut grid = KeyGrid::new(centres, pitch_x, pitch_y, None);
        grid.space = keys
            .iter()
            .filter(|k| k.code == 32)
            .map(|k| KeyRect {
                left: k.x as f64,
                top: k.y as f64,
                right: (k.x + k.w) as f64,
                bottom: (k.y + k.h) as f64,
            })
            .collect();
        Some(grid)
    }

    /// The same keys with each centre moved by `offset(letter)` (adaptive
    /// touch's learned offsets), keeping the drawn bottom row for the
    /// missed-space rules.
    pub fn shifted(&self, offset: impl Fn(char) -> (f64, f64)) -> KeyGrid {
        let centres = self
            .centres
            .iter()
            .map(|&(c, p)| {
                let (dx, dy) = offset(c);
                (
                    c,
                    KeyPoint {
                        x: p.x + dx,
                        y: p.y + dy,
                    },
                )
            })
            .collect();
        KeyGrid {
            centres,
            ..self.clone()
        }
    }

    /// The space bar a tap at `x` is over (within half a key of either
    /// end): with a split layout's two bars, the one on its own half.
    fn bar_under(&self, x: f64) -> Option<KeyRect> {
        let slack = self.pitch_x / 2.0;
        self.space
            .iter()
            .find(|b| b.right > b.left && x >= b.left - slack && x <= b.right + slack)
            .copied()
    }

    pub fn centre(&self, c: char) -> Option<KeyPoint> {
        self.centres.iter().find(|(d, _)| *d == c).map(|(_, p)| *p)
    }

    /// How far a tap strays from its key's centre, one standard deviation
    /// sideways and up or down.
    pub(crate) fn spreads(&self) -> (f64, f64) {
        (self.spread_x(), self.vertical_spread())
    }
    fn spread_x(&self) -> f64 {
        self.pitch_x * 0.29
    }
    // hex R1's reference pitch is 39.5 × 56: keep its vertical spread and its
    // 6-nat split prior on that layout; on shorter rows the travel to space
    // is shorter, so scale its Gaussian cost down to the 2%-omission prior.
    fn reference_y(&self) -> f64 {
        self.pitch_x * (56.0 / 39.5)
    }
    fn vertical_spread(&self) -> f64 {
        0.26 * self.pitch_y.max(self.reference_y())
    }
    pub(crate) fn missed_space_cost(&self) -> f64 {
        let row_scale = (self.pitch_y / self.reference_y()).min(1.0);
        3.9f64.max(6.0 * row_scale * row_scale)
    }

    /// How much likelier the space bar than the bottom letter row a space
    /// tap at (x, y) was, in nats (0 when the row is likelier); infinity
    /// when the bar is unknown or the tap isn't above it (hex `rowCost`).
    pub(crate) fn row_cost(&self, x: f64, y: f64) -> f64 {
        let Some(bar) = self.bar_under(x) else {
            return f64::INFINITY;
        };
        let to_bar = (y - bar.centre_y()) / self.vertical_spread();
        let to_row = (y - self.bottom_y) / self.vertical_spread();
        (0.5 * (to_row * to_row - to_bar * to_bar)).max(0.0)
    }

    /// What reading a tap on the bottom letter row's lower half, over the
    /// space bar, as a space the thumb missed costs: the omitted space's
    /// cost and [`BAR_WEIGHT`] times how much likelier the row than the bar
    /// the tap was (none at the bar), so a tap just under the key's centre
    /// stays its letter and one at its lower edge reads as the space
    /// (hex `barCost`, 05f2229f); infinity elsewhere.
    fn bar_cost(&self, x: f64, y: f64) -> f64 {
        let Some(bar) = self.bar_under(x) else {
            return f64::INFINITY;
        };
        if y <= self.bottom_y {
            return f64::INFINITY;
        }
        let to_bar = (y - bar.centre_y()) / self.vertical_spread();
        let to_row = (y - self.bottom_y) / self.vertical_spread();
        self.missed_space_cost() + BAR_WEIGHT * (0.5 * (to_bar * to_bar - to_row * to_row)).max(0.0)
    }
}

/// One tap read against one model's alphabet: the cost of each letter code
/// in nats (0 for the likeliest), the letters within reach, cheapest first,
/// and what reading it as a missed space costs.
#[derive(Clone, Debug)]
pub(crate) struct Tap {
    cost: Vec<f64>,
    choices: Vec<usize>,
    below_letters: bool,
    missed_space_cost: f64,
    /// What reading this tap as a space the finger missed costs when it
    /// landed on the bottom row's upper half, or infinity.
    space_cost: f64,
    /// The same for a tap on the bottom row's lower half over the bar
    /// ([`KeyGrid::bar_cost`]).
    bar_cost: f64,
}

/// One reading of the taps: a word (or words), its cost in nats and its
/// frequency cost in eighths of a nat.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub text: String,
    pub cost: f64,
    pub frequency: i32,
}

/// What space would put in (`replace`) and the other likelier readings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decision {
    pub replace: Option<String>,
    pub readings: Vec<Reading>,
    /// What the spelling as typed costs; `None` when it isn't read.
    pub typed_cost: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Found {
    word: usize,
    cost: f64,
}

fn spatial_sorted(mut v: Vec<Found>) -> Vec<Found> {
    v.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.word.cmp(&b.word)));
    v
}

#[derive(Clone, Copy)]
struct State {
    lo: usize,
    hi: usize,
    tap: usize,
    edits: u32,
    cost: f64,
}

/// One language's reader: its model, hex's language-model weight for it,
/// and the language's penalty in nats (0 for the likeliest language).
pub(crate) struct Reader<'a> {
    pub model: &'a TypingModel,
    pub penalty: f64,
    pub swears: bool,
    lm_weight: f64,
    space_tap_cost: f64,
}

impl<'a> Reader<'a> {
    pub fn new(model: &'a TypingModel, penalty: f64, swears: bool) -> Reader<'a> {
        let lang = model.language();
        Reader {
            model,
            penalty,
            swears,
            // Google Books English has richer word pairs; these are the
            // shared iOS R1 weights.
            lm_weight: if lang == "en" { 1.5 } else { 1.25 },
            // Spanish's many one- and two-letter words make a letter read as a
            // space too cheap a split: there, only a tap below the letters is one.
            space_tap_cost: if lang == "es" { f64::INFINITY } else { 5.0 },
        }
    }

    /// The language-model part of a reading of `words` words costing `lm`
    /// nats: hex's weight times the cost and this language's penalty.
    fn lm(&self, lm: f64, words: u32) -> f64 {
        self.lm_weight * (lm + self.penalty * words as f64)
    }

    /// What `words` words costing `lm` nats cost in this language's reading.
    pub fn words_cost(&self, lm: f64, words: u32) -> f64 {
        self.lm(lm, words)
    }

    /// Whether every letter of `typed` is in this model's alphabet, without
    /// an apostrophe (hex returns no decision otherwise).
    pub fn reads(&self, typed: &[char]) -> bool {
        typed.iter().all(|&c| c != '\'' && self.model.code(c) != 0)
    }

    pub fn score(&self, grid: &KeyGrid, x: f64, y: f64, spread: f64) -> Tap {
        let model = self.model;
        let n = model.alphabet() + 1;
        let mut costs = vec![f64::INFINITY; n];
        let sx = grid.spread_x() * spread;
        let sy = grid.vertical_spread() * spread;
        for &(c, p) in &grid.centres {
            let code = model.code(c);
            if code == 0 {
                continue;
            }
            let dx = (x - p.x) / sx;
            let dy = (y - p.y) / sy;
            costs[code] = 0.5 * (dx * dx + dy * dy);
        }
        let min = costs.iter().copied().fold(f64::INFINITY, f64::min);
        // An accented letter also comes from its base letter's key, even when
        // it has a key of its own (ä from a, ñ from n): whichever is cheaper.
        let raw = costs.clone();
        for i in 1..n {
            let base = model.base(i);
            if base != i && raw[base].is_finite() {
                costs[i] = raw[i].min(raw[base] + ACCENT_COST);
            }
        }
        if min.is_finite() {
            for c in costs.iter_mut().skip(1) {
                *c -= min;
            }
        }
        let mut choices: Vec<usize> = (1..n).filter(|&i| costs[i] <= MAX_TAP_COST).collect();
        choices.sort_by(|&a, &b| costs[a].total_cmp(&costs[b]));
        Tap {
            cost: costs,
            choices,
            below_letters: y > grid.bottom_y,
            missed_space_cost: grid.missed_space_cost(),
            space_cost: self.space_cost(grid, x, y),
            bar_cost: grid.bar_cost(x, y),
        }
    }

    /// A letter picked exactly (a hold menu's ä): it reads as that letter
    /// only, never as a missed space; another language without it cannot
    /// read the word.
    pub fn certain(&self, grid: &KeyGrid, c: char) -> Tap {
        let code = self.model.code(c);
        let mut cost = vec![f64::INFINITY; self.model.alphabet() + 1];
        if code != 0 {
            cost[code] = 0.0;
        }
        Tap {
            cost,
            choices: if code != 0 { vec![code] } else { Vec::new() },
            below_letters: false,
            missed_space_cost: grid.missed_space_cost(),
            space_cost: f64::INFINITY,
            bar_cost: f64::INFINITY,
        }
    }

    // A tap on the bottom letter row's upper half, above the space bar, read
    // as a space the finger missed ("ofbthe"): the more likely the row than
    // the bar, the dearer.
    fn space_cost(&self, grid: &KeyGrid, x: f64, y: f64) -> f64 {
        let Some(bar) = grid.bar_under(x) else {
            return f64::INFINITY;
        };
        if !self.space_tap_cost.is_finite()
            || y <= grid.bottom_y - grid.pitch_y / 2.0
            || y > grid.bottom_y
        {
            return f64::INFINITY;
        }
        let to_bar = (y - bar.centre_y()) / grid.vertical_spread();
        let to_row = (y - grid.bottom_y) / grid.vertical_spread();
        self.space_tap_cost
            + SPACE_TAP_WEIGHT * (0.5 * (to_bar * to_bar - to_row * to_row)).max(0.0)
    }

    fn spelled_cost(&self, taps: &[Tap], from: usize, spelling: &[char]) -> f64 {
        spelling
            .iter()
            .enumerate()
            .map(|(i, &c)| taps[from + i].cost[self.model.code(c)])
            .sum()
    }

    /// One word in place of two, where the space between them was tapped for
    /// a letter on the row above ("deli ate" -> "delicate"): the likeliest
    /// reading of all the taps, the space read as a letter, when it beats the
    /// two words as they read by the margin and the space tap was near
    /// enough the row (`reach`, from `row_cost`). Lowercase spellings; the
    /// merged word and its cost.
    #[allow(clippy::too_many_arguments)]
    pub fn merge(
        &self,
        first: &[char],
        first_taps: &[Tap],
        space: &Tap,
        reach: f64,
        second: &[char],
        second_taps: &[Tap],
        previous: i32,
        first_valid: bool,
        second_valid: bool,
    ) -> Option<(String, f64)> {
        let model = self.model;
        if reach > MERGE_REACH
            || first.is_empty()
            || second.is_empty()
            || first_taps.len() != first.len()
            || second_taps.len() != second.len()
            || !self.reads(first)
            || !self.reads(second)
        {
            return None;
        }
        let taps: Vec<Tap> = first_taps
            .iter()
            .chain(std::iter::once(space))
            .chain(second_taps)
            .cloned()
            .collect();
        // Each word as space would leave it: as typed, or its likeliest
        // reading ("i dkdnt" is "I didn't").
        let reading = |spelling: &[char], from: usize, before: i32, valid: bool| -> (f64, i32) {
            let s: String = spelling.iter().collect();
            let typed = model.index(&s);
            let spatial = self.spelled_cost(&taps, from, spelling);
            let lm = match typed {
                Some(t) => model.language_cost(before, t),
                None if valid => KNOWN_COST,
                None => UNKNOWN_COST,
            };
            let mut best = spatial + self.lm(lm, 1);
            let mut word = typed.map_or(-1, |t| t as i32);
            for f in spatial_sorted(self.search(
                &taps,
                from,
                from + spelling.len(),
                1,
                before,
                model,
                true,
            ))
            .into_iter()
            .take(3)
            {
                let cost = f.cost + self.lm(model.language_cost(before, f.word), 1);
                if cost < best {
                    best = cost;
                    word = f.word as i32;
                }
            }
            (best, word)
        };
        let (first_cost, first_word) = reading(first, 0, previous, first_valid);
        let split = first_cost + reading(second, first.len() + 1, first_word, second_valid).0;
        if !split.is_finite() {
            return None;
        }
        let mut best = None;
        let mut best_cost = f64::INFINITY;
        for f in spatial_sorted(self.search(&taps, 0, taps.len(), 1, previous, model, true))
            .into_iter()
            .take(3)
        {
            if model.length(f.word) <= first.len().max(second.len())
                || model.never.blocks_following(f.word, self.swears, previous)
            {
                continue;
            }
            let cost = f.cost + self.lm(model.language_cost(previous, f.word), 1) + reach;
            if cost < best_cost {
                best = Some(f.word);
                best_cost = cost;
            }
        }
        let best = best?;
        let margin = if first_valid && second_valid {
            7.0
        } else {
            2.0
        };
        (split - best_cost >= margin).then(|| (model.text(best), best_cost))
    }

    // Keep at most 48 promising prefixes at each spelling depth. One extra,
    // missing or transposed letter is possible; an untyped apostrophe costs
    // nothing. The words of `lexicon` the taps from..end read as. Only the
    // model's own words (`own`) are checked against the never-suggest list:
    // your own words are yours to offer.
    #[allow(clippy::too_many_arguments)]
    fn search<L: Lexicon + ?Sized>(
        &self,
        taps: &[Tap],
        from: usize,
        end: usize,
        edits: u32,
        previous: i32,
        lexicon: &L,
        own: bool,
    ) -> Vec<Found> {
        let model = self.model;
        let depth_limit = end - from + edits as usize + 2;
        let context = model.never.restricted_context(previous);
        let apostrophe = model.apostrophe();
        let mut layers: Vec<Vec<State>> = vec![Vec::new(); depth_limit + 1];
        layers[0].push(State {
            lo: 0,
            hi: lexicon.size(),
            tap: from,
            edits: 0,
            cost: 0.0,
        });
        let mut found: HashMap<usize, f64> = HashMap::new();
        // Dropping a clearly aimed, distinct tap needs more evidence than
        // dropping a repeat or a tap between keys. Accents share their key.
        let first_choice = |t: usize| taps[t].choices.first().copied();
        let extra_tap: Vec<f64> = (0..end - from)
            .map(|i| {
                let t = from + i;
                let Some(code) = first_choice(t) else {
                    return EDIT_COST;
                };
                let key = model.base(code);
                for n in [t.wrapping_sub(1), t + 1] {
                    if (from..end).contains(&n)
                        && first_choice(n).is_some_and(|c| model.base(c) == key)
                    {
                        return EDIT_COST;
                    }
                }
                let gap = taps[t]
                    .choices
                    .iter()
                    .find(|&&c| model.base(c) != key)
                    .map_or(MAX_TAP_COST, |&c| taps[t].cost[c]);
                EDIT_COST + gap.min(4.0)
            })
            .collect();
        for d in 0..=depth_limit {
            let mut layer = std::mem::take(&mut layers[d]);
            if layer.len() > 48 {
                layer.sort_by(|a, b| a.cost.total_cmp(&b.cost));
                layer.truncate(48);
            }
            let mut i = 0;
            while i < layer.len() {
                let s = layer[i];
                i += 1;
                if s.tap == end
                    && lexicon.length(s.lo) == d
                    && (!own || !model.never.blocks(s.lo, self.swears, context))
                    && s.cost < found.get(&s.lo).copied().unwrap_or(f64::INFINITY)
                {
                    found.insert(s.lo, s.cost);
                }
                if d == depth_limit {
                    continue;
                }
                let mut push = |c: usize, next: usize, e: u32, cost: f64| {
                    if let Some((lo, hi)) = lexicon.child(s.lo, s.hi, d, c) {
                        layers[d + 1].push(State {
                            lo,
                            hi,
                            tap: next,
                            edits: e,
                            cost,
                        });
                    }
                };
                let t = s.tap;
                if t < end {
                    for &c in &taps[t].choices {
                        push(c, t + 1, s.edits, s.cost + taps[t].cost[c]);
                    }
                }
                if d > 0 && apostrophe != 0 {
                    push(apostrophe, t, s.edits, s.cost);
                }
                if s.edits >= edits {
                    continue;
                }
                for c in 1..=model.alphabet() {
                    if c != apostrophe {
                        push(c, t, s.edits + 1, s.cost + EDIT_COST);
                    }
                }
                if t < end {
                    layer.push(State {
                        tap: t + 1,
                        edits: s.edits + 1,
                        cost: s.cost + extra_tap[t - from],
                        ..s
                    });
                }
                if t + 1 >= end || d + 2 > depth_limit {
                    continue;
                }
                let (first, second) = (&taps[t + 1], &taps[t]);
                for &a in first.choices.iter().take(3) {
                    let Some((rlo, rhi)) = lexicon.child(s.lo, s.hi, d, a) else {
                        continue;
                    };
                    for &b in second.choices.iter().take(3) {
                        if b == a {
                            continue;
                        }
                        if let Some((lo, hi)) = lexicon.child(rlo, rhi, d + 1, b) {
                            layers[d + 2].push(State {
                                lo,
                                hi,
                                tap: t + 2,
                                edits: s.edits + 1,
                                cost: s.cost + first.cost[a] + second.cost[b] + 5.0,
                            });
                        }
                    }
                }
            }
        }
        found
            .into_iter()
            .map(|(word, cost)| Found { word, cost })
            .collect()
    }

    fn can_stand_alone(&self, word: usize) -> bool {
        self.model.length(word) > 1 || self.model.frequency_cost(word) < 56
    }

    /// The typed spelling's own reading: its cost (spatial plus language
    /// model) and whether it is a known word, a listed rare word, one of
    /// yours.
    fn literal(
        &self,
        typed: &[char],
        taps: &[Tap],
        previous: i32,
        user: Option<&UserWords>,
    ) -> Literal {
        let model = self.model;
        let s: String = typed.iter().collect();
        let literal = model.index(&s);
        let yours = user.is_some_and(|u| u.index(&s).is_some());
        let known = literal.is_some() || model.known(&s) || yours;
        // A rare word the books use, outside the model: what it costs by its
        // count, not a known word's.
        let listed = if literal.is_none() && !yours {
            model.valid_cost(&s)
        } else {
            None
        };
        let mut lm = match (literal, listed) {
            (Some(l), _) => model.language_cost(previous, l),
            (None, Some(c)) => c,
            _ if known => KNOWN_COST,
            _ => UNKNOWN_COST,
        };
        let mut words = 1;
        // One of your own words scores as a moderately common one, in any
        // language.
        if yours && USER_WORD_COST < lm + self.penalty {
            lm = USER_WORD_COST;
            words = 0;
        }
        Literal {
            cost: self.lm(lm, words) + self.spelled_cost(taps, 0, typed),
            index: literal,
            known,
            listed: listed.is_some(),
        }
    }

    /// Every reading `decide` weighs for this language: the five best
    /// one-word readings, your own words (`user`), a model word with an
    /// ending unless the typed word is one (`inflected`), and two words
    /// where a space was missed or tapped on the bottom row.
    #[allow(clippy::too_many_arguments)]
    fn readings(
        &self,
        typed: &[char],
        taps: &[Tap],
        previous: i32,
        literal: Option<usize>,
        user: Option<&UserWords>,
        inflected: bool,
        out: &mut Vec<Reading>,
    ) {
        let model = self.model;
        // iOS applies the language score only to the five best spatial readings.
        for f in spatial_sorted(self.search(taps, 0, taps.len(), 1, previous, model, true))
            .into_iter()
            .take(5)
        {
            if Some(f.word) != literal {
                out.push(Reading {
                    text: model.text(f.word),
                    cost: f.cost + self.lm(model.language_cost(previous, f.word), 1),
                    frequency: model.frequency_cost(f.word),
                });
            }
        }
        if let Some(user) = user.filter(|u| u.size() > 0) {
            let typed_str: String = typed.iter().collect();
            let yours = user.index(&typed_str);
            let lexicon = user.lexicon(model);
            for f in spatial_sorted(self.search(taps, 0, taps.len(), 1, previous, &lexicon, false))
                .into_iter()
                .take(3)
            {
                if Some(f.word) != yours {
                    out.push(Reading {
                        text: user.text(f.word).to_string(),
                        cost: f.cost + self.lm_weight * USER_WORD_COST,
                        frequency: (USER_WORD_COST * 8.0) as i32,
                    });
                }
            }
        }
        // A model word with a regular ending spelled as tapped ("deadlinem"
        // -> "deadlinen", "gooyled" -> "googled"), priced as a word the
        // lists know, or as its stem and an ending when that is dearer (a
        // rare stem is not a likely word with an ending either).
        let n = taps.len();
        let typed_str: String = typed.iter().collect();
        for len in (1..=4).filter(|_| !inflected) {
            let Some(stem_end) = n.checked_sub(len).filter(|&k| k >= MIN_STEM) else {
                break;
            };
            let stems: Vec<Found> =
                spatial_sorted(self.search(taps, 0, stem_end, 1, previous, model, true))
                    .into_iter()
                    .filter(|f| model.length(f.word) >= MIN_STEM)
                    .take(3)
                    .collect();
            for ending in endings(model.language())
                .iter()
                .filter(|e| e.chars().count() == len)
            {
                let spelled: Vec<char> = ending.chars().collect();
                if !self.reads(&spelled) {
                    continue;
                }
                let tail = self.spelled_cost(taps, stem_end, &spelled);
                for f in &stems {
                    let text = format!("{}{ending}", model.text(f.word));
                    if text != typed_str && model.index(&text).is_none() {
                        out.push(Reading {
                            text,
                            cost: f.cost
                                + tail
                                + self.lm(
                                    KNOWN_COST
                                        .max(model.language_cost(previous, f.word) + ENDING_COST),
                                    1,
                                ),
                            frequency: (KNOWN_COST * 8.0) as i32,
                        });
                    }
                }
            }
        }
        if taps.len() < 3 {
            return;
        }
        let alone = |f: &Found| self.can_stand_alone(f.word);
        let half = |a: usize, b: usize, prev: i32| -> Vec<Found> {
            spatial_sorted(self.search(taps, a, b, 0, prev, model, true))
                .into_iter()
                .take(3)
                .filter(alone)
                .collect()
        };
        // Around a tap on the bottom row read as space, each half only as the
        // letters typed, so a name's middle letter is never a space with slips
        // around it.
        let exact = |a: usize, b: usize| -> Vec<Found> {
            let spelling: String = typed[a..b].iter().collect();
            let Some(word) = model.index(&spelling) else {
                return Vec::new();
            };
            if model.never.blocks(word, self.swears, -1) {
                return Vec::new();
            }
            let f = Found {
                word,
                cost: self.spelled_cost(taps, a, &typed[a..b]),
            };
            if alone(&f) { vec![f] } else { Vec::new() }
        };
        let mut pair = |left: &[Found], right: &[Found], extra: f64| {
            for l in left {
                for r in right {
                    if model
                        .never
                        .blocks_following(r.word, self.swears, l.word as i32)
                    {
                        continue;
                    }
                    let lm = model.language_cost(previous, l.word)
                        + model.language_cost(l.word as i32, r.word);
                    out.push(Reading {
                        text: format!("{} {}", model.text(l.word), model.text(r.word)),
                        cost: l.cost + r.cost + extra + self.lm(lm, 2),
                        frequency: model.frequency_cost(l.word) + model.frequency_cost(r.word),
                    });
                }
            }
        };
        for k in 1..taps.len() {
            let left = half(0, k, previous);
            if !left.is_empty() {
                pair(&left, &half(k, taps.len(), -1), taps[k].missed_space_cost);
            }
            if k + 1 >= taps.len() {
                continue;
            }
            if taps[k].below_letters {
                if !left.is_empty() {
                    pair(
                        &left,
                        &half(k + 1, taps.len(), -1),
                        taps[k].missed_space_cost,
                    );
                }
            } else if taps[k].space_cost.is_finite() {
                let exact_left = exact(0, k);
                if !exact_left.is_empty() {
                    pair(&exact_left, &exact(k + 1, taps.len()), taps[k].space_cost);
                }
            }
        }
    }

    // What a missed space can still make of taps nothing else read: the
    // cheaper of a word and a slipped second word, or three to six words
    // spelled as typed, taken only when its words, without the spaces' cost,
    // cost no more than the run nobody knows does.
    fn missed_space_reading(
        &self,
        taps: &[Tap],
        typed: &[char],
        previous: i32,
        literal_cost: f64,
    ) -> Option<Reading> {
        let space = taps[0].missed_space_cost;
        let affordable = |r: Option<Reading>| {
            r.filter(|r| r.cost - space * r.text.matches(' ').count() as f64 <= literal_cost)
        };
        let slipped = affordable(self.slipped_second_word(taps, typed, previous));
        let segmented = affordable(self.exact_segmentation(taps, typed, previous));
        match (slipped, segmented) {
            (Some(s), Some(g)) => Some(if g.cost < s.cost { g } else { s }),
            (s, g) => s.or(g),
        }
    }

    // The first letters as a word and the rest one slip from a word after
    // it, clearing the margin it would need typed after that first word
    // ("specialchsracter" -> "special character"). A rest that is a word
    // already is the ordinary split's; the first word is two letters or more.
    fn slipped_second_word(&self, taps: &[Tap], typed: &[char], previous: i32) -> Option<Reading> {
        let model = self.model;
        let n = typed.len();
        let mut best: Option<Reading> = None;
        for k in 2..=n.saturating_sub(3) {
            let head: String = typed[..k].iter().collect();
            let rest: String = typed[k..].iter().collect();
            let Some(left) = model.index(&head) else {
                continue;
            };
            if !self.can_stand_alone(left)
                || model.never.blocks(left, self.swears, previous)
                || model.index(&rest).is_some()
            {
                continue;
            }
            let left_spatial = self.spelled_cost(taps, 0, &typed[..k]);
            let right_literal = self.spelled_cost(taps, k, &typed[k..]) + self.lm(UNKNOWN_COST, 1);
            let left_cost = left_spatial + self.lm(model.language_cost(previous, left), 1);
            for f in spatial_sorted(self.search(taps, k, n, 1, left as i32, model, true))
                .into_iter()
                .take(5)
            {
                if model
                    .never
                    .blocks_following(f.word, self.swears, left as i32)
                {
                    continue;
                }
                let right_cost = f.cost + self.lm(model.language_cost(left as i32, f.word), 1);
                if right_literal - right_cost < 2.0 {
                    continue;
                }
                let cost = left_cost + right_cost + taps[k].missed_space_cost;
                if best.as_ref().is_none_or(|b| cost < b.cost) {
                    best = Some(Reading {
                        text: format!("{} {}", model.text(left), model.text(f.word)),
                        cost,
                        frequency: model.frequency_cost(left) + model.frequency_cost(f.word),
                    });
                }
            }
        }
        best
    }

    // Three to six words typed with no spaces, each spelled as typed
    // ("seeyoutomorrow" -> "see you tomorrow"): the cheapest path per end,
    // last word and word count, words found by walking the model's list one
    // letter at a time from each start.
    fn exact_segmentation(&self, taps: &[Tap], typed: &[char], previous: i32) -> Option<Reading> {
        let model = self.model;
        let n = typed.len();
        if !(5..=32).contains(&n) {
            return None;
        }
        let mut spatial = vec![0.0; n + 1];
        for i in 0..n {
            spatial[i + 1] = spatial[i] + taps[i].cost[model.code(typed[i])];
        }
        let key = |last: i64, count: usize| (last << 8) | count as i64;
        let mut states: Vec<HashMap<i64, (Vec<usize>, f64)>> = vec![HashMap::new(); n + 1];
        states[0].insert(key(-1, 0), (Vec::new(), 0.0));
        let mut best: Option<(Vec<usize>, f64)> = None;
        for start in 0..n {
            if states[start].is_empty() {
                continue;
            }
            let mut ends = Vec::new();
            let (mut lo, mut hi) = (0, model.size());
            for end in start + 1..=n {
                let Some((a, b)) = model.child(lo, hi, end - start - 1, model.code(typed[end - 1]))
                else {
                    break;
                };
                (lo, hi) = (a, b);
                if model.length(lo) == end - start
                    && self.can_stand_alone(lo)
                    && !model.never.blocks(lo, self.swears, -1)
                {
                    ends.push((end, lo));
                }
            }
            if ends.is_empty() {
                continue;
            }
            let mut paths: Vec<(i64, (Vec<usize>, f64))> =
                states[start].iter().map(|(k, v)| (*k, v.clone())).collect();
            paths.sort_by_key(|(k, _)| *k);
            for (k, (words_so_far, path_cost)) in paths {
                let last = k >> 8;
                let before = if last >= 0 { last as i32 } else { previous };
                for &(end, word) in &ends {
                    if model.never.blocks_following(word, self.swears, before) {
                        continue;
                    }
                    let mut words = words_so_far.clone();
                    words.push(word);
                    let cost = path_cost
                        + (spatial[end] - spatial[start])
                        + self.lm(model.language_cost(before, word), 1)
                        + if words_so_far.is_empty() {
                            0.0
                        } else {
                            taps[start].missed_space_cost
                        };
                    if end == n {
                        if (3..=6).contains(&words.len())
                            && best.as_ref().is_none_or(|b| cost < b.1)
                        {
                            best = Some((words, cost));
                        }
                        continue;
                    }
                    if words.len() >= 6 {
                        continue;
                    }
                    let next = key(word as i64, words.len());
                    if states[end].get(&next).is_some_and(|known| known.1 <= cost) {
                        continue;
                    }
                    states[end].insert(next, (words, cost));
                }
            }
        }
        best.map(|(words, cost)| Reading {
            text: words
                .iter()
                .map(|&w| model.text(w))
                .collect::<Vec<_>>()
                .join(" "),
            cost,
            frequency: words.iter().map(|&w| model.frequency_cost(w)).sum(),
        })
    }

    // Taps on the bottom row's lower half over the bar read as the spaces
    // the thumb missed (`bar_cost`), several in one word ("thebcatbsat" ->
    // "the cat sat") and one ending it before the real space ("hellob" ->
    // "hello"), each word of four letters or more one slip from a word, a
    // shorter one spelled as typed (a two-letter one only a common word).
    // At most six words, from the `BAR_CANDIDATES` cheapest such taps,
    // taken only when they cost `BAR_MARGIN` less than the spelling as
    // typed with `BAR_WORD` more for each word after the first. The tap
    // ending the word is an extra tap more than a space: it costs
    // `TRAILING_SPACE_COST` and how far above the bar it landed (hex
    // `spaceTapReading`, 05f2229f).
    fn bar_reading(
        &self,
        taps: &[Tap],
        typed: &[char],
        previous: i32,
        literal_cost: f64,
    ) -> Option<Reading> {
        let model = self.model;
        let n = taps.len();
        if n > 32 || typed.len() != n {
            return None;
        }
        let mut spaces: Vec<usize> = (1..n).filter(|&i| taps[i].bar_cost.is_finite()).collect();
        spaces.sort_by(|&a, &b| taps[a].bar_cost.total_cmp(&taps[b].bar_cost));
        spaces.truncate(BAR_CANDIDATES);
        spaces.sort_unstable();
        if spaces.is_empty() {
            return None;
        }
        let ends: Vec<usize> = spaces.iter().copied().chain(std::iter::once(n)).collect();
        let mut starts: Vec<usize> = std::iter::once(0)
            .chain(spaces.iter().map(|&s| s + 1))
            .filter(|&s| s < n)
            .collect();
        starts.dedup();
        // Each stretch between two candidates and its up to three likeliest
        // readings as one word with one slip; under four letters only the
        // word the letters spell, and of two letters only a common one.
        let mut words: HashMap<(usize, usize), Vec<Found>> = HashMap::new();
        for &s in &starts {
            for &e in &ends {
                if e <= s || e - s > 20 {
                    continue;
                }
                let read: Vec<Found> = if e - s >= 4 {
                    let before = if s == 0 { previous } else { -1 };
                    spatial_sorted(self.search(taps, s, e, 1, before, model, true))
                        .into_iter()
                        .take(3)
                        .collect()
                } else {
                    let spelling: String = typed[s..e].iter().collect();
                    model
                        .index(&spelling)
                        .map(|word| Found {
                            word,
                            cost: self.spelled_cost(taps, s, &typed[s..e]),
                        })
                        .filter(|f| {
                            e - s > 2 || model.frequency_cost(f.word) <= SHORT_WORD_FREQUENCY
                        })
                        .into_iter()
                        .collect()
                };
                let found: Vec<Found> = read
                    .into_iter()
                    .filter(|f| {
                        self.can_stand_alone(f.word) && !model.never.blocks(f.word, self.swears, -1)
                    })
                    .collect();
                if !found.is_empty() {
                    words.insert((s, e), found);
                }
            }
        }
        // Per position, the cheapest path per last word and word count, so a
        // cheaper path of more words never displaces one of fewer that the
        // six-word cap would still let go on: (words, cost, taps read as spaces).
        type Path = (Vec<usize>, f64, usize);
        let mut states: HashMap<usize, HashMap<(i64, usize), Path>> = HashMap::new();
        states
            .entry(0)
            .or_default()
            .insert((-1, 0), (Vec::new(), 0.0, 0));
        let mut best: Option<Path> = None;
        for &s in &starts {
            let Some(here) = states.get(&s).cloned() else {
                continue;
            };
            let mut here: Vec<_> = here.into_iter().collect();
            here.sort_by_key(|(k, _)| *k);
            for &e in &ends {
                let Some(found) = words.get(&(s, e)) else {
                    continue;
                };
                // Past the stretch: the tap read as a space, the tap ending
                // the word, or the word's end.
                let space = if e == n {
                    0.0
                } else if e == n - 1 {
                    taps[e].bar_cost - taps[e].missed_space_cost + TRAILING_SPACE_COST
                } else {
                    taps[e].bar_cost
                };
                for (_, (path, cost, spaced)) in &here {
                    if path.len() >= 6 {
                        continue;
                    }
                    let before = path.last().map_or(previous, |&w| w as i32);
                    for f in found {
                        if model.never.blocks_following(f.word, self.swears, before) {
                            continue;
                        }
                        let mut next = path.clone();
                        next.push(f.word);
                        let next_cost =
                            cost + f.cost + self.lm(model.language_cost(before, f.word), 1) + space;
                        let next_spaced = spaced + usize::from(e < n);
                        let at = e + 1;
                        if at >= n {
                            // At least one tap read as a space: none is the
                            // one-word and missed-space readings' job.
                            if next_spaced > 0 && best.as_ref().is_none_or(|b| next_cost < b.1) {
                                best = Some((next, next_cost, next_spaced));
                            }
                            continue;
                        }
                        let k = (f.word as i64, next.len());
                        let known = states.entry(at).or_default();
                        if known.get(&k).is_none_or(|p| p.1 > next_cost) {
                            known.insert(k, (next, next_cost, next_spaced));
                        }
                    }
                }
            }
        }
        let (words, cost, _) = best?;
        if cost > literal_cost - BAR_MARGIN + self.lm_weight * BAR_WORD * (words.len() - 1) as f64 {
            return None;
        }
        let text = words
            .iter()
            .map(|&w| model.text(w))
            .collect::<Vec<_>>()
            .join(" ");
        if words.len() == 1 && same_word(&text, &typed.iter().collect::<String>()) {
            return None;
        }
        Some(Reading {
            text,
            cost,
            frequency: words.iter().map(|&w| model.frequency_cost(w)).sum(),
        })
    }
}

struct Literal {
    cost: f64,
    index: Option<usize>,
    known: bool,
    listed: bool,
}

/// One language's input to `decide`: its reader, the taps scored against
/// its alphabet and the word before as its context index.
pub(crate) struct Input<'a, 'b> {
    pub reader: &'b Reader<'a>,
    pub taps: &'b [Tap],
    pub previous: i32,
}

/// The spelling as typed and every reading of it, cheapest first, as
/// `decide` weighs them; `None` when the word isn't read at all.
struct Scored {
    chars: Vec<char>,
    cost: f64,
    /// Per live language (in `decide`'s order), what a reading of several
    /// words in it is weighed against ([`Scored::base`]).
    split_base: Vec<f64>,
    known: bool,
    listed: bool,
    readings: Vec<Reading>,
    /// The live language each of `readings` was read in.
    langs: Vec<usize>,
}

impl Scored {
    /// What `reading`, read in live language `lang`, must beat: the
    /// spelling as typed, at its cheapest language's cost. A spelling no
    /// language has is weighed against a reading of several words (a split)
    /// in the reading's own language, as hex's one language weighs it: the
    /// cheapest unknown spelling is Swedish's (its model weighs 1.25 to
    /// English's 1.5), which held English splits to 5.5 nats more than
    /// hex's. One-word readings keep the cheapest: their margins were
    /// measured on it (docs/autocorrect.md, Parameters).
    fn base(&self, reading: &Reading, lang: usize) -> f64 {
        if reading.text.contains(' ') {
            self.split_base[lang]
        } else {
            self.cost
        }
    }

    /// The margin `reading` must clear over the spelling as typed:
    /// `KNOWN_MARGIN` over a known word, 2 nats over a spelling nobody knows. A listed rare word
    /// takes a one-word fix as a spelling nobody knows does, but is split
    /// into words only as a known word is.
    fn clears(&self, reading: &Reading, lang: usize, typed: &str) -> bool {
        let margin = if self.known
            && fold_accents(&reading.text.to_lowercase()) != fold_accents(typed)
            && !(self.listed && !reading.text.contains(' '))
        {
            KNOWN_MARGIN
        } else {
            2.0
        };
        self.base(reading, lang) - reading.cost >= margin
    }
}

fn scored(typed: &str, inputs: &[Input], user: Option<&UserWords>) -> Option<Scored> {
    let chars: Vec<char> = typed.chars().collect();
    let n = chars.len();
    if !(2..=32).contains(&n) {
        return None;
    }
    let live: Vec<&Input> = inputs
        .iter()
        .filter(|i| i.reader.penalty.is_finite() && i.taps.len() == n && i.reader.reads(&chars))
        .collect();
    if live.is_empty()
        || inputs.iter().any(|i| {
            i.reader
                .model
                .never
                .blocks_spelling(typed, i.reader.swears, i.previous)
        })
    {
        return None;
    }
    let models: Vec<&TypingModel> = inputs.iter().map(|i| i.reader.model).collect();
    let inflected = inflects_known(typed, &models, user);
    let literals: Vec<Literal> = live
        .iter()
        .map(|i| i.reader.literal(&chars, i.taps, i.previous, user))
        .collect();
    let cost = literals
        .iter()
        .map(|l| l.cost)
        .fold(f64::INFINITY, f64::min);
    if !cost.is_finite() {
        return None;
    }
    let known = literals.iter().any(|l| l.known) || inflected;
    let listed = literals.iter().any(|l| l.listed) && !literals.iter().any(|l| l.index.is_some());
    let split_base = literals
        .iter()
        .map(|l| if known || listed { cost } else { l.cost })
        .collect();
    let mut readings = Vec::new();
    let mut langs = Vec::new();
    // Your own words are read once, against the likeliest language's taps.
    for (k, (i, l)) in live.iter().zip(&literals).enumerate() {
        i.reader.readings(
            &chars,
            i.taps,
            i.previous,
            l.index,
            if k == 0 { user } else { None },
            inflected,
            &mut readings,
        );
        langs.resize(readings.len(), k);
    }
    let mut both: Vec<(Reading, usize)> = readings.into_iter().zip(langs).collect();
    both.sort_by(|a, b| {
        a.0.cost
            .total_cmp(&b.0.cost)
            .then_with(|| a.0.text.cmp(&b.0.text))
    });
    let (readings, langs) = both.into_iter().unzip();
    Some(Scored {
        chars,
        cost,
        split_base,
        known,
        listed,
        readings,
        langs,
    })
}

/// Whether `decide` reading `inputs` would put `reading` in place of
/// `typed`: it is a reading of them that beats the spelling as typed by its
/// margin. Adaptive touch asks with the taps read on the drawn keys, so a
/// correction its own centres make is one the keyboard makes without them
/// (hex `SpatialDecoder.replaces`).
pub(crate) fn replaces(
    reading: &str,
    typed: &str,
    inputs: &[Input],
    user: Option<&UserWords>,
) -> bool {
    scored(typed, inputs, user).is_some_and(|s| {
        s.readings
            .iter()
            .zip(&s.langs)
            .find(|(r, _)| r.text.to_lowercase() == reading.to_lowercase())
            .is_some_and(|(r, &lang)| s.clears(r, lang, typed))
    })
}

/// What space should put in place of `typed` (lowercase), read in every
/// language at once (hex `SpatialDecoder.decide`, over several models).
/// The spelling as typed costs its cheapest language's reading; every
/// language's readings compete with it and with each other, each paying
/// its language's penalty.
pub(crate) fn decide(typed: &str, inputs: &[Input], user: Option<&UserWords>) -> Decision {
    let Some(scored) = scored(typed, inputs, user) else {
        return Decision::default();
    };
    let live: Vec<&Input> = inputs
        .iter()
        .filter(|i| {
            i.reader.penalty.is_finite()
                && i.taps.len() == scored.chars.len()
                && i.reader.reads(&scored.chars)
        })
        .collect();
    let (chars, cost, known) = (&scored.chars[..], scored.cost, scored.known);
    let readings = &scored.readings;
    let best = readings.first();
    let mut replace = best
        .filter(|b| scored.clears(b, scored.langs[0], typed))
        .map(|b| b.text.clone());
    // The strip shows what reads likelier than the spelling as typed at its
    // cheapest: a split held to its own language would crowd out a
    // half-typed word's completions ("tomor": "tom or").
    let mut shown: Vec<Reading> = Vec::new();
    for r in readings
        .iter()
        .filter(|r| r.cost < cost && !same_word(&r.text, typed))
    {
        if !shown.iter().any(|s| same_word(&s.text, &r.text)) {
            shown.push(r.clone());
        }
    }
    // Nothing above read a spelling that is no word at all: a missed space
    // may still explain it, with a slip in the second word or three or more
    // words run together. Never a known spelling or a likelier reading that
    // only missed the margin; not German, whose model is lowercase and whose
    // nouns take their capital in the one-word path.
    if replace.is_none() && !known && chars.len() >= 5 {
        let fallback = live
            .iter()
            .zip(&scored.split_base)
            .filter(|(i, _)| i.reader.model.language() != "de")
            .filter_map(|(i, &base)| {
                i.reader
                    .missed_space_reading(i.taps, chars, i.previous, base)
            })
            .min_by(|a, b| a.cost.total_cmp(&b.cost));
        if let Some(fallback) = fallback {
            let likeliest = shown.first();
            if likeliest
                .is_none_or(|l| fallback.cost <= l.cost || same_word(&l.text, &fallback.text))
            {
                replace = Some(fallback.text.clone());
                shown.retain(|s| !same_word(&s.text, &fallback.text));
                shown.insert(0, fallback);
            }
        }
    }
    // Bottom-row taps over the space bar as the spaces the thumb missed:
    // several in one word, and one ending it (hex 05f2229f, a Labs switch
    // there, always on here).
    if replace.is_none() && !known && chars.len() >= 4 {
        let fallback = live
            .iter()
            .zip(&scored.split_base)
            .filter_map(|(i, &base)| i.reader.bar_reading(i.taps, chars, i.previous, base))
            .min_by(|a, b| a.cost.total_cmp(&b.cost));
        if let Some(fallback) = fallback {
            let likeliest = shown.first();
            if likeliest
                .is_none_or(|l| fallback.cost <= l.cost || same_word(&l.text, &fallback.text))
            {
                replace = Some(fallback.text.clone());
                shown.retain(|s| !same_word(&s.text, &fallback.text));
                shown.insert(0, fallback);
            }
        }
    }
    if readings.is_empty() && replace.is_none() {
        return Decision::default();
    }
    shown.truncate(3);
    Decision {
        replace,
        readings: shown,
        typed_cost: Some(cost),
    }
}

/// Regular endings of each language (at most four letters), read on its
/// own words only: across languages they make more slips look like words
/// than they keep real ones.
fn endings(language: &str) -> &'static [&'static str] {
    match language {
        "en" => &["s", "es", "ed", "d", "ing", "er", "ers"],
        "sv" => &[
            "s", "n", "t", "r", "a", "en", "et", "er", "ar", "or", "na", "de", "te", "ade", "at",
            "ande", "ende", "arna", "erna", "orna",
        ],
        _ => &[],
    }
}

/// A stem shorter than this is never read as a word with an ending: a slip
/// on a short word is likelier. Swedish's one-letter endings (n, t, r, a,
/// s) make a slip of a four-letter word look inflected too often.
const MIN_STEM: usize = 4;
fn min_stem(language: &str) -> usize {
    if language == "sv" { 5 } else { MIN_STEM }
}
/// What an ending adds to its stem's cost in a reading, in nats.
const ENDING_COST: f64 = 4.0;
const VOWELS: &str = "aeiouyåäö";

/// English doubles the last consonant of a one-syllable word before a
/// vowel ending ("ship" -> "shipping"): "shiping" is no inflection.
fn doubles(stem: &str) -> bool {
    let c: Vec<char> = stem.chars().collect();
    let vowel = |c: char| VOWELS.contains(c);
    let syllables = c
        .iter()
        .enumerate()
        .filter(|&(i, &x)| vowel(x) && (i == 0 || !vowel(c[i - 1])))
        .count();
    let n = c.len();
    syllables == 1
        && n >= 3
        && !vowel(c[n - 1])
        && !"wxy".contains(c[n - 1])
        && vowel(c[n - 2])
        && !vowel(c[n - 3])
}

/// Whether `typed` (lowercase) is a known word with a regular ending
/// ("autocorrect" + s, "rebase" + d, "lint" + ing, "kontor" + et): a word
/// of the ending's language among `models`, or one of yours. Before an
/// ending that starts with a vowel the stem may have lost a final e
/// ("rebasing") or doubled its last consonant ("shipped"); y may turn into
/// i ("tried").
fn inflects_known(typed: &str, models: &[&TypingModel], user: Option<&UserWords>) -> bool {
    models.iter().any(|m| {
        let english = m.language() == "en";
        let known = |w: &str| {
            w.chars().count() >= min_stem(m.language())
                && (m.index(w).is_some() || m.known(w) || user.is_some_and(|u| u.owns(w)))
        };
        endings(m.language()).iter().any(|e| {
            let Some(stem) = typed.strip_suffix(e) else {
                return false;
            };
            let vowel = e.starts_with(|c| VOWELS.contains(c));
            let mut chars = stem.chars().rev();
            let (last, before) = (chars.next(), chars.next());
            (known(stem) && !(english && vowel && doubles(stem)))
                || (vowel && known(&format!("{stem}e")))
                || (vowel
                    && last == before
                    && last.is_some_and(|c| !VOWELS.contains(c))
                    && known(&stem[..stem.len() - last.map_or(0, char::len_utf8)]))
                || (last == Some('i') && known(&format!("{}y", &stem[..stem.len() - 1])))
        })
    })
}

/// Kotlin's `equals(ignoreCase = true)`.
pub(crate) fn same_word(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `s` without its accents, every combining mark U+0300–036F (hex
/// `foldAccents` as of db22acef): Swedish types å from its base key as it
/// does ä and ö (`ACCENT_COST`), so putting it back takes the same margin.
fn fold_accents(s: &str) -> String {
    s.nfd()
        .filter(|c| !('\u{0300}'..='\u{036F}').contains(c))
        .collect()
}
