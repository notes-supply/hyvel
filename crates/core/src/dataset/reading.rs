//! The reading view written into every export: the recorder's records
//! folded into passages a person or an agent can read without tools, each
//! walking back to the gestures, keys and coordinates behind it. A view of
//! the records it is given and nothing else: it never adds text that is
//! not already in them, and it never guesses intent.
//!
//! Fed the stored segments as they are copied (any chunking), it returns
//! the `guide` lines (how to read the export), one `reading` summary and,
//! per passage, a `passage` line (text, keystroke stream, words) and a
//! `steps` line (every step in order, with its finger evidence).
//!
//! A passage is a stretch of one field the keyboard followed without a
//! gap: it ends at anything that makes the text around the cursor unknown
//! (an external change, a pause, a field change, a stop, a loss, a missing
//! record) and at the end of the export.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use super::schema::*;

/// Bounds for a phone at export time (the store itself holds at most
/// 64 MiB, far fewer steps than these).
const MAX_STEPS: usize = 400_000;
const MAX_GESTURES: usize = 400_000;
const MAX_LINE: usize = 4 << 20;
/// Marks text in `text` the records do not contain (the app's, a
/// clipboard paste, dictation, an adopted word): never invented.
pub const UNRECORDED: char = '\u{FFFC}';
/// One backspace in a keystroke stream.
pub const ERASE: char = '⌫';
/// Around text a strip pick put in place of the word being typed.
pub const PICK_OPEN: char = '«';
pub const PICK_CLOSE: char = '»';

const GUIDE: &str = include_str!("guide.md");

/// A gesture as this view keeps it: its samples counted, not kept.
#[derive(Clone, Debug)]
struct Finger {
    g: Gesture,
    samples: usize,
    /// A swipe: the letters whose keys its path crossed, in order.
    path_keys: Option<String>,
}

/// What a step's gesture shows: where the finger was, on which key of
/// which layer, and what the keyboard did with it.
#[derive(Clone, Debug, Default, Serialize)]
struct FingerView {
    g: u64,
    source: String,
    outcome: Outcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    layer: Option<String>,
    /// The key the touch went down on (its tap action; `text:x` types x).
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    /// Down point (px, key-surface coordinates).
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<[f32; 2]>,
    /// Down point relative to the hit key's centre, in key widths/heights
    /// (±0.5 is the key's edge).
    #[serde(skip_serializing_if = "Option::is_none")]
    rel: Option<[f32; 2]>,
    /// The closest other key and the finger's distance to its touch area,
    /// in key widths (0 would be inside it).
    #[serde(skip_serializing_if = "Option::is_none")]
    nearest_other: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nearest_gap: Option<f32>,
    /// What the gesture did, in order: action token and why it ran
    /// (tap, hold, rollover, repeat, popup, scrub, accessibility, toolbar).
    actions: Vec<(String, Via)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    popup_items: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    popup_picked: Option<usize>,
    #[serde(skip_serializing_if = "is_zero")]
    other_fingers_down: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    released_on_other_key: Option<String>,
    /// A swipe: the letters whose keys its path crossed, in order (derived
    /// from its samples and the geometry; repeats collapsed).
    #[serde(skip_serializing_if = "Option::is_none")]
    path_keys: Option<String>,
    samples: usize,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One step, in the order it happened. `by` says whose decision it was:
/// `finger` (a key or touch), `keyboard` (auto-correction, suggestions
/// placed by a pick count as `finger` on the strip), `app` (unknown to the
/// records). Fields absent where they do not apply.
#[derive(Clone, Debug, Default, Serialize)]
struct Step {
    seq: Option<u64>,
    ms: Option<u64>,
    #[serde(rename = "do")]
    act: &'static str,
    by: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    word: Option<u64>,
    /// Typed or erased character (null: not recorded).
    #[serde(skip_serializing_if = "Option::is_none")]
    ch: Option<Option<String>>,
    /// erase: inside the composing `word` or in committed text.
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    typed: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Option<String>>,
    /// Everything this step put into the field (suffix, separator).
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inserted: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target_word: Option<Option<u64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<usize>,
    /// The strip shown when the word ended (suggestions, in order), and the
    /// entry the keyboard would auto-correct to.
    #[serde(skip_serializing_if = "Option::is_none")]
    offered: Option<Vec<Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    autocorrect_offered: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    protected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    finger: Option<FingerView>,
    #[serde(skip)]
    g: Option<u64>,
    #[serde(skip)]
    order: u64,
}

/// A word as the passage saw it.
#[derive(Clone, Debug, Default, Serialize)]
struct WordView {
    word: u64,
    /// Keystrokes into the word as typed, `⌫` for each backspace.
    keys: String,
    /// The composing text when it ended (null: not recorded).
    typed: Option<String>,
    /// The word it became (null: not recorded or never finished).
    result: Option<String>,
    /// as_typed | swiped | autocorrected | picked_<kind> | erased | undone |
    /// abandoned (ended by `ends` of its passage) | unfinished (open when
    /// recording or the export ended) | adopted_app_word
    how: String,
    /// Recorded (`adopt.resumes`): backspacing into the word committed
    /// last made it the word being typed again, as this new word.
    #[serde(skip_serializing_if = "Option::is_none")]
    resumes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resumed_by: Option<u64>,
    /// Derived by this view, not recorded: the word began from the rest
    /// of the word committed last, whose end was just erased (`adopt.text`
    /// names that text, not the word).
    #[serde(skip_serializing_if = "Option::is_none")]
    continues: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    continued_by: Option<u64>,
    /// Characters of it erased after it was committed (backspacing into it).
    #[serde(skip_serializing_if = "is_zero")]
    erased_after_commit: u32,
    #[serde(skip_serializing_if = "is_false")]
    reverted: bool,
    /// Recorded (`commit.revised`): the auto-correction of this later word
    /// changed this one (`how` revised_by_next or joined_with_next).
    #[serde(skip_serializing_if = "Option::is_none")]
    revised_by: Option<u64>,
    #[serde(skip_serializing_if = "is_false")]
    undone: bool,
    #[serde(skip_serializing_if = "is_false")]
    redone: bool,
    gestures: Vec<u64>,
    /// Undoing a segment pick restores the preceding committed word.
    #[serde(skip)]
    before_pick: Option<u64>,
    /// Begun by a swipe (its keys came from the decoder).
    #[serde(skip)]
    swiped: bool,
}

#[derive(Debug, Default)]
struct Passage {
    run: String,
    field: Option<u64>,
    begins: String,
    ends: String,
    from_seq: Option<u64>,
    to_seq: Option<u64>,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    anchor: Option<(u64, u64)>,
    typed: String,
    text: String,
    composing: Option<(u64, Option<String>)>,
    /// The word being typed when the passage ended, never finished.
    unfinished: Option<Option<String>>,
    /// The word whose committed text ends the passage's text (erasing
    /// into it touches that word).
    last_committed: Option<u64>,
    unknown_edits: u32,
    steps: Vec<Step>,
    words: Vec<WordView>,
    word_index: HashMap<u64, usize>,
    /// A word whose auto-correction revised the word before it: that word
    /// and its `result` and `how` before, put back if the correction is
    /// reverted.
    revisions: HashMap<u64, (u64, Option<String>, String)>,
}

impl Passage {
    fn word(&mut self, id: u64) -> &mut WordView {
        let i = *self.word_index.entry(id).or_insert_with(|| {
            self.words.push(WordView {
                word: id,
                how: "unfinished".into(),
                ..WordView::default()
            });
            self.words.len() - 1
        });
        &mut self.words[i]
    }

