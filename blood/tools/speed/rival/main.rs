//! `speed.blood` in Rust, asking the Rust engine: `rival MODELS LANGUAGES warm|cold|check EVERY ROUNDS FILE...`.
//! A line for every EVERYth recorded request: its best time in nanoseconds, and what it allocated (built with
//! `--cfg count`, else 0). `check` counts the answers that differ from the recorded ones instead. `run.sh` copies it
//! into a patched copy of the Rust crates.

#![allow(unexpected_cfgs)]

use hyvel_core::predict::personal::{Personal, VocabOp};
use hyvel_core::predict::{Kind, LangMode, Prediction, WeightedLanguage};
use hyvel_core::typing::adaptive::FastTaps;
use hyvel_core::typing::query::{Finished, Request, read};
use hyvel_core::typing::{Correction, Key, KeyGrid, Languages, UserWords, load_selected, profiles};
use std::fmt::Write as _;
use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

#[cfg(count)]
mod count {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static HEAP: AtomicU64 = AtomicU64::new(0);
    struct Counting;
    // SAFETY: every call goes to the system's allocator unchanged.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            HEAP.fetch_add(1, Relaxed);
            unsafe { System.alloc(l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            HEAP.fetch_add(1, Relaxed);
            unsafe { System.realloc(p, l, n) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static COUNTING: Counting = Counting;
}

fn heap_allocs() -> u64 {
    #[cfg(count)]
    return count::HEAP.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(count))]
    0
}

struct Asked {
    typed: String,
    before: String,
    touches: Vec<(i32, i32)>,
    fast: FastTaps,
    mode: LangMode,
    correct: bool,
    capitalize: bool,
    rejected: Vec<String>,
    previous: Option<Finished>,
    keys: usize,
    rules: usize,
    answer: String,
}

fn whole(s: &str) -> i32 {
    s.parse().unwrap()
}

/// Taps as `x,y,spread;…`.
fn taps(text: &str) -> (Vec<(i32, i32)>, FastTaps) {
    let mut at = Vec::new();
    let mut spreads = Vec::new();
    for t in text.split(';').filter(|t| !t.is_empty()) {
        let f: Vec<&str> = t.split(',').collect();
        at.push((whole(f[0]), whole(f[1])));
        spreads.push(f[2].parse().unwrap());
    }
    (at, FastTaps::of(&spreads))
}

fn keys(text: &str) -> Option<Arc<KeyGrid>> {
    let keys: Vec<Key> = text
        .split(';')
        .map(|k| {
            let n: Vec<i32> = k.split(',').map(whole).collect();
            Key { code: n[0], x: n[1], y: n[2], w: n[3], h: n[4] }
        })
        .collect();
    KeyGrid::from_keys(&keys).map(Arc::new)
}

fn asked(f: &[&str], grids: &[Option<Arc<KeyGrid>>], rules: usize) -> Asked {
    let languages: Vec<WeightedLanguage> = f[6]
        .split(';')
        .map(|u| {
            let (name, sure) = u.split_once('=').unwrap();
            let model = profiles::model(name).unwrap();
            let code = if f[14] == "uk" { "en-GB" } else { model };
            WeightedLanguage { code, model, confidence: sure.parse().unwrap() }
        })
        .collect();
    let mode = if languages.len() == 1 { LangMode::Single(languages[0].code) } else { LangMode::Auto(languages.into()) };
    let grid = grids.last().unwrap();
    let previous = (f[10] != "-").then(|| {
        let p: Vec<&str> = f[10].split('\u{1f}').collect();
        let (taps, fast) = taps(p[1]);
        let space = (p[2] != "-").then(|| {
            let (x, y) = p[2].split_once(',').unwrap();
            (whole(x), whole(y))
        });
        // The recording has only the text the space left: as if its fix had put all of that in.
        let fix = Correction { original: p[0].into(), replacement: p[3].strip_suffix(' ').unwrap().into() };
        Finished { before: String::new(), typed: p[0].into(), taps, fast, grid: grid.clone(), fix: Some(fix), space }
    });
    let (touches, fast) = taps(f[5]);
    Asked {
        typed: f[3].into(),
        before: f[4].replace('\u{1e}', "\n"),
        touches,
        fast,
        mode,
        correct: f[7] == "1",
        capitalize: f[8] == "1",
        rejected: f[9].split('\u{1f}').filter(|r| !r.is_empty()).map(String::from).collect(),
        previous,
        keys: grids.len() - 1,
        rules,
        answer: f[11..14].join("\t"),
    }
}

/// The one call that is measured, under a name a profiler can find.
#[inline(never)]
#[unsafe(no_mangle)]
fn answer(l: &Languages, user: Arc<UserWords>, personal: &Personal, r: &Request) -> Prediction {
    read(l, user, personal, r)
}

fn written(p: &Prediction) -> String {
    let kind = |i: usize, k: Kind| match k {
        Kind::Typed => 't',
        _ if p.autocorrect == Some(i) => 'f',
        Kind::Prediction => 'n',
        _ => 'w',
    };
    let strip: Vec<String> =
        p.candidates.iter().enumerate().map(|(i, c)| format!("{}{}", kind(i, c.kind), c.text)).collect();
    let fix = p.fix.as_ref().map_or("-".into(), |f| format!("{}\u{1f}{}", f.original, f.replacement));
    format!("{}\t{fix}\t{}", strip.join("\u{1f}"), u8::from(p.typed_known))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [models, languages, what, every, rounds, files @ ..] = &args[..] else {
        eprintln!("rival MODELS LANGUAGES warm|cold|check EVERY ROUNDS FILE...");
        std::process::exit(2);
    };
    let loaded = load_selected(models.as_ref(), languages.split(',')).unwrap();
    let mut grids: Vec<Option<Arc<KeyGrid>>> = vec![None];
    let mut rules: Vec<(Arc<UserWords>, Personal)> = Vec::new();
    let mut all = Vec::new();
    for file in files {
        let (mut yours, mut hidden, mut lent) = (Vec::new(), Vec::new(), Vec::new());
        rules.push((Arc::new(UserWords::default()), Personal::new()));
        for line in std::fs::read_to_string(file).unwrap().lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let words = || f[1..].iter().filter(|w| !w.is_empty()).map(|w| w.to_string()).collect::<Vec<_>>();
            match f[0] {
                "K" => grids.push(keys(f[1])),
                "L" => lent = words(),
                "U" => {
                    yours = words();
                    yours.append(&mut lent);
                    let personal = rules.last().unwrap().1.clone();
                    rules.push((Arc::new(UserWords::new(&yours)), personal));
                }
                "H" => hidden = words(),
                "N" => {
                    let mut p = Personal::new();
                    for word in &hidden {
                        p.apply(&VocabOp::Suppress { word: word.clone() }).unwrap();
                    }
                    for word in words() {
                        p.apply(&VocabOp::NeverCorrect { word }).unwrap();
                    }
                    rules.push((Arc::new(UserWords::new(&yours)), p));
                }
                "Q" => all.push(asked(&f, &grids, rules.len() - 1)),
                _ => {}
            }
        }
    }
    let every: usize = every.parse().unwrap();
    let all: Vec<Asked> = all.into_iter().step_by(every).collect();
    let mut junk = vec![0u64; if what == "cold" { 12_000_000 } else { 0 }];
    let mut best = vec![u64::MAX; all.len()];
    let mut heap = vec![0; all.len()];
    let mut wrong = 0;
    for _ in 0..rounds.parse::<usize>().unwrap() {
        for (i, a) in all.iter().enumerate() {
            let (user, personal) = &rules[a.rules];
            let user = user.clone();
            let r = Request {
                typed: &a.typed,
                before: &a.before,
                touches: &a.touches,
                fast: a.fast,
                grid: grids[a.keys].as_deref(),
                personal: None,
                mode: &a.mode,
                correct: a.correct,
                rejected: &a.rejected,
                previous: a.previous.as_ref(),
                capitalize: a.capitalize,
                word_packs: &[],
                caps_locked: false,
                max_candidates: 5,
            };
            for x in junk.iter_mut().step_by(8) {
                *x = x.wrapping_add(1);
            }
            black_box(&junk);
            let before = heap_allocs();
            let start = Instant::now();
            let p = black_box(answer(&loaded, user, personal, &r));
            best[i] = best[i].min(start.elapsed().as_nanos() as u64);
            heap[i] = heap_allocs() - before;
            if what == "check" && written(&p) != a.answer {
                wrong += 1;
                if wrong <= 6 {
                    eprintln!("want {}\ngot  {}\nfor  {} | {}", a.answer, written(&p), a.typed, a.before);
                }
            }
        }
    }
    let mut out = String::new();
    if what == "check" {
        let _ = writeln!(out, "{} asked, {wrong} differ", all.len());
    } else {
        for (b, h) in best.iter().zip(&heap) {
            let _ = writeln!(out, "{b} {h}");
        }
    }
    print!("{out}");
    std::process::exit(i32::from(wrong > 0));
}
