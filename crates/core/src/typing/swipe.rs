//! Swipe typing's decoder: a finger's path across the letter keys read as
//! a word. Ported from hex's Android keyboard (<https://github.com/anomalyco/hex>
//! at b174c41f, MIT, Copyright (c) 2026 Christopher Langton and the hex
//! authors; `licenses/hex-MIT.txt`): `SwipeDecoder.kt` and `SwipeReader`,
//! themselves a port of iPhone Hex's decoder after SHARK2 (Kristensson and
//! Zhai, 2004), with the same parameters. Made bilingual as the rest of the
//! typing core: each language reads the path against its own model and pays
//! its penalty (see [`super::Languages`]).
//!
//! 1. The path is resampled to evenly spaced points in key pitches (the
//!    grid's `pitch_x` across, `pitch_y` down).
//! 2. Words come from the model's sorted word list: those starting on a key
//!    near where the finger went down are one range per letter. Of those,
//!    only words ending on a key near where it lifted, with every key near
//!    the path and an ideal path (the polyline through their keys' centres)
//!    about as long, are scored.
//! 3. Each is scored on where its ideal path runs against the gesture (a
//!    quick point-by-point pass, then dynamic time warping for the best 80),
//!    on its shape alone, and on how near the finger went down and lifted to
//!    its first and last keys;
//! 4. the best 80 also on how their keys account for where the finger
//!    turned and slowed (from the points' times);
//! 5. and weighed with the model's cost of the word after the word before.
//!
//! Nothing is built ahead or kept between swipes: a read touches only the
//! loaded models and its own arrays, so it runs on the swipe worker.

use std::collections::HashSet;

use super::decoder::KeyGrid;
use super::model::TypingModel;
use super::user::UserWords;
use super::word::lookup;
use super::{Languages, weights_for};
use crate::predict::LangMode;
use crate::predict::personal::Personal;

/// iPhone Hex's parameters, tuned on synthetic swipes of its autocorrect
/// benchmark's held-out sentences.
struct Parameters {
    /// Points the gesture and each word's ideal path are resampled to.
    samples: usize,
    /// Keys this many pitches from where the finger went down (lifted) may
    /// start (end) the word.
    start_radius: f64,
    end_radius: f64,
    max_start_keys: usize,
    max_end_keys: usize,
    /// Every key of a word passes at most this far from the path (pitches).
    near_radius: f64,
    /// How much shorter or longer than the gesture a word's ideal path may be.
    min_length_ratio: f64,
    max_length_ratio: f64,
    /// How far from its first and last keys a finger goes down and lifts:
    /// most within the first spread, the rest (`stray`) within the second.
    start_sigma: f64,
    end_sigma: f64,
    start_stray_sigma: f64,
    end_stray_sigma: f64,
    stray: f64,
    /// Nats per mean squared pitch between the paths, and between their
    /// shapes (each in a unit box).
    location_weight: f64,
    shape_weight: f64,
    /// Weight of the word model's cost, -ln P(word | word before).
    lm_weight: f64,
    /// Words of the quick pass the aligned pass scores again.
    shortlist: usize,
    /// Past this many words, only the likeliest by how near their keys lie
    /// to the path get the quick pass.
    prefilter: usize,
    /// How far (a share of the samples) the aligned pass may run ahead or behind.
    band: f64,
    /// The shortest path read as a swipe (pitches).
    minimum_length: f64,
    /// A contraction whose first word never follows the word before costs this much more.
    contraction_missing_pair: f64,
    /// Turns and pauses: the path is read every `evidence_step` pitches.
    evidence_step: f64,
    turn_window: f64,
    turn_from: f64,
    turn_full: f64,
    dwell_window: f64,
    dwell_from: f64,
    dwell_full: f64,
    evidence_floor: f64,
    evidence_spacing: f64,
    evidence_guard: f64,
    evidence_sigma: f64,
    evidence_reach: f64,
    /// Nats for a full turn or pause no key of the word accounts for, a key
    /// the word goes straight through without a pause (only with times),
    /// and a key it turns at without a turn or pause.
    unexplained_cost: f64,
    straight_key_cost: f64,
    corner_key_cost: f64,
    straight_angle: f64,
}

const P: Parameters = Parameters {
    samples: 32,
    start_radius: 1.6,
    end_radius: 2.1,
    max_start_keys: 4,
    max_end_keys: 8,
    near_radius: 1.5,
    min_length_ratio: 0.4,
    max_length_ratio: 1.8,
    start_sigma: 0.3,
    end_sigma: 0.3,
    start_stray_sigma: 0.8,
    end_stray_sigma: 0.9,
    stray: 0.25,
    location_weight: 30.0,
    shape_weight: 60.0,
    lm_weight: 1.0,
    shortlist: 80,
    prefilter: 1500,
    band: 0.1,
    minimum_length: 0.6,
    contraction_missing_pair: 3.0,
    evidence_step: 0.1,
    turn_window: 0.2,
    turn_from: 35.0,
    turn_full: 120.0,
    dwell_window: 0.1,
    dwell_from: 1.3,
    dwell_full: 4.0,
    evidence_floor: 0.1,
    evidence_spacing: 0.8,
    evidence_guard: 0.7,
    evidence_sigma: 0.35,
    evidence_reach: 1.4,
    unexplained_cost: 6.0,
    straight_key_cost: 2.5,
    corner_key_cost: 2.0,
    straight_angle: 20.0,
};

