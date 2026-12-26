//! Writes down every request the typing gate and the swipe tests make of the Rust typing core, with its answer and its
//! time, and everything adaptive touch is told, so another implementation can be asked and told the same things. Copied into a throwaway tree by `parity.sh`.

use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use super::decoder::KeyGrid;
use super::query::{Finished, Request, read_plain};
use super::swipe::{Read, SwipeQuery, read_scored_plain};
use super::user::UserWords;
use super::adaptive::{End, FastTaps};
use super::conversion::{Dictionaries, Input, suffix};
use super::regional::English;
use super::{Languages, romaji};
use crate::predict::personal::Personal;
use crate::predict::{Kind, LangMode, Prediction, Predictor};
use crate::session::SuggestQuery;

struct Asked {
    languages: Languages,
    user: Arc<UserWords>,
    personal: Rc<Personal>,
    typed: String,
    before: String,
    touches: Vec<(i32, i32)>,
    fast: FastTaps,
    grid: Option<KeyGrid>,
    own: Option<Arc<KeyGrid>>,
    mode: LangMode,
    correct: bool,
    rejected: Vec<String>,
    previous: Option<Finished>,
    capitalize: bool,
    word_packs: Vec<String>,
    caps_locked: bool,
    /// Asked in a language without a model.
    unread: Option<(Predictor, SuggestQuery)>,
    /// What adaptive touch was told before this.
    lessons: Vec<Lesson>,
    answer: Prediction,
}

impl Asked {
    fn again(&self, user: Arc<UserWords>) -> Prediction {
        if let Some((p, q)) = &self.unread {
            return p.suggest(None, q);
        }
        read_plain(&self.languages, user, &self.personal, &Request {
            typed: &self.typed,
            before: &self.before,
            touches: &self.touches,
            fast: self.fast,
            grid: self.grid.as_ref(),
            personal: self.own.clone(),
            mode: &self.mode,
            correct: self.correct,
            rejected: &self.rejected,
            previous: self.previous.as_ref(),
            capitalize: self.capitalize,
            word_packs: &self.word_packs,
            caps_locked: self.caps_locked,
            max_candidates: 5,
        })
    }
}

/// A line, and the keys it is about.
struct Lesson {
    keys: String,
    line: String,
}

struct Swiped {
    languages: Languages,
    user: UserWords,
    personal: Rc<Personal>,
    query: SwipeQuery,
    limit: usize,
    answer: Read,
}

thread_local! {
    static LESSONS: RefCell<Option<Vec<Lesson>>> = const { RefCell::new(None) };
    static HASTY: RefCell<FastTaps> = RefCell::new(FastTaps::default());
    static TAUGHT: RefCell<String> = const { RefCell::new(String::new()) };
    static SWIPES: RefCell<Vec<Swiped>> = const { RefCell::new(Vec::new()) };
    static HEARD: RefCell<Vec<(String, Vec<String>)>> = const { RefCell::new(Vec::new()) };
    static ENDS: RefCell<Vec<(String, bool, bool)>> = const { RefCell::new(Vec::new()) };
    static ASKED: RefCell<Option<Vec<Asked>>> = const { RefCell::new(None) };
}

/// Memory in use, in kB.
pub fn resident() -> u64 {
    let pages = std::fs::read_to_string("/proc/self/statm").unwrap();
    pages.split(' ').nth(1).unwrap().parse::<u64>().unwrap() * 4
}

