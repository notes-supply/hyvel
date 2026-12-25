//! Dictation under random events: whatever happens, in whatever order, no
//! finished dictation exists only in memory, nothing leaves in a private
//! field, and every draft can be ended.
use std::collections::{HashSet, VecDeque};

use serde_json::Value;

use super::TEXT;
use super::clipboard::panel_of;
use crate::config::{Config, VOICE_CONSENT_VERSION};
use crate::effect::{DictationAction, DictationView, Effect};
use crate::session::{EditorProfile, Observed, Session, VoiceOutcome};
use crate::text::Utf16;

/// The host: a disk that can be full, an app that can refuse text, and jobs
/// whose results arrive late or never.
struct Host {
    s: Session,
    seed: u64,
    /// The saved transcript list, and saves on their way to it.
    disk: String,
    saves: VecDeque<(u64, String)>,
    jobs: Vec<Effect>,
    full: bool,
    refuses: bool,
    bar: Option<DictationView>,
    /// Originals the user inserted or dismissed: they may go.
    used: HashSet<String>,
    words: u32,
}

fn session(disk: &str) -> Session {
    let mut cfg = Config::default_config();
    cfg.voice.enabled = true;
    cfg.voice.consent_version = VOICE_CONSENT_VERSION;
    cfg.voice.mode = "clean".into();
    let mut s = Session::new(cfg);
    s.voice_transcripts_restore(disk);
    s
}