impl Parameters {
    /// -ln of a point landing `squared` pitches² from a key's centre under
    /// a tight and a stray spread; 0 at the centre.
    fn cost(&self, squared: f64, sigma: f64, straying: f64) -> f64 {
        let near = (1.0 - self.stray) / (sigma * sigma);
        let far = self.stray / (straying * straying);
        let density = near * (-squared / (2.0 * sigma * sigma)).exp()
            + far * (-squared / (2.0 * straying * straying)).exp();
        ((near + far) / density.max(f64::MIN_POSITIVE)).ln()
    }
}

/// A common English contraction's cost (-ln P), about a word ranked
/// 1,500th: Google Books splits them.
const CONTRACTION_COST: f64 = 7.5;
/// One of your own words, as the tap decoder scores it.
const OWN_WORD_COST: f64 = 11.0;
/// A rare name or abbreviation costs this much more (`SwipeReader.ranked`)
/// unless it is commoner than about the model's 2,500th word.
const NAME_COST: f64 = 4.0;
const COMMON_NAME_COST: f64 = 10.0;

const COMMONEST_CONTRACTIONS: [&str; 10] = [
    "i'm", "don't", "it's", "i'll", "can't", "that's", "didn't", "you're", "i've", "doesn't",
];
const COMMON_CONTRACTIONS: [&str; 19] = [
    "isn't",
    "there's",
    "let's",
    "won't",
    "what's",
    "he's",
    "she's",
    "wasn't",
    "i'd",
    "we're",
    "they're",
    "haven't",
    "couldn't",
    "wouldn't",
    "aren't",
    "you'll",
    "we'll",
    "shouldn't",
    "you've",
];

/// English contractions read beside the model's words: hex's
/// `englishFixes` that have an apostrophe and its suggest-only words.
const CONTRACTIONS: &str = "I'm I've don't can't won't didn't doesn't isn't aren't wasn't weren't \
    hasn't haven't hadn't wouldn't couldn't shouldn't mustn't needn't you're you've you'd you'll \
    they're they've they'd they'll we've she's he's it'll that's there's here's where's who's \
    what's how's when's why's ain't y'all o'clock ma'am c'mon would've could've should've \
    might've must've it'd that'd who'd there'd what'd how'd he'd that'll who'll there'll what'll \
    shan't mightn't I'll I'd we're we'd we'll it's let's he'll she'll";

/// An English contraction's cost by how often a chat uses it: the commonest
/// like a word ranked about 300th, common ones at [`CONTRACTION_COST`], the
/// rest ("he'll", "ma'am") about 10,000th.
fn cost_of_contraction(word: &str) -> f64 {
    let lower = word.to_lowercase();
    if COMMONEST_CONTRACTIONS.contains(&lower.as_str()) {
        CONTRACTION_COST - 1.5
    } else if COMMON_CONTRACTIONS.contains(&lower.as_str()) {
        CONTRACTION_COST
    } else {
        CONTRACTION_COST + 2.0
    }
}

/// A word read beside the model's: as you'd see it ("I'm"), its cost, and
/// whether it is a contraction its first word's pairs weigh.
struct ExtraWord<'a> {
    text: &'a str,
    cost: f64,
    contraction: bool,
}

/// Words read beside a model's, each with its own cost (-ln P): English
/// contractions, which Google Books barely counts ("do n't"), and your own
/// words.
struct Extras {
    codes: Vec<Vec<usize>>,
    texts: Vec<String>,
    costs: Vec<f64>,
    /// The model's index of the same word, for its pairs.
    model_index: Vec<Option<usize>>,
    /// A contraction's first word in the model ("i" for "I'm").
    heads: Vec<Option<usize>>,
    /// The model's words read only as extra words.
    indices: HashSet<usize>,
}

impl Extras {
    fn new(model: &TypingModel, entries: &[ExtraWord]) -> Extras {
        let mut seen = HashSet::new();
        let mut x = Extras {
            codes: Vec::new(),
            texts: Vec::new(),
            costs: Vec::new(),
            model_index: Vec::new(),
            heads: Vec::new(),
            indices: HashSet::new(),
        };
        for e in entries {
            let lower = lookup(&e.text.to_lowercase());
            if lower.chars().count() < 2 || !seen.insert(lower.clone()) {
                continue;
            }
            let encoded: Vec<usize> = lower.chars().map(|c| model.code(c)).collect();
            if encoded.contains(&0) {
                continue;
            }
            let index = model.index(&lower);
            x.codes.push(encoded);
            x.texts.push(e.text.to_string());
            x.costs.push(e.cost);
            x.model_index.push(index);
            x.heads.push(
                e.contraction
                    .then(|| head(&lower))
                    .flatten()
                    .and_then(|h| model.index(h)),
            );
            x.indices.extend(index);
        }
        x
    }
}

/// A contraction's first word: "do" for "don't", "will" for "won't", "i"
/// for "i'm"; none for "ain't", "o'clock", "ma'am", "c'mon" (hex db22acef).
fn head(contraction: &str) -> Option<&str> {
    match contraction {
        "won't" => return Some("will"),
        "can't" => return Some("can"),
        "shan't" => return Some("shall"),
        "y'all" => return Some("you"),
        "ain't" | "o'clock" | "ma'am" | "c'mon" => return None,
        _ => {}
    }
    if let Some(h) = contraction.strip_suffix("n't") {
        return (!h.is_empty()).then_some(h);
    }
    match contraction.find('\'') {
        Some(at) if at > 0 => Some(&contraction[..at]),
        _ => None,
    }
}

const SKIP: i32 = -1;
const MISSING: i32 = -2;