/// What stands before the cursor in every combination of a word, a mark and a space, asked with and without a word
/// after it, and whether a sentence ends there.
pub fn marks(languages: &Languages, user: Arc<UserWords>, grid: &KeyGrid, mode: &LangMode, english: &LangMode) {
    let personal = Personal::new();
    let mut seen = Vec::new();
    for lead in ["", "so ", "a@", "x/", "3", "2 ", "\n", "“"] {
        for word in ["", "the", "it's", "don’t", "vs", "Dr", "ms", "e.g", "etc", "å"] {
            for mark in ["", ".", "!", ",", ":", ".”", "?\"", "\"", "'", "’", ")", " »", ".\n", "\n", "-", "—", "(", "7"] {
                for space in ["", " ", "  ", "\u{a0}"] {
                    seen.push(format!("{lead}{word}{mark}{space}"));
                }
            }
        }
    }
    seen.sort();
    seen.dedup();
    for before in &seen {
        for typed in ["", "i", "its", "teh"] {
            let at = |c| grid.centre(c).map(|p| (p.x as i32, p.y as i32)).unwrap();
            let touches: Vec<_> = typed.chars().map(at).collect();
            read(languages, user.clone(), &personal, &Request {
                typed,
                before,
                touches: &touches,
                fast: Default::default(),
                grid: Some(grid),
                personal: None,
                mode,
                correct: true,
                rejected: &[],
                previous: None,
                capitalize: super::word::starts_sentence(before),
                word_packs: &[],
                caps_locked: false,
                max_candidates: 5,
            });
        }
        let ends = |m| super::word::sentence_break(before, m);
        ENDS.with(|e| e.borrow_mut().push((before.clone(), ends(Some(english)), ends(None))));
    }
}

/// The languages the word evidence found `word` in.
pub fn heard(word: &str, languages: &[String]) {
    HEARD.with(|h| h.borrow_mut().push((word.into(), languages.to_vec())));
}

/// Whether what adaptive touch is told goes on record too.
pub fn start(learning: bool) {
    HEARD.with(|h| h.borrow_mut().clear());
    SWIPES.with(|s| s.borrow_mut().clear());
    TAUGHT.with(|t| t.borrow_mut().clear());
    LESSONS.with(|l| *l.borrow_mut() = learning.then(Vec::new));
    ASKED.with(|a| *a.borrow_mut() = Some(Vec::new()));
}

pub fn read(l: &Languages, user: Arc<UserWords>, personal: &Personal, r: &Request) -> Prediction {
    let answer = read_plain(l, user.clone(), personal, r);
    ASKED.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.push(Asked {
                languages: l.clone(),
                user,
                personal: same(a, personal),
                typed: r.typed.into(),
                before: r.before.into(),
                touches: r.touches.to_vec(),
                fast: r.fast,
                grid: r.grid.cloned(),
                own: r.personal.clone(),
                mode: r.mode.clone(),
                correct: r.correct,
                rejected: r.rejected.to_vec(),
                previous: r.previous.cloned(),
                capitalize: r.capitalize,
                word_packs: r.word_packs.to_vec(),
                caps_locked: r.caps_locked,
                unread: None,
                lessons: LESSONS.with(|l| l.borrow_mut().as_mut().map(std::mem::take)).unwrap_or_default(),
                answer: answer.clone(),
            });
        }
    });
    answer
}

fn same(asked: &[Asked], personal: &Personal) -> Rc<Personal> {
    let last = asked.last().map(|x| x.personal.clone()).filter(|p| **p == *personal);
    last.unwrap_or_else(|| Rc::new(personal.clone()))
}

/// The same for a language without a model, where only packs have something to offer.
pub fn unread(personal: &Personal, q: &SuggestQuery, answer: &Prediction) {
    ASKED.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            let mut p = Predictor::new();
            p.personal = personal.clone();
            a.push(Asked {
                languages: Languages::default(),
                user: p.typing_user_words(&q.mode, q.dictionary.as_deref()),
                personal: same(a, personal),
                typed: q.typed.clone(),
                before: q.extra.before.clone().unwrap_or_default(),
                touches: Vec::new(),
                fast: Default::default(),
                grid: None,
                own: None,
                mode: q.mode.clone(),
                correct: q.allow_autocorrect,
                rejected: q.rejected.clone(),
                previous: None,
                capitalize: q.extra.capitalize,
                word_packs: q.word_packs.clone(),
                caps_locked: q.extra.caps_locked,
                unread: Some((p, q.clone())),
                lessons: Vec::new(),
                answer: answer.clone(),
            });
        }
    });
}

