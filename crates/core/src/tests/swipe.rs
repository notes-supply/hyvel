//! Swipe typing: the decoder (hex's, over the shipped typing models) with
//! synthetic swipes, and the session's swipe gesture end to end.

use crate::config::Config;
use crate::dataset::{Body, EditOp, Envelope, MotionAction, Outcome, RawSample, Via};
use crate::effect::Effect;
use crate::predict::LangMode;
use crate::predict::personal::Personal;
use crate::session::{EditorKind, EditorProfile, EnterAction};
use crate::snapshot::snapshot;
use crate::typing::swipe::SwipeQuery;
use crate::typing::{KeyGrid, KeyPoint, UserWords};

use super::TEXT;
use super::agent_log::Doc;
use super::contextual::typing;
use super::typing_features::H;

/// A letter key as drawn: centre and size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LetterKey {
    pub(crate) ch: char,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

/// A QWERTY letter block: 100 × 150 px keys, rows offset as drawn.
pub(crate) fn qwerty() -> Vec<LetterKey> {
    let rows: [(&str, f32); 3] = [("qwertyuiop", 0.0), ("asdfghjkl", 0.5), ("zxcvbnm", 1.5)];
    let mut keys = Vec::new();
    for (r, (letters, offset)) in rows.iter().enumerate() {
        for (c, ch) in letters.chars().enumerate() {
            keys.push(LetterKey {
                ch,
                x: (offset + c as f32 + 0.5) * 100.0,
                y: (r as f32 + 0.5) * 150.0,
                w: 100.0,
                h: 150.0,
            });
        }
    }
    keys
}

fn grid(keys: &[LetterKey]) -> std::sync::Arc<KeyGrid> {
    let centres = keys
        .iter()
        .map(|k| {
            (
                k.ch,
                KeyPoint {
                    x: f64::from(k.x),
                    y: f64::from(k.y),
                },
            )
        })
        .collect();
    std::sync::Arc::new(KeyGrid::new(centres, 100.0, 150.0, None))
}

/// Deterministic noise (xorshift), uniform in [-1, 1].
pub(crate) struct Noise(u64);