/// The letters a person swipes through for one without a key.
fn spelled(c: char) -> Vec<char> {
    match c {
        'ß' => vec!['s'],
        'œ' => vec!['o', 'e'],
        'æ' => vec!['a', 'e'],
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => vec!['a'],
        'ç' | 'ć' | 'č' => vec!['c'],
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' => vec!['e'],
        'ì' | 'í' | 'î' | 'ï' => vec!['i'],
        'ñ' | 'ń' => vec!['n'],
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' => vec!['o'],
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => vec!['u'],
        'ý' | 'ÿ' => vec!['y'],
        'ś' | 'š' => vec!['s'],
        'ź' | 'ż' | 'ž' => vec!['z'],
        _ => Vec::new(),
    }
}

/// The grid's letter keys in pitches, and which keys each of the model's
/// letters types through: its own, else its unaccented letter's (é on e),
/// else the keys a person swipes for it (ß on s, œ on o and e); the
/// apostrophe has none and is skipped.
struct Keys {
    x: Vec<f64>,
    y: Vec<f64>,
    primary: Vec<usize>,
    first: Vec<i32>,
    second: Vec<i32>,
    codes_of_key: Vec<Vec<usize>>,
}

impl Keys {
    fn new(model: &TypingModel, grid: &KeyGrid, gesture: &Gesture) -> Keys {
        let mut letters: Vec<(char, f64, f64)> = grid
            .centres
            .iter()
            .filter(|(c, _)| *c != '\'')
            .map(|&(c, p)| (c, p.x / grid.pitch_x, p.y / grid.pitch_y))
            .collect();
        // The first copy of a split letter serves interior positions. Keep
        // both centres for the endpoints, even if the path crosses the other.
        let distance = |&(_, x, y): &(char, f64, f64)| {
            distance_to_polyline(x, y, &gesture.raw_x, &gesture.raw_y)
        };
        letters.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| distance(a).total_cmp(&distance(b)))
        });
        let index = |c: char| letters.iter().position(|l| l.0 == c);
        let alphabet = model.alphabet();
        let mut first = vec![MISSING; alphabet + 1];
        let mut second = vec![-1; alphabet + 1];
        let mut by_key = vec![Vec::new(); letters.len()];
        let apostrophe = model.apostrophe();
        for code in 1..=alphabet {
            if code == apostrophe {
                first[code] = SKIP;
                continue;
            }
            let c = model.character(code);
            let own = index(c).or_else(|| index(model.character(model.base(code))));
            let keys: Vec<Option<usize>> = match own {
                Some(k) => vec![Some(k)],
                None => spelled(c).into_iter().map(index).collect(),
            };
            if keys.is_empty() || keys.iter().any(Option::is_none) {
                continue;
            }
            let keys: Vec<usize> = keys.into_iter().flatten().collect();
            first[code] = keys[0] as i32;
            if let Some(&k) = keys.get(1) {
                second[code] = k as i32;
            }
            by_key[keys[0]].push(code);
        }
        Keys {
            x: letters.iter().map(|l| l.1).collect(),
            y: letters.iter().map(|l| l.2).collect(),
            primary: letters.iter().filter_map(|l| index(l.0)).collect(),
            first,
            second,
            codes_of_key: by_key,
        }
    }
    fn len(&self) -> usize {
        self.x.len()
    }
    fn skips(&self, code: usize) -> bool {
        self.first[code] == SKIP
    }
    fn last(&self, code: usize) -> i32 {
        if self.second[code] >= 0 {
            self.second[code]
        } else {
            self.first[code]
        }
    }
}

/// The finger's path in pitches without repeated points, resampled, its
/// shape, and where it turned or paused.
struct Gesture {
    raw_x: Vec<f64>,
    raw_y: Vec<f64>,
    length: f64,
    points_x: Vec<f64>,
    points_y: Vec<f64>,
    shape_x: Vec<f64>,
    shape_y: Vec<f64>,
    evidence_x: Vec<f64>,
    evidence_y: Vec<f64>,
    strength: Vec<f64>,
    timed: bool,
}

impl Gesture {
    /// `times` in seconds, one per point.
    fn of(path: &[(f64, f64)], times: Option<&[f64]>, pitch_x: f64, pitch_y: f64) -> Option<Self> {
        let t = times.filter(|t| t.len() >= path.len());
        let (mut raw_x, mut raw_y, mut stamps) = (Vec::new(), Vec::new(), Vec::new());
        let mut length = 0.0;
        for (i, &(x, y)) in path.iter().enumerate() {
            let (vx, vy) = (x / pitch_x, y / pitch_y);
            if let (Some(&lx), Some(&ly)) = (raw_x.last(), raw_y.last()) {
                let step = hypot(vx - lx, vy - ly);
                if step <= 1e-4 {
                    continue;
                }
                length += step;
            }
            raw_x.push(vx);
            raw_y.push(vy);
            // A still finger sends no points: the time it stayed goes to
            // the next one's step.
            if let Some(t) = t {
                stamps.push(stamps.last().map_or(t[i], |&s: &f64| t[i].max(s)));
            }
        }
        let n = raw_x.len();
        if n < 2 || length <= 0.0 {
            return None;
        }
        let mut px = vec![0.0; P.samples];
        let mut py = vec![0.0; P.samples];
        resample(&raw_x, &raw_y, n, length, &mut px, &mut py);
        let (sx, sy) = normalized(&px, &py);
        let timed = t.is_some() && stamps[n - 1] - stamps[0] > 0.02;
        let (ex, ey, strength) = evidence(&raw_x, &raw_y, timed.then_some(&stamps[..]), length);
        Some(Gesture {
            raw_x,
            raw_y,
            length,
            points_x: px,
            points_y: py,
            shape_x: sx,
            shape_y: sy,
            evidence_x: ex,
            evidence_y: ey,
            strength,
            timed,
        })
    }
}