pub fn swiped(l: &Languages, user: &UserWords, personal: &Personal, q: &SwipeQuery, limit: usize) -> Read {
    let answer = read_scored_plain(l, user, personal, q, limit);
    if ASKED.with(|a| a.borrow().is_some()) {
        SWIPES.with(|s| {
            let mut s = s.borrow_mut();
            let last = s.last().map(|x| x.personal.clone()).filter(|p| **p == *personal);
            s.push(Swiped {
                languages: l.clone(),
                user: user.clone(),
                personal: last.unwrap_or_else(|| Rc::new(personal.clone())),
                query: q.clone(),
                limit,
                answer: answer.clone(),
            });
        });
    }
    answer
}

fn taps(touches: &[(i32, i32)], fast: &FastTaps) -> String {
    let one = |(i, t): (usize, &(i32, i32))| format!("{},{},{:?}", t.0, t.1, fast.haste(i));
    touches.iter().enumerate().map(one).collect::<Vec<_>>().join(";")
}

fn keys(grid: Option<&KeyGrid>) -> String {
    let one = |k: &super::Key| format!("{},{},{},{},{}", k.code, k.x, k.y, k.w, k.h);
    grid.map_or(String::new(), |g| g.keys.iter().map(one).collect::<Vec<_>>().join(";"))
}

fn note(grid: Option<&KeyGrid>, line: String) {
    assert!(!line.contains('\n'));
    LESSONS.with(|l| {
        if let Some(l) = l.borrow_mut().as_mut() {
            l.push(Lesson { keys: keys(grid), line });
        }
    });
}

pub fn lesson(what: String) {
    note(None, format!("T\t{what}"));
}

/// How hasty the taps of the word about to end were.
pub fn hasty(fast: FastTaps) {
    HASTY.with(|h| *h.borrow_mut() = fast);
}

pub fn word(grid: Option<&KeyGrid>, typed: &str, touches: &[(i32, i32)], end: Option<End>, before: Option<&str>, may: bool) {
    let (Some(end), Some(before)) = (end, before) else { return lesson("lost".into()) };
    // The new keyboard says the text before all that a correction changed.
    let before = match end {
        End::Corrected { revised: true } => before.trim_end().rsplit_once(' ').map_or("", |b| b.0),
        _ => before,
    };
    let end = match end {
        End::Typed { known: true } => "stood".into(),
        End::Typed { known: false } => "unknown".into(),
        End::Corrected { .. } => "fixed".into(),
        End::Picked { over_correction: true, .. } => "kept".into(),
        End::Picked { text, .. } => format!("picked:{text}"),
    };
    let taps = HASTY.with(|h| taps(touches, &h.borrow()));
    let before = before.replace('\n', "\u{1e}");
    note(grid, format!("T\tword\t{typed}\t{before}\t{taps}\t{end}\t{}", u8::from(may)));
}

pub fn erased(index: usize, letter: Option<&str>, at: Option<(i32, i32)>) {
    let at = at.map_or("-1".into(), |(x, y)| format!("{x},{y}"));
    lesson(format!("erased\t{index}\t{}\t{at}", letter.unwrap_or("")));
}

pub fn undone(from: &str, to: &str, haste: f32) {
    lesson(format!("undone\t{from}\t{to}\t{haste:?}"));
}

