//! `old-field SCRIPTS SEQUENCES SEED > trace`: the scripts first, then random sequences.
//! A trace is the steps and, after each, the field as the old session left it. `rig.main` replays it.

mod app;
mod record;

use app::{App, Report, string, units};
use hyvel_core::config::Config;
use hyvel_core::effect::Effect;
use hyvel_core::layout::Bounds;
use hyvel_core::predict::dictionary::Dictionary;
use hyvel_core::predict::personal::{Personal, VocabOp};
use hyvel_core::predict::{Candidate, Kind, Prediction};
use hyvel_core::session::{EditorKind, EditorProfile, EnterAction, Origin, Session, SuggestQuery};
use hyvel_core::snapshot::snapshot;
use hyvel_core::text::Utf16;
use hyvel_core::typing::Correction;
use std::collections::HashMap;
use std::fmt::Write;

const DENSITY: f32 = 2.5;

/// Android's own dictionary, the same as `PHRASES` in `rig/host.blood`.
const PHRASES: &[[&str; 3]] = &[
    ["on my way", "omw", "en_US"],
    ["be right back", "br", ""],
    ["see you soon", "s.o", "en"],
    ["Quivora", "", "en"],
    ["hej", "omw", "sv"],
];

struct Row {
    fix: String,
    unknown: bool,
    more: Vec<String>,
}

fn table() -> HashMap<&'static str, Row> {
    include_str!("../../words.tsv")
        .lines()
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let more = c.get(3).unwrap_or(&"").split(',').filter(|s| !s.is_empty());
            (c[0], Row { fix: c[1].into(), unknown: c[2] == "unknown", more: more.map(String::from).collect() })
        })
        .collect()
}

fn offer(text: &str, kind: Kind) -> Candidate {
    Candidate { text: text.into(), kind, score: 0.0, cost: 0.0 }
}

/// Readings, and how much of the text each uses up. The same as in `rig/host.blood`.
const READINGS: &[(&str, &str, usize)] =
    &[("かんじ", "漢字", 9), ("かんじ", "感", 6), ("がっこう", "学校", 12), ("nihao", "你好", 5), ("nihao", "你", 2)];

/// The same canned engine as `rig.engine`: what it says depends only on the question.
fn engine(rows: &HashMap<&str, Row>, q: &SuggestQuery) -> Prediction {
    let mut p = Prediction::typed_only(&q.typed);
    if q.typed.is_empty() {
        p.candidates = ["the", "going", "fine"].map(|w| offer(w, Kind::Prediction)).into();
        return p;
    }
    if matches!(q.mode.layout(), "ja" | "zh") {
        let read = READINGS.iter().filter(|r| r.0 == q.typed);
        p.candidates = read.map(|r| offer(r.1, Kind::Conversion(r.2))).collect();
        p.candidates.push(offer(&q.typed, Kind::Typed));
        return p;
    }
    let refused = |w: &str| q.rejected.iter().any(|r| *r == w.to_lowercase());
    let row = rows.get(q.typed.as_str());
    p.typed_known = !row.is_none_or(|r| r.unknown);
    // As the real one: what doesn't start like a word stays as it is.
    let before = q.extra.before.as_deref().unwrap_or("");
    if before.ends_with(|c: char| !c.is_whitespace() && !"([{“‘\",;!?".contains(c)) {
        return p;
    }
    let mut fix = row.filter(|r| !r.fix.is_empty()).map(|r| (q.typed.clone(), r.fix.clone()));
    if let Some(l) = q.extra.previous.as_ref().filter(|l| !refused(&l.typed)) {
        let stands = l.fix.as_ref().map_or(&l.typed, |f| &f.replacement);
        if before == format!("{}{stands} ", l.before)
            && let Some(r) = rows.get(format!("{} {}", l.typed, q.typed).as_str())
        {
            fix = Some((format!("{stands} {}", q.typed), r.fix.clone()));
        }
    }
    let fix = fix.filter(|f| q.allow_autocorrect && f.0 != f.1 && !refused(&f.0) && !refused(&q.typed));
    if let Some((from, to)) = &fix {
        p.candidates.push(offer(to, Kind::Correction));
        if *from == q.typed {
            p.autocorrect = Some(1);
        }
        p.fix = Some(Correction { original: from.clone(), replacement: to.clone() });
    }
    for w in row.map_or(&[][..], |r| &r.more) {
        if !p.candidates.iter().any(|c| c.text == *w) {
            p.candidates.push(offer(w, Kind::Completion));
        }
    }
    p
}

