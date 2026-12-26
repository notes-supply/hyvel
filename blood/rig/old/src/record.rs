//! `old-field record MODELS SCRIPT`: plays a script of touches (`tools/logs/type.py`) on the old keyboard with its typing
//! log on, and writes what was recorded. `keyboard/replay_tests.blood` does the same on the new one.
use crate::app::{App, Report, string};
use crate::{at, unescape};
use hyvel_core::config::Config;
use hyvel_core::dataset::{MotionInput, Outbox, to_jsonl};
use hyvel_core::effect::Effect;
use hyvel_core::layout::Bounds;
use hyvel_core::predict::Predictor;
use hyvel_core::predict::language::LanguageEvidence;
use hyvel_core::predict::personal::Personal;
use hyvel_core::session::{EditorKind, EditorProfile, EnterAction, Origin, Session};
use hyvel_core::snapshot::snapshot;
use hyvel_core::typing::Languages;
use hyvel_core::typing::swipe::read_scored;
use std::sync::Arc;

const DENSITY: f32 = 2.5;

struct Player<'a> {
    s: Session,
    app: App,
    t: u64,
    models: &'a Languages,
    predictor: Predictor,
    words: Personal,
    asked: Option<u64>,
    swiped: Option<u64>,
    timers: Vec<(u64, u64)>,
    hidden: bool,
}