/// One reading: the word as the model spells it (lowercase, with its
/// accents), or an extra word as given, and its cost in nats.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub text: String,
    pub cost: f64,
}

/// The likeliest words of one model for a swipe along `path` (pixels of
/// `grid`, `times` in seconds), best first; empty when it can't be read as
/// one. `previous` is the word before, lowercase.
fn read_model(
    model: &TypingModel,
    extras: &Extras,
    path: &[(f64, f64)],
    times: Option<&[f64]>,
    grid: &KeyGrid,
    previous: Option<&str>,
    limit: usize,
) -> Vec<Candidate> {
    let swears = false;
    if grid.pitch_x <= 0.0 || grid.pitch_y <= 0.0 || path.len() < 2 || limit == 0 {
        return Vec::new();
    }
    let Some(g) = Gesture::of(path, times, grid.pitch_x, grid.pitch_y) else {
        return Vec::new();
    };
    if g.length < P.minimum_length {
        return Vec::new();
    }
    let keys = Keys::new(model, grid, &g);
    if keys.len() < 2 || keys.len() > 64 {
        return Vec::new();
    }
    let n_raw = g.raw_x.len();
    let (start_x, start_y) = (g.raw_x[0], g.raw_y[0]);
    let (end_x, end_y) = (g.raw_x[n_raw - 1], g.raw_y[n_raw - 1]);

    // 1. The keys the word may start and end on, and how near the path
    // passes each key.
    let near: Vec<f64> = (0..keys.len())
        .map(|k| distance_to_polyline(keys.x[k], keys.y[k], &g.raw_x, &g.raw_y))
        .collect();
    let mut start_cost = vec![f64::INFINITY; keys.len()];
    let mut end_cost = vec![f64::INFINITY; keys.len()];
    let mut start_at = [None; 64];
    let mut end_at = [None; 64];
    let starts = nearest(&keys, start_x, start_y, P.start_radius, P.max_start_keys);
    for &(k, squared) in &starts {
        start_at[keys.primary[k]].get_or_insert(k);
        start_cost[k] = P.cost(squared, P.start_sigma, P.start_stray_sigma);
    }
    for (k, squared) in nearest(&keys, end_x, end_y, P.end_radius, P.max_end_keys) {
        end_at[keys.primary[k]].get_or_insert(k);
        end_cost[k] = P.cost(squared, P.end_sigma, P.end_stray_sigma);
    }

    // 2. Words that start on a start key, end on an end key, keep near the
    // path and are about as long: their keys (repeats run together,
    // apostrophes left out). An id is a model word's index, or -1 - n for
    // extra word n.
    let mut words: Vec<i64> = Vec::new();
    let mut offsets: Vec<usize> = vec![0];
    let mut sequence: Vec<usize> = Vec::new();
    let mut lengths: Vec<f64> = Vec::new();
    let mut nearness: Vec<f64> = Vec::new();
    let mut scratch = [0usize; 64];
    let mut consider = |word: &[usize], id: i64| {
        // The last key first: most words end elsewhere.
        let mut j = word.len().saturating_sub(1);
        while j > 0 && keys.skips(word[j]) {
            j -= 1;
        }
        if j == 0 {
            return;
        }
        let end_key = keys.last(word[j]);
        if end_key < 0 {
            return;
        }
        let Some(end) = end_at[end_key as usize] else {
            return;
        };
        let (mut n, mut last) = (0usize, -1i32);
        for &code in word {
            if keys.skips(code) {
                continue;
            }
            let first = keys.first[code];
            if first < 0 {
                return;
            }
            for k in [first, keys.second[code]] {
                if k < 0 || k == last {
                    continue;
                }
                let ku = k as usize;
                if n >= scratch.len() || near[ku] > P.near_radius {
                    return;
                }
                scratch[n] = ku;
                n += 1;
                last = k;
            }
        }
        if n < 2 {
            return;
        }
        let Some(start) = start_at[scratch[0]] else {
            return;
        };
        scratch[0] = start;
        scratch[n - 1] = end;
        let mut length = 0.0;
        let mut squares = near[start] * near[start];
        for pair in scratch[..n].windows(2) {
            let (a, b) = (pair[0], pair[1]);
            length += hypot(keys.x[a] - keys.x[b], keys.y[a] - keys.y[b]);
            squares += near[b] * near[b];
        }
        let ratio = length / g.length;
        if !(P.min_length_ratio..=P.max_length_ratio).contains(&ratio) {
            return;
        }
        sequence.extend_from_slice(&scratch[..n]);
        words.push(id);
        lengths.push(length);
        offsets.push(sequence.len());
        nearness.push(squares / n as f64);
    };
    let mut codes = [0usize; 64];
    for &(s, _) in &starts {
        let key = keys.primary[s];
        if start_at[key] != Some(s) {
            continue;
        }
        for &code in &keys.codes_of_key[key] {
            for i in model.starting_with(code) {
                if model.never.blocks(i, swears, -1) || extras.indices.contains(&i) {
                    continue;
                }
                let n = model.codes(i, &mut codes);
                consider(&codes[..n], i as i64);
            }
        }
    }
    for (n, c) in extras.codes.iter().enumerate() {
        if c.len() <= 64 {
            consider(c, -1 - n as i64);
        }
    }
    if words.is_empty() {
        return Vec::new();
    }

    // 3. A quick point-by-point pass over them all, then the aligned pass
    // for the best.
    let samples = P.samples;
    let band = ((P.band * samples as f64) as usize).max(1);
    let mut template_x = vec![0.0; samples];
    let mut template_y = vec![0.0; samples];
    let mut vx = [0.0f64; 64];
    let mut vy = [0.0f64; 64];
    let mut spatial = |c: usize, aligned: bool| -> f64 {
        let (from, to) = (offsets[c], offsets[c + 1]);
        let m = to - from;
        for v in from..to {
            vx[v - from] = keys.x[sequence[v]];
            vy[v - from] = keys.y[sequence[v]];
        }
        resample(&vx, &vy, m, lengths[c], &mut template_x, &mut template_y);
        let location = if aligned {
            warped_distance(&g.points_x, &g.points_y, &template_x, &template_y, band)
        } else {
            mean_squared_distance(&g.points_x, &g.points_y, &template_x, &template_y)
        };
        let shape = shape_distance(&g.shape_x, &g.shape_y, &template_x, &template_y);
        let evidence = if aligned {
            evidence_cost(&vx[..m], &vy[..m], &g)
        } else {
            0.0
        };
        start_cost[sequence[from]]
            + end_cost[sequence[to - 1]]
            + P.location_weight * location
            + P.shape_weight * shape
            + evidence
    };
    let lm = |id: i64, previous: i32| lm_cost(model, extras, id, previous);
    let mut pool: Vec<usize> = (0..words.len()).collect();
    if pool.len() > P.prefilter {
        let rough: Vec<f64> = pool
            .iter()
            .map(|&c| {
                start_cost[sequence[offsets[c]]]
                    + end_cost[sequence[offsets[c + 1] - 1]]
                    + P.location_weight * nearness[c]
                    + P.lm_weight * lm(words[c], -1)
            })
            .collect();
        pool.sort_by(|&a, &b| rough[a].total_cmp(&rough[b]));
        pool.truncate(P.prefilter);
    }
    let quick: Vec<f64> = pool
        .iter()
        .map(|&c| spatial(c, false) + P.lm_weight * lm(words[c], -1))
        .collect();
    let mut order: Vec<usize> = (0..pool.len()).collect();
    order.sort_by(|&a, &b| quick[a].total_cmp(&quick[b]));

    let previous_word = previous
        .and_then(|p| model.index(&p.to_lowercase()))
        .map_or(-1, |i| i as i32);
    let mut scored: Vec<(i64, f64)> = Vec::new();
    for &q in order.iter().take(limit.max(P.shortlist)) {
        let c = pool[q];
        let word = words[c];
        if word >= 0
            && model
                .never
                .blocks_following(word as usize, swears, previous_word)
        {
            continue;
        }
        scored.push((
            word,
            spatial(c, true) + P.lm_weight * lm(word, previous_word),
        ));
    }
    scored.sort_by(|a, b| a.1.total_cmp(&b.1));
    scored
        .into_iter()
        .take(limit)
        .map(|(word, cost)| Candidate {
            text: if word >= 0 {
                model.text(word as usize)
            } else {
                extras.texts[(-1 - word) as usize].clone()
            },
            cost,
        })
        .collect()
}