    fn take_suffix(&mut self, t: &str) -> bool {
        if self.text.ends_with(t) {
            self.text.truncate(self.text.len() - t.len());
            true
        } else {
            false
        }
    }

    fn remove(&mut self, t: &Option<String>) {
        match t {
            Some(t) if self.take_suffix(t) => {}
            Some(t) if t.is_empty() => {}
            _ => {
                // The text removed is not in the records (the app's, or
                // from before the passage): what the field holds there is
                // unknown from here on.
                self.unknown_edits += 1;
            }
        }
    }

    /// A backspace in committed text: it belongs to the last committed
    /// word while what it removes is that word's.
    fn erase_committed(&mut self, removed: &Option<String>) {
        self.remove(removed);
        if removed.is_none() {
            self.last_committed = None;
        }
        if let Some(w) = self.last_committed {
            self.word(w).erased_after_commit += 1;
        }
    }

    fn insert(&mut self, t: &Option<String>) {
        match t {
            Some(t) => self.text.push_str(t),
            None => {
                self.text.push(UNRECORDED);
                self.unknown_edits += 1;
            }
        }
    }
}

/// A strip as last shown for a word: entry texts (null: not recorded) and
/// the entry auto-correction would apply.
type Strip = (Option<Vec<Option<String>>>, Option<usize>);

#[derive(Debug, Default)]
struct Run {
    last_seq: Option<u64>,
    first_seq: Option<u64>,
    gaps: Vec<[u64; 2]>,
    losses: u64,
    stops: u64,
    /// The last strip shown per word (items, auto-correction index).
    strips: HashMap<u64, Strip>,
    /// Committed form per word (for resumes and undo targets).
    committed: HashMap<u64, Option<String>>,
    referenced: HashSet<u64>,
    /// Passage index each word lives in.
    word_passage: HashMap<u64, usize>,
}

#[derive(Serialize)]
struct RunSummary<'a> {
    run: &'a str,
    first_seq: Option<u64>,
    last_seq: Option<u64>,
    /// [after, before]: seq numbers missing between them (storage loss).
    seq_gaps: &'a [[u64; 2]],
    loss_records: u64,
    stops: u64,
}

/// Streaming builder; see the module documentation.
#[derive(Default)]
pub struct Reading {
    pending: Vec<u8>,
    anchor: Option<(u64, u64)>,
    runs: BTreeMap<String, Run>,
    run_order: Vec<String>,
    geometries: HashMap<String, Vec<KeyRecord>>,
    gestures: HashMap<(String, u64), Finger>,
    passages: Vec<Passage>,
    /// Open passage per run.
    open: HashMap<String, usize>,
    /// Why each run's last passage ended (the next one begins after it).
    ended: HashMap<String, String>,
    segments: u64,
    records: u64,
    malformed: u64,
    unknown: u64,
    steps: usize,
    truncated: bool,
}

impl Reading {
    pub fn new() -> Reading {
        Reading::default()
    }