impl Noise {
    pub(crate) fn new(seed: u64) -> Noise {
        Noise(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub(crate) fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
    /// Roughly normal (sum of three uniforms), unit spread.
    pub(crate) fn gauss(&mut self) -> f32 {
        (self.next() + self.next() + self.next()) * 1.0
    }
}

/// The key a person swipes for `c`: its own, or its base letter's (å ä ö
/// are hold-menu entries on the default layout).
fn key_of(keys: &[LetterKey], c: char) -> Option<LetterKey> {
    let base = match c {
        'å' | 'ä' | 'à' | 'á' | 'â' => 'a',
        'ö' | 'ó' | 'ô' => 'o',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'ü' | 'ú' => 'u',
        _ => c,
    };
    keys.iter().find(|k| k.ch == c || k.ch == base).copied()
}

fn length(path: &[(f32, f32)]) -> f32 {
    path.windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .sum()
}

/// `n` points evenly spaced along `points` by arc length (`n` ≥ 2).
fn resample(points: &[(f32, f32)], n: usize) -> Vec<(f32, f32)> {
    let total = length(points);
    if total <= f32::EPSILON || n < 2 {
        return vec![points[0]; n.max(1)];
    }
    let step = total / (n - 1) as f32;
    let mut out = vec![points[0]];
    let mut want = step;
    let mut walked = 0.0;
    for w in points.windows(2) {
        let seg = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
        while seg > 0.0 && walked + seg >= want && out.len() < n - 1 {
            let t = (want - walked) / seg;
            out.push((
                w[0].0 + t * (w[1].0 - w[0].0),
                w[0].1 + t * (w[1].1 - w[0].1),
            ));
            want += step;
        }
        walked += seg;
    }
    while out.len() < n {
        out.push(points[points.len() - 1]);
    }
    out
}

/// A human-like swipe of `word`: each key reached within a spread of
/// `sloppy` half-key sizes (a normal-ish deviation, so sometimes further),
/// corners rounded within a third of a key (a finger reaches the key at a
/// reversal), sampled every ~12 px. Letters without a key use their base
/// letter's key, as on the default layout; `'` has none.
pub(crate) fn synth_swipe(
    keys: &[LetterKey],
    word: &str,
    sloppy: f32,
    n: &mut Noise,
) -> Vec<(f32, f32)> {
    let mut pts: Vec<(f32, f32)> = Vec::new();
    let mut prev: Option<char> = None;
    for c in word.chars() {
        let Some(k) = key_of(keys, c) else {
            continue;
        };
        if prev == Some(k.ch) {
            continue;
        }
        prev = Some(k.ch);
        pts.push((
            k.x + n.gauss() * sloppy * k.w * 0.5,
            k.y + n.gauss() * sloppy * k.h * 0.5,
        ));
    }
    let r = keys.first().map_or(30.0, |k| k.w / 3.0);
    let mut path = pts.first().copied().into_iter().collect::<Vec<_>>();
    for i in 1..pts.len().saturating_sub(1) {
        let (a, b, c) = (pts[i - 1], pts[i], pts[i + 1]);
        let toward = |from: (f32, f32), to: (f32, f32), d: f32| {
            let len = (to.0 - from.0).hypot(to.1 - from.1).max(1e-3);
            let d = d.min(0.4 * len);
            (
                from.0 + (to.0 - from.0) / len * d,
                from.1 + (to.1 - from.1) / len * d,
            )
        };
        let (p0, p2) = (toward(b, a, r), toward(b, c, r));
        for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let u = 1.0 - t;
            path.push((
                u * u * p0.0 + 2.0 * u * t * b.0 + t * t * p2.0,
                u * u * p0.1 + 2.0 * u * t * b.1 + t * t * p2.1,
            ));
        }
    }
    if pts.len() > 1 {
        path.push(pts[pts.len() - 1]);
    }
    let len = length(&path);
    resample(&path, ((len / 12.0) as usize).max(2))
}

/// The commonest words of a typing model that a qwerty swipe can spell
/// (accents on their base keys) over two keys or more (one key is a tap),
/// commonest first.
fn common(lang: &str, count: usize) -> Vec<String> {
    let keys = qwerty();
    let models = typing();
    let Some(m) = models.models().find(|m| m.language() == lang) else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for (w, s) in (0..m.words()).map(|i| (m.text(i), -m.frequency_cost(i))) {
        let w = w.as_str();
        let path: Option<Vec<char>> = w.chars().map(|c| key_of(&keys, c).map(|k| k.ch)).collect();
        if let Some(mut path) = path {
            path.dedup();
            if path.len() >= 2 {
                all.push((w.to_string(), s));
            }
        }
    }
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    all.into_iter().take(count).map(|(w, _)| w).collect()
}

fn query(path: Vec<(f32, f32)>, before: &str, mode: LangMode) -> SwipeQuery {
    SwipeQuery {
        dictionary: None,
        path,
        times: Vec::new(),
        grid: grid(&qwerty()),
        before: before.to_string(),
        mode,
        live: false,
    }
}

fn decode(q: &SwipeQuery, limit: usize) -> Vec<String> {
    crate::typing::swipe::read(&typing(), &UserWords::default(), &Personal::new(), q, limit)
}

/// Top-1 and top-3 accuracy over `words` (lowercase comparison), and the
/// misses.
fn accuracy(words: &[String], mode: LangMode, sloppy: f32) -> (f32, f32, Vec<(String, String)>) {
    let layout = qwerty();
    let mut n = Noise::new(31);
    let (mut top1, mut top3) = (0, 0);
    let mut misses = Vec::new();
    for w in words {
        let got = decode(
            &query(synth_swipe(&layout, w, sloppy, &mut n), "", mode.clone()),
            3,
        );
        let hit = |g: &String| g.to_lowercase() == *w;
        if got.first().is_some_and(hit) {
            top1 += 1;
        } else {
            misses.push((w.clone(), got.first().cloned().unwrap_or_default()));
        }
        if got.iter().any(hit) {
            top3 += 1;
        }
    }
    let n = words.len() as f32;
    (top1 as f32 / n, top3 as f32 / n, misses)
}

#[test]
fn a_clean_swipe_over_a_word_decodes_to_it() {
    let layout = qwerty();
    let mut n = Noise::new(1);
    for w in [
        "hello", "the", "keyboard", "swipe", "typing", "because", "people", "world",
    ] {
        let got = decode(
            &query(
                synth_swipe(&layout, w, 0.0, &mut n),
                "",
                LangMode::Single("en"),
            ),
            5,
        );
        assert_eq!(got.first().map(String::as_str), Some(w), "{w}: {got:?}");
    }
}

/// As shipped: automatic language, no words before, the language evidence
/// leaning a little towards the word's language (as after a word or two).
#[test]
fn common_words_swiped_sloppily_are_found_in_both_languages() {
    for (lang, bias, floor1, floor3) in [("en", -0.3f32, 0.85f32, 0.95f32), ("sv", 0.3, 0.80, 0.93)]
    {
        let words = common(lang, 500);
        for sloppy in [0.3f32, 0.5] {
            let (top1, top3, misses) = accuracy(&words, LangMode::bilingual(bias), sloppy);
            eprintln!(
                "{lang} sloppy {sloppy}: top-1 {top1:.3} top-3 {top3:.3}; misses {:?}",
                &misses[..misses.len().min(30)]
            );
            if sloppy == 0.5 {
                assert!(top1 >= floor1, "{lang} top-1 {top1}");
                assert!(top3 >= floor3, "{lang} top-3 {top3}");
            }
        }
    }
}

#[test]
fn accents_contractions_and_names_go_in_as_written() {
    let layout = qwerty();
    let mut n = Noise::new(3);
    let mut best = |word: &str, mode: LangMode| {
        decode(&query(synth_swipe(&layout, word, 0.0, &mut n), "", mode), 3)
    };
    // Swedish å ä ö are swiped through a o: the word keeps its letters.
    assert!(best("också", LangMode::Single("sv")).contains(&"också".to_string()));
    // English contractions are read without their apostrophe's key.
    assert_eq!(best("dont", LangMode::Single("en"))[0], "don't");
    // English "i" and its contractions, and names, take their capital.
    assert_eq!(best("im", LangMode::Single("en"))[0], "I'm");
    assert_eq!(best("monday", LangMode::Single("en"))[0], "Monday");
}

#[test]
fn your_own_words_are_swiped_your_way_and_suppressed_ones_never() {
    let layout = qwerty();
    let mut n = Noise::new(8);
    let q = query(
        synth_swipe(&layout, "hyvel", 0.0, &mut n),
        "",
        LangMode::Single("en"),
    );
    let user = UserWords::new(["Hyvel"]);
    let got = crate::typing::swipe::read(&typing(), &user, &Personal::new(), &q, 3);
    assert_eq!(got[0], "Hyvel", "{got:?}");
    let q = query(
        synth_swipe(&layout, "hello", 0.0, &mut n),
        "",
        LangMode::Single("en"),
    );
    let mut personal = Personal::new();
    personal
        .apply(&crate::predict::personal::VocabOp::Suppress {
            word: "hello".into(),
        })
        .unwrap();
    let got = crate::typing::swipe::read(&typing(), &UserWords::default(), &personal, &q, 5);
    assert!(
        !got.iter().any(|w| w.eq_ignore_ascii_case("hello")),
        "{got:?}"
    );
}

#[test]
fn a_tiny_path_or_a_layer_without_letters_decodes_nothing() {
    let mut q = query(
        vec![(50.0, 225.0), (70.0, 225.0)],
        "",
        LangMode::Single("en"),
    );
    assert!(decode(&q, 3).is_empty());
    let mut n = Noise::new(4);
    q.path = synth_swipe(&qwerty(), "hello", 0.0, &mut n);
    q.grid = std::sync::Arc::new(KeyGrid::new(
        vec![('1', KeyPoint { x: 0.0, y: 0.0 })],
        100.0,
        150.0,
        None,
    ));
    assert!(decode(&q, 3).is_empty());
}

#[test]
fn a_swipe_can_start_on_either_copy_of_a_split_letter() {
    for (word, right) in [
        ("good", true),
        ("game", true),
        ("bag", true),
        ("very", true),
        ("great", false),
        ("vast", false),
    ] {
        let mut s = S::with(Config {
            languages: vec!["en".into()],
            ..Config::default()
        });
        let fx = s.h.s.set_bounds(crate::layout::Bounds {
            width_px: 2250,
            height_px: 660,
            density: 2.5,
        });
        s.host(fx);
        let mut keys = s.letters();
        if right {
            keys.reverse();
        }
        if matches!(word, "game" | "bag") {
            // The stroke to/from A passes closer to the other G.
            let g = keys.iter_mut().find(|k| k.ch == 'g').expect("split G");
            g.y += g.h * 0.21;
        }
        let path = synth_swipe(&keys, word, 0.0, &mut s.noise);
        s.slide(0, &path);
        assert_eq!(s.text(), word, "right copy: {right}");
    }
}

/// The words before a swipe choose between words whose paths are alike.
#[test]
fn the_word_before_chooses_between_alike_paths() {
    let layout = qwerty();
    let mut n = Noise::new(21);
    let mut best = |before: &str, word: &str, mode: LangMode| {
        decode(
            &query(
                synth_swipe(&layout, word, 0.0, &mut n),
                before,
                mode.clone(),
            ),
            3,
        )
    };
    let got = best("I want ", "to", LangMode::Single("en"));
    assert_eq!(got[0], "to", "{got:?}");
    assert!(got.contains(&"too".to_string()), "{got:?}");
    for (before, want) in [("jag ", "har"), ("titta ", "här")] {
        let got = best(before, "har", LangMode::Single("sv"));
        assert_eq!(got[0], want, "after {before:?}: {got:?}");
    }
}

#[test]
fn decoding_both_languages_is_fast_enough_for_the_worker() {
    let layout = qwerty();
    let words = common("en", 200);
    let mut n = Noise::new(9);
    let queries: Vec<SwipeQuery> = words
        .iter()
        .map(|w| {
            query(
                synth_swipe(&layout, w, 0.5, &mut n),
                "",
                LangMode::bilingual(0.0),
            )
        })
        .collect();
    let t = std::time::Instant::now();
    for q in &queries {
        std::hint::black_box(decode(q, 8));
    }
    let per = t.elapsed() / queries.len() as u32;
    eprintln!("{per:?} per decode");
    // Debug build on the host; the phone runs an optimised build.
    assert!(per < std::time::Duration::from_millis(150), "{per:?}");
}

// ---- the session's swipe gesture, end to end ------------------------------

/// A session in a text field with the shipped typing models, a synthetic
/// editor, and a swipe worker that answers at once.
struct S {
    h: H,
    doc: Doc,
    t: u64,
    noise: Noise,
    /// Every effect, in order.
    seen: Vec<Effect>,
}

impl S {
    fn new() -> S {
        S::with(Config::default_config())
    }