struct Old {
    s: Session,
    app: App,
    t: u64,
    rows: HashMap<&'static str, Row>,
    personal: Personal,
    asked: Option<u64>,
    prose: bool,
    /// A password or a terminal, whose text the service never reads.
    hidden: bool,
    /// `OLD_SHOW=1` prints the edits.
    show: bool,
    /// Answers and reports wait for `flush`.
    late: bool,
    slow: bool,
    /// Since it last read the text, the session has selected a word and so forgotten the text.
    blind: bool,
    /// Since then it has sent a forward delete or the field's action, and has not noticed that this changed the text.
    stale: bool,
    /// Text went that a delete was not about.
    wrong: bool,
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\t", "\t").replace("\\\\", "\\")
}

fn at(n: usize) -> Utf16 {
    Utf16(n as u32)
}

impl Old {
    fn new(c: &[&str]) -> Old {
        let on = |i: usize| c[i] == "1";
        let (style, corrects, learns, late, slow, language) = (c[2], on(3), on(4), on(5), on(6), c[8]);
        let json = format!(
            r#"{{"language":"{language}","languages":["{language}"],"writing_style":"{style}","autocorrect":{corrects},"learn_words":{learns}}}"#
        );
        let mut cfg = Config::parse(&json).unwrap();
        (cfg.word_delete_ms, cfg.word_pause_ms) = (100, 0);
        let mut s = Session::new(cfg);
        let height_px = s.desired_height(DENSITY);
        if on(7) {
            let rows = PHRASES.iter().map(|r| r.map(String::from)).collect();
            s.set_dictionary(Dictionary::from_rows(rows).map(std::sync::Arc::new));
        }
        s.set_bounds(Bounds { width_px: 1028, height_px, density: DENSITY });
        Old {
            s,
            app: App::default(),
            t: 1000,
            rows: table(),
            personal: Personal::new(),
            asked: None,
            prose: false,
            hidden: false,
            show: std::env::var_os("OLD_SHOW").is_some(),
            late,
            slow,
            blind: false,
            stale: false,
            wrong: false,
        }
    }

    /// What `EffectDispatcher.apply` does: the edits in one batch, then a refusal or a read.
    fn apply(&mut self, fx: Vec<Effect>) {
        if self.show {
            eprintln!("  {:?}", fx.iter().filter(|e| e.is_edit() || matches!(e, Effect::ReadContext | Effect::Notice { .. })).collect::<Vec<_>>());
        }
        for op in self.s.take_vocab_ops() {
            let _ = self.personal.apply(&op);
        }
        let (mut refused, mut read) = (false, false);
        for e in &fx {
            if e.is_edit() && refused {
                continue;
            }
            match e {
                Effect::CommitText { text } => self.app.commit(text),
                Effect::SetComposing { text } => self.app.compose(text),
                Effect::FinishComposing => self.app.finish(),
                Effect::DeleteBefore { utf16 } => {
                    let before = self.app.before();
                    let gone = self.app.delete(utf16.0 as usize);
                    let one = hyvel_core::text::last_grapheme(&before) == Some(gone.as_str());
                    let words = hyvel_core::text::word_starts(&before);
                    self.wrong |= !gone.is_empty() && !one && !words.contains(&gone.len());
                }
                Effect::ReplaceBefore { expect, text } => refused |= !self.app.replace(expect, text),
                Effect::ResumeComposing { start, end, expect } => {
                    refused |= !self.app.adopt(start.0 as usize, end.0 as usize, expect);
                }
                Effect::SetSelection { start, end } => self.app.select(start.0 as usize, end.0 as usize),
                Effect::Key { key, meta } => {
                    self.app.key(key, *meta);
                    self.stale |= key == "forward_del";
                }
                Effect::EditorAction => {
                    self.app.act();
                    self.stale = true;
                }
                Effect::ReadContext => read = true,
                Effect::Suggest { request } => self.asked = Some(*request),
                _ => {}
            }
        }
        self.app.report();
        if refused {
            let fx = self.s.guarded_edit_rejected();
            self.apply(fx);
        } else if read && !self.hidden && let Some((a, b, before, after)) = self.app.around() {
            (self.blind, self.stale) = (false, false);
            let fx = self.s.provide_context(at(a), at(b), Some(before), Some(after));
            self.apply(fx);
        }
    }