/// The file that all it learned so far goes in.
pub fn stored(bytes: Vec<u8>) {
    note(None, format!("F\t{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()));
}

/// What adaptive touch now makes of the keys: its centres once they are in use, and what haste adds to a tap's spread.
pub fn taught(grid: Option<&KeyGrid>, own: Option<&KeyGrid>, gain: f32) {
    let own = own.map_or("-".into(), |g| {
        g.centres.iter().map(|(c, p)| format!("{},{:?},{:?}", *c as u32, p.x, p.y)).collect::<Vec<_>>().join(";")
    });
    let line = format!("A\t{gain:?}\t{own}");
    if TAUGHT.with(|t| std::mem::replace(&mut *t.borrow_mut(), line.clone()) != line) {
        note(grid, line);
    }
}

fn in_use(mode: &LangMode) -> String {
    match mode {
        LangMode::Single(code) => super::profiles::model(code).map_or(String::new(), |m| format!("{m}=0")),
        LangMode::Auto(group) => {
            group.iter().map(|l| format!("{}={:?}", l.model, l.confidence)).collect::<Vec<_>>().join(";")
        }
    }
}

/// The keys, your words, and the words never offered or never corrected, as far as they were written.
struct Known {
    keys: String,
    words: Option<String>,
    rules: Rc<Personal>,
}

impl Known {
    fn keys(&mut self, keys: String, out: &mut String) {
        if !keys.is_empty() && keys != self.keys {
            let _ = writeln!(out, "K\t{keys}");
            self.keys = keys;
        }
    }

    fn words(&mut self, user: &UserWords, personal: &Rc<Personal>, out: &mut String) {
        // Only the person's own words have a spelling that a pack must follow. The others are only known.
        let words: Vec<&str> = (0..user.size()).map(|i| user.text(i)).collect();
        let own: Vec<&String> = personal.preferred.values().chain(personal.accepted.values().map(|w| &w.display)).collect();
        let (own, lent): (Vec<&str>, Vec<&str>) = words.iter().partition(|w| own.iter().any(|o| o == *w));
        let line = format!("L\t{}\nU\t{}", lent.join("\t"), own.join("\t"));
        if self.words.as_ref() != Some(&line) {
            let _ = writeln!(out, "{line}");
            self.words = Some(line);
        }
        if **personal != *self.rules {
            self.rules = personal.clone();
            let list = |s: &std::collections::BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>().join("\t");
            let _ = writeln!(out, "H\t{}\nN\t{}", list(&personal.suppressed), list(&personal.never_correct));
        }
    }
}

/// Each question's best time of `passes`, and one time each for about 1000 of them out of cold caches.
fn timed(count: usize, passes: usize, ask: &dyn Fn(usize)) -> (Vec<u64>, Vec<u64>) {
    let (mut warm, mut cold) = (vec![u64::MAX; count], vec![0; count]);
    let mut junk = vec![0u64; 12_000_000];
    let every = count.div_ceil(1000).max(1);
    for pass in 0..passes + 1 {
        for i in (0..count).step_by(if pass == passes { every } else { 1 }) {
            if pass == passes {
                chill(&mut junk);
            }
            let t = Instant::now();
            ask(i);
            let took = t.elapsed().as_nanos() as u64;
            if pass == passes { cold[i] = took } else { warm[i] = warm[i].min(took) }
        }
    }
    (warm, cold)
}

/// `P` lines have a path, `S` lines how much of the last path had been swiped, whether the finger was still down, and
/// the words read with their costs.
fn swipes(all: &[Swiped], passes: usize, known: &mut Known, out: &mut String) {
    let (warm, cold) = timed(all.len(), passes, &|i| {
        let s = &all[i];
        std::hint::black_box(read_scored_plain(&s.languages, &s.user, &s.personal, &s.query, s.limit));
    });
    let spots = |q: &SwipeQuery| -> Vec<String> {
        q.path.iter().zip(&q.times).map(|(p, t)| format!("{:?},{:?},{t:?}", p.0, p.1)).collect()
    };
    let mut path: Vec<String> = Vec::new();
    for (i, s) in all.iter().enumerate() {
        assert_eq!((s.query.path.len(), s.limit), (s.query.times.len(), 5));
        known.keys(keys(Some(&s.query.grid)), out);
        known.words(&s.user, &s.personal, out);
        let here = spots(&s.query);
        if !path.starts_with(&here) {
            // First guesses read the start of the path that the lifted finger leaves, unless that was thinned.
            let whole = all[i..].iter().find(|s| !s.query.live).map(|s| spots(&s.query));
            path = whole.filter(|w| w.starts_with(&here)).unwrap_or_else(|| here.clone());
            let _ = writeln!(out, "P\t{}", path.join(";"));
        }
        assert!(!s.query.before.contains('\t'));
        let costs: Vec<String> = s.answer.costs.iter().map(|c| format!("{c:?}")).collect();
        let line = [
            warm[i].to_string(),
            cold[i].to_string(),
            here.len().to_string(),
            u8::from(s.query.live).to_string(),
            s.query.before.replace('\n', "\u{1e}"),
            in_use(&s.query.mode),
            s.answer.words.join("\u{1f}"),
            costs.join(";"),
            match English::for_mode(&s.query.mode) {
                Some(English::Us) => "us",
                Some(English::Uk) => "uk",
                None => "-",
            }
            .into(),
        ];
        let _ = writeln!(out, "S\t{}", line.join("\t"));
    }
}

/// Reads enough memory to push everything else out of the caches, as the app's own work does between two keys.
pub fn chill(junk: &mut [u64]) {
    for x in junk.iter_mut().step_by(8) {
        *x = x.wrapping_add(1);
    }
    std::hint::black_box(junk);
}

/// One line per request, tab-separated; `K` (keys), `L` (words from elsewhere), `U` (your words), `H` (never offered) and
/// `N` (never corrected) lines hold until the next one, `T` lines are what adaptive touch was told, `A` lines what it made of the keys then and `F` lines the file it keeps,
/// `E` lines are words and the languages they were found in, and `B` lines texts and whether a sentence ends there, in
/// English and otherwise.
pub fn finish(path: &std::path::Path, passes: usize) {
    let asked = ASKED.with(|a| a.borrow_mut().take()).unwrap();
    let swiped = SWIPES.with(|s| std::mem::take(&mut *s.borrow_mut()));
    let last = LESSONS.with(|l| l.borrow_mut().take()).unwrap_or_default();
    // A swipe's recording is about its swipes; what the strip offered between them is asked elsewhere.
    let asked = if swiped.is_empty() { asked } else { Vec::new() };
    if !swiped.is_empty() {
        HEARD.with(|h| h.borrow_mut().clear());
    }
    let (ns, cold) = timed(asked.len(), passes, &|i| drop(std::hint::black_box(asked[i].again(asked[i].user.clone()))));
    let mut out = String::new();
    let mut known = Known { keys: String::new(), words: None, rules: Rc::new(Personal::new()) };
    let told = |lessons: &[Lesson], known: &mut Known, out: &mut String| {
        for l in lessons {
            known.keys(l.keys.clone(), out);
            let _ = writeln!(out, "{}", l.line);
        }
    };
    for ((a, ns), cold) in asked.iter().zip(&ns).zip(&cold) {
        assert!(!a.before.contains('\t') && !a.typed.contains(['\t', '\n']));
        told(&a.lessons, &mut known, &mut out);
        known.keys(keys(a.grid.as_ref()), &mut out);
        known.words(&a.user, &a.personal, &mut out);
        let previous = a.previous.as_ref().map_or("-".into(), |p| {
            let full = format!("{}{}", p.before, p.typed);
            let left = match &p.fix {
                None => format!("{full} "),
                Some(f) => {
                    let kept = super::word::drop_last_chars(&full, f.original.chars().count());
                    format!("{kept}{} ", f.replacement)
                }
            };
            let space = p.space.map_or("-".into(), |(x, y)| format!("{x},{y}"));
            [p.typed.clone(), taps(&p.taps, &p.fast), space, left].join("\u{1f}")
        });
        let p = &a.answer;
        let strip: Vec<String> = p
            .candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let kind = match c.kind {
                    Kind::Typed => 't',
                    _ if p.autocorrect == Some(i) => 'f',
                    Kind::Prediction => 'n',
                    _ => 'w',
                };
                format!("{kind}{}", c.text)
            })
            .collect();
        let region = match (&a.mode, English::for_mode(&a.mode)) {
            (LangMode::Single(_), Some(English::Us)) => "us",
            (LangMode::Single(_), Some(English::Uk)) => "uk",
            _ => "-",
        };
        // Which choices may trade places, as `render_candidates` groups them.
        let mut groups = vec![0; p.candidates.len()];
        for (i, c) in p.candidates.iter().enumerate().skip(1) {
            groups[i] = match c.kind {
                _ if p.apostrophe_choice() == Some(i) => i,
                Kind::Pack => i,
                Kind::PackTie => groups[i - 1],
                _ if groups[i - 1] != 0 => 5,
                _ => 0,
            };
        }
        let fix = p.fix.as_ref().map_or("-".into(), |f| format!("{}\u{1f}{}", f.original, f.replacement));
        let _ = writeln!(
            out,
            "Q\t{}",
            [
                ns.to_string(),
                cold.to_string(),
                a.typed.clone(),
                a.before.replace('\n', "\u{1e}"),
                taps(&a.touches, &a.fast),
                in_use(&a.mode),
                u8::from(a.correct).to_string(),
                u8::from(a.capitalize).to_string(),
                a.rejected.join("\u{1f}"),
                previous,
                strip.join("\u{1f}"),
                fix,
                u8::from(p.typed_known).to_string(),
                region.into(),
                a.word_packs.join(";"),
                u8::from(a.caps_locked).to_string(),
                groups.iter().map(ToString::to_string).collect(),
            ]
            .join("\t")
        );
    }
    told(&last, &mut known, &mut out);
    swipes(&swiped, passes, &mut known, &mut out);
    let mut heard = HEARD.with(|h| std::mem::take(&mut *h.borrow_mut()));
    heard.sort();
    heard.dedup();
    for (word, languages) in heard {
        let _ = writeln!(out, "E\t{word}\t{}", languages.join(";"));
    }
    for (before, english, other) in ENDS.with(|e| std::mem::take(&mut *e.borrow_mut())) {
        let _ = writeln!(out, "B\t{}\t{}\t{}", before.replace('\n', "\u{1e}"), u8::from(english), u8::from(other));
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, out).unwrap();
    eprintln!("{}: {} requests, {} swipes", path.display(), ns.len(), swiped.len());
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n
    }
    fn of<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// Every key of `keys` in turn, as they are asked while someone types.