/// -ln P(word | previous) with the unigram backoff, as the tap decoder's;
/// an extra word's own cost when lower.
fn lm_cost(model: &TypingModel, extras: &Extras, id: i64, previous: i32) -> f64 {
    if id >= 0 {
        return model.language_cost(previous, id as usize);
    }
    let n = (-1 - id) as usize;
    let mut own = 0.92 + extras.costs[n];
    // A contraction is as much likelier after the word before as its first
    // word is.
    if let Some(head) = extras.heads[n]
        && previous >= 0
    {
        let alone = 0.92 + model.unigram_cost(head);
        let pair = model
            .pair_cost(previous, head)
            .unwrap_or(alone + P.contraction_missing_pair);
        own += pair - alone;
    }
    match extras.model_index[n] {
        Some(index) => own.min(model.language_cost(previous, index)),
        None => own,
    }
}

fn hypot(dx: f64, dy: f64) -> f64 {
    (dx * dx + dy * dy).sqrt()
}

/// The keys within `radius` of the point, nearest first, at most `limit`,
/// with their squared distances; the nearest two however far.
fn nearest(keys: &Keys, px: f64, py: f64, radius: f64, limit: usize) -> Vec<(usize, f64)> {
    let mut sorted: Vec<(usize, f64)> = (0..keys.len())
        .map(|k| {
            let (dx, dy) = (keys.x[k] - px, keys.y[k] - py);
            (k, dx * dx + dy * dy)
        })
        .collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let found: Vec<(usize, f64)> = sorted
        .iter()
        .take(limit)
        .filter(|(_, sq)| *sq <= radius * radius)
        .copied()
        .collect();
    if found.len() < 2 {
        sorted.truncate(limit.min(2));
        sorted
    } else {
        found
    }
}

fn distance_to_polyline(px: f64, py: f64, lx: &[f64], ly: &[f64]) -> f64 {
    let mut best = f64::INFINITY;
    for i in 1..lx.len() {
        let (ax, ay) = (lx[i - 1], ly[i - 1]);
        let (dx, dy) = (lx[i] - ax, ly[i] - ay);
        let span = dx * dx + dy * dy;
        let t = if span > 0.0 {
            ((px - ax) * dx + (py - ay) * dy) / span
        } else {
            0.0
        }
        .clamp(0.0, 1.0);
        let (ex, ey) = (px - (ax + t * dx), py - (ay + t * dy));
        best = best.min(ex * ex + ey * ey);
    }
    best.sqrt()
}