impl Player<'_> {
    /// `EffectDispatcher.apply` with the workers' answers at once.
    fn apply(&mut self, fx: Vec<Effect>) {
        for op in self.s.take_vocab_ops() {
            let _ = self.words.apply(&op);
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
                    self.app.delete(utf16.0 as usize);
                }
                Effect::ReplaceBefore { expect, text } => refused |= !self.app.replace(expect, text),
                Effect::ResumeComposing { start, end, expect } => refused |= !self.app.adopt(start.0 as usize, end.0 as usize, expect),
                Effect::SetSelection { start, end } => self.app.select(start.0 as usize, end.0 as usize),
                Effect::Key { key, meta } => self.app.key(key, *meta),
                Effect::EditorAction => self.app.act(),
                Effect::ReadContext => read = true,
                Effect::Suggest { request } => self.asked = Some(*request),
                Effect::Swipe { request } => self.swiped = Some(*request),
                Effect::ScheduleTimer { token, delay_ms } => self.timers.push((self.t + u64::from(*delay_ms), *token)),
                _ => {}
            }
        }
        self.app.report();
        if refused {
            let fx = self.s.guarded_edit_rejected();
            self.apply(fx);
        } else if read && !self.hidden && let Some((a, b, before, after)) = self.app.around() {
            let fx = self.s.provide_context(at(a), at(b), Some(before), Some(after));
            self.apply(fx);
        }
        loop {
            if let Some(Report { a, b, word }) = self.app.reports.pop_front() {
                let fx = self.s.update_selection(at(a), at(b), word.map(|w| (at(w.0), at(w.1))));
                self.apply(fx);
            } else if let Some(r) = self.asked.take() {
                let Some(q) = self.s.suggestion_query(r) else { continue };
                let words = self.predictor.suggest(Some(self.models), &q);
                let fx = self.s.suggestion_result(r, words);
                self.apply(fx);
            } else if let Some(r) = self.swiped.take() {
                let Some(q) = self.s.swipe_query(r) else { continue };
                let read = read_scored(self.models, &self.predictor.typing_user_words(&q.mode, q.dictionary.as_deref()), &self.words, &q, 5);
                let fx = self.s.swipe_result(r, read);
                self.apply(fx);
            } else {
                return;
            }
        }
    }

    /// Time goes by, and every timer that comes due rings.
    fn pass(&mut self, ms: u64) {
        let until = self.t + ms;
        while let Some(i) = (0..self.timers.len()).filter(|i| self.timers[*i].0 <= until).min_by_key(|i| self.timers[*i].0) {
            let (due, token) = self.timers.remove(i);
            self.t = self.t.max(due);
            let fx = self.s.timer(token, self.t);
            self.apply(fx);
        }
        self.t = until;
    }

    fn key(&self, name: &str) -> Option<(f32, f32, f32, f32)> {
        let k = snapshot(&self.s).keys.into_iter().find(|k| k.label.eq_ignore_ascii_case(name) || k.a11y.to_lowercase().starts_with(name))?;
        Some((k.x + k.w / 2.0, k.y + k.h / 2.0, k.w, k.h))
    }

    /// Android's action codes: down 0, up 1, move 2, cancel 3, another down 5, another up 6.
    fn finger(&mut self, action: i32, id: usize, (x, y): (f32, f32)) {
        let n = f32::NAN;
        let packed = [id as f32, 0.0, x, y, 0.4, n, 31.0, 22.0, n, n, 0.05, 1.0, 0.0];
        let Some(m) = MotionInput::from_packed(action, 0, self.s.bounds_generation(), self.t, 3, &packed, 1, 1) else { panic!("motion") };
        let fx = self.s.motion(&m);
        self.apply(fx);
    }

    fn step(&mut self, line: &str) {
        let c: Vec<&str> = line.split('\t').collect();
        let n = |i: usize| c[i].parse::<f32>().unwrap();
        // Two fingers can be down, and both must be in the packed event; the old host sends the one that acts.
        match c[0] {
            "open" => {
                let kind = match c[1] {
                    "Email" => EditorKind::Email,
                    "Url" => EditorKind::Url,
                    "Number" => EditorKind::Number,
                    "Password" => EditorKind::Password,
                    "Terminal" => EditorKind::Raw,
                    _ => EditorKind::Text,
                };
                let act = c[2] == "act";
                let profile = EditorProfile { kind, multiline: !act, enter_action: if act { EnterAction::Standard } else { EnterAction::None }, private: c[3] == "1", search: false };
                self.app = App::new(&unescape(c[4]), &unescape(c[5]), false);
                self.hidden = matches!(c[1], "Password" | "Terminal");
                let around = self.app.around().filter(|_| !self.hidden);
                let (before, after) = around.map_or((None, None), |(_, _, b, a)| (Some(b), Some(a)));
                let fx = self.s.start_input(profile, at(self.app.a), at(self.app.b), before, after, false);
                self.apply(fx);
            }
            "leave" => {
                self.s.dataset_clock(self.t);
                let fx = self.s.finish_input();
                self.apply(fx);
            }
            "tap" | "hold" => {
                if let Some((x, y, w, h)) = self.key(c[1]) {
                    let p = (x + n(2) * w, y + n(3) * h);
                    self.finger(0, 0, p);
                    self.pass(n(4) as u64);
                    self.finger(1, 0, p);
                }
            }
            "drag" => {
                if let Some((x, y, ..)) = self.key(c[1]) {
                    self.finger(0, 0, (x, y));
                    self.pass(n(4) as u64);
                    for i in 1..=8 {
                        self.finger(2, 0, (x + n(2) * DENSITY * i as f32 / 8.0, y + n(3) * DENSITY * i as f32 / 8.0));
                        self.pass(16);
                    }
                    self.finger(if c[5] == "cancel" { 3 } else { 1 }, 0, (x + n(2) * DENSITY, y + n(3) * DENSITY));
                }
            }
            "roll" => {
                if let (Some(a), Some(b)) = (self.key(c[1]), self.key(c[2])) {
                    self.finger(0, 0, (a.0, a.1));
                    self.pass(30);
                    self.finger(5, 1, (b.0, b.1));
                    self.pass(30);
                    self.finger(6, 0, (a.0, a.1));
                    self.pass(30);
                    self.finger(1, 1, (b.0, b.1));
                }
            }
            "swipe" => {
                let at: Option<Vec<_>> = c[1].chars().map(|l| self.key(&l.to_string())).collect();
                if let Some(at) = at {
                    self.finger(0, 0, (at[0].0, at[0].1));
                    let steps = n(2) as i32 / 8;
                    for (a, b) in at.iter().zip(&at[1..]) {
                        for i in 1..=steps {
                            self.pass(8);
                            let share = i as f32 / steps as f32;
                            self.finger(2, 0, (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share));
                        }
                    }
                    let end = at[at.len() - 1];
                    self.finger(if c.len() > 3 { 3 } else { 1 }, 0, (end.0, end.1));
                }
            }
            "pick" => {
                if let Some(i) = self.s.candidates().iter().position(|w| *w == c[1]) {
                    self.s.dataset_clock(self.t);
                    let fx = self.s.pick_candidate(i);
                    self.apply(fx);
                } else {
                    println!("%no {}", c[1]);
                }
            }
            "tool" => {
                let fx = self.s.toolbar_action(c[1], self.t);
                self.apply(fx);
            }
            "insert" => {
                self.s.dataset_clock(self.t);
                let from = match c[1] {
                    "emoji" => Origin::Emoji,
                    "voice" => Origin::Voice,
                    _ => Origin::Clipboard,
                };
                let fx = self.s.insert_text(&unescape(c[2]), from);
                self.apply(fx);
            }
            "move" | "app" => {
                self.s.dataset_clock(self.t);
                let end = self.app.text.len();
                let (a, b) = ((n(1) as usize).min(end), (n(2) as usize).min(end));
                if c[0] == "move" { self.app.select(a, b) } else { self.app.edit(a.min(b), a.max(b), &unescape(c[3])) }
                self.app.report();
                self.apply(vec![]);
            }
            "mark" => {
                let fx = self.s.dataset_hold(c[1] == "hold", self.t);
                self.apply(fx);
            }
            "log" => {
                self.s.dataset_clock(self.t);
                let fx = self.s.dataset_configure((c[1] != "off").then(|| c[1].into()));
                self.apply(fx);
            }
            "wait" => self.pass(n(1) as u64),
            _ => panic!("step {line}"),
        }
        self.pass(60);
    }
}