    /// Everything still on its way arrives, reports before answers.
    fn arrive(&mut self, answers: bool) {
        loop {
            if let Some(Report { a, b, word }) = self.app.reports.pop_front() {
                let fx = self.s.update_selection(at(a), at(b), word.map(|w| (at(w.0), at(w.1))));
                self.apply(fx);
            } else if let Some(r) = self.asked.take_if(|_| answers) {
                if let Some(q) = self.s.suggestion_query(r) {
                    let p = engine(&self.rows, &q);
                    let fx = self.s.suggestion_result(r, p);
                    self.apply(fx);
                }
            } else {
                return;
            }
        }
    }

    fn key_centre(&self, name: &str) -> (f32, f32) {
        let k = snapshot(&self.s).keys.into_iter().find(|k| k.label.eq_ignore_ascii_case(name) || k.a11y.starts_with(name)).unwrap();
        (k.x + k.w / 2.0, k.y + k.h / 2.0)
    }

    fn down(&mut self, (x, y): (f32, f32)) -> Vec<Effect> {
        self.t += 1000;
        self.s.pointer_down(0, x, y, self.s.bounds_generation(), self.t)
    }

    fn open(&mut self, c: &[&str]) {
        let (kind, enter, private, mute, again) = (c[1], c[2], c[3] == "1", c[4] == "1", c[7] == "1");
        self.prose = matches!(kind, "Text" | "Search") && self.s.config().language == "en";
        let kind_of = match kind {
            "Address" => EditorKind::Address,
            "Email" => EditorKind::Email,
            "Url" => EditorKind::Url,
            "Number" => EditorKind::Number,
            "Plain" => EditorKind::Uri,
            "Password" => EditorKind::Password,
            "Terminal" => EditorKind::Raw,
            _ => EditorKind::Text,
        };
        let profile = EditorProfile {
            kind: kind_of,
            multiline: enter != "Key",
            enter_action: if enter == "Act" { EnterAction::Standard } else { EnterAction::None },
            private,
            search: kind == "Search",
        };
        if again {
            self.app.finish();
        } else {
            let fx = self.s.finish_input();
            self.apply(fx);
            self.app = App::new(&unescape(c[5]), &unescape(c[6]), mute);
        }
        self.hidden = matches!(kind, "Password" | "Terminal");
        let (before, after) = match self.app.around().filter(|_| !self.hidden) {
            Some((_, _, b, a)) => (Some(b), Some(a)),
            None => (None, None),
        };
        (self.blind, self.stale) = (false, false);
        let fx = self.s.start_input(profile, at(self.app.a), at(self.app.b), before, after, again);
        self.apply(fx);
    }