/// The first `count` points of a line `length` long, evenly spaced along it
/// into the outputs, first and last included.
fn resample(
    lx: &[f64],
    ly: &[f64],
    count: usize,
    length: f64,
    out_x: &mut [f64],
    out_y: &mut [f64],
) {
    let samples = out_x.len();
    out_x[0] = lx[0];
    out_y[0] = ly[0];
    out_x[samples - 1] = lx[count - 1];
    out_y[samples - 1] = ly[count - 1];
    if samples <= 2 {
        return;
    }
    let step = length / (samples - 1) as f64;
    let mut segment = 0;
    let mut walked = 0.0;
    let one = 1.min(count - 1);
    let mut span = hypot(lx[one] - lx[0], ly[one] - ly[0]);
    for i in 1..samples - 1 {
        let target = step * i as f64;
        while walked + span < target && segment + 2 < count {
            walked += span;
            segment += 1;
            span = hypot(lx[segment + 1] - lx[segment], ly[segment + 1] - ly[segment]);
        }
        let b = (segment + 1).min(count - 1);
        let t = if span > 0.0 {
            ((target - walked) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out_x[i] = lx[segment] + t * (lx[b] - lx[segment]);
        out_y[i] = ly[segment] + t * (ly[b] - ly[segment]);
    }
}

/// Centroid, and the scale that makes the bounding box's longer side 1.
fn frame(xs: &[f64], ys: &[f64]) -> (f64, f64, f64) {
    let (mut sx, mut sy) = (0.0, 0.0);
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for (&x, &y) in xs.iter().zip(ys) {
        sx += x;
        sy += y;
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    let side = (max_x - min_x).max(max_y - min_y);
    let n = xs.len() as f64;
    (sx / n, sy / n, if side > 1e-6 { 1.0 / side } else { 1.0 })
}

fn normalized(xs: &[f64], ys: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let (cx, cy, scale) = frame(xs, ys);
    (
        xs.iter().map(|x| (x - cx) * scale).collect(),
        ys.iter().map(|y| (y - cy) * scale).collect(),
    )
}

/// Mean squared distance between the gesture's normalized shape and the
/// template's.
fn shape_distance(sx: &[f64], sy: &[f64], tx: &[f64], ty: &[f64]) -> f64 {
    let (cx, cy, scale) = frame(tx, ty);
    let mut total = 0.0;
    for i in 0..sx.len() {
        let dx = sx[i] - (tx[i] - cx) * scale;
        let dy = sy[i] - (ty[i] - cy) * scale;
        total += dx * dx + dy * dy;
    }
    total / sx.len() as f64
}

fn mean_squared_distance(ax: &[f64], ay: &[f64], bx: &[f64], by: &[f64]) -> f64 {
    let mut total = 0.0;
    for i in 0..ax.len() {
        let (dx, dy) = (ax[i] - bx[i], ay[i] - by[i]);
        total += dx * dx + dy * dy;
    }
    total / ax.len() as f64
}

/// Dynamic time warping of two equally long point lists within a band,
/// symmetric steps (a diagonal step counts twice), as a mean squared
/// distance.
fn warped_distance(ax: &[f64], ay: &[f64], bx: &[f64], by: &[f64], band: usize) -> f64 {
    let n = ax.len();
    let mut prev = vec![f64::INFINITY; n];
    let mut cur = vec![f64::INFINITY; n];
    for i in 0..n {
        cur.fill(f64::INFINITY);
        let (lo, hi) = (i.saturating_sub(band), (i + band).min(n - 1));
        for j in lo..=hi {
            let (dx, dy) = (ax[i] - bx[j], ay[i] - by[j]);
            let c = dx * dx + dy * dy;
            let mut best = if i == 0 && j == 0 {
                2.0 * c
            } else {
                f64::INFINITY
            };
            if i > 0 && j > 0 {
                best = best.min(prev[j - 1] + 2.0 * c);
            }
            if i > 0 {
                best = best.min(prev[j] + c);
            }
            if j > 0 {
                best = best.min(cur[j - 1] + c);
            }
            cur[j] = best;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[n - 1] / (2 * n) as f64
}

/// The path's turns and pauses in order along it (x, y, strength): the path
/// is read every `evidence_step` pitches; a point scores by how sharply the
/// path turns there and how long the finger took over it against the rest
/// of the swipe; the strongest at least `evidence_spacing` apart, away from
/// the ends, count.
fn evidence(
    raw_x: &[f64],
    raw_y: &[f64],
    times: Option<&[f64]>,
    length: f64,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let none = (Vec::new(), Vec::new(), Vec::new());
    let raw_count = raw_x.len();
    let count = (length / P.evidence_step) as usize + 1;
    if count < 5 {
        return none;
    }
    let mut px = vec![0.0; count];
    let mut py = vec![0.0; count];
    resample(raw_x, raw_y, raw_count, length, &mut px, &mut py);
    let step = length / (count - 1) as f64;
    let mut score = vec![0.0; count];
    let k = ((P.turn_window / step).round() as usize).max(1);
    if count > 2 * k {
        for i in k..count - k {
            let (ax, ay) = (px[i] - px[i - k], py[i] - py[i - k]);
            let (bx, by) = (px[i + k] - px[i], py[i + k] - py[i]);
            let angle = (ax * by - ay * bx)
                .abs()
                .atan2(ax * bx + ay * by)
                .to_degrees();
            score[i] = ((angle - P.turn_from) / (P.turn_full - P.turn_from)).clamp(0.0, 1.0);
        }
    }
    let guard = (P.evidence_guard / step).ceil() as usize;
    if count <= 2 * guard + 1 {
        return none;
    }
    if let Some(times) = times {
        // The time at each point read, from the raw points' times along the path.
        let mut at = vec![0.0; count];
        let mut segment = 0;
        let mut walked = 0.0;
        let mut span = hypot(raw_x[1] - raw_x[0], raw_y[1] - raw_y[0]);
        for (i, a) in at.iter_mut().enumerate() {
            let target = step * i as f64;
            while walked + span < target && segment + 2 < raw_count {
                walked += span;
                segment += 1;
                span = hypot(
                    raw_x[segment + 1] - raw_x[segment],
                    raw_y[segment + 1] - raw_y[segment],
                );
            }
            let t = if span > 0.0 {
                ((target - walked) / span).clamp(0.0, 1.0)
            } else {
                0.0
            };
            *a = times[segment] + t * (times[(segment + 1).min(raw_count - 1)] - times[segment]);
        }
        let w = ((P.dwell_window / step).round() as usize).max(1);
        let per_pitch: Vec<f64> = (0..count)
            .map(|i| {
                let (lo, hi) = (i.saturating_sub(w), (i + w).min(count - 1));
                (at[hi] - at[lo]) / (step * (hi - lo) as f64)
            })
            .collect();
        let mut middle = per_pitch[guard..count - guard].to_vec();
        middle.sort_by(f64::total_cmp);
        let median = middle[middle.len() / 2];
        if median > 0.0 {
            let (from, full) = (P.dwell_from.ln(), P.dwell_full.ln());
            for i in guard..count - guard {
                if per_pitch[i] > 0.0 {
                    let dwell =
                        (((per_pitch[i] / median).ln() - from) / (full - from)).clamp(0.0, 1.0);
                    score[i] = score[i].max(dwell);
                }
            }
        }
    }
    // The strongest first, each keeping its neighbours within the spacing out.
    let spacing = ((P.evidence_spacing / step).round() as usize).max(1);
    let mut order: Vec<usize> = (guard..count - guard)
        .filter(|&i| score[i] >= P.evidence_floor)
        .collect();
    order.sort_by(|&a, &b| score[b].total_cmp(&score[a]).then(a.cmp(&b)));
    let mut taken: Vec<usize> = Vec::new();
    for i in order {
        if taken.iter().all(|&t| t.abs_diff(i) >= spacing) {
            taken.push(i);
        }
    }
    taken.sort_unstable();
    (
        taken.iter().map(|&i| px[i]).collect(),
        taken.iter().map(|&i| py[i]).collect(),
        taken.iter().map(|&i| score[i]).collect(),
    )
}

/// Nats for how well a word's keys (`kx`, `ky`, in pitches) account for the
/// path's turns and pauses, in order: an edit distance where a key accounts
/// for the ones near it, a turn or pause no key accounts for costs by its
/// strength, and a key with none costs `corner_key_cost` where the word
/// turns, `straight_key_cost` where it goes straight on (when the path has
/// times). The first and last keys cost nothing without one.
fn evidence_cost(kx: &[f64], ky: &[f64], g: &Gesture) -> f64 {
    let n = g.strength.len();
    let m = kx.len();
    if m < 2 {
        return 0.0;
    }
    let reach = P.evidence_reach * P.evidence_reach;
    let spread = 2.0 * P.evidence_sigma * P.evidence_sigma;
    let straight = P.straight_angle.to_radians().cos();
    let missing = |i: usize| -> f64 {
        if i == 0 || i >= m - 1 {
            return 0.0;
        }
        let (ax, ay) = (kx[i] - kx[i - 1], ky[i] - ky[i - 1]);
        let (bx, by) = (kx[i + 1] - kx[i], ky[i + 1] - ky[i]);
        let (la, lb) = (hypot(ax, ay), hypot(bx, by));
        if la <= 1e-6 || lb <= 1e-6 {
            return 0.0;
        }
        if (ax * bx + ay * by) / (la * lb) >= straight {
            if g.timed { P.straight_key_cost } else { 0.0 }
        } else {
            P.corner_key_cost
        }
    };
    let accounts = |i: usize, j: usize| -> f64 {
        let (dx, dy) = (kx[i] - g.evidence_x[j], ky[i] - g.evidence_y[j]);
        let d = dx * dx + dy * dy;
        if d <= reach {
            d / spread
        } else {
            f64::INFINITY
        }
    };
    let unexplained = |j: usize| P.unexplained_cost * g.strength[j];
    // Row i: keys 0..=i placed; column j: the first j turns and pauses read.
    let mut prev = vec![0.0; n + 1];
    let mut cur = vec![0.0; n + 1];
    for j in 0..n {
        prev[j + 1] = prev[j] + unexplained(j).min(accounts(0, j));
    }
    for i in 1..m {
        let skip = missing(i);
        cur[0] = prev[0] + skip;
        for j in 0..n {
            let near = accounts(i, j);
            let mut best = prev[j + 1] + skip;
            best = best.min(prev[j] + near);
            best = best.min(cur[j] + unexplained(j).min(near));
            cur[j + 1] = best;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[n]
}

/// What the swipe worker reads: the session's snapshot at the request.
#[derive(Clone, Debug)]
pub struct SwipeQuery {
    /// The finger's path, pixels of `grid`.
    pub path: Vec<(f32, f32)>,
    /// When each point was reached (milliseconds, one clock); empty when
    /// unknown (then only the path's turns count, not its pauses).
    pub times: Vec<f64>,
    /// The letter keys of the layer swiped on.
    pub grid: std::sync::Arc<KeyGrid>,
    /// The text before the cursor (the word before weighs each reading).
    pub before: String,
    pub mode: LangMode,
    /// −1 (English) … +1 (Swedish), the session's language evidence.
    pub second_bias: f32,
    /// A preview while the finger is still moving.
    pub live: bool,
}

/// The best `limit` words for a swipe, best first, as they go in
/// mid-sentence ("I", names the books capitalise, your own spellings):
/// every language the mode reads, each paying its penalty, with English's
/// contractions and your words beside the models'. Suppressed words never
/// appear.
pub fn read(
    languages: &Languages,
    user: &UserWords,
    personal: &Personal,
    q: &SwipeQuery,
    limit: usize,
) -> Vec<String> {
    read_scored(languages, user, personal, q, limit).words
}

/// A swipe's readings, best first, with their costs (nats, lower is
/// likelier) and how long reading took when measured.
#[derive(Clone, Debug, Default)]
pub struct Read {
    pub words: Vec<String>,
    pub costs: Vec<f64>,
    pub decode_us: Option<u64>,
}

impl From<Vec<String>> for Read {
    fn from(words: Vec<String>) -> Read {
        Read {
            words,
            ..Read::default()
        }
    }
}

/// [`read`] with each reading's cost.
pub fn read_scored(
    languages: &Languages,
    user: &UserWords,
    personal: &Personal,
    q: &SwipeQuery,
    limit: usize,
) -> Read {
    let mut langs = languages.clone();
    langs.weigh(&weights_for(q.mode, q.second_bias));
    let path: Vec<(f64, f64)> = q
        .path
        .iter()
        .map(|&(x, y)| (f64::from(x), f64::from(y)))
        .collect();
    let times: Option<Vec<f64>> =
        (q.times.len() == q.path.len()).then(|| q.times.iter().map(|t| t / 1000.0).collect());
    let previous = super::word::previous_word(&q.before);
    let previous = (!previous.is_empty()).then_some(previous.as_str());
    let own: Vec<&str> = (0..user.size()).map(|i| user.text(i)).collect();
    let mut found: Vec<(String, f64)> = Vec::new();
    for (_, model, penalty) in langs.active() {
        let mut entries: Vec<ExtraWord> = Vec::new();
        if model.language() == "en" {
            entries.extend(CONTRACTIONS.split_whitespace().map(|c| ExtraWord {
                text: c,
                cost: cost_of_contraction(c),
                contraction: true,
            }));
        }
        entries.extend(own.iter().map(|w| ExtraWord {
            text: w,
            cost: OWN_WORD_COST,
            contraction: false,
        }));
        let extras = Extras::new(model, &entries);
        for c in read_model(
            model,
            &extras,
            &path,
            times.as_deref(),
            &q.grid,
            previous,
            limit.max(3),
        ) {
            let name = rare_name(model, user, &c.text);
            let cost = c.cost + P.lm_weight * penalty + if name { NAME_COST } else { 0.0 };
            let mut display = cased(model, user, &c.text);
            if model.language() == "en"
                && !personal.is_known(&display)
                && !personal.is_suppressed(&display)
                && let Some(local) =
                    super::regional::English::for_mode(q.mode).and_then(|e| e.form(&display))
            {
                display = local;
            }
            found.push((display, cost));
        }
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    let key = |w: &str| lookup(&w.to_lowercase());
    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(|(w, _)| {
            let k = key(w);
            !personal.is_suppressed(&k)
                && !personal.is_suppressed(&k.replace('\'', "\u{2019}"))
                && seen.insert(k)
        })
        .take(limit)
        .fold(Read::default(), |mut r, (w, c)| {
            r.words.push(w);
            r.costs.push(c);
            r
        })
}

/// A rare name or abbreviation (`SwipeReader.ranked`): the model's
/// lowercase list holds names a loose swipe of a common word could read as.
/// Common ones and your own words cost nothing more, nor does any in
/// English, whose model holds names at their own counts.
fn rare_name(model: &TypingModel, user: &UserWords, text: &str) -> bool {
    if model.language() == "en"
        || text != text.to_lowercase()
        || text.chars().count() < 2
        || model.capitals_percent(text) < 95
        || user.owns(text)
    {
        return false;
    }
    model
        .index(text)
        .is_none_or(|i| model.unigram_cost(i) > COMMON_NAME_COST)
}

/// A reading as it goes in mid-sentence (hex's `swiped`): English "i" and
/// its contractions take their capital, and so do words with a spelling of
/// their own and names the books nearly always capitalise; your own words
/// keep your spelling unless that is an ordinary word with a stray capital.
fn cased(model: &TypingModel, user: &UserWords, reading: &str) -> String {
    let lower = reading.to_lowercase();
    if user.owns(reading) {
        let ordinary = model
            .index(&lookup(&lower))
            .is_some_and(|_| model.capitals_percent(&lower) < 95);
        return if !reading.chars().skip(1).any(char::is_uppercase) && ordinary {
            lower
        } else {
            reading.to_string()
        };
    }
    if model.language() == "en" && (lower == "i" || lower.starts_with("i'")) {
        return format!("I{}", &lower[1..]);
    }
    if lower.chars().count() < 2 {
        return lower;
    }
    if let Some(s) = model.spelling(&lower) {
        return s;
    }
    if model.capitals_percent(&lower) >= 95 {
        return super::english::capitalize_first(&lower);
    }
    lower
}