    /// The next bytes of the stored segments, in order (any chunking).
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let Some(i) = rest.iter().position(|b| *b == b'\n') {
            if self.pending.is_empty() {
                self.line(&rest[..i]);
            } else {
                let mut l = std::mem::take(&mut self.pending);
                l.extend_from_slice(&rest[..i]);
                self.line(&l);
            }
            rest = &rest[i + 1..];
        }
        if self.pending.len() + rest.len() > MAX_LINE {
            self.malformed += 1;
            self.pending.clear();
        } else {
            self.pending.extend_from_slice(rest);
        }
    }

    /// A segment boundary: a segment cut by a crash or write error may end
    /// without a newline.
    pub fn end_segment(&mut self) {
        if !self.pending.is_empty() {
            let l = std::mem::take(&mut self.pending);
            self.line(&l);
        }
    }

    fn line(&mut self, l: &[u8]) {
        let l = l.trim_ascii();
        if l.is_empty() {
            return;
        }
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(l) else {
            self.malformed += 1;
            return;
        };
        if v.get("run").is_none() {
            if v.get("type").and_then(|t| t.as_str()) == Some("segment") {
                self.segments += 1;
                self.anchor = v["created_wall_ms"]
                    .as_u64()
                    .zip(v["created_elapsed_ms"].as_u64());
            }
            return;
        }
        match serde_json::from_value::<Envelope>(v) {
            Ok(e) => {
                self.records += 1;
                self.record(e);
            }
            Err(_) => self.unknown += 1,
        }
    }

    fn passage(&mut self, run: &str) -> Option<&mut Passage> {
        let i = *self.open.get(run)?;
        self.passages.get_mut(i)
    }

    fn close(&mut self, run: &str, ends: &str) {
        self.ended.insert(run.to_string(), ends.to_string());
        if let Some(i) = self.open.remove(run) {
            let p = &mut self.passages[i];
            p.ends = ends.into();
            for w in &mut p.words {
                if w.how == "unfinished" && ends != "export_ended" && ends != "recording_stopped" {
                    w.how = "abandoned".into();
                }
            }
        }
    }

    fn begin(&mut self, e: &Envelope, field: Option<u64>, begins: &str) -> usize {
        let begins = match (begins, self.ended.get(&e.run)) {
            ("unknown", Some(after)) => format!("after_{after}"),
            _ => begins.to_string(),
        };
        let i = self.passages.len();
        self.passages.push(Passage {
            run: e.run.clone(),
            field,
            begins,
            ends: "export_ended".into(),
            anchor: self.anchor,
            ..Passage::default()
        });
        self.open.insert(e.run.clone(), i);
        i
    }

    /// The open passage for an edit in `field`, beginning one if needed.
    fn ensure(&mut self, e: &Envelope, field: Option<u64>, begins: &str) -> usize {
        match self.open.get(&e.run) {
            Some(i) if self.passages[*i].field == field || field.is_none() => *i,
            Some(_) => {
                self.close(&e.run, "field_changed");
                self.begin(e, field, "field_changed")
            }
            None => self.begin(e, field, begins),
        }
    }

    fn record(&mut self, e: Envelope) {
        let run = e.run.clone();
        if !self.runs.contains_key(&run) {
            self.run_order.push(run.clone());
        }
        let r = self.runs.entry(run.clone()).or_default();
        if let Some(seq) = e.seq {
            if let Some(last) = r.last_seq
                && seq > last + 1
            {
                r.gaps.push([last, seq]);
                r.last_seq = Some(seq);
                r.first_seq.get_or_insert(seq);
                self.close(&run, "records_missing");
            } else {
                r.last_seq = Some(r.last_seq.map_or(seq, |l| l.max(seq)));
                r.first_seq.get_or_insert(seq);
            }
        }
        match &e.body {
            Body::Run(info) => {
                self.close(&run, "run_ended");
                self.begin(
                    &e,
                    None,
                    if info.reason == "session_reset" {
                        "session_reset"
                    } else {
                        "recording_started"
                    },
                );
            }
            Body::Context(c) => {
                let same = self
                    .passage(&run)
                    .is_some_and(|p| p.field.is_none() || p.field == Some(c.field));
                if same {
                    if let Some(p) = self.passage(&run) {
                        p.field = Some(c.field);
                    }
                } else {
                    let after = if self.open.contains_key(&run) {
                        self.close(&run, "field_changed");
                        "field_changed"
                    } else {
                        "recording_allowed"
                    };
                    self.begin(&e, Some(c.field), after);
                }
                let detail = format!(
                    "field {} ({}, {}{}; language {}, {} window, {} profile)",
                    c.field,
                    c.editor_kind,
                    if c.multiline {
                        "multiline"
                    } else {
                        "single line"
                    },
                    if c.enter_action { ", enter sends" } else { "" },
                    c.language,
                    c.window_profile,
                    c.content_profile
                );
                self.step(
                    &e,
                    Step {
                        act: "context",
                        by: "app",
                        detail: Some(detail),
                        ..Step::default()
                    },
                );
            }
            Body::Pause(_) => self.close(&run, "recording_paused"),
            Body::Stop(s) => {
                if let Some(r) = self.runs.get_mut(&run) {
                    r.stops += 1;
                }
                if s.discarded || s.unfinished.is_some() {
                    let detail = match (s.unfinished, s.discarded) {
                        (Some(w), false) => format!(
                            "recording turned off while word {w} was being typed: its keystrokes are kept; it was never committed"
                        ),
                        (Some(w), true) => format!(
                            "recording turned off while word {w} was being typed (its keystrokes are kept, never committed) and a touch was still down (not recorded)"
                        ),
                        (None, _) => "recording turned off; a touch still down, or a word whose text is not recordable, was not recorded".into(),
                    };
                    self.step(
                        &e,
                        Step {
                            act: "stop",
                            by: "finger",
                            word: s.unfinished,
                            detail: Some(detail),
                            ..Step::default()
                        },
                    );
                }
                self.close(&run, "recording_stopped");
            }
            Body::Loss(_) => {
                if let Some(r) = self.runs.get_mut(&run) {
                    r.losses += 1;
                }
                self.close(&run, "records_lost");
            }
            Body::Geometry(g) => {
                self.geometries
                    .insert(g.geometry_id.clone(), g.keys.clone());
            }
            Body::Gesture(g) => self.gesture(&e, g),
            Body::Candidates(c) => {
                if let Some(w) = c.word {
                    let items = c
                        .items
                        .as_ref()
                        .map(|i| i.iter().map(|c| c.text.clone()).collect());
                    if let Some(r) = self.runs.get_mut(&run) {
                        r.strips.insert(w, (items, c.autocorrect));
                    }
                }
            }
            Body::Invalidate(i) => {
                let reason = i.reason.clone();
                if let Some(p) = self.passage(&run) {
                    if let Some((w, t)) = p.composing.take() {
                        p.word(w).how = "abandoned".into();
                        p.unfinished = Some(t);
                    }
                    for w in &i.words {
                        p.word(*w).how = "abandoned".into();
                    }
                }
                self.close(&run, &reason);
            }
            Body::Edit(ed) => self.edit(&e, ed),
        }
    }

    fn gesture(&mut self, e: &Envelope, g: &Gesture) {
        let path_keys = (g.outcome == Outcome::Swipe)
            .then(|| {
                let keys = self.geometries.get(g.geometry_id.as_ref()?)?;
                let mut out = String::new();
                for (x, y) in g.samples.x.iter().zip(&g.samples.y) {
                    let hit = keys.iter().find(|k| k.hits(*x, *y));
                    if let Some(c) = hit.and_then(|k| k.action.strip_prefix("text:"))
                        && c.chars().count() == 1
                        && !out.ends_with(c)
                    {
                        out.push_str(c);
                    }
                }
                Some(out)
            })
            .flatten();
        let f = Finger {
            path_keys,
            samples: g.samples.len(),
            g: Gesture {
                samples: Samples::default(),
                ..g.clone()
            },
        };
        let referenced = self
            .runs
            .get(&e.run)
            .is_some_and(|r| r.referenced.contains(&g.gesture));
        if self.gestures.len() < MAX_GESTURES {
            self.gestures.insert((e.run.clone(), g.gesture), f);
        } else {
            self.truncated = true;
        }
        if !referenced {
            // A touch that edited nothing (modifier, layer switch, miss,
            // cancellation, dismissed menu): part of what the fingers did.
            // A swipe's word is typed after its release, by later edits
            // naming it (none if nothing was decoded or the field changed).
            let (act, detail) = match g.outcome {
                Outcome::NoKey | Outcome::StaleGeometry => ("miss", None),
                Outcome::Swipe => (
                    "swipe_path",
                    Some(
                        "the finger swiped across path_keys; the word the decoder chose follows as a swipe step naming this gesture (none: nothing was decoded, or the field changed first)"
                            .to_string(),
                    ),
                ),
                _ => ("touch", None),
            };
            self.step(
                &Envelope {
                    ms: g.down.as_ref().and_then(|d| d.ms).or(e.ms),
                    ..e.clone()
                },
                Step {
                    act,
                    by: "finger",
                    g: Some(g.gesture),
                    detail,
                    ..Step::default()
                },
            );
        }
    }

    fn step(&mut self, e: &Envelope, mut s: Step) {
        if self.steps >= MAX_STEPS {
            self.truncated = true;
            return;
        }
        self.steps += 1;
        let i = match self.open.get(&e.run) {
            Some(i) => *i,
            None => self.begin(e, None, "unknown"),
        };
        let p = &mut self.passages[i];
        s.seq = e.seq;
        s.ms = e.ms;
        if p.from_seq.is_none() {
            p.from_seq = e.seq;
        }
        if e.seq.is_some() {
            p.to_seq = e.seq.max(p.to_seq);
        }
        if let Some(ms) = e.ms {
            p.start_ms = Some(p.start_ms.map_or(ms, |m| m.min(ms)));
            p.end_ms = Some(p.end_ms.map_or(ms, |m| m.max(ms)));
        }
        p.steps.push(s);
    }

    fn edit(&mut self, e: &Envelope, ed: &Edit) {
        let run = e.run.clone();
        if let Some(g) = ed.cause
            && let Some(r) = self.runs.get_mut(&run)
        {
            r.referenced.insert(g);
        }
        let pi = self.ensure(e, ed.field, "unknown");
        let strip = ed
            .word
            .and_then(|w| self.runs.get(&run).and_then(|r| r.strips.get(&w)).cloned());
        let (offered, autocorrect_offered) = match strip {
            Some((items, ac)) => {
                let ac_text = ac.and_then(|i| items.as_ref()?.get(i).cloned().flatten());
                (items, ac_text)
            }
            None => (None, None),
        };
        // A swipe's edits are the decoder's choice, not keystrokes.
        let swiped = ed
            .cause
            .and_then(|g| self.gestures.get(&(run.clone(), g)))
            .is_some_and(|f| f.g.outcome == Outcome::Swipe);
        let mut s = Step {
            word: ed.word,
            g: ed.cause,
            by: if swiped { "keyboard" } else { "finger" },
            ..Step::default()
        };
        let mut resumed: Option<(u64, u64)> = None;
        let mut continued: Option<(u64, u64)> = None;
        let mut committed: Option<(u64, Option<String>)> = None;
        let resume_text = match &ed.op {
            EditOp::Adopt {
                resumes: Some(old), ..
            } => self
                .runs
                .get(&run)
                .and_then(|r| r.committed.get(old).cloned())
                .flatten(),
            _ => None,
        };
        let p = &mut self.passages[pi];
        let word_gesture = |p: &mut Passage, w: Option<u64>, g: Option<u64>| {
            if let (Some(w), Some(g)) = (w, g) {
                let wv = p.word(w);
                if !wv.gestures.contains(&g) {
                    wv.gestures.push(g);
                }
            }
        };
        match &ed.op {
            EditOp::Compose {
                appended,
                composing,
                ..
            } => {
                if appended.as_deref() == Some("") {
                    s.act = "resume_conversion";
                    s.by = "keyboard";
                    s.text = Some(composing.clone());
                } else {
                    s.act = if swiped { "swipe" } else { "type" };
                    s.ch = Some(appended.clone());
                }
                if swiped {
                    s.detail = Some(
                        "the swipe decoder chose this word for the finger's path (the gesture's path_keys); its letters were not tapped one by one"
                            .into(),
                    );
                }
                p.typed.push_str(appended.as_deref().unwrap_or("\u{FFFC}"));
                if let Some(w) = ed.word {
                    p.composing = Some((w, composing.clone()));
                    let wv = p.word(w);
                    wv.keys.push_str(appended.as_deref().unwrap_or("\u{FFFC}"));
                    wv.typed = composing.clone();
                    wv.swiped |= swiped;
                }
                word_gesture(p, ed.word, ed.cause);
            }
            EditOp::ComposeDelete {
                removed, composing, ..
            } => {
                s.act = "erase";
                s.from = Some("word");
                s.ch = Some(removed.clone());
                p.typed.push(ERASE);
                if let Some(w) = ed.word {
                    let wv = p.word(w);
                    wv.keys.push(ERASE);
                    wv.typed = composing.clone();
                    if composing.as_deref() == Some("") {
                        wv.how = "erased".into();
                        p.composing = None;
                    } else {
                        p.composing = Some((w, composing.clone()));
                    }
                }
                word_gesture(p, ed.word, ed.cause);
            }
            EditOp::Adopt {
                len,
                resumes,
                text: own,
            } if ed.word.is_some() && (resumes.is_some() || own.is_some()) => {
                if let Some(w) = ed.word {
                    s.act = "resume_word";
                    let text = own.clone().or(resume_text);
                    // The resumed word leaves the committed text again.
                    if *len <= p.text.chars().count() {
                        p.text.truncate(super::tail_start(&p.text, *len));
                    }
                    s.text = Some(text.clone());
                    p.composing = Some((w, text.clone()));
                    // Own text without a word id: the rest of the word
                    // committed last (its end was just erased).
                    let continues = p.last_committed.filter(|_| resumes.is_none());
                    s.target_word = resumes.map(Some);
                    p.last_committed = None;
                    let wv = p.word(w);
                    wv.resumes = *resumes;
                    wv.continues = continues;
                    if let Some(old) = continues {
                        s.detail = Some(format!(
                            "took up the rest of word {old}, committed just before (link derived by this view)"
                        ));
                    }
                    wv.typed = text.clone();
                    resumed = resumes.map(|old| (old, w));
                    continued = continues.map(|old| (old, w));
                }
            }
            EditOp::Adopt { len, .. } => {
                s.act = "adopt_app_word";
                s.by = "app";
                s.detail = Some(format!(
                    "{len} characters of the app's text became the word being edited (not recorded)"
                ));
                p.unknown_edits += 1;
                if let Some(w) = ed.word {
                    p.composing = Some((w, None));
                    p.word(w).how = "adopted_app_word".into();
                }
            }
            EditOp::Commit {
                typed,
                committed: c,
                text,
                separator,
                autocorrected,
                untouched,
                protected,
                finalized,
                revised,
                ..
            } => {
                s.act = "commit";
                s.by = if *autocorrected || *finalized {
                    "keyboard"
                } else {
                    "finger"
                };
                s.typed = Some(typed.clone());
                s.result = Some(c.clone());
                s.text = Some(text.clone());
                s.detail = Some(
                    if *autocorrected {
                        "auto-corrected when the separator was typed"
                    } else if *untouched {
                        "committed unchanged (an adopted word)"
                    } else if *finalized {
                        "no separator was typed: the keyboard committed the word as it stood because something else ended it (the field closed, a cursor key, enter)"
                    } else {
                        "committed as typed"
                    }
                    .into(),
                );
                s.protected = *protected;
                s.offered = offered;
                s.autocorrect_offered = autocorrect_offered;
                if !separator.is_empty() {
                    p.typed.push_str(separator);
                }
                if let Some(r) = revised {
                    s.detail = Some(
                        "auto-corrected when the separator was typed, changing the word before it too"
                            .into(),
                    );
                    s.target_word = Some(r.word);
                    s.removed = Some(r.removed.clone());
                    p.remove(&r.removed);
                    if let Some(before) = r.word {
                        let wv = p.word(before);
                        let was = (wv.result.clone(), wv.how.clone());
                        wv.how = if r.result.is_none() && r.removed.is_some() {
                            "joined_with_next"
                        } else {
                            "revised_by_next"
                        }
                        .into();
                        wv.result = r.result.clone();
                        wv.revised_by = ed.word;
                        if let Some(w) = ed.word {
                            p.revisions.insert(w, (before, was.0, was.1));
                        }
                    }
                }
                p.insert(text);
                p.composing = None;
                if let Some(w) = ed.word {
                    let wv = p.word(w);
                    wv.typed = typed.clone().or(wv.typed.take());
                    wv.result = c.clone();
                    p.last_committed = Some(w);
                    let wv = p.word(w);
                    if wv.how != "adopted_app_word" {
                        wv.how = if *autocorrected {
                            "autocorrected"
                        } else if wv.swiped {
                            "swiped"
                        } else if *finalized {
                            "finalized"
                        } else {
                            "as_typed"
                        }
                        .into();
                    }
                    committed = Some((w, c.clone()));
                }
                word_gesture(p, ed.word, ed.cause);
            }
            EditOp::Pick {
                typed,
                picked,
                kind,
                index,
                text,
                ..
            } => {
                s.act = "pick_suggestion";
                s.typed = Some(typed.clone());
                s.result = Some(picked.clone());
                s.text = Some(text.clone());
                s.detail = Some(format!("{kind} suggestion picked from the strip"));
                s.index = Some(*index);
                s.offered = offered;
                s.autocorrect_offered = autocorrect_offered;
                p.typed.push(PICK_OPEN);
                p.typed.push_str(text.as_deref().unwrap_or("\u{FFFC}"));
                p.typed.push(PICK_CLOSE);
                p.insert(text);
                p.composing = None;
                if let Some(w) = ed.word {
                    let previous = p.last_committed;
                    let wv = p.word(w);
                    wv.before_pick = previous;
                    wv.typed = typed.clone().or(wv.typed.take());
                    wv.result = picked.clone();
                    wv.how = format!("picked_{kind}");
                    p.last_committed = Some(w);
                    committed = Some((w, picked.clone()));
                }
            }
            EditOp::PredictionPick {
                picked,
                index,
                text,
                ..
            } => {
                s.act = "pick_prediction";
                s.result = Some(Some(picked.clone()));
                s.text = Some(Some(text.clone()));
                s.index = Some(*index);
                s.detail = Some("next-word prediction picked from the strip".into());
                p.typed.push(PICK_OPEN);
                p.typed.push_str(text);
                p.typed.push(PICK_CLOSE);
                p.insert(&Some(text.clone()));
            }
            EditOp::Insert { origin, text, .. } => {
                s.act = "insert";
                s.text = Some(text.clone());
                s.detail = Some(format!("origin {origin}"));
                if text.is_none() {
                    s.by = "app";
                    s.detail = Some(format!("origin {origin}; content never recorded"));
                }
                if origin == "typing" || origin == "emoji" {
                    p.typed.push_str(text.as_deref().unwrap_or("\u{FFFC}"));
                } else {
                    p.typed.push(UNRECORDED);
                }
                p.insert(text);
            }
            EditOp::Delete { removed, .. } => {
                s.act = "erase";
                s.from = Some("committed");
                s.ch = Some(removed.clone());
                s.word = p.last_committed.filter(|_| removed.is_some());
                p.typed.push(ERASE);
                p.erase_committed(removed);
            }
            EditOp::Key { key, meta, removed } => {
                if key == "del" && *meta == 0 {
                    s.act = "erase";
                    s.from = Some("committed");
                    s.ch = Some(removed.clone());
                    s.detail = Some("sent as a key event (the app gave no text)".into());
                    p.typed.push(ERASE);
                    p.erase_committed(removed);
                } else {
                    s.act = "key";
                    s.detail = Some(if *meta == 0 {
                        key.clone()
                    } else {
                        format!("{key} meta={meta}")
                    });
                }
            }
            EditOp::DeleteSelection => {
                s.act = "delete_selection";
                s.detail = Some("a selection was deleted (its text is not recorded)".into());
                p.unknown_edits += 1;
                p.text.push(UNRECORDED);
            }
            EditOp::RevertAutocorrect {
                target_word,
                restored,
                removed,
                inserted,
            } => {
                s.act = "revert_autocorrect";
                s.target_word = Some(*target_word);
                s.result = Some(restored.clone());
                s.removed = Some(removed.clone());
                s.inserted = Some(inserted.clone());
                s.detail =
                    Some("backspace right after an auto-correction restored the typed word".into());
                p.typed.push(ERASE);
                p.remove(removed);
                p.insert(inserted);
                if let Some(w) = target_word {
                    let wv = p.word(*w);
                    wv.reverted = true;
                    wv.how = "reverted_to_typed".into();
                    wv.result = restored.clone();
                    // The word it revised is back as it was.
                    if let Some((before, result, how)) = p.revisions.remove(w) {
                        let wv = p.word(before);
                        wv.result = result;
                        wv.how = how;
                        wv.revised_by = None;
                    }
                }
            }
            EditOp::Undo {
                origin,
                target_word,
                removed,
                inserted,
            }
            | EditOp::Redo {
                origin,
                target_word,
                removed,
                inserted,
            } => {
                let redo = matches!(ed.op, EditOp::Redo { .. });
                s.act = if redo { "redo" } else { "undo" };
                s.target_word = Some(*target_word);
                s.removed = Some(removed.clone());
                s.inserted = Some(inserted.clone());
                s.detail = Some(format!("of a {origin} edit"));
                if origin == "composing" {
                    p.composing = None;
                    p.insert(inserted);
                } else {
                    p.remove(removed);
                    p.insert(inserted);
                }
                if let Some(w) = target_word {
                    // A replay can remove a temporarily finalized reading.
                    // Erasing past the remaining keys belongs to the prefix
                    // now present, never to the reading that just left.
                    if origin == "candidate" && p.word_index.contains_key(w) {
                        p.last_committed = match inserted.as_deref() {
                            // Only a reopened reading leaves no committed
                            // text. A full pick restores its own typed word.
                            Some("") => p.word(*w).before_pick,
                            Some(_) => Some(*w),
                            None => None,
                        };
                    }
                    let wv = p.word(*w);
                    if redo {
                        wv.redone = true;
                    } else {
                        wv.undone = true;
                        if origin == "composing" {
                            wv.how = "undone".into();
                        }
                    }
                }
            }
            EditOp::Context { action } => {
                s.act = "editor_command";
                s.detail = Some(format!("{action} (content never recorded)"));
                if action != "copy" {
                    p.unknown_edits += 1;
                }
            }
            EditOp::SelectWord => {
                s.act = "select_word";
                p.unknown_edits += 1;
            }
            EditOp::EditorAction => {
                s.act = "editor_action";
                s.detail = Some("enter sent the field's action (e.g. send, search)".into());
            }
        }
        let r = self.runs.entry(run).or_default();
        if let Some((w, c)) = committed {
            r.committed.insert(w, c);
            r.word_passage.insert(w, pi);
        }
        if let Some(w) = ed.word {
            r.word_passage.entry(w).or_insert(pi);
        }
        for (link, recorded) in [(resumed, true), (continued, false)] {
            if let Some((old, new)) = link
                && let Some(op) = r.word_passage.get(&old).copied()
                && let Some(wv) = self.passages[op].word_index.get(&old).copied()
            {
                let wv = &mut self.passages[op].words[wv];
                if recorded {
                    wv.resumed_by = Some(new);
                } else {
                    wv.continued_by = Some(new);
                }
            }
        }
        self.step(e, s);
    }

    fn finger(&self, run: &str, g: u64) -> Option<FingerView> {
        let Finger {
            g: ge,
            samples,
            path_keys,
        } = self.gestures.get(&(run.to_string(), g))?;
        let keys = ge
            .geometry_id
            .as_ref()
            .and_then(|id| self.geometries.get(id));
        let down = ge.down.as_ref().map(|d| (d.x, d.y));
        let key = ge.key.as_ref().map(|k| k.id);
        let mut v = FingerView {
            g,
            source: format!("{:?}", ge.source).to_lowercase(),
            outcome: ge.outcome,
            layer: ge.layer.clone(),
            key: ge.key.as_ref().map(|k| k.action.clone()),
            at: down.map(|(x, y)| [round1(x), round1(y)]),
            path_keys: path_keys.clone(),
            actions: ge
                .actions
                .iter()
                .map(|a| (a.action.clone(), a.via))
                .collect(),
            popup_items: ge.popup.as_ref().map(|p| p.items.clone()),
            popup_picked: ge.popup.as_ref().and_then(|p| p.committed),
            other_fingers_down: ge.concurrent,
            samples: *samples,
            ..FingerView::default()
        };
        if ge.kind != "pointer" {
            v.source = format!("{} ({})", v.source, ge.kind);
        }
        if let (Some(keys), Some((x, y))) = (keys, down) {
            let hit = key.and_then(|id| keys.iter().find(|k| k.id == id));
            let unit = hit.map_or_else(
                || keys.first().map_or(1.0, |k| k.hit[2].max(1.0)),
                |k| k.hit[2].max(1.0),
            );
            if let Some(k) = hit {
                let [kx, ky, kw, kh] = k.hit;
                v.rel = Some([
                    round2((x - (kx + kw / 2.0)) / kw.max(1.0)),
                    round2((y - (ky + kh / 2.0)) / kh.max(1.0)),
                ]);
            }
            if let Some((k, d)) = keys
                .iter()
                .filter(|k| Some(k.id) != key)
                .map(|k| (k, rect_distance(k.hit, x, y)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                v.nearest_other = Some(k.action.clone());
                v.nearest_gap = Some(round2(d / unit));
            }
            if let (Some(up), Some(down)) = (ge.up.as_ref().and_then(|u| u.key), key)
                && up != down
            {
                v.released_on_other_key =
                    keys.iter().find(|k| k.id == up).map(|k| k.action.clone());
            }
        }
        Some(v)
    }

    /// Every line to write before the stored segments: the guide, the
    /// summary, and two lines per passage. JSON lines, newline-terminated.
    pub fn finish(mut self) -> Vec<u8> {
        self.end_segment();
        let mut out = Vec::new();
        for (i, text) in GUIDE.lines().enumerate() {
            push(
                &mut out,
                &Guide {
                    kind: "guide",
                    line: i + 1,
                    text,
                },
            );
        }
        for p in &mut self.passages {
            // In time order; a step without a time keeps its place.
            let mut at = 0;
            for s in &mut p.steps {
                at = s.ms.unwrap_or(at);
                s.order = at;
            }
            p.steps.sort_by_key(|s| s.order);
        }
        let runs: Vec<RunSummary> = self
            .run_order
            .iter()
            .map(|r| {
                let s = &self.runs[r];
                RunSummary {
                    run: r,
                    first_seq: s.first_seq,
                    last_seq: s.last_seq,
                    seq_gaps: &s.gaps,
                    loss_records: s.losses,
                    stops: s.stops,
                }
            })
            .collect();
        let shown: Vec<&Passage> = self
            .passages
            .iter()
            .filter(|p| !p.steps.iter().all(|s| s.act == "context"))
            .collect();
        push(
            &mut out,
            &Summary {
                kind: "reading",
                reading_version: 1,
                passages: shown.len(),
                words: shown.iter().map(|p| p.words.len()).sum(),
                steps: shown.iter().map(|p| p.steps.len()).sum(),
                segments_read: self.segments,
                records_read: self.records,
                malformed_lines: self.malformed,
                unreadable_records: self.unknown,
                truncated: self.truncated,
                runs,
            },
        );
        for (n, p) in shown.iter().enumerate() {
            let wall = |ms: Option<u64>| {
                let (w, e) = p.anchor?;
                Some(iso((w as i64 + ms? as i64 - e as i64).max(0) as u64))
            };
            push(
                &mut out,
                &PassageLine {
                    kind: "passage",
                    passage: n + 1,
                    run: &p.run,
                    field: p.field,
                    begins: &p.begins,
                    ends: &p.ends,
                    from_seq: p.from_seq,
                    to_seq: p.to_seq,
                    start: wall(p.start_ms),
                    end: wall(p.end_ms),
                    start_ms: p.start_ms,
                    end_ms: p.end_ms,
                    typed: &p.typed,
                    text: &p.text,
                    unfinished: p
                        .unfinished
                        .clone()
                        .or_else(|| p.composing.as_ref().map(|(_, t)| t.clone()))
                        .map(|t| t.unwrap_or_else(|| UNRECORDED.to_string())),
                    unknown_edits: p.unknown_edits,
                    words: &p.words,
                },
            );
            let steps: Vec<Step> = p
                .steps
                .iter()
                .map(|s| {
                    let mut s = s.clone();
                    s.finger = s.g.and_then(|g| self.finger(&p.run, g));
                    if s.finger.is_none() && s.g.is_none() && s.by == "finger" {
                        // No gesture: a strip tap, a lifecycle commit or a panel.
                        if matches!(s.act, "commit") {
                            s.by = "keyboard";
                        }
                    }
                    s
                })
                .collect();
            push(
                &mut out,
                &StepsLine {
                    kind: "steps",
                    passage: n + 1,
                    steps,
                },
            );
        }
        out
    }
}

