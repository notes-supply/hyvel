//! The agent-log demonstration: an explicit synthetic typing session (no
//! personal input) driven through the real session, recorded and folded
//! into the export's reading view. Its records are the input of the JVM
//! export demonstration (`DatasetDemoExportTest`); the exported file is
//! what a fresh analyst gets, with no other context.
//!
//! What it plants (the analyst is not told): repeated slips on the key
//! next to the intended one, corrected in different ways, beside the same
//! letter sequences typed on purpose and kept. The shipped typing models
//! read it; nothing here changes the keyboard.

use super::TEXT;
use super::typing_features::H;
use crate::dataset::{Envelope, Reading, to_jsonl};
use crate::effect::Effect;
use crate::session::{EditorKind, EditorProfile};
use crate::text::Utf16;

/// One scripted action.
#[derive(Clone, Copy)]
enum A {
    /// Tap the key labelled `.0` at (`.1`, `.2`) key sizes from its centre.
    Tap(&'static str, f32, f32),
    /// Pick the strip entry with this text.
    Pick(&'static str),
    /// Pause before the next action (ms).
    Wait(u64),
    /// Slide over the centres of the word's letter keys.
    Swipe(&'static str),
}
use A::*;

/// The app's side of a text field, as an `InputConnection` would apply
/// the session's effects (positions in chars: the demo text is BMP-only),
/// answering context reads like the host does.
#[derive(Default)]
pub(crate) struct Doc {
    pub(crate) text: Vec<char>,
    pub(crate) cursor: usize,
    pub(crate) composing: Option<(usize, usize)>,
}

impl Doc {
    fn replace(&mut self, (a, b): (usize, usize), with: &str) -> (usize, usize) {
        let w: Vec<char> = with.chars().collect();
        let n = w.len();
        self.text.splice(a..b, w);
        self.cursor = a + n;
        (a, a + n)
    }

    fn region(&self) -> (usize, usize) {
        self.composing.unwrap_or((self.cursor, self.cursor))
    }

    pub(crate) fn before(&self) -> String {
        self.text[..self.cursor].iter().collect()
    }

    pub(crate) fn after(&self) -> String {
        self.text[self.cursor..].iter().collect()
    }

    /// Applies the edits; true when the session asked to read the context.
    pub(crate) fn apply(&mut self, fx: &[Effect]) -> bool {
        let mut read = false;
        for e in fx {
            match e {
                Effect::CommitText { text } => {
                    let r = self.region();
                    self.replace(r, text);
                    self.composing = None;
                }
                Effect::SetComposing { text } => {
                    let r = self.region();
                    self.composing = Some(self.replace(r, text));
                }
                Effect::ResumeComposing { start, end, .. } => {
                    self.composing = Some((start.0 as usize, end.0 as usize));
                }
                Effect::FinishComposing => self.composing = None,
                Effect::DeleteBefore { utf16 } => {
                    let a = self.cursor.saturating_sub(utf16.0 as usize);
                    self.replace((a, self.cursor), "");
                }
                Effect::ReplaceBefore { expect, text } => {
                    let n = expect.chars().count();
                    if self.before().ends_with(expect.as_str()) {
                        self.replace((self.cursor - n, self.cursor), text);
                    }
                }
                Effect::ReadContext => read = true,
                _ => {}
            }
        }
        read
    }
}

struct Demo {
    h: H,
    t: u64,
    out: Vec<Envelope>,
    pointer: i32,
    doc: Doc,
}

impl Demo {
    /// Run effects like the host: worker results, then the editor, then a
    /// context read if asked for (which may adopt the word before the
    /// cursor).
    fn host(&mut self, fx: Vec<Effect>) {
        self.h.drive(&mut self.doc, fx);
    }

    fn tap(&mut self, label: &str, rx: f32, ry: f32) {
        use crate::dataset::{MotionAction, RawSample};
        let (kx, ky, kw, kh) = super::key_rect(&self.h.s, label);
        let (x, y) = (kx + kw * (0.5 + rx), ky + kh * (0.5 + ry));
        // Synthetic contact values that vary per tap.
        let n = self.t / 7;
        let sample = |x: f32, y: f32, dt: f32, historical: bool| RawSample {
            dt_ms: dt,
            x,
            y,
            pressure: Some(0.28 + (n % 9) as f32 * 0.03),
            touch_major: Some(26.0 + (n % 6) as f32),
            touch_minor: Some(21.0 + (n % 4) as f32),
            orientation: Some(0.05),
            tool_type: Some(1),
            historical,
            ..Default::default()
        };
        self.pointer = (self.pointer + 1) % 4;
        let id = self.pointer;
        let s = &mut self.h.s;
        let events = [
            (MotionAction::Down, vec![sample(x, y, 0.0, false)], 0),
            (
                MotionAction::Move,
                vec![
                    sample(x + 0.4, y + 0.6, -6.0, true),
                    sample(x + 0.9, y + 1.2, 0.0, false),
                ],
                28,
            ),
            (
                MotionAction::Up,
                vec![sample(x + 1.1, y + 1.4, 0.0, false)],
                64,
            ),
        ];
        let mut fx = Vec::new();
        for (action, samples, dt) in events {
            fx.extend(s.motion(&super::motion(s, action, id, samples, self.t + dt, 3)));
        }
        self.host(fx);
        self.t += 150 + (self.t / 13) % 90;
        self.take();
    }

    /// A swipe through the centres of `word`'s keys: 18 ms a step, a few
    /// samples between keys.
    fn swipe(&mut self, word: &str) {
        let points: Vec<(f32, f32)> = word
            .chars()
            .map(|c| {
                let (x, y, w, h) = super::key_rect(&self.h.s, &c.to_string());
                (x + w / 2.0, y + h / 2.0)
            })
            .collect();
        let mut path = vec![points[0]];
        for pair in points.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            path.extend((1..=4).map(|i| {
                let f = i as f32 / 4.0;
                (ax + (bx - ax) * f, ay + (by - ay) * f)
            }));
        }
        use crate::dataset::{MotionAction, MotionInput, PointerTrack, RawSample};
        let s = &mut self.h.s;
        let ev = |s: &crate::session::Session, action, (x, y): (f32, f32), t| MotionInput {
            action,
            action_index: 0,
            bounds_gen: s.bounds_generation(),
            time_ms: t,
            device: Some(3),
            pointers: vec![PointerTrack {
                id: 0,
                samples: vec![RawSample {
                    x,
                    y,
                    pressure: Some(0.31),
                    touch_major: Some(27.0),
                    touch_minor: Some(22.0),
                    orientation: Some(0.05),
                    tool_type: Some(1),
                    ..Default::default()
                }],
            }],
            history_dropped: 0,
        };
        let last = path.len() - 1;
        let mut fx = Vec::new();
        for (i, &p) in path.iter().enumerate() {
            let action = match i {
                0 => MotionAction::Down,
                _ if i == last => MotionAction::Up,
                _ => MotionAction::Move,
            };
            fx.extend(s.motion(&ev(s, action, p, self.t)));
            self.t += 18;
        }
        self.host(fx);
        self.t += 400;
        self.take();
    }

    fn take(&mut self) {
        self.out.extend(self.h.s.take_dataset_records());
    }

    fn run(&mut self, script: &[A]) {
        for a in script {
            match *a {
                Tap(k, rx, ry) => self.tap(k, rx, ry),
                Pick(w) => {
                    let i = self
                        .h
                        .s
                        .candidates()
                        .iter()
                        .position(|c| c == w)
                        .unwrap_or_else(|| panic!("{w} not offered: {:?}", self.h.s.candidates()));
                    self.h.s.dataset_clock(self.t);
                    let fx = self.h.s.pick_candidate(i);
                    self.host(fx);
                    self.t += 420;
                    self.take();
                }
                Wait(ms) => self.t += ms,
                Swipe(w) => self.swipe(w),
            }
        }
    }

    /// Centred taps for each character of `w` (lower case letters,
    /// space as "space").
    fn word(&mut self, w: &str) {
        for c in w.chars() {
            let label = if c == ' ' {
                "space".to_string()
            } else {
                c.to_string()
            };
            self.tap(&label, jitter(self.t, 0), jitter(self.t, 1));
        }
    }

    fn field(&mut self, profile: EditorProfile) {
        let fx = self.h.s.finish_input();
        self.host(fx);
        self.doc = Doc::default();
        let fx = super::open(&mut self.h.s, profile, "");
        self.h.pump(fx);
        self.t += 2500;
        self.take();
    }
}

/// A small deterministic aim error (key sizes), so ordinary taps are not
/// all dead centre.
fn jitter(t: u64, axis: u64) -> f32 {
    (((t / 3 + axis * 5) % 11) as f32 - 5.0) * 0.025
}

/// The session, start to stop. Comments name what is planted; the export
/// carries none of them.
#[rustfmt::skip]
pub(crate) fn demo_session() -> Vec<Envelope> {
    let h = H::new();
    let mut d = Demo {
        h,
        t: 1_000_000,
        out: Vec::new(),
        pointer: 0,
        doc: Doc::default(),
    };
    d.h.s.dataset_configure(Some("demo-7f3a".into()));
    d.take();

    // Field 1, a chat message.
    // "y3s" for "yes": the finger lands on the lower edge of 3 (above e);
    // erased at once and retyped.
    d.run(&[
        Tap("y", 0.05, 0.1), Tap("3", -0.08, 0.46), Tap("s", 0.0, -0.05), Wait(380),
        Tap("Backspace", 0.0, 0.0), Tap("Backspace", 0.05, 0.0), Tap("e", -0.05, 0.05),
        Tap("s", 0.02, 0.0), Tap(",", 0.0, 0.0), Tap("space", 0.1, 0.0),
    ]);
    // "irs" for "its": r hit on its right edge (next to t), erased and retyped.
    d.run(&[
        Tap("i", 0.0, 0.0), Tap("r", 0.44, 0.02), Tap("s", 0.05, 0.1), Wait(300),
        Tap("Backspace", 0.0, 0.0), Tap("Backspace", 0.0, 0.05), Tap("t", -0.1, 0.0),
        Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0),
    ]);
    d.word("fine");
    d.run(&[Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    d.word("i think ");
    // "irs" again: this time the space auto-corrects it to "its".
    d.run(&[Tap("i", 0.05, 0.0), Tap("r", 0.41, -0.05), Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    d.word("time to go");
    d.run(&[Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0), Wait(1500)]);
    // "y3s" committed, noticed after the space: backspaced into and fixed.
    d.run(&[
        Tap("y", 0.0, 0.0), Tap("3", 0.05, 0.47), Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0),
        Wait(700), Tap("Backspace", 0.0, 0.0), Tap("Backspace", 0.0, 0.0),
        Tap("Backspace", 0.0, 0.0), Tap("e", 0.0, 0.0), Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0),
    ]);
    d.word("i can bring it ");
    d.run(&[Swipe("tomorrow")]);
    d.run(&[Tap(".", 0.0, 0.0), Wait(900)]);
    // An unfinished word, ended by the user moving the cursor.
    d.word(" see yo");
    // The app finishes the composition when the cursor moves.
    d.doc.composing = None;
    d.doc.cursor = 3;
    let fx = d.h.s.update_selection(Utf16(3), Utf16(3), None);
    d.host(fx);
    d.take();

    // A password field: nothing typed there may appear.
    d.field(EditorProfile {
        kind: EditorKind::Password,
        ..TEXT
    });
    d.word("hunter");
    d.take();

    // Field 2, a note.
    d.field(TEXT);
    d.word("my notes");
    d.run(&[Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    // "irs" for "its" a third time: the slip again, fixed by picking "Its"
    // from the strip.
    d.run(&[
        Tap("Shift", 0.0, 0.0), Tap("i", 0.0, 0.0), Tap("r", 0.45, 0.0), Tap("s", 0.0, 0.0),
        Wait(600), Pick("Its"),
    ]);
    d.word("own form");
    d.run(&[Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    // "irs" for "its" a fourth time, auto-corrected by the space.
    d.word("i think ");
    d.run(&[Tap("i", 0.0, 0.0), Tap("r", 0.43, 0.06), Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    d.word("ok");
    d.run(&[Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0), Wait(1100)]);
    // "IRS" on purpose: Shift for each letter, centred taps.
    d.word("the ");
    d.run(&[
        Tap("Shift", 0.0, 0.0), Tap("i", 0.0, 0.0), Tap("Shift", 0.0, 0.0), Tap("r", -0.02, 0.0),
        Tap("Shift", 0.0, 0.0), Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0),
    ]);
    d.word("form");
    d.run(&[Tap(",", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    // "irs" on purpose in lower case: auto-corrected to "its", and the
    // backspace right after restores it (with its space).
    d.run(&[
        Tap("i", 0.0, 0.0), Tap("r", 0.0, 0.03), Tap("s", 0.0, 0.0), Tap("space", 0.0, 0.0),
        Wait(500), Tap("Backspace", 0.0, 0.0),
    ]);
    d.word("rules");
    d.run(&[Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0)]);
    // "y3s" on purpose: a handle typed from the symbols layer.
    d.word("my handle is y");
    d.run(&[
        Tap("?123", 0.0, 0.0), Tap("3", 0.0, 0.0), Tap("ABC", 0.0, 0.0), Tap("s", 0.0, 0.0),
        Tap("space", 0.0, 0.0),
    ]);
    d.word("and ");
    // A touch above the keys (no key), then "y3s" for "yes" a third time,
    // erased inside the word.
    d.run(&[
        Tap("5", 0.0, -0.62), Tap("y", 0.0, 0.0), Tap("3", 0.1, 0.45), Tap("s", 0.0, 0.0),
        Wait(400), Tap("Backspace", 0.0, 0.0), Tap("Backspace", 0.0, 0.0), Tap("e", 0.0, 0.0),
        Tap("s", 0.0, 0.0), Tap(".", 0.0, 0.0), Tap("space", 0.0, 0.0),
    ]);
    // The last word is left unfinished: the person stops recording the
    // way the phone offers it. Opening Settings (the record mark) closes
    // the field first, which finishes the word as it stands, then Stop.
    d.word("see you tomorr");
    d.t += 900;
    let fx = d.h.s.finish_input();
    d.host(fx);
    d.take();
    d.t += 1800;
    d.h.s.dataset_configure(None);
    d.take();
    d.out
}

#[test]
fn partial_picks_keep_only_the_recorded_reading_through_undo_and_redo() {
    for (lang, keys, pick, expected) in [
        ("ja", "kanjikyo", "漢字", "漢字きょ"),
        ("zh", "nihao'xi'an", "你好", "你好xi'an"),
    ] {
        for cycles in [0, 2] {
            let mut e = super::languages::converting(lang);
            e.s.dataset_configure(Some("conversion".into()));
            e.type_text(keys);
            e.pick(pick);
            for _ in 0..cycles {
                e.key_toolbar("undo");
                e.key_toolbar("redo");
            }
            e.key("enter");
            let records = e.s.take_dataset_records();
            let lines = reading(&records);
            let mut hex = crate::dataset::HexExport::new(0);
            let mut bytes = hex.feed(
                br#"{"type":"segment","created_wall_ms":1795000000000,"created_elapsed_ms":990000}
"#,
            );
            bytes.extend(hex.feed(&to_jsonl(&records)));
            bytes.extend(hex.end_segment());
            bytes.extend(hex.finish(&crate::predict::personal::Personal::new(), "0.7.47-alpha"));
            let export = String::from_utf8(bytes).unwrap();
            assert!(
                export
                    .lines()
                    .filter_map(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                    .any(|v| v["src"] == "conversion"
                        && v["inserted"] == expected.strip_prefix(pick).unwrap()),
                "{lang}: {export}"
            );
            let rows = passages(&lines);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["text"], expected, "{lang} after {cycles} cycles");
            assert_eq!(rows[0]["unknown_edits"], 0);
            for action in ["undo", "redo"] {
                let count = lines
                    .iter()
                    .filter_map(|line| line["steps"].as_array())
                    .flatten()
                    .filter(|s| s["do"] == action)
                    .count();
                assert_eq!(count, cycles, "recorded {action} once per press");
            }
        }
        // A new recording must not name either side of an earlier pick.
        let mut e = super::languages::converting(lang);
        e.type_text(keys);
        e.pick(pick);
        e.s.dataset_configure(Some("later".into()));
        e.key_toolbar("undo");
        e.key_toolbar("redo");
        e.key("enter");
        let log = String::from_utf8(to_jsonl(&e.s.take_dataset_records())).unwrap();
        assert!(!log.contains(expected) && !log.contains(keys) && !log.contains(pick));
    }
}

#[test]
fn space_releases_the_pinyin_pick_and_its_touch_before_a_pause() {
    let mut e = super::languages::converting("zh");
    e.s.dataset_configure(Some("conversion".into()));
    e.type_text("nihaozh ");
    e.s.dataset_hold(true, e.t);
    let lines = reading(&e.s.take_dataset_records());
    let rows = passages(&lines);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["text"], "你好");
    assert!(rows[0]["unfinished"].is_null());
    let pick = lines
        .iter()
        .filter_map(|l| l["steps"].as_array())
        .flatten()
        .find(|s| s["do"] == "pick_suggestion")
        .unwrap();
    assert!(pick["finger"].is_object(), "{pick}");
}

#[test]
fn a_rolled_space_releases_only_after_lift_and_keeps_later_keys_private() {
    for lift in [false, true] {
        let mut e = super::languages::converting("zh");
        e.s.dataset_configure(Some("conversion".into()));
        e.type_text("nihaozh");
        let (x, y, w, h) = super::key_rect(&e.s, "space");
        let (x, y) = (x + w * 0.5, y + h * 0.5);
        let generation = e.s.bounds_generation();
        e.s.pointer_down(1, x, y, generation, e.t + 1);
        e.key("o"); // commits 你好 while Space is down, then adds o to zh
        if lift {
            e.s.pointer_up(1, x, y, e.t + 1);
        }
        e.s.dataset_hold(true, e.t + 2);
        let lines = reading(&e.s.take_dataset_records());
        let rows = passages(&lines);
        if lift {
            assert_eq!(rows[0]["text"], "你好");
            assert!(rows[0]["unfinished"].is_null());
            assert_eq!(rows[0]["words"].as_array().unwrap().len(), 1);
        } else {
            assert!(rows.is_empty());
        }
    }
}

#[test]
fn undoing_a_full_conversion_keeps_erasure_on_the_restored_word() {
    let mut e = super::languages::converting("zh");
    e.s.dataset_configure(Some("conversion".into()));
    e.type_text("nihaozh");
    e.pick("你好");
    e.type_text("ongguo ");
    e.key_toolbar("undo");
    e.key("backspace");
    e.s.dataset_configure(None);
    let lines = reading(&e.s.take_dataset_records());
    let row = passages(&lines)[0];
    assert_eq!(row["text"], "你好zhonggu");
    let words = row["words"].as_array().unwrap();
    assert_eq!(words[0]["result"], "你好");
    assert!(words[0]["erased_after_commit"].is_null());
    assert_eq!(words[1]["result"], "中国");
    assert_eq!(words[1]["erased_after_commit"], 1);
}

#[test]
fn erasing_after_conversion_replay_targets_the_picked_word() {
    for (lang, keys, pick, tail, left) in [
        ("ja", "kanjikyo", "漢字", 3, "漢"),
        ("zh", "nihaozh", "你好", 2, "你"),
    ] {
        let mut e = super::languages::converting(lang);
        e.s.dataset_configure(Some("conversion".into()));
        e.type_text(keys);
        e.pick(pick);
        e.key_toolbar("undo");
        e.key_toolbar("redo");
        for _ in 0..=tail {
            e.key("backspace");
        }
        e.s.dataset_configure(None);
        let lines = reading(&e.s.take_dataset_records());
        let row = passages(&lines)[0];
        assert_eq!(row["text"], left);
        let words = row["words"].as_array().unwrap();
        let erased: Vec<_> = words
            .iter()
            .filter(|w| w["erased_after_commit"] == 1)
            .collect();
        assert_eq!(erased.len(), 1, "{words:?}");
        assert_eq!(erased[0]["result"], pick, "{words:?}");
    }
}

#[test]
fn pausing_after_a_partial_conversion_keeps_only_the_committed_prefix() {
    for (lang, keys, pick, suffix) in [
        ("ja", "kanjikyo", "漢字", "きょ"),
        ("zh", "nihao'xi'an", "你好", "xi'an"),
    ] {
        for action in ["pick", "redo", "stop"] {
            let mut e = super::languages::converting(lang);
            e.s.dataset_configure(Some("conversion".into()));
            e.type_text(keys);
            e.pick(pick);
            if action == "redo" {
                e.key_toolbar("undo");
                e.key_toolbar("redo");
            }
            if action == "stop" {
                e.s.dataset_configure(None);
            } else {
                e.s.dataset_hold(true, e.t);
            }
            let lines = reading(&e.s.take_dataset_records());
            let rows = passages(&lines);
            assert_eq!(rows[0]["text"], pick, "{lang} after {action}");
            if action == "stop" {
                assert_eq!(rows[0]["unfinished"], suffix);
            } else {
                assert!(rows[0]["unfinished"].is_null());
            }
        }
    }
}

fn reading(records: &[Envelope]) -> Vec<serde_json::Value> {
    let mut r = Reading::new();
    r.feed(br#"{"type":"segment","created_wall_ms":1795000000000,"created_elapsed_ms":990000}"#);
    r.feed(b"\n");
    r.feed(&to_jsonl(records));
    String::from_utf8(r.finish())
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn passages(lines: &[serde_json::Value]) -> Vec<&serde_json::Value> {
    lines.iter().filter(|l| l["type"] == "passage").collect()
}

#[test]
fn the_demo_session_reads_back_as_typed_corrected_and_committed_by_finger() {
    let rs = demo_session();
    let lines = reading(&rs);
    let ps = passages(&lines);
    let texts: Vec<&str> = ps.iter().map(|p| p["text"].as_str().unwrap()).collect();
    let typed: Vec<&str> = ps.iter().map(|p| p["typed"].as_str().unwrap()).collect();
    assert_eq!(
        texts[0],
        "yes, it's fine. I think it's time to go. yes I can bring it tomorrow. see "
    );
    assert_eq!(ps[0]["unfinished"], "yo");
    assert_eq!(ps[0]["ends"], "external_change");
    assert!(
        typed[0].starts_with("y3s⌫⌫es, irs⌫⌫ts fine."),
        "{}",
        typed[0]
    );
    // After the cursor moved, the keyboard took up the app's word: not
    // recorded, then the password field paused recording.
    assert_eq!(texts[1], "\u{FFFC}");
    assert_eq!(ps[1]["ends"], "recording_paused");
    assert_eq!(ps[2]["begins"], "recording_allowed");
    assert_eq!(
        texts[2],
        "my notes. Its own form. I think it's ok. the IRS form, irsrules. my handle is y3s and yes. see you tomorr"
    );
    // The unfinished word was finished by the field closing, not by a
    // separator, and says so.
    let last = ps[2]["words"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (last["typed"].as_str(), last["how"].as_str()),
        (Some("tomorr"), Some("finalized"))
    );
    assert_eq!(ps[2]["ends"], "recording_paused");
    assert!(
        lines
            .iter()
            .any(|l| l["type"] == "reading" && l["runs"][0]["stops"] == 1)
    );
    assert_eq!(ps.len(), 3);
    // The fix after the commit: the view links the words, and says the
    // link is its own (the record names the text, not the word).
    let words = ps[0]["words"].as_array().unwrap();
    let fixed = words
        .iter()
        .find(|w| w["continues"].is_u64())
        .expect("a continued word");
    assert_eq!(fixed["typed"], "yes");
    assert!(fixed.get("resumes").is_none());
    let earlier = words
        .iter()
        .find(|w| w["word"] == fixed["continues"])
        .unwrap();
    assert_eq!(earlier["result"], "y3s");
    assert_eq!(earlier["erased_after_commit"], 3);
    // Both the retyped "its" before "fine" and the corrected "irs" before
    // "time" became "it's". Each revision names the word that caused it.
    let revised: Vec<_> = words
        .iter()
        .filter(|w| w["how"] == "revised_by_next")
        .map(|w| (w["result"].as_str().unwrap(), w["revised_by"].is_u64()))
        .collect();
    assert_eq!(revised, [("it's", true), ("I", true), ("it's", true)]);
    let all = serde_json::to_string(&lines).unwrap();
    assert!(!all.contains("hunter") && !all.contains("hunt")); // Each slip walks back to its finger: the 3s typed on the base layer
    // landed on the edge next to e, every r for "its" next to t; the
    // deliberate 3 came from the symbols layer.
    let steps: Vec<&serde_json::Value> = lines
        .iter()
        .filter(|l| l["type"] == "steps")
        .flat_map(|l| l["steps"].as_array().unwrap())
        .filter(|s| s["do"] == "type")
        .collect();
    let finger = |ch: &str| -> Vec<(String, f64, f64, String)> {
        steps
            .iter()
            .filter(|s| s["ch"].as_str().is_some_and(|c| c.eq_ignore_ascii_case(ch)))
            .map(|s| {
                let f = &s["finger"];
                (
                    f["layer"].as_str().unwrap().to_string(),
                    f["rel"][0].as_f64().unwrap(),
                    f["rel"][1].as_f64().unwrap(),
                    f["nearest_other"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect()
    };
    let threes = finger("3");
    assert_eq!(threes.len(), 4);
    let slips: Vec<_> = threes.iter().filter(|f| f.0 == "base").collect();
    assert!(
        slips.len() == 3 && slips.iter().all(|f| f.2 > 0.4),
        "{threes:?}"
    );
    let near_t = finger("r")
        .into_iter()
        .filter(|f| f.3 == "text:t" && f.1 > 0.4);
    assert_eq!(near_t.count(), 4);
}

/// "Export for hex" of the demo session: hex's typing-log lines (schema 1),
/// the scorecard and the vocabulary, with nothing the records leave out.
#[test]
fn the_demo_session_exports_for_hex() {
    let segment = serde_json::json!({"type": "segment", "created_wall_ms": 1_796_896_800_000u64,
        "created_elapsed_ms": 1_000_000, "app": {"version": "0.7.25-alpha", "version_code": 83},
        "device": {"manufacturer": "Synthetic", "model": "Demo", "android_api": 36}});
    let mut bytes = format!("{segment}\n").into_bytes();
    bytes.extend(to_jsonl(&demo_session()));
    let mut hex = crate::dataset::HexExport::new(60);
    let mut out = Vec::new();
    for chunk in bytes.chunks(4096) {
        out.extend(hex.feed(chunk));
    }
    out.extend(hex.end_segment());
    let mut personal = crate::predict::personal::Personal::new();
    let _ = personal.apply(&crate::predict::personal::VocabOp::Accept {
        word: "Hyvel".into(),
    });
    out.extend(hex.finish(&personal, "0.7.25-alpha"));
    let text = String::from_utf8(out).unwrap();
    assert!(!text.contains("hunter"), "the password field leaked");
    let mut files: Vec<(String, Vec<serde_json::Value>)> = Vec::new();
    for l in text.lines() {
        match l.strip_prefix('#') {
            Some(name) => files.push((name.into(), Vec::new())),
            None => files
                .last_mut()
                .unwrap()
                .1
                .push(serde_json::from_str(l).unwrap()),
        }
    }
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(
        names,
        [
            "typing-logs/2026-12-10.ndjson",
            "typing-replay-scorecard.json",
            "hex-words.hexwords",
            "!summary"
        ]
    );
    // Every line as typing-logs.md says: the common fields, `seq` 1, 2, 3…
    // per session, every touch's layout in full earlier in the file, and
    // the text rebuilt from `deleted` and `inserted` as hex's reader does.
    let log = &files[0].1;
    let (mut seqs, mut layouts, mut texts) = (
        std::collections::HashMap::new(),
        std::collections::HashSet::new(),
        std::collections::HashMap::<String, String>::new(),
    );
    let mut kinds = std::collections::BTreeSet::new();
    for e in log {
        assert_eq!(e["v"], 1);
        assert!(e["t"].is_i64() && e["mt"].is_f64(), "{e}");
        let kind = e["type"].as_str().unwrap();
        kinds.insert(format!(
            "{kind}:{}",
            e["op"].as_str().or(e["phase"].as_str()).unwrap_or("")
        ));
        let Some(session) = e["session"].as_str() else {
            assert_eq!(kind, "skipped");
            continue;
        };
        assert!(session.len() == 12 && session.chars().all(|c| c.is_ascii_hexdigit()));
        let seq = seqs.entry(session.to_string()).or_insert(0);
        *seq += 1;
        assert_eq!(e["seq"], *seq, "{e}");
        match kind {
            "layout" if e.get("keys").is_some() => {
                layouts.insert(e["hash"].as_str().unwrap().to_string());
            }
            "touch" => assert!(layouts.contains(e["layout"].as_str().unwrap()), "{e}"),
            "edit" => {
                let t = texts.entry(session.into()).or_default();
                if let Some(d) = e["deleted"].as_str() {
                    assert!(t.ends_with(d), "{t:?} does not end with {e}");
                    t.truncate(t.len() - d.len());
                }
                t.push_str(e["inserted"].as_str().unwrap_or(""));
            }
            _ => {}
        }
    }
    let mut texts: Vec<String> = texts.into_values().collect();
    texts.sort();
    assert_eq!(
        texts,
        [
            "my notes. Its own form. I think it's ok. the IRS form, irsrules. my handle is y3s and yes. see you tomorr",
            "yes, it's fine. I think it's time to go. yes I can bring it tomorrow. see yo",
        ]
    );
    for k in [
        "session_start:",
        "layout:",
        "touch:began",
        "touch:moved",
        "touch:ended",
        "edit:insert",
        "edit:delete",
        "edit:autocorrect",
        "edit:suggestion",
        "candidates:",
        "ui:",
        "session_end:",
        "skipped:",
    ] {
        assert!(kinds.contains(k), "no {k}: {kinds:?}");
    }
    let swipe = log.iter().find(|e| e["action"] == "swipe_end").unwrap();
    assert_eq!(
        (&swipe["readings"][0]["text"], &swipe["chosenRank"]),
        (&serde_json::json!("tomorrow"), &serde_json::json!(1))
    );
    let fix = log
        .iter()
        .find(|e| e["op"] == "autocorrect" && e["from"] == "irs")
        .unwrap();
    assert_eq!(
        (&fix["to"], &fix["editDist"], &fix["keyDist"]),
        (&"its".into(), &1.into(), &1.into())
    );
    // The scorecard: counts and per-key offsets only, no text.
    let card = &files[1].1[0];
    assert_eq!(card["kind"], "typing_replay_scorecard");
    assert_eq!(card["counts"]["sessions"], 2);
    assert_eq!(card["counts"]["swipes"], 1);
    assert_eq!(card["autocorrect"]["editDist"], serde_json::json!({"1": 8}));
    let stats = &card["keys"][0]["stats"];
    assert!(
        stats["s"][0].as_u64().unwrap() >= 5 && stats.get("3").is_none(),
        "{stats}"
    );
    for word in ["irs", "tomorrow", "notes"] {
        assert!(!card.to_string().contains(word));
    }
    // hex.words: the vocabulary as terms, every field hex's schema allows.
    assert_eq!(
        files[2].1[0],
        serde_json::json!({"format": "hex.words", "version": 1,
            "madeBy": {"app": "Hyvel", "version": "0.7.25-alpha"},
            "vocabulary": [{"term": "Hyvel"}], "replacements": []})
    );
    assert_eq!(files[3].1[0]["terms"], 1);
}

/// "Export for hex" over a store that holds what it cannot read (a line a
/// crash cut, a record of a kind it does not know, a gesture whose sample
/// columns disagree): everything else converts as before, and what was left
/// out is counted in the summary, never a panic that loses the export.
#[test]
fn the_hex_export_converts_around_lines_it_cannot_read() {
    let segment = serde_json::json!({"type": "segment", "created_wall_ms": 1_796_896_800_000u64,
        "created_elapsed_ms": 1_000_000, "app": {"version": "0.7.25-alpha", "version_code": 83}});
    let records = String::from_utf8(to_jsonl(&demo_session())).unwrap();
    let export = |records: &str| {
        let mut hex = crate::dataset::HexExport::new(60);
        let mut out = hex.feed(format!("{segment}\n{records}").as_bytes());
        out.extend(hex.end_segment());
        out.extend(hex.finish(&crate::predict::personal::Personal::new(), "x"));
        let text = String::from_utf8(out).unwrap();
        let summary: serde_json::Value =
            serde_json::from_str(text.rsplit("#!summary\n").next().unwrap().trim()).unwrap();
        let edits = text.matches("\"type\":\"edit\"").count();
        (summary, edits)
    };
    let (clean, edits) = export(&records);
    assert_eq!(clean["unreadable"], 0);
    let mut damaged = String::new();
    let mut cut = false;
    for l in records.lines() {
        let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
        if !cut
            && v["type"] == "gesture"
            && v["samples"]["x"].as_array().is_some_and(|x| x.len() > 2)
        {
            v["samples"]["x"] = serde_json::json!([1.0]);
            damaged.push_str("{\"run\":\"x\",\"type\":\"from_a_later_build\"}\n{\"cut\":\n");
            cut = true;
        }
        damaged.push_str(&format!("{v}\n"));
    }
    assert!(cut);
    let (summary, damaged_edits) = export(&damaged);
    assert_eq!(summary["unreadable"], 2, "{summary}");
    assert_eq!(damaged_edits, edits);
    assert_eq!(summary["days"], clean["days"]);
}

/// The records the JVM demonstration exports. Regenerate with `mise run
/// protocol:update`.
#[test]
fn demo_records_fixture_is_current() {
    let text = String::from_utf8(to_jsonl(&demo_session())).unwrap();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../android/app/src/test/resources/agent-log-demo-records.jsonl"
    );
    if std::env::var("UPDATE_PROTOCOL").is_ok() {
        std::fs::write(path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        on_disk == text,
        "agent-log demo records changed: run `mise run protocol:update`"
    );
}