    fn step(&mut self, op: &str) {
        if self.show {
            eprintln!("{op}");
        }
        let c: Vec<&str> = op.split('\t').collect();
        self.wrong = false;
        self.t += 40;
        let n = |i: usize| c[i].parse::<usize>().unwrap();
        let before = (self.app.text.clone(), self.app.a, self.app.b, self.app.word);
        let named = match c[0] {
            "key" => Some(format!("text:{}", c[1])),
            "back" => Some("backspace".into()),
            "undo" | "redo" | "enter" | "left" | "right" | "select-word" => Some(c[0].into()),
            "del" => Some("delete".into()),
            _ => None,
        };
        match c[0] {
            "open" => self.open(&c),
            "space" => {
                self.t += n(1) as u64;
                let fx = self.s.toolbar_action("space", self.t);
                self.apply(fx);
            }
            "hold" => {
                let mut fx = {
                    let p = self.key_centre("Backspace");
                    self.down(p)
                };
                for _ in 0..n(1) {
                    let timer = fx.iter().rev().find_map(|e| match e {
                        Effect::ScheduleTimer { token, delay_ms } => Some((*token, *delay_ms)),
                        _ => None,
                    });
                    self.apply(std::mem::take(&mut fx));
                    if !self.late {
                        self.arrive(!self.slow);
                    }
                    let Some((token, delay)) = timer else { break };
                    self.t += u64::from(delay);
                    fx = self.s.timer(token, self.t);
                }
                self.apply(fx);
                let (x, y) = self.key_centre("Backspace");
                let fx = self.s.pointer_up(0, x, y, self.t);
                self.apply(fx);
            }
            "slide" => {
                let (x, y) = self.key_centre("Backspace");
                let fx = self.down((x, y));
                self.apply(fx);
                let end = x - (53.0 + 36.0 * (n(1) as f32 - 1.0) + 5.0) * DENSITY;
                let fx = self.s.pointer_move(0, end, y);
                self.apply(fx);
                if !self.late {
                    self.arrive(!self.slow);
                }
                let x = if c[2] == "1" { end } else { x - 40.0 * DENSITY };
                let mut fx = self.s.pointer_move(0, x, y);
                fx.extend(self.s.pointer_up(0, x, y, self.t));
                self.apply(fx);
            }
            // Elsewhere the board makes it a tap.
            "swipe" if !self.prose => {}
            "swipe" => {
                let words: Vec<String> = c[1].split(',').map(String::from).collect();
                let (from, to) = (self.key_centre("q"), self.key_centre("r"));
                let mut fx = self.down(from);
                fx.extend(self.s.pointer_move(0, to.0, to.1));
                fx.extend(self.s.pointer_up(0, to.0, to.1, self.t + 200));
                let request = fx.iter().rev().find_map(|e| match e {
                    Effect::Swipe { request } => Some(*request),
                    _ => None,
                });
                if let Some(r) = request {
                    fx.extend(self.s.swipe_result(r, words));
                }
                self.apply(fx);
            }
            "shift" => {
                let at = self.key_centre("Shift");
                let mut fx = self.down(at);
                fx.extend(self.s.pointer_up(0, at.0, at.1, self.t));
                self.apply(fx);
            }
            "pick" => {
                let fx = self.s.pick_candidate(n(1));
                self.apply(fx);
            }
            "insert" => {
                let fx = self.s.insert_text(&unescape(c[1]), Origin::Emoji);
                self.apply(fx);
            }
            "hide" => {
                let fx = self.s.vocab_edit(VocabOp::Suppress { word: c[1].into() });
                self.apply(fx);
            }
            "move" => {
                self.app.select(n(1), n(2));
                self.app.report();
            }
            "app" => {
                self.app.edit(n(1), n(2), &unescape(c[3]));
                self.app.unseen |= !self.app.report();
            }
            "set" => {
                self.app.text = units(&unescape(c[1]));
                self.app.word = None;
                self.app.select(usize::MAX, usize::MAX);
                self.app.unseen |= !self.app.report();
            }
            "flush" => {}
            _ => {
                let fx = self.s.toolbar_action(&named.unwrap_or_else(|| panic!("step {op}")), self.t);
                self.apply(fx);
            }
        }
        // A letter goes on with the word that is marked, or adds a word. Nothing else goes.
        if let ["key", k] = c[..]
            && k.chars().all(char::is_alphanumeric)
            && before.1 == before.2
            && self.s.config().language == "en"
        {
            let (was, now) = (&before.0, &self.app.text);
            self.wrong |= match (before.3, self.app.word) {
                (Some((x, y)), Some((p, q))) => (string(&was[x..y]) + k).to_lowercase() != string(&now[p..q]).to_lowercase(),
                (Some(_), None) => true,
                (None, _) => {
                    let start = was.iter().zip(now).take_while(|(a, b)| a == b).count();
                    now.len() < was.len() || was[start..] != now[now.len() - (was.len() - start)..]
                }
            };
        }
        self.blind |= matches!(c[0], "select-word" | "space") && self.app.a != self.app.b;
        let flush = c[0] == "flush";
        if !self.late || flush {
            self.arrive(!self.slow || flush);
        }
    }

    /// `=` is a field at rest, `~` one with reports still on their way.
    fn state(&self) -> String {
        let word = self.app.word.map_or("-".into(), |w| format!("{},{}", w.0, w.1));
        let rest = self.app.reports.is_empty();
        let (a, b) = (self.app.a.min(self.app.b), self.app.a.max(self.app.b));
        format!(
            "{}\t{}\t{a}\t{b}\t{word}\t{}\t{}\t{}",
            if rest { "=" } else { "~" },
            escape(&string(&self.app.text)),
            self.s.candidates().join("|"),
            u8::from(self.wrong),
            u8::from(self.app.unseen) + 2 * u8::from(self.blind) + 4 * u8::from(self.stale)
        )
    }