    fn with(cfg: Config) -> S {
        let h = H::with(cfg, TEXT);
        S {
            h,
            doc: Doc::default(),
            t: 10_000,
            noise: Noise::new(5),
            seen: Vec::new(),
        }
    }

    /// The host: swipe and suggestion workers, the editor, context reads.
    fn host(&mut self, fx: Vec<Effect>) {
        self.seen.extend(self.h.drive(&mut self.doc, fx));
    }

    fn letters(&self) -> Vec<LetterKey> {
        snapshot(&self.h.s)
            .keys
            .iter()
            .filter(|k| k.label.chars().count() == 1 && k.label.chars().all(char::is_alphabetic))
            .map(|k| LetterKey {
                ch: k
                    .label
                    .chars()
                    .next()
                    .unwrap_or(' ')
                    .to_lowercase()
                    .next()
                    .unwrap_or(' '),
                x: k.x + k.w / 2.0,
                y: k.y + k.h / 2.0,
                w: k.w,
                h: k.h,
            })
            .collect()
    }

    /// Slide one finger along `path` as the host delivers it: one motion
    /// call per event, moves batching two historical samples with the
    /// current one.
    fn slide(&mut self, pid: i32, path: &[(f32, f32)]) {
        let sample = |x: f32, y: f32, dt: f32, historical: bool| RawSample {
            dt_ms: dt,
            x,
            y,
            pressure: Some(0.5),
            tool_type: Some(1),
            historical,
            ..Default::default()
        };
        self.t += 40;
        let (x, y) = path[0];
        let fx = self.h.s.motion(&super::motion(
            &self.h.s,
            MotionAction::Down,
            pid,
            vec![sample(x, y, 0.0, false)],
            self.t,
            1,
        ));
        self.host(fx);
        for batch in path[1..].chunks(3) {
            self.t += 16;
            let n = batch.len();
            let samples = batch
                .iter()
                .enumerate()
                .map(|(i, &(x, y))| sample(x, y, -(((n - 1 - i) * 5) as f32), i + 1 < n))
                .collect();
            let fx = self.h.s.motion(&super::motion(
                &self.h.s,
                MotionAction::Move,
                pid,
                samples,
                self.t,
                1,
            ));
            self.host(fx);
        }
        let (x, y) = path[path.len() - 1];
        self.t += 8;
        let fx = self.h.s.motion(&super::motion(
            &self.h.s,
            MotionAction::Up,
            pid,
            vec![sample(x, y, 0.0, false)],
            self.t,
            1,
        ));
        self.host(fx);
    }