pub fn record(models: &str, script: &str) {
    let models = hyvel_core::typing::load_selected(std::path::Path::new(models), ["en", "sv"]).unwrap();
    let evidence = Arc::new(LanguageEvidence::new(&models));
    let mut p: Option<Player> = None;
    for line in std::fs::read_to_string(script).unwrap().lines() {
        if let Some(settings) = line.strip_prefix("seq\t") {
            let (name, json) = settings.split_once('\t').unwrap();
            let mut s = Session::new(Config::parse(json).unwrap());
            s.set_language_evidence(Some(evidence.clone()));
            let height_px = s.desired_height(DENSITY);
            // The toolbar and the strip, into which hold menus may reach.
            s.set_overlay_above(240);
            s.set_bounds(Bounds { width_px: 1028, height_px, density: DENSITY });
            p = Some(Player { s, app: App::default(), t: 1_000_000, models: &models, predictor: Predictor::new(), words: Personal::new(), asked: None, swiped: None, timers: vec![], hidden: false });
            println!("%seq {name}");
            continue;
        }
        let p = p.as_mut().unwrap();
        p.step(line);
        print!("{}", String::from_utf8(to_jsonl(&p.s.take_dataset_records())).unwrap());
        println!("%step {}\t{line}\t{}\t{}\t{}", p.t, string(&p.app.text).replace('\n', "\\n"), p.app.a, p.app.word.map_or(String::new(), |w| format!("{w:?}")));
    }
}

/// `old-field clear MODELS`: a word is being written when the log is cleared, in the order of `DatasetConfigure` in
/// `crates/android/src/lib.rs`. What is printed is what the old keyboard still stores after the clear.
pub fn clear(models: &str) {
    let models = hyvel_core::typing::load_selected(std::path::Path::new(models), ["en"]).unwrap();
    let mut s = Session::new(Config::default_config());
    s.set_bounds(Bounds { width_px: 1028, height_px: s.desired_height(DENSITY), density: DENSITY });
    let mut p = Player { s, app: App::default(), t: 1_000_000, models: &models, predictor: Predictor::new(), words: Personal::new(), asked: None, swiped: None, timers: vec![], hidden: false };
    let mut queue = Outbox::new();
    queue.reset(1);
    p.step("log\ta");
    p.step("open\tText\tline\t0\t\t");
    for c in "secret".chars() {
        p.step(&format!("tap\t{c}\t0\t0\t40"));
    }
    queue.push(p.s.take_dataset_records());
    queue.reset(2);
    p.step("log\tb");
    queue.push(p.s.take_dataset_records());
    print!("{}", String::from_utf8(to_jsonl(&queue.drain(2))).unwrap());
}