impl Host {
    fn below(&mut self, n: u64) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) % n
    }

    fn apply(&mut self, fx: Vec<Effect>) {
        let mut insertion = None;
        for e in fx {
            match e {
                Effect::Dictation { view } => self.bar = view,
                Effect::VoiceSave { ticket } => {
                    self.saves.push_back((ticket, self.s.voice_transcripts()));
                }
                Effect::VoiceInsert { ticket } => insertion = Some(ticket),
                Effect::VoiceRecord { .. }
                | Effect::VoiceTranscribe { .. }
                | Effect::VoiceClean { .. } => {
                    assert!(!self.s.is_private(), "{e:?}");
                    self.jobs.push(e);
                }
                _ => {}
            }
        }
        assert_eq!(self.bar, self.s.dictation(), "the bar is up to date");
        assert!(self.bar.is_none() || !self.s.is_private());
        // What a process death right now would leave: the list and the draft.
        let durable = format!("{}{:?}", self.disk, self.s.voice_snapshot());
        for t in self.transcripts() {
            let text = t[t["version"].as_str().unwrap()].as_str().unwrap();
            let used = self.used.contains(t["original"].as_str().unwrap());
            assert!(used || durable.contains(text), "{text} is only in memory");
        }
        if let Some(ticket) = insertion {
            self.insert(ticket);
        }
    }

    fn transcripts(&self) -> Vec<Value> {
        serde_json::from_str(&self.s.voice_transcripts()).unwrap()
    }

    fn insert(&mut self, ticket: u64) {
        assert!(!self.s.is_private());
        let usable = self.below(6) > 0;
        let observed = usable.then_some(Observed {
            sel_start: Utf16(0),
            sel_end: Utf16(0),
            before: None,
            after: None,
        });
        let fx = self.s.voice_insert_observed(ticket, observed);
        let check = fx.contains(&Effect::VoiceInsertCheck { ticket });
        for e in &fx {
            if let Effect::CommitText { text } = e {
                assert!(!text.trim().is_empty(), "never nothing over a selection");
                let of =
                    |t: &Value| [&t["original"], &t["cleaned"]].map(|v| v.as_str() == Some(text));
                let id = self
                    .transcripts()
                    .into_iter()
                    .find(|t| of(t).contains(&true));
                if !self.refuses {
                    self.used
                        .insert(id.unwrap()["original"].as_str().unwrap().into());
                }
            }
        }
        self.apply(fx);
        if check {
            let fx = self.s.voice_insert_checked(ticket, !self.refuses);
            self.apply(fx);
        }
    }

    fn save(&mut self) {
        if let Some((ticket, list)) = self.saves.pop_front() {
            let outcome = if self.full {
                VoiceOutcome::Failed("disk full".into())
            } else {
                self.disk = list;
                VoiceOutcome::Saved
            };
            let fx = self.s.voice_result(ticket, outcome);
            self.apply(fx);
        }
    }

    fn open(&mut self, private: bool) {
        let fx = super::open(&mut self.s, EditorProfile { private, ..TEXT }, "");
        self.apply(fx);
    }

    fn tap(&mut self, action: Option<DictationAction>) {
        if let (Some(view), Some(action)) = (self.s.dictation(), action) {
            let fx = self.s.voice_action(view.draft, action);
            self.apply(fx);
        }
    }

    fn finish_a_job(&mut self) {
        if self.jobs.is_empty() {
            return;
        }
        let at = self.below(self.jobs.len() as u64) as usize;
        self.words += 1;
        let failed = VoiceOutcome::Failed("broken".into());
        let (ticket, outcome) = match (self.jobs.remove(at), self.below(5)) {
            (Effect::VoiceRecord { ticket, .. }, 0) => (ticket, failed),
            (Effect::VoiceRecord { ticket, .. }, _) => (ticket, VoiceOutcome::Limit),
            (Effect::VoiceTranscribe { ticket, .. }, 0) => (ticket, VoiceOutcome::Empty),
            (Effect::VoiceTranscribe { ticket, .. }, 1)
            | (Effect::VoiceClean { ticket, .. }, 0) => (ticket, failed),
            (Effect::VoiceTranscribe { ticket, .. } | Effect::VoiceClean { ticket, .. }, _) => {
                (ticket, VoiceOutcome::Text(format!("W{}.", self.words), 0))
            }
            _ => unreachable!(),
        };
        let fx = self.s.voice_result(ticket, outcome);
        self.apply(fx);
    }

    fn recent(&mut self) {
        let fx = self.s.toolbar_action("clipboard", 0);
        let ids: Vec<u64> = panel_of(&fx).recent.iter().map(|i| i.id).collect();
        self.apply(fx);
        if ids.is_empty() {
            return;
        }
        let at = self.below(ids.len() as u64) as usize;
        let action = ["insert", "copy", "version", "dismiss"][self.below(4) as usize];
        if action == "dismiss" {
            let original = self.transcripts()[at]["original"].as_str().unwrap().into();
            self.used.insert(original);
        }
        let fx = self.s.voice_recent(ids[at], action, 0);
        self.apply(fx);
    }

    fn restart(&mut self) {
        let draft = self.s.voice_snapshot();
        (self.s, self.bar) = (session(&self.disk), None);
        self.saves.clear();
        self.jobs.clear();
        self.open(false);
        if let Some(draft) = draft {
            let fx = self.s.voice_restore(&draft);
            self.apply(fx);
        }
    }

    fn step(&mut self) {
        let view = self.s.dictation();
        match self.below(24) {
            0..=2 => {
                let fx = self.s.toolbar_action("voice", 0);
                self.apply(fx);
            }
            3..=7 => self.tap(view.and_then(|v| v.button)),
            8 => self.tap(view.and_then(|v| v.tap)),
            9 | 10 => self.tap(view.and_then(|v| v.back)),
            11..=14 => self.finish_a_job(),
            15..=17 => self.save(),
            18 => self.full = !self.full,
            19 => self.refuses = !self.refuses,
            20 => {
                let private = self.below(3) == 0;
                self.open(private);
            }
            21 => {
                let fx = self.s.window_hidden();
                self.apply(fx);
            }
            22 => self.recent(),
            _ => self.restart(),
        }
    }

    /// With room on the disk and a field to use, the bar leads out.
    fn end(&mut self) {
        (self.full, self.refuses) = (false, false);
        self.open(false);
        for _ in 0..8 {
            while !self.saves.is_empty() {
                self.save();
            }
            let Some(view) = self.s.dictation() else {
                break;
            };
            self.tap(view.back.or(view.button));
        }
        assert!(
            self.s.voice_snapshot().is_none(),
            "{:?}",
            self.s.dictation()
        );
    }
}

#[test]
fn no_order_of_events_loses_a_dictation_or_leaves_one_stuck() {
    for seed in 1..=1500u64 {
        let mut host = Host {
            s: session("[]"),
            seed: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            disk: "[]".into(),
            saves: VecDeque::new(),
            jobs: Vec::new(),
            full: false,
            refuses: false,
            bar: None,
            used: HashSet::new(),
            words: 0,
        };
        host.open(false);
        for _ in 0..80 {
            host.step();
        }
        host.end();
    }
}