    fn swipe(&mut self, word: &str) {
        let keys = self.letters();
        let path = synth_swipe(&keys, word, 0.3, &mut self.noise);
        self.slide(0, &path);
    }

    fn key(&mut self, label: &str) {
        let fx = self.h.key(label);
        self.host(fx);
    }

    fn backspace(&mut self) {
        self.key("Backspace");
    }

    fn text(&self) -> String {
        self.doc.text.iter().collect()
    }

    fn strip(&self) -> Option<(Vec<(String, &'static str)>, u64)> {
        self.seen.iter().rev().find_map(|e| match e {
            Effect::Candidates { items, strip, .. } => Some((
                items.iter().map(|i| (i.text.clone(), i.kind)).collect(),
                *strip,
            )),
            _ => None,
        })
    }

    /// Finger 0 down at the path's start and along the rest of it, each
    /// event applied as the host applies it.
    fn drag(&mut self, path: &[(f32, f32)]) {
        let g = self.h.s.bounds_generation();
        let fx = self.h.s.pointer_down(0, path[0].0, path[0].1, g, 100);
        self.host(fx);
        self.moves(&path[1..]);
    }

    fn moves(&mut self, path: &[(f32, f32)]) {
        for &(x, y) in path {
            let fx = self.h.s.pointer_move(0, x, y);
            self.host(fx);
        }
    }

    /// Swipe `word` with the host holding back the decoder: the request.
    fn unanswered(&mut self, word: &str) -> u64 {
        let keys = self.letters();
        let path = synth_swipe(&keys, word, 0.0, &mut self.noise);
        let g = self.h.s.bounds_generation();
        let mut fx = self.h.s.pointer_down(0, path[0].0, path[0].1, g, 100);
        for &(x, y) in &path[1..] {
            fx.extend(self.h.s.pointer_move(0, x, y));
        }
        let (x, y) = path[path.len() - 1];
        fx.extend(self.h.s.pointer_up(0, x, y, 300));
        fx.iter()
            .rev()
            .find_map(|e| match e {
                Effect::Swipe { request } => Some(*request),
                _ => None,
            })
            .unwrap()
    }

    fn trail(&self) -> Vec<(bool, Option<String>)> {
        self.seen
            .iter()
            .filter_map(|e| match e {
                Effect::SwipeTrail { active, preview } => Some((*active, preview.clone())),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn an_automatic_third_model_contributes_to_taps_swipes_and_context() {
    let cfg = Config::parse(r#"{"languages":["en","sv","es","ko","en-GB"]}"#).unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../android/app/src/main/assets/typing");
    let models =
        crate::typing::load_selected(&dir, cfg.languages.iter().map(String::as_str)).unwrap();
    assert_eq!(models.names(), ["en", "sv", "es"]);
    let mut s = S::with(cfg);
    s.h.with_models(std::sync::Arc::new(models));
    for c in "gracia".chars() {
        s.key(&c.to_string());
    }
    assert!(s.h.strip().contains(&"gracias".into()), "{:?}", s.h.strip());
    s.key("s");
    s.key("space");
    let weights = crate::typing::weights_for(&s.h.s.lang_mode());
    assert!(
        weights[0].1 < 1.0 && weights[1].1 < 1.0 && weights[2].1 == 1.0,
        "{weights:?}"
    );
    s.swipe("amigo");
    assert_eq!(s.text(), "gracias amigo");
    let id = s.unanswered("hello");
    let read = s.h.decode(&s.h.s.swipe_query(id).unwrap());
    let fx = s.h.s.toolbar_action("language:ko", s.t + 1);
    s.host(fx);
    let fx = s.h.s.swipe_result(id, read);
    s.host(fx);
    assert_eq!(s.text(), "gracias amigo");
    s.h.key_toolbar("language:auto");
    assert_eq!(
        crate::typing::weights_for(&s.h.s.lang_mode()),
        [("en", 1.0), ("sv", 1.0), ("es", 1.0)]
    );
}

#[test]
fn a_swipe_follows_a_french_quotation_with_a_space_and_capital() {
    for before in ["« Bonjour. »", "‹Bonjour.›"] {
        let mut s =
            S::with(Config::parse(r#"{"language":"en","writing_style":"sentences"}"#).unwrap());
        s.doc.text = before.chars().collect();
        s.doc.cursor = s.doc.text.len();
        s.h.editor_moved_to(before);
        s.swipe("hello");
        assert_eq!(s.text(), format!("{before} Hello"));
    }
}

#[test]
fn writing_style_counts_the_space_inserted_before_a_swipe() {
    let mut s = S::with(Config::parse(r#"{"language":"en","writing_style":"sentences"}"#).unwrap());
    s.swipe("hello");
    s.swipe("world");
    s.key(".");
    s.swipe("this");
    s.swipe("works");
    assert_eq!(s.text(), "Hello world. This works");
    s.key(".");
    s.key("Shift");
    s.h.t += 500;
    s.key("Shift");
    s.swipe("hello");
    assert_eq!(s.text(), "Hello world. This works. hello");
}

#[test]
fn writing_style_distinguishes_continuations_from_sentence_endings_on_swipe() {
    for (keys, initial) in [
        ("vs.", "hello"),
        ("etc.", "Hello"),
        ("mr.", "hello"),
        ("mrs.", "hello"),
        ("ms.", "hello"),
        ("2\nms.", "hello"),
        ("250 ms.", "Hello"),
        ("250ms.", "Hello"),
    ] {
        let mut s =
            S::with(Config::parse(r#"{"language":"en","writing_style":"sentences"}"#).unwrap());
        for key in keys.chars() {
            match key {
                ' ' => s.key("space"),
                '\n' => s.key("enter"),
                _ => s.key(&key.to_string()),
            }
        }
        s.swipe("hello");
        assert!(s.text().ends_with(initial), "{}", s.text());
    }
}

#[test]
fn a_swipe_keeps_the_copied_link_next_to_its_alternatives() {
    let mut s = S::new();
    let fx =
        s.h.s
            .clipboard_changed("https://x.com/demo/status/42", false, false, 1);
    let id = fx
        .iter()
        .find_map(|e| match e {
            Effect::Status { status } => Some(status.copied.as_ref()?.id),
            _ => None,
        })
        .unwrap();
    s.swipe("hello");
    assert_eq!(s.text(), "hello");
    assert!(s.strip().unwrap().0.len() > 1);
    s.key("space");
    let fx =
        s.h.s
            .clipboard_paste(id, 15_000, crate::session::ClipPaste::Shortcut);
    s.host(fx);
    assert_eq!(s.text(), "hello https://sharing.sh/x/demo/42");
}

#[test]
fn a_swipe_retires_a_link_after_sleep_even_before_its_timer() {
    let mut s = S::new();
    s.h.s
        .clipboard_changed("https://x.com/demo/status/42", false, false, 1);
    s.t = 120_001;
    s.swipe("hello");
    assert_eq!(s.text(), "hello");
    assert!(
        s.seen
            .iter()
            .any(|e| matches!(e, Effect::Status {status} if status.copied.is_none()))
    );
}

#[test]
fn a_swipe_types_its_word_and_the_next_swipe_adds_the_space() {
    let mut s = S::new();
    s.swipe("hello");
    assert_eq!(s.text(), "hello");
    assert!(
        s.doc.composing.is_some(),
        "the swiped word stays open for a pick"
    );
    let (items, _) = s.strip().unwrap();
    assert_eq!(items[0], ("hello".to_string(), "typed"));
    assert!(
        items.len() > 1 && items[1..].iter().all(|i| i.1 == "swipe"),
        "{items:?}"
    );
    s.swipe("world");
    assert_eq!(s.text(), "hello world");
    s.key(".");
    s.swipe("this");
    s.swipe("works");
    assert_eq!(s.text(), "hello world. this works");
    assert_eq!(s.h.s.stats.swipes, 4); // Typing after a swipe continues its word.
    let mut s = S::new();
    s.swipe("work");
    s.key("s");
    s.key("space");
    assert_eq!(s.text(), "works ");
    // Shift capitalises the swiped word once.
    let mut s = S::new();
    s.key("Shift");
    s.swipe("hello");
    s.swipe("there");
    assert_eq!(s.text(), "Hello there");
}

#[test]
fn the_trail_follows_the_finger_with_a_live_word_and_ends_on_release() {
    let mut s = S::new();
    s.swipe("keyboard");
    let trail = s.trail();
    assert_eq!(trail.first(), Some(&(true, None)));
    assert_eq!(trail.last(), Some(&(false, None)));
    assert!(
        trail.iter().any(|(a, p)| *a && p.is_some()),
        "a live word while swiping: {trail:?}"
    );
    assert!(
        s.h.s.pressed_keys().next().is_none(),
        "no key stays pressed after a swipe"
    );
}

#[test]
fn one_backspace_removes_the_swiped_word_and_its_space() {
    let mut s = S::new();
    s.swipe("hello");
    s.swipe("world");
    s.backspace();
    assert_eq!(s.text(), "hello");
    // An ordinary backspace again once the swiped word is gone.
    s.backspace();
    assert_eq!(s.text(), "hell");
}

#[test]
fn picking_another_word_replaces_the_swiped_one() {
    let mut s = S::new();
    s.swipe("good");
    let (items, strip) = s.strip().unwrap();
    let (alt, _) = items.get(1).cloned().unwrap();
    let fx = s.h.s.pick_shown(1, strip);
    s.host(fx);
    assert_eq!(s.text(), format!("{alt} "));
    s.swipe("morning");
    assert_eq!(s.text(), format!("{alt} morning"));
}

#[test]
fn soon_after_a_tap_a_slide_needs_a_whole_key_to_become_a_swipe() {
    let mut s = S::new();
    let keys = s.letters();
    let at = |c: char| keys.iter().find(|k| k.ch == c).copied().unwrap();
    let (t, g) = (at('t'), at('g'));
    // A short slide is a tap.
    s.slide(0, &[(g.x, g.y), (g.x + g.w * 0.3, g.y)]);
    assert_eq!(s.text(), "g");
    assert!(s.trail().is_empty());
    s.key("h");
    // Straight after the tap: three quarters of a key rolls on as a tap.
    let fx =
        s.h.s
            .pointer_down(0, t.x, t.y, s.h.s.bounds_generation(), s.h.t + 100);
    s.host(fx);
    let fx = s.h.s.pointer_move(0, t.x + 0.75 * t.w, t.y);
    s.host(fx);
    let fx = s.h.s.pointer_up(0, t.x + 0.75 * t.w, t.y, s.h.t + 150);
    s.host(fx);
    assert_eq!(s.text(), "ght");
    assert!(s.trail().is_empty());
    // Later, the same slide is a swipe's start.
    let fx =
        s.h.s
            .pointer_down(0, g.x, g.y, s.h.s.bounds_generation(), s.h.t + 2_000);
    s.host(fx);
    let fx = s.h.s.pointer_move(0, g.x + 0.75 * g.w, g.y);
    s.host(fx);
    assert_eq!(s.trail().first(), Some(&(true, None)));
}

#[test]
fn passwords_addresses_and_disabled_swipe_only_accept_taps() {
    for (kind, swipe) in [
        (EditorKind::Password, true),
        (EditorKind::Address, true),
        (EditorKind::Text, false),
    ] {
        let mut cfg = Config::default_config();
        cfg.swipe = swipe;
        let mut s = S::with(cfg);
        let profile = EditorProfile {
            kind,
            multiline: false,
            enter_action: EnterAction::Standard,
            private: kind == EditorKind::Password,
            search: false,
        };
        let fx = super::open(&mut s.h.s, profile, "");
        s.host(fx);
        s.swipe("hello");
        assert!(s.trail().is_empty(), "{kind:?} swipe={swipe}");
        assert!(!s.seen.iter().any(|e| matches!(e, Effect::Swipe { .. })));
        // The press still types its own key, as without swiping.
        assert_eq!(s.text(), "h", "{kind:?} swipe={swipe}");
    }
}

#[test]
fn another_finger_types_nothing_while_one_swipes() {
    let mut s = S::new();
    let keys = s.letters();
    let path = synth_swipe(&keys, "hello", 0.0, &mut s.noise);
    s.drag(&path[..path.len() / 2]);
    let z = keys.iter().find(|k| k.ch == 'z').unwrap();
    let g = s.h.s.bounds_generation();
    let fx = s.h.s.pointer_down(1, z.x, z.y, g, 150);
    s.host(fx);
    let fx = s.h.s.pointer_up(1, z.x, z.y, 160);
    s.host(fx);
    s.moves(&path[path.len() / 2..]);
    let (x, y) = path[path.len() - 1];
    let fx = s.h.s.pointer_up(0, x, y, 300);
    s.host(fx);
    assert_eq!(s.text(), "hello");
}

#[test]
fn a_late_or_cancelled_swipe_types_nothing() {
    let mut s = S::new();
    let request = s.unanswered("hello");
    let q = s.h.s.swipe_query(request).unwrap();
    assert!(!q.live);
    let words = s.h.decode(&q);
    // The user typed before the decoder answered.
    s.key("a");
    let out = s.h.s.swipe_result(request, words);
    s.host(out);
    assert_eq!(s.text(), "a");

    let mut s = S::new();
    let keys = s.letters();
    let path = synth_swipe(&keys, "hello", 0.0, &mut s.noise);
    s.drag(&path);
    let fx = s.h.s.cancel_all();
    s.host(fx);
    assert_eq!(s.text(), "");
    assert_eq!(s.trail().last(), Some(&(false, None)));
}

fn gesture_of(rs: &[Envelope], outcome: Outcome) -> Option<u64> {
    rs.iter().find_map(|e| match &e.body {
        Body::Gesture(g) if g.outcome == outcome => Some(g.gesture),
        _ => None,
    })
}

#[test]
fn the_dataset_records_a_swipe_and_the_word_it_typed() {
    let mut s = S::new();
    s.h.s.dataset_configure(Some("run-swipe".into()));
    let _ = s.h.s.take_dataset_records();
    s.swipe("hello");
    s.key("space");
    let rs = s.h.s.take_dataset_records();
    let g = rs
        .iter()
        .find_map(|e| match &e.body {
            Body::Gesture(g) if g.outcome == Outcome::Swipe => Some(g.clone()),
            _ => None,
        })
        .expect("a swipe gesture");
    assert!(
        g.samples.t_ms.len() > 3,
        "the path's samples are the gesture's"
    );
    assert!(
        g.actions
            .iter()
            .any(|a| a.action == "swipe" && a.via == Via::Swipe)
    );
    let typed: Vec<_> = rs
        .iter()
        .filter_map(|e| match &e.body {
            Body::Edit(ed) if ed.cause == Some(g.gesture) => Some(&ed.op),
            _ => None,
        })
        .collect();
    assert!(
        typed
            .iter()
            .any(|op| matches!(op, EditOp::Compose { appended: Some(a), .. } if a == "hello")),
        "{typed:?}"
    );
    // The export's reading view says so: the decoder chose it, not taps.
    let mut r = crate::dataset::Reading::new();
    r.feed(br#"{"type":"segment","created_wall_ms":1795000000000,"created_elapsed_ms":990000}"#);
    r.feed(b"\n");
    r.feed(&crate::dataset::to_jsonl(&rs));
    let view = String::from_utf8(r.finish()).unwrap();
    assert!(view.contains(r#""how":"swiped""#), "{view}");
    assert!(
        view.contains(r#""do":"swipe_path","by":"finger""#),
        "{view}"
    );
    assert!(view.contains(r#""do":"swipe","by":"keyboard""#), "{view}");
    let path = view
        .split(r#""path_keys":""#)
        .nth(1)
        .and_then(|t| t.split('"').next())
        .unwrap();
    assert!(
        path.starts_with('h') && path.ends_with('o') && path.contains('l'),
        "{path}"
    );
}

#[test]
fn a_swipe_word_that_arrives_after_a_recording_pause_names_no_gesture() {
    let mut s = S::new();
    s.h.s.dataset_configure(Some("run-swipe".into()));
    let request = s.unanswered("hello");
    let q = s.h.s.swipe_query(request).unwrap();
    let words = s.h.decode(&q);
    let before = s.h.s.take_dataset_records();
    let gesture = gesture_of(&before, Outcome::Swipe);
    // Recording stops and starts again before the word arrives.
    s.h.s.dataset_configure(None);
    s.h.s.dataset_configure(Some("run-swipe-2".into()));
    let out = s.h.s.swipe_result(request, words);
    s.host(out);
    assert_eq!(s.text(), "hello");
    // Flush the word without another gesture. Gesture IDs restart at 1.
    s.h.s.finish_input();
    let after = s.h.s.take_dataset_records();
    assert!(!serde_json::to_string(&after).unwrap().contains("hello"));
    for e in &after {
        if let Body::Edit(ed) = &e.body {
            assert!(ed.cause.is_none() || ed.cause != gesture, "{e:?}");
        }
    }
}

#[test]
fn android_dictionary_swipe_uses_stored_case_and_retires_a_removed_reading() {
    let mut s = S::new();
    let d = crate::predict::dictionary::Dictionary::from_rows(vec![[
        "Hyvel".into(),
        "".into(),
        "en_US".into(),
    ]]);
    let fx = s.h.s.set_dictionary(d.map(std::sync::Arc::new));
    s.host(fx);
    let id = s.unanswered("hyvel");
    let read = s.h.decode(&s.h.s.swipe_query(id).unwrap());
    assert_eq!(
        read.words.first().map(String::as_str),
        Some("Hyvel"),
        "{:?}",
        read.words
    );
    let fx = s.h.s.set_dictionary(None);
    let retry = fx
        .iter()
        .find_map(|e| match e {
            Effect::Swipe { request } => Some(*request),
            _ => None,
        })
        .unwrap();
    assert!(s.h.s.swipe_query(retry).unwrap().dictionary.is_none());
    let fx = s.h.s.swipe_result(id, read);
    s.host(fx);
    assert_eq!(s.text(), "");
    let d = crate::predict::dictionary::Dictionary::from_rows(vec![[
        "HyVel".into(),
        "".into(),
        "en".into(),
    ]]);
    let fx = s.h.s.set_dictionary(d.map(std::sync::Arc::new));
    assert!(s.h.s.swipe_query(retry).is_none());
    s.host(fx);
    assert_eq!(s.text(), "HyVel");
}

#[test]
fn android_dictionary_refresh_keeps_the_finger_down() {
    let mut s = S::new();
    let path = synth_swipe(&s.letters(), "hello", 0.0, &mut s.noise);
    let mid = path.len() / 2;
    s.drag(&path[..mid]);
    let d = crate::predict::dictionary::Dictionary::from_rows(vec![[
        "Quivora".into(),
        "".into(),
        "en".into(),
    ]]);
    let fx = s.h.s.set_dictionary(d.map(std::sync::Arc::new));
    s.host(fx);
    s.moves(&path[mid..]);
    let (x, y) = *path.last().unwrap();
    let fx = s.h.s.pointer_up(0, x, y, 300);
    s.host(fx);
    assert_eq!(s.text(), "hello");
}

#[test]
fn android_dictionary_arriving_after_private_mode_cannot_retry_a_private_swipe() {
    let mut s = S::new();
    s.h.s.dataset_configure(Some("android".into()));
    s.h.key_toolbar("private");
    let request = s.unanswered("hello");
    let read = s.h.decode(&s.h.s.swipe_query(request).unwrap());
    s.h.key_toolbar("private");
    let d = crate::predict::dictionary::Dictionary::from_rows(vec![[
        "Quivora".into(),
        "".into(),
        "en".into(),
    ]]);
    let fx = s.h.s.set_dictionary(d.map(std::sync::Arc::new));
    s.host(fx);
    let fx = s.h.s.swipe_result(request, read);
    s.host(fx);
    assert_eq!(s.text(), "");
    assert!(
        !serde_json::to_string(&s.h.s.take_dataset_records())
            .unwrap()
            .contains("hello")
    );
}

#[test]
fn android_dictionary_retry_keeps_a_paused_swipe_out_of_the_resumed_log() {
    use crate::session::HOLD_MS;
    for timer in [false, true] {
        let mut s = S::new();
        s.h.s.dataset_configure(Some("android".into()));
        let pause = s.h.s.dataset_hold(true, s.t);
        let request = s.unanswered("hello");
        let read = s.h.decode(&s.h.s.swipe_query(request).unwrap());
        if timer {
            let token = super::deadline(&pause, HOLD_MS as u32);
            s.h.s.timer(token, s.t + HOLD_MS);
        } else {
            s.h.s.dataset_hold(false, s.t + 1);
        }
        assert_eq!(s.h.s.dataset_state(), "recording");
        let d = crate::predict::dictionary::Dictionary::from_rows(vec![[
            "Quivora".into(),
            "".into(),
            "en".into(),
        ]]);
        let fx = s.h.s.set_dictionary(d.map(std::sync::Arc::new));
        s.host(fx);
        let fx = s.h.s.swipe_result(request, read);
        s.host(fx);
        s.key("space");
        assert_eq!(s.text(), "hello ");
        s.swipe("world");
        s.key("space");
        let log = serde_json::to_string(&s.h.s.take_dataset_records()).unwrap();
        assert!(log.contains(r#""appended":"world""#));
        assert!(!log.contains("hello"), "timer={timer}");
    }
}

#[test]
fn a_contextual_revision_cannot_restate_a_paused_swipe() {
    for (held, undo) in [(true, false), (true, true), (false, true), (false, false)] {
        let mut s = S::with(Config::parse(r#"{"language":"en"}"#).unwrap());
        s.h.s.dataset_configure(Some("swipe".into()));
        if held {
            s.h.s.dataset_hold(true, s.t);
        }
        let request = s.unanswered("its");
        if held {
            s.h.s.dataset_hold(false, s.t + 1);
        }
        let fx = s.h.s.swipe_result(request, vec!["its".to_owned()]);
        s.host(fx);
        for key in ["space", "f", "i", "n", "e", "space"] {
            s.key(key);
        }
        assert_eq!(s.text(), "it's fine ");
        if undo {
            let fx = s.h.s.toolbar_action("undo", s.t + 2);
            s.host(fx);
            assert_eq!(s.text(), "its fine ");
            let fx = s.h.s.toolbar_action("redo", s.t + 3);
            s.host(fx);
            assert_eq!(s.text(), "it's fine ");
        } else {
            s.backspace();
            assert_eq!(s.text(), "its fine ");
        }
        let log = serde_json::to_string(&s.h.s.take_dataset_records()).unwrap();
        assert_eq!(log.contains("it's fine"), !held);
        assert_eq!(log.contains("its fine"), !held);
    }
}

#[test]
fn the_globe_retires_a_released_swipe_before_its_answer() {
    for second in ["ko", "sv"] {
        let cfg = Config::parse(&format!(r#"{{"primary":"en","secondary":"{second}"}}"#)).unwrap();
        let mut s = S::with(cfg);
        let id = s.unanswered("hello");
        let read = s.h.decode(&s.h.s.swipe_query(id).unwrap());
        let fx = s.h.s.toolbar_action("language", s.t + 1);
        s.host(fx);
        let fx = s.h.s.swipe_result(id, read);
        s.host(fx);
        assert_eq!(s.text(), "");
        assert!(s.h.s.swipe_query(id).is_none());
    }
}