fn typed_out(keys: &str, before: Option<char>, out: &mut Vec<(String, Option<char>)>) {
    for (i, c) in keys.char_indices() {
        out.push((keys[..i + c.len_utf8()].into(), before));
    }
}

/// Readings to convert to Japanese: the dictionary's own, sentences made of them key by key, and keys at random.
fn kana_keys(data: &[u8]) -> Vec<(String, Option<char>)> {
    let n = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
    let (index, count) = (12 + n(4) * n(4), n(8));
    let blob = index + 4 * (count + 1);
    let reading = |i: usize| -> String {
        let at = blob + n(index + 4 * i);
        data[at + 1..=at + data[at] as usize].iter().map(|&b| char::from_u32(0x3040 + u32::from(b)).unwrap()).collect()
    };
    let mut spelled: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for row in " k c s t n h m y r w g z d b p f v ky sh sy ch cy ty ts ny hy my ry gy j jy zy dy by py fy vy th dh tw dw kw q gw wh x l xy ly xts".split(' ') {
        for vowel in ["a", "i", "u", "e", "o"] {
            let keys = format!("{row}{vowel}");
            let kana = romaji::hiragana(&keys);
            if !kana.contains(|c: char| c.is_ascii()) {
                spelled.entry(kana).or_default().push(keys);
            }
        }
    }
    let mut dice = Dice(41);
    let mut keys = |kana: &str| {
        let c: Vec<char> = kana.chars().collect();
        let (mut out, mut i, mut twice) = (String::new(), 0, false);
        while i < c.len() {
            let two: String = c[i..c.len().min(i + 2)].iter().collect();
            let one = c[i].to_string();
            if c[i] == 'っ' && i + 1 < c.len() {
                twice = true;
                i += 1;
                continue;
            }
            let (next, took) = match (spelled.get(&two), spelled.get(&one), c[i]) {
                (Some(s), _, _) => (dice.of(s).clone(), two.chars().count()),
                (_, Some(s), _) => (dice.of(s).clone(), 1),
                (_, _, 'ん') => ((*dice.of(&["n", "n", "nn", "n'"])).into(), 1),
                (_, _, 'ー') => ("-".into(), 1),
                _ => (one, 1),
            };
            if std::mem::take(&mut twice) {
                out.push_str(if next.starts_with(['a', 'i', 'u', 'e', 'o', 'n']) { "xtsu" } else { &next[..next.chars().next().unwrap().len_utf8()] });
            }
            out.push_str(&next);
            i += took;
        }
        out
    };
    let mut out: Vec<_> = (0..count).step_by(5).map(|i| (keys(&reading(i)), None)).collect();
    out.extend((0..count).step_by(97).map(|i| (reading(i), None)));
    let mut dice = Dice(42);
    for k in 0..1500 {
        let made: String = (0..2 + dice.below(5)).map(|_| reading(dice.below(count))).collect();
        typed_out(&if k % 6 == 0 { made } else { keys(&made) }, None, &mut out);
    }
    let any: Vec<char> = "aiueoaiueokstnhmyrwgzdbpfvjxlcqAKー-'’゛かきつはやっんゃう漢1。🙂".chars().collect();
    for _ in 0..900 {
        let made: String = (0..4 + dice.below(24)).map(|_| *dice.of(&any)).collect();
        typed_out(&made, None, &mut out);
    }
    for long in [63, 64, 65, 66] {
        out.push(("あ".repeat(long), None));
        out.push(("ka".repeat(long), None));
    }
    for raw in ["kanjikyo", "kan'ikyo", "watashihagakuseidesu", "kyouha、gakkouniikimashita。", "ko-hi-wonomimasu", "は゛なし", "かき゛くけ゛こ"] {
        typed_out(raw, None, &mut out);
    }
    out
}