    fn words(&self) -> String {
        let mut out = String::from("words");
        for w in self.personal.word_states() {
            if w.saved || w.observations > 0 {
                let _ = write!(out, "\t{}:{}:{}", w.key, if w.saved { "saved" } else { "seen" }, w.observations);
            }
        }
        out
    }
}

/// The state, the words to type, and whether to type abbreviations too.
struct Dice(u64, &'static [&'static str], bool);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n.max(1) as u64) as usize
    }

    fn of<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.roll(xs.len())]
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.roll(100) < percent
    }
}

const WORDS: &[&str] = &[
    "teh", "dont", "im", "its", "fine", "were", "going", "hello", "hellowrld", "recieve", "frie", "etc", "hyvel",
    "quxz", "the", "snake", "cat", "so", "ok", "a", "i", "hel", "lo", "x1", "åäö", "it's",
];
const PHRASE_WORDS: &[&str] = &["omw", "Omw", "br", "brown", "s.o", "s.", "quivora", "'omw'", "omw's", "xomw", "OMW"];
const MARKED_WORDS: &[&str] = &["Cˇesky´", "kuˇnˇ", "du˚m", "´a", "κο´σμοσ", "σας", "ασ", "Αθη´να", "aˇ´", "hel´lo", "ς1"];
const HANGUL_WORDS: &[&str] = &["ㄷㅏㄹㄱㅏ", "ㅎㅏㄴㄱㅡㄹ", "ㅗㅏ", "ㄱㅏㄸㅏ", "ㅁㅜㅓ", "ab1", "ㄱㄱ"];
const READING_WORDS: &[&str] = &["kanji", "gakkou", "nihao", "kon'ya", "ko-hi-", "kyo", "nn", "は゛", "ka1", "tb"];
const TEXTS: &[&str] = &[
    "", "hello world", "one two three four", "say 🙂 ok", "a 👩🏽‍💻", "path/to", "teh ", "Hi. ", "line one\nline two",
    "send me the frie", "e\u{301}te\u{301}", "🇸🇪🇳🇴",
    "a rather long text that goes on for more than the sixty four characters the keyboard may read before the cursor",
];

impl Dice {
    /// The next steps, given the field as it is. A word is several steps.
    fn steps(&mut self, app: &App) -> Vec<String> {
        let n = app.text.len();
        let spot = |d: &mut Dice| {
            let mut at = d.roll(n + 1);
            if at > 0 && at < n && (0xDC00..0xE000).contains(&app.text[at]) {
                at -= 1;
            }
            at
        };
        match self.roll(100) {
            0..30 => {
                let words = if self.2 && self.chance(40) { PHRASE_WORDS } else { self.1 };
                let mut v: Vec<String> = self.of(words).chars().map(|c| format!("key\t{c}")).collect();
                match self.roll(10) {
                    0..6 => v.push("space\t0".into()),
                    6 => v.push(format!("key\t{}", self.of(&[".", ",", "!", "?", ")", "/", "@", ":"]))),
                    7 => v.push("enter".into()),
                    _ => {}
                }
                v
            }
            30..42 => vec!["back".into(); 1 + self.roll(3)],
            42..50 => vec![format!("pick\t{}", self.roll(4))],
            50..56 => vec![format!("space\t{}", self.of(&["0", "500", "2000"]))],
            56..61 => vec![format!("key\t{}", self.of(&[".", ",", "'", "’", "(", "\"", "-", "_", "7", "/", "e", "s"]))],
            61 => vec!["shift".into(), self.of(&["key\ta", "key\ts", "key\t,", "space\t0", "space\t0"]).into()],
            62..69 => vec!["undo".into(); 1 + self.roll(2)],
            69..73 => vec!["redo".into()],
            73..75 => vec!["enter".into()],
            75..79 => {
                let at = spot(self);
                vec![format!("move\t{at}\t{at}")]
            }
            79 => {
                let (a, b) = (spot(self), spot(self));
                vec![format!("move\t{}\t{}", a.min(b), a.max(b))]
            }
            80..82 => {
                let (a, b) = (spot(self), spot(self));
                let (a, b) = (a.min(b), a.max(b).min(a.min(b) + 6));
                let b = if b > a && b < n && (0xDC00..0xE000).contains(&app.text[b]) { b - 1 } else { b };
                vec![format!("app\t{a}\t{b}\t{}", self.of(&["", "x", "new", "🙂", "a b"]))]
            }
            82 => vec![format!("set\t{}", escape(self.of(TEXTS)))],
            83..86 => vec![format!("hold\t{}", 1 + self.roll(8))],
            86..89 => vec![format!("slide\t{}\t{}", 1 + self.roll(3), self.roll(2))],
            89..92 => vec![format!("swipe\t{}", self.of(&["hello,help,hell", "the,they", "cat"]))],
            92 => vec!["select-word".into()],
            93 => vec![format!("insert\t{}", self.of(&["🐈", "pasted text", "two\\nlines"]))],
            94 => vec![self.of(&["left", "right", "del"]).into()],
            95 => vec![format!("hide\t{}", self.of(&["the", "friend", "hello", "it's"]))],
            96 => vec![self.open(true)],
            97 => vec![self.open(false)],
            _ => vec!["flush".into()],
        }
    }