pub(super) fn push<T: Serialize>(out: &mut Vec<u8>, v: &T) {
    if let Ok(json) = serde_json::to_vec(v) {
        out.extend_from_slice(&json);
        out.push(b'\n');
    }
}

#[derive(Serialize)]
struct Guide<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    line: usize,
    text: &'a str,
}

#[derive(Serialize)]
struct Summary<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    reading_version: u32,
    passages: usize,
    words: usize,
    steps: usize,
    segments_read: u64,
    records_read: u64,
    malformed_lines: u64,
    unreadable_records: u64,
    /// The view stopped at its bound (the records below are complete).
    truncated: bool,
    runs: Vec<RunSummary<'a>>,
}

#[derive(Serialize)]
struct PassageLine<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    passage: usize,
    run: &'a str,
    field: Option<u64>,
    begins: &'a str,
    ends: &'a str,
    from_seq: Option<u64>,
    to_seq: Option<u64>,
    start: Option<String>,
    end: Option<String>,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
    typed: &'a str,
    text: &'a str,
    unfinished: Option<String>,
    unknown_edits: u32,
    words: &'a [WordView],
}

#[derive(Serialize)]
struct StepsLine {
    #[serde(rename = "type")]
    kind: &'static str,
    passage: usize,
    steps: Vec<Step>,
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn rect_distance([x, y, w, h]: [f32; 4], px: f32, py: f32) -> f32 {
    let dx = (x - px).max(0.0).max(px - (x + w));
    let dy = (y - py).max(0.0).max(py - (y + h));
    (dx * dx + dy * dy).sqrt()
}

/// UTC, ISO 8601 with milliseconds.
fn iso(ms: u64) -> String {
    let secs = ms / 1000;
    let rem = secs % 86_400;
    format!(
        "{}T{:02}:{:02}:{:02}.{:03}Z",
        super::hex::civil((secs / 86_400) as i64),
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        ms % 1000
    )
}