/// The same for Chinese, after a character and without one.
fn pinyin_keys(data: &str) -> Vec<(String, Option<char>)> {
    let rows: Vec<(&str, &str, &str)> = data
        .lines()
        .map(|l| {
            let mut f = l.split('\t');
            (f.next().unwrap(), f.next().unwrap(), f.nth(1).unwrap())
        })
        .collect();
    let mut dice = Dice(43);
    let mut out = Vec::new();
    let mut last = "";
    for (key, _, word) in &rows {
        if *key != last && dice.below(2) == 0 {
            let before = (dice.below(3) > 0).then(|| dice.of(&rows).2.chars().next().unwrap());
            out.push((key.to_string(), before));
        }
        // The word itself, split after its first character.
        if word.chars().count() == 2 && dice.below(8) == 0 {
            let width = rows.iter().find(|r| r.2 == *word).map(|r| usize::from(r.1.as_bytes()[0] - b'0')).unwrap();
            out.push((key.get(width..).unwrap_or(key).into(), word.chars().next()));
        }
        last = key;
    }
    for _ in 0..2200 {
        let mut made = String::new();
        for _ in 0..1 + dice.below(5) {
            let (key, widths, _) = *dice.of(&rows);
            let marked = dice.below(4) == 0;
            let mut at = 0;
            for w in widths.bytes() {
                let end = at + usize::from(w - b'0');
                let syllable = &key[at..end];
                made.push_str(&match dice.below(9) {
                    0 => syllable.to_uppercase(),
                    1 => syllable.replace('v', "ü"),
                    2 => syllable[..1].into(),
                    _ => syllable.into(),
                });
                if marked {
                    made.push(*dice.of(&['\'', '\'', '’']));
                }
                at = end;
            }
        }
        let before = (dice.below(2) == 0).then(|| dice.of(&rows).2.chars().last().unwrap());
        typed_out(&made, before, &mut out);
    }
    let letters: Vec<char> = "abcdefghijklmnopqrstuvwxyz".chars().collect();
    for _ in 0..4000 {
        out.push(((0..1 + dice.below(4)).map(|_| *dice.of(&letters)).collect(), None));
    }
    let any: Vec<char> = "aeiounghzcsxjqüÜv''’A2 你.".chars().collect();
    for _ in 0..1200 {
        let made: String = (0..2 + dice.below(12)).map(|_| *dice.of(&any)).collect();
        typed_out(&made, None, &mut out);
    }
    out.extend([31, 32, 33].map(|n| ("a".repeat(n), None)));
    out
}