    fn open(&mut self, again: bool) -> String {
        let kind = if self.chance(70) {
            "Text"
        } else {
            self.of(&["Search", "Address", "Email", "Url", "Number", "Plain", "Password", "Terminal"])
        };
        format!(
            "open\t{kind}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.of(&["Line", "Line", "Act", "Key"]),
            u8::from(self.chance(10)),
            u8::from(self.chance(8)),
            escape(self.of(TEXTS)),
            self.of(&["", "", "", " more", "tail", "\\nnext"]),
            u8::from(again)
        )
    }
}

fn start(head: &str) -> Old {
    Old::new(&head.split('\t').collect::<Vec<_>>())
}

struct Counting;
static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        unsafe { std::alloc::System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(p, l) }
    }
}
#[global_allocator]
static HEAP: Counting = Counting;

/// The same sentences as `keyboard/speed_tests.blood`, touched on the keys with the shipped models. What the main thread
/// does in Rust, up to the JSON it hands to Java, and what the suggestion worker does. Java's part isn't in it.
fn touches(models: &str, line: &str, logs: bool) {
    let languages = hyvel_core::typing::load_selected(std::path::Path::new(models), ["en", "sv"]).unwrap();
    let evidence = std::sync::Arc::new(hyvel_core::predict::language::LanguageEvidence::new(&languages));
    let predictor = hyvel_core::predict::Predictor::new();
    let names = ["finger down", "finger up", "the app's report", "words, on a worker", "all of a key"];
    let mut times: [Vec<u64>; 5] = Default::default();
    let mut made = 0;
    // What Java asks for: the effects, and all keys again when they changed.
    fn json(o: &Old, fx: &[Effect]) -> usize {
        let keys = fx.iter().any(|e| matches!(e, Effect::Redraw { layout: true }));
        serde_json::to_string(fx).unwrap().len() + if keys { serde_json::to_string(&snapshot(&o.s)).unwrap().len() } else { 0 }
    }
    for round in 0..21 {
        let mut o = start("seq\ttouch\tstandard\t1\t1\t1\t1\t0\ten");
        o.s = Session::new(Config::default_config());
        o.s.set_language_evidence(Some(evidence.clone()));
        o.s.set_bounds(Bounds { width_px: 1028, height_px: o.s.desired_height(DENSITY), density: DENSITY });
        if logs {
            o.s.dataset_configure(Some("r".into()));
        }
        o.step("open\tText\tLine\t0\t0\t\t\t0");
        for c in line.chars() {
            let place = o.key_centre(&if c == ' ' { "Space".into() } else { c.to_string() });
            let (mut spent, mut new) = ([0u64; 5], 0);
            let mut time = |o: &mut Old, part: usize, act: &mut dyn FnMut(&mut Old) -> Vec<Effect>| {
                let (from, news) = (std::time::Instant::now(), MADE.load(std::sync::atomic::Ordering::Relaxed));
                let fx = act(o);
                std::hint::black_box(json(o, &fx));
                // As the JNI layer does after every call.
                std::hint::black_box(o.s.take_dataset_records());
                spent[part] += from.elapsed().as_nanos() as u64;
                new += MADE.load(std::sync::atomic::Ordering::Relaxed) - news;
                o.apply(fx);
            };
            o.t += 80;
            time(&mut o, 0, &mut |o| o.s.pointer_down(0, place.0, place.1, o.s.bounds_generation(), o.t));
            o.t += 40;
            time(&mut o, 1, &mut |o| o.s.pointer_up(0, place.0, place.1, o.t));
            loop {
                if let Some(Report { a, b, word }) = o.app.reports.pop_front() {
                    time(&mut o, 2, &mut |o| o.s.update_selection(at(a), at(b), word.map(|w| (at(w.0), at(w.1)))));
                } else if let Some(r) = o.asked.take() {
                    time(&mut o, 3, &mut |o| {
                        let Some(q) = o.s.suggestion_query(r) else { return vec![] };
                        let words = predictor.suggest(Some(&languages), &q);
                        o.s.suggestion_result(r, words)
                    });
                } else {
                    break;
                }
            }
            if round > 0 {
                spent[4] = spent[..4].iter().sum();
                (0..5).for_each(|i| times[i].push(spent[i]));
                made += new;
            }
        }
        if round == 20 {
            println!("old{} wrote: {}", if logs { ", logging," } else { "" }, string(&o.app.text));
        }
    }
    for (name, mut all) in names.iter().zip(times) {
        all.sort();
        println!("old{} {name}: median {:.1} us, 99% {:.1} us", if logs { ", logging," } else { "" }, all[all.len() / 2] as f64 / 1000.0, all[all.len() * 99 / 100] as f64 / 1000.0);
    }
    println!("old: {} allocations a key", made / (20 * line.len() as u64));
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 3 && args[1] == "clear" {
        return record::clear(&args[2]);
    }
    if args.len() == 4 && args[1] == "record" {
        return record::record(&args[2], &args[3]);
    }
    if args.len() == 4 && args[1] == "touches" {
        touches(&args[2], &args[3], false);
        return touches(&args[2], &args[3], true);
    }
    let scripts = std::fs::read_to_string(&args[1]).unwrap();
    let (sequences, seed): (u64, u64) = (args[2].parse().unwrap(), args[3].parse().unwrap());
    let mut out = String::new();
    let mut old: Option<Old> = None;
    for line in scripts.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if line.starts_with("seq\t") {
            if let Some(o) = &old {
                let _ = writeln!(out, "{}", o.words());
            }
            old = Some(start(line));
            let _ = writeln!(out, "{line}");
            continue;
        }
        let o = old.as_mut().unwrap();
        // `type hello` is one key for each letter, and `·` a space.
        let steps: Vec<String> = match line.strip_prefix("type ") {
            Some(t) => t.chars().map(|c| if c == '·' { "space\t2000".into() } else { format!("key\t{c}") }).collect(),
            None => vec![line.to_string()],
        };
        for step in steps {
            o.step(&step);
            let _ = writeln!(out, "{step}\n{}", o.state());
        }
    }
    if let Some(o) = &old {
        let _ = writeln!(out, "{}", o.words());
    }
    for i in 0..sequences {
        let mut d = Dice((seed + i).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, WORDS, false);
        for _ in 0..8 {
            d.roll(2);
        }
        let head = format!(
            "seq\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            seed + i,
            d.of(&["standard", "standard", "casual", "sentences"]),
            u8::from(!d.chance(10)),
            u8::from(!d.chance(10)),
            u8::from(d.chance(20)),
            u8::from(d.chance(15)),
            u8::from(d.chance(25)),
            d.of(&["en", "en", "en", "en", "en", "en", "en", "en", "en", "en", "cs", "el", "sk", "ko", "ja", "zh"])
        );
        let mut o = start(&head);
        let _ = writeln!(out, "{head}");
        d.1 = match head.rsplit('\t').next() {
            Some("cs" | "sk" | "el") => MARKED_WORDS,
            Some("ko") => HANGUL_WORDS,
            Some("ja" | "zh") => READING_WORDS,
            _ => WORDS,
        };
        d.2 = head.contains("\t1\ten");
        let mut steps = vec![d.open(false)];
        for _ in 0..40 {
            for step in std::mem::take(&mut steps) {
                o.step(&step);
                let _ = writeln!(out, "{step}\n{}", o.state());
            }
            steps = d.steps(&o.app);
        }
        o.step("flush");
        let _ = writeln!(out, "flush\n{}\n{}", o.state(), o.words());
    }
    print!("{out}");
}