/// How long one dictionary takes to load, and what it adds to memory, in a process of its own.
pub fn load(dir: &std::path::Path, code: &str) {
    let (start, before) = (Instant::now(), resident());
    let mut all = Dictionaries::default();
    all.load(dir, code).unwrap();
    eprintln!("{code} dictionary in {} µs, {} kB", start.elapsed().as_micros(), resident() - before);
    let again = Instant::now();
    Dictionaries::default().load(dir, code).unwrap();
    eprintln!("{code} dictionary again in {} µs", again.elapsed().as_micros());
}

/// One `C` line for each reading: the language, its keys, the character before, what the field shows, and the choices,
/// each after how many of the keys it uses up, 0 for all, or `t` for the reading itself.
pub fn conversions(path: &std::path::Path, dir: &std::path::Path, code: &str) {
    let mut all = Dictionaries::default();
    all.load(dir, code).unwrap();
    let asked = match code {
        "ja" => kana_keys(&std::fs::read(dir.join("ja.kana")).unwrap()),
        _ => pinyin_keys(&std::fs::read_to_string(dir.join("zh.pinyin")).unwrap()),
    };
    let asked: Vec<(String, Input)> = asked
        .into_iter()
        .map(|(raw, preceding)| (super::orthography::compose(code, &raw), Input { raw, preceding }))
        .collect();
    let mut warm = vec![u64::MAX; asked.len()];
    let mut cold = vec![0; asked.len()];
    let mut junk = vec![0u64; 12_000_000];
    let every = asked.len().div_ceil(1000);
    for pass in 0..4 {
        for (i, (typed, input)) in asked.iter().enumerate() {
            if pass == 3 {
                if i % every != 0 {
                    continue;
                }
                chill(&mut junk);
            }
            let t = Instant::now();
            let p = std::hint::black_box(all.predict(code, typed, input));
            let took = t.elapsed().as_nanos() as u64;
            if pass == 3 { cold[i] = took } else { warm[i] = warm[i].min(took) }
            drop(p);
        }
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    for (i, (typed, input)) in asked.iter().enumerate() {
        let p = all.predict(code, typed, input);
        let choices: Vec<String> = p
            .candidates
            .iter()
            .map(|c| {
                let used = match c.kind {
                    Kind::Typed => "t".into(),
                    Kind::Conversion(n) if n < typed.len() => {
                        (input.raw.len() - suffix(code, &input.raw, n).unwrap().len()).to_string()
                    }
                    _ => "0".into(),
                };
                format!("{used}:{}", c.text)
            })
            .collect();
        let before = input.preceding.map(String::from).unwrap_or_default();
        use std::io::Write;
        writeln!(out, "C\t{}\t{}\t{code}\t{}\t{before}\t{typed}\t{}", warm[i], cold[i], input.raw, choices.join("\u{1f}")).unwrap();
    }
    eprintln!("{}: {} requests", path.display(), asked.len());
}
