//! The recorder's state: which run is recording, whether the current
//! context allows it, gestures being assembled, the composing word edits
//! belong to, and records staged until they may leave the session.
//!
//! The session decides *what* happened (it owns gestures and edits) and
//! calls these methods; nothing here reads session state. Every method is a
//! no-op while not recording, so the cost when off is one branch.

use super::schema::*;
use super::{MotionAction, RawSample, SCHEMA, SCHEMA_VERSION};

/// Samples kept per gesture; later ones are counted in `samples_truncated`.
pub const MAX_SAMPLES: usize = 256;
/// Actions kept per gesture (a held repeat or a long scrub acts many
/// times); later ones are counted in `actions_truncated`.
pub const MAX_ACTIONS: usize = 64;
/// Records held back for the open word, by count and by estimated size
/// ([`super::weight`]). Beyond either, what is held is discarded (never
/// released early: it may yet be followed by a privacy transition), a
/// `loss` with stage `staging` says so, and the word continues redacted.
pub const MAX_STAGED: usize = 512;
pub const MAX_STAGED_BYTES: usize = 2 << 20;
/// Internal → record ids remembered per kind (gesture, word, strip,
/// field). Older ones are forgotten: a later reference to one (an undo far
/// back) names no word rather than a wrong one.
const MAX_IDS: usize = 1024;
/// Selection changes kept per hold menu.
const MAX_SELECTIONS: usize = 64;
/// Distinct geometries remembered per run (beyond: described again).
const MAX_GEOMETRIES: usize = 64;
/// Recorded text kept before the cursor to name what a deletion removes.
const MAX_OWN_CHARS: usize = 4096;

/// A word as an edit transaction remembers it: the recording span it was
/// recorded in, its internal id, and whether its text may be recorded. It
/// resolves only within that span (spans are unique across runs, stops and
/// clears), so undoing a word typed before a pause or a clear never names
/// or restores it, and a redacted word's text is never restated later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordRef {
    span: u64,
    id: u64,
    redacted: bool,
}

/// Proof that some text was recorded in a recording span: it may be
/// restated only while that same span lasts (never after a pause, a stop,
/// a clear or a restart, all of which begin a new span).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recorded {
    span: u64,
}

/// A gesture a later edit names as its cause: a swipe's word is typed when
/// the decoder answers, after the finger lifted. Only within its span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GestureRef {
    span: u64,
    id: u64,
}

/// A [`WordRef`] that resolved in the current span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub id: u64,
    /// Its text came (partly) from where recording was not allowed, or
    /// from the app: not recorded, now or later.
    pub redacted: bool,
}

/// Internal ids are assigned when something starts; the ids records carry
/// are assigned densely on release, so nothing discarded or unrecorded (a
/// private stretch, a password field, strips shown while paused) leaves a
/// gap that would count it.
#[derive(Debug, Default)]
struct Ids {
    /// Per kind; internal ids only grow, so the oldest is the first.
    map: [std::collections::BTreeMap<u64, u64>; 4],
    next: [u64; 4],
}

impl Ids {
    const GESTURE: u8 = 0;
    const WORD: u8 = 1;
    const STRIP: u8 = 2;
    const FIELD: u8 = 3;

    /// The record id of something being described or still current.
    fn get(&mut self, kind: u8, internal: u64) -> u64 {
        let (map, next) = (&mut self.map[kind as usize], &mut self.next[kind as usize]);
        if let Some(id) = map.get(&internal) {
            return *id;
        }
        *next += 1;
        map.insert(internal, *next);
        if map.len() > MAX_IDS {
            map.pop_first();
        }
        *next
    }

    fn opt(&mut self, kind: u8, v: &mut Option<u64>) {
        if let Some(x) = v {
            *x = self.get(kind, *x);
        }
    }

    /// A reference back to something described earlier: unknown (null)
    /// once forgotten, never a fresh id.
    fn refer(&mut self, kind: u8, v: &mut Option<u64>) {
        *v = v.and_then(|x| self.map[kind as usize].get(&x).copied());
    }

    fn renumber(&mut self, body: &mut Body) {
        match body {
            Body::Context(c) => c.field = self.get(Self::FIELD, c.field),
            Body::Gesture(g) => {
                g.gesture = self.get(Self::GESTURE, g.gesture);
                self.opt(Self::FIELD, &mut g.field);
            }
            Body::Edit(e) => {
                self.opt(Self::GESTURE, &mut e.cause);
                self.opt(Self::FIELD, &mut e.field);
                self.opt(Self::WORD, &mut e.word);
                match &mut e.op {
                    EditOp::Pick { strip, .. } | EditOp::PredictionPick { strip, .. } => {
                        *strip = self.get(Self::STRIP, *strip);
                    }
                    EditOp::RevertAutocorrect { target_word, .. }
                    | EditOp::Undo { target_word, .. }
                    | EditOp::Redo { target_word, .. } => self.refer(Self::WORD, target_word),
                    EditOp::Adopt { resumes, .. } => self.refer(Self::WORD, resumes),
                    _ => {}
                }
            }
            Body::Candidates(c) => {
                c.strip = self.get(Self::STRIP, c.strip);
                self.opt(Self::FIELD, &mut c.field);
                self.opt(Self::WORD, &mut c.word);
            }
            Body::Invalidate(i) => {
                self.opt(Self::FIELD, &mut i.field);
                for w in &mut i.words {
                    *w = self.get(Self::WORD, *w);
                }
            }
            Body::Stop(s) => self.refer(Self::WORD, &mut s.unfinished),
            Body::Run(_) | Body::Pause(_) | Body::Geometry(_) | Body::Loss(_) => {}
        }
    }
}
/// Concurrent pointers tracked (Android reports at most 16).
const MAX_OPEN: usize = 16;

#[derive(Debug, Default)]
pub struct Recorder {
    a: Option<Box<Active>>,
    /// Recording spans handed out by this recorder and every one it
    /// replaced: a span number is never reused, across runs either.
    spans: u64,
    /// Released by a run that has since stopped (its `stop` last), until
    /// taken.
    ended: Vec<Envelope>,
}

#[derive(Debug)]
struct Open {
    pointer: i32,
    down_ms: Option<u64>,
    outcome: Option<Outcome>,
    g: Gesture,
}

#[derive(Debug, Clone, Copy)]
struct Word {
    id: u64,
    adopted: bool,
}

#[derive(Debug, Default)]
struct Active {
    /// The configured run id; resets append `.N`.
    base: String,
    incarnation: u32,
    run: String,
    seq: u64,
    next_gesture: u64,
    next_word: u64,
    config_id: String,
    allowed: bool,
    field: Option<u64>,
    clock: Option<u64>,
    device: Option<i32>,
    open: Vec<Open>,
    cause: Option<u64>,
    word: Option<Word>,
    staged: Vec<Envelope>,
    /// A partial conversion may start the next word before the touch
    /// that picked its prefix has lifted. Keep the two batches distinct.
    conversion: Option<(usize, Vec<u64>)>,
    /// Estimated size of `staged` ([`super::weight`]).
    staged_weight: usize,
    released: Vec<Envelope>,
    ids: Ids,
    /// Advances every time recording becomes allowed (see [`WordRef`]).
    span: u64,
    last_context: Option<ContextInfo>,
    /// (bounds generation, layer index, key count) of the last geometry
    /// checked, the id it produced, and the ids described in this run.
    geometry_key: Option<(u32, usize, usize)>,
    geometry_id: Option<String>,
    described: Vec<String>,
    last_strip: Option<u64>,
    /// The last word this keyboard committed in this field, while nothing
    /// external has happened since (see [`Recorder::resumable`]).
    last_commit: Option<(u64, String)>,
    /// The committed text just before the cursor that this keyboard typed
    /// and recorded in this span and field, with nothing unseen since
    /// (bounded, oldest first out). Only what it holds is ever restated as
    /// `removed`/`inserted`; anything unknown empties it.
    own: String,
}

impl Active {
    fn new(base: String, incarnation: u32, config_id: String, reason: &str) -> Active {
        let run = if incarnation == 0 {
            base.clone()
        } else {
            format!("{base}.{incarnation}")
        };
        let mut a = Active {
            base,
            incarnation,
            run,
            next_gesture: 1,
            next_word: 1,
            config_id: config_id.clone(),
            ..Active::default()
        };
        a.release_now(Body::Run(RunInfo {
            schema: SCHEMA.into(),
            schema_version: SCHEMA_VERSION,
            reason: reason.into(),
            config_id,
        }));
        a
    }

    /// `ms` is when it happened; `seq` is given on release, so records
    /// discarded unreleased (a privacy transition) leave no gap: gaps in
    /// `seq` are storage losses only.
    fn envelope(&self, body: Body) -> Envelope {
        Envelope {
            run: self.run.clone(),
            seq: None,
            ms: self.clock,
            body,
        }
    }

    fn release(&mut self, mut e: Envelope) {
        self.seq += 1;
        e.seq = Some(self.seq);
        self.ids.renumber(&mut e.body);
        self.released.push(e);
    }

    fn release_staged(&mut self) {
        self.conversion = None;
        self.staged_weight = 0;
        for e in std::mem::take(&mut self.staged) {
            self.release(e);
        }
    }

    fn stage(&mut self, body: Body) {
        let e = self.envelope(body);
        self.staged_weight += super::weight(&e);
        self.staged.push(e);
        if self.staged.len() > MAX_STAGED || self.staged_weight > MAX_STAGED_BYTES {
            self.overflow();
        }
    }

    /// Held-back records exceeded the bound. Releasing them early would let
    /// a later privacy transition find the word already gone, so they are
    /// discarded instead (counted, without content), and the word goes on
    /// redacted: none of its text so far is known to the records.
    fn overflow(&mut self) {
        self.conversion = None;
        let mut lost = Loss {
            stage: "staging".into(),
            ..Loss::default()
        };
        for e in std::mem::take(&mut self.staged) {
            lost.count(&e);
        }
        self.staged_weight = 0;
        if let Some(w) = &mut self.word {
            w.adopted = true;
        }
        self.last_commit = None;
        self.own.clear();
        self.release_now(Body::Loss(lost));
    }

    /// Records that describe no typed content (geometry, run, context,
    /// pause) leave at once: later records may refer to them.
    fn release_now(&mut self, body: Body) {
        let e = self.envelope(body);
        self.release(e);
    }

    /// Content leaves once no word is open and no open gesture has acted
    /// yet (a finger merely resting, e.g. a held Shift, does not hold back
    /// the words typed meanwhile).
    fn release_if_idle(&mut self) {
        if self.staged.is_empty() || self.open.iter().any(|o| !o.g.actions.is_empty()) {
            return;
        }
        if self.word.is_none() {
            self.release_staged();
        } else if let Some((cut, gestures)) = self.conversion.take() {
            // Held contacts can lift after the conversion. Only their
            // completed gestures travel with the prefix. Everything
            // describing the new, unfinished word stays private.
            let mut tail = self.staged.split_off(cut);
            self.staged.extend(tail.extract_if(
                ..,
                |e| matches!(&e.body, Body::Gesture(g) if gestures.contains(&g.gesture)),
            ));
            self.release_staged();
            self.staged_weight = tail.iter().map(super::weight).sum();
            self.staged = tail;
        }
    }

    /// Fail closed: nothing staged or in progress survives.
    fn discard(&mut self) {
        self.conversion = None;
        self.staged.clear();
        self.staged_weight = 0;
        self.open.clear();
        self.word = None;
        self.cause = None;
        self.last_strip = None;
        self.last_commit = None;
        self.own.clear();
    }

    /// Recording is turned off (an explicit stop, not a privacy
    /// transition): what is held back may leave, except what is not
    /// resolved or not recordable.
    ///
    /// - A touch still down never leaves, nor any edit it made and what
    ///   was staged after that edit (its outcome is unknown).
    /// - A word whose text is redacted never leaves (fail closed).
    /// - Otherwise the open word's keystrokes leave as they are, and the
    ///   `stop` names it as unfinished: never committed.
    ///
    /// While paused nothing is held (the pause discarded it).
    fn stop(&mut self) {
        let mut discarded = !self.open.is_empty();
        let open: Vec<u64> = self.open.iter().map(|o| o.g.gesture).collect();
        if let Some(cut) = self.staged.iter().position(
            |e| matches!(&e.body, Body::Edit(ed) if ed.cause.is_some_and(|c| open.contains(&c))),
        ) {
            self.staged.truncate(cut);
            discarded = true;
        }
        let word = self.word;
        let mut unfinished = None;
        if word.is_some_and(|w| w.adopted) {
            discarded |= !self.staged.is_empty() || word.is_some();
            self.staged.clear();
        } else if let Some(w) = word {
            let typed = self
                .staged
                .iter()
                .any(|e| matches!(&e.body, Body::Edit(ed) if ed.word == Some(w.id)));
            unfinished = typed.then_some(w.id);
        }
        if self.allowed {
            self.release_staged();
        }
        self.discard();
        self.release_now(Body::Stop(Stop {
            discarded,
            unfinished,
        }));
    }

    fn own_push(&mut self, t: Option<&str>) {
        let Some(t) = t else {
            self.own.clear();
            return;
        };
        self.own.push_str(t);
        self.own
            .drain(..super::tail_start(&self.own, MAX_OWN_CHARS));
    }

    /// `t` left the text before the cursor: drop it when it was ours,
    /// otherwise nothing before the cursor is known any more.
    fn own_take(&mut self, t: Option<&str>) {
        match t {
            Some(t) if self.own.ends_with(t) => {
                let n = self.own.len() - t.len();
                self.own.truncate(n);
            }
            _ => self.own.clear(),
        }
    }

    /// Keep [`Active::own`] in step with what an edit did to the text
    /// before the cursor (the composing word is not part of it).
    fn own_apply(&mut self, op: &EditOp) {
        match op {
            EditOp::Compose { .. } | EditOp::ComposeDelete { .. } => {}
            EditOp::Commit {
                text,
                revised: Some(r),
                ..
            } => {
                self.own_take(r.removed.as_deref());
                self.own_push(text.as_deref());
            }
            EditOp::Commit { text, .. }
            | EditOp::Pick { text, .. }
            | EditOp::Insert { text, .. } => self.own_push(text.as_deref()),
            EditOp::PredictionPick { text, .. } => self.own_push(Some(text)),
            EditOp::Delete { removed, .. } | EditOp::Key { removed, .. } => {
                self.own_take(removed.as_deref());
            }
            EditOp::Adopt { len, resumes, text } => {
                // A resumed word is the end of `own` again being composed.
                if (resumes.is_some() || text.is_some()) && *len <= self.own.chars().count() {
                    self.own.truncate(super::tail_start(&self.own, *len));
                } else {
                    self.own.clear();
                }
            }
            EditOp::Undo {
                origin, inserted, ..
            } if origin == "composing" => self.own_push(inserted.as_deref()),
            EditOp::RevertAutocorrect {
                removed, inserted, ..
            }
            | EditOp::Undo {
                removed, inserted, ..
            }
            | EditOp::Redo {
                removed, inserted, ..
            } => {
                self.own_take(removed.as_deref());
                self.own_push(inserted.as_deref());
            }
            EditOp::DeleteSelection
            | EditOp::Context { .. }
            | EditOp::SelectWord
            | EditOp::EditorAction => self.own.clear(),
        }
    }

    fn new_gesture(&mut self) -> u64 {
        let id = self.next_gesture;
        self.next_gesture += 1;
        id
    }

    fn open_mut(&mut self, pointer: i32) -> Option<&mut Open> {
        self.open.iter_mut().find(|o| o.pointer == pointer)
    }

    /// `release`: false when the caller decides next (cancellation runs
    /// before a possible privacy transition).
    fn close(&mut self, pointer: i32, outcome: Outcome, release: bool) {
        if let Some(i) = self.open.iter().position(|o| o.pointer == pointer) {
            let mut o = self.open.remove(i);
            o.g.outcome = o.outcome.unwrap_or(outcome);
            self.stage(Body::Gesture(Box::new(o.g)));
        }
        if release {
            self.release_if_idle();
        }
    }

    fn open_word(&mut self, adopted: bool) -> u64 {
        let id = self.next_word;
        self.next_word += 1;
        self.word = Some(Word { id, adopted });
        id
    }
}

/// What a new touch gesture was hit-tested against.
pub struct TouchStart {
    pub pointer: i32,
    pub x: f32,
    pub y: f32,
    pub key: Option<KeyRef>,
    pub layer: Option<String>,
    pub geometry_id: Option<String>,
    pub concurrent: u32,
    pub phase: &'static str,
}

impl Recorder {
    /// Start recording under run id `run`, or stop (`None`): everything not
    /// yet released is dropped either way.
    ///
    /// A run that was recording ends with a `stop` (taken with the next
    /// [`Recorder::take_released`]); see `Active::stop`.
    pub fn configure(&mut self, run: Option<String>, config_id: String) {
        if let Some(mut a) = self.a.take() {
            a.stop();
            self.ended.append(&mut a.released);
        }
        self.a = run.map(|r| Box::new(Active::new(r, 0, config_id, "configured")));
    }

    /// The log was cleared: nothing recorded so far may still leave, the word
    /// in progress and the last run's `stop` included.
    pub fn clear(&mut self) {
        self.a = None;
        self.ended.clear();
    }

    /// The recorder of a session replacing this one after an internal error:
    /// same configuration, a new run id (nothing joins across the reset).
    pub fn reincarnate(&self) -> Recorder {
        Recorder {
            a: self.a.as_ref().map(|a| {
                Box::new(Active::new(
                    a.base.clone(),
                    a.incarnation + 1,
                    a.config_id.clone(),
                    "session_reset",
                ))
            }),
            spans: self.spans,
            ended: Vec::new(),
        }
    }

    pub fn on(&self) -> bool {
        self.a.is_some()
    }

    /// On and allowed in the current context.
    pub fn recording(&self) -> bool {
        self.a.as_ref().is_some_and(|a| a.allowed)
    }

    pub fn set_config_id(&mut self, id: String) {
        if let Some(a) = &mut self.a {
            a.config_id = id;
        }
    }

    pub fn config_id(&self) -> Option<&str> {
        self.a.as_ref().map(|a| a.config_id.as_str())
    }

    /// Time of the call being handled (session clock).
    pub fn set_clock(&mut self, ms: u64) {
        if let Some(a) = &mut self.a {
            a.clock = Some(ms);
        }
    }

    /// Released records for storage; ends the current call's time.
    pub fn take_released(&mut self) -> Vec<Envelope> {
        let mut out = std::mem::take(&mut self.ended);
        if let Some(a) = &mut self.a {
            a.clock = None;
            a.device = None;
            out.append(&mut a.released);
        }
        out
    }

    /// The policy result for the current context. Leaving an allowed context
    /// discards everything staged and in progress and writes a `pause`;
    /// entering one or a new field, or a changed context, writes a `context`
    /// (`ctx` is required whenever `allowed`). `composing`: the editor has a
    /// composing word now; entering mid-word, its text came from where
    /// recording was not allowed, so the word is recorded as redacted.
    pub fn set_allowed(
        &mut self,
        allowed: bool,
        field: Option<u64>,
        ctx: Option<ContextInfo>,
        composing: bool,
    ) {
        let Some(a) = &mut self.a else { return };
        match (a.allowed, allowed, ctx) {
            (true, false, _) => {
                a.discard();
                a.allowed = false;
                a.field = None;
                a.last_context = None;
                a.release_now(Body::Pause(Pause {}));
            }
            (false, true, Some(ctx)) => {
                a.geometry_key = None;
                a.allowed = true;
                self.spans += 1;
                a.span = self.spans;
                a.field = field;
                a.last_commit = None;
                a.own.clear();
                if composing {
                    a.open_word(true);
                }
                a.last_context = Some(ctx.clone());
                a.release_now(Body::Context(ctx));
            }
            (true, true, Some(ctx))
                if a.field != field || a.last_context.as_ref() != Some(&ctx) =>
            {
                if a.field != field {
                    a.last_commit = None;
                    a.own.clear();
                }
                a.field = field;
                a.last_context = Some(ctx.clone());
                a.release_now(Body::Context(ctx));
            }
            _ => {}
        }
    }

    /// Release what is staged if nothing holds it back (after a
    /// cancellation that turned out not to be a privacy transition).
    pub fn release_idle(&mut self) {
        if let Some(a) = self.a.as_mut().filter(|a| a.allowed) {
            a.release_if_idle();
        }
    }

    /// The device of the motion event being handled.
    pub fn set_device(&mut self, device: Option<i32>) {
        if let Some(a) = &mut self.a {
            a.device = device;
        }
    }

    // ---- geometry ----------------------------------------------------------

    /// Whether the geometry identified by `key` still has to be described.
    pub fn geometry_stale(&self, key: (u32, usize, usize)) -> bool {
        self.a
            .as_ref()
            .is_some_and(|a| a.allowed && a.geometry_key != Some(key))
    }

    /// Describe the current geometry; emitted only when its content changed.
    pub fn set_geometry(&mut self, key: (u32, usize, usize), g: Option<Geometry>) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        a.geometry_key = Some(key);
        match g {
            Some(g) => {
                a.geometry_id = Some(g.geometry_id.clone());
                if !a.described.contains(&g.geometry_id) {
                    if a.described.len() >= MAX_GEOMETRIES {
                        a.described.clear();
                    }
                    a.described.push(g.geometry_id.clone());
                    a.release_now(Body::Geometry(g));
                }
            }
            None => a.geometry_id = None,
        }
    }

    pub fn geometry_id(&self) -> Option<String> {
        self.a.as_ref().and_then(|a| a.geometry_id.clone())
    }

    // ---- touch gestures ------------------------------------------------------

    pub fn touch_down(&mut self, t: TouchStart) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        // A pointer id still open lost its release: closed as cancelled.
        a.close(t.pointer, Outcome::Cancelled, true);
        if a.open.len() >= MAX_OPEN {
            return;
        }
        let id = a.new_gesture();
        let ms = a.clock;
        let g = Gesture {
            gesture: id,
            kind: "pointer".into(),
            field: a.field,
            pointer: Some(t.pointer),
            device: a.device,
            geometry_id: t.geometry_id,
            layer: t.layer,
            key: t.key,
            down: Some(Point { ms, x: t.x, y: t.y }),
            concurrent: t.concurrent,
            phases: vec![PhaseEvent {
                ms,
                phase: t.phase.into(),
            }],
            ..Gesture::default()
        };
        a.open.push(Open {
            pointer: t.pointer,
            down_ms: ms,
            outcome: None,
            g,
        });
    }

    /// `dropped`: samples of this event the host could not pack (history
    /// beyond its bound), counted as truncated.
    pub fn touch_samples(
        &mut self,
        pointer: i32,
        event: MotionAction,
        time_ms: u64,
        samples: &[RawSample],
        dropped: u32,
    ) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let Some(o) = a.open_mut(pointer) else { return };
        o.g.samples_truncated = o.g.samples_truncated.saturating_add(dropped);
        let base = o.down_ms.unwrap_or(time_ms);
        let s = &mut o.g.samples;
        for r in samples {
            if s.len() >= MAX_SAMPLES {
                o.g.samples_truncated += 1;
                continue;
            }
            s.t_ms.push((time_ms as i64 - base as i64) as f32 + r.dt_ms);
            s.x.push(r.x);
            s.y.push(r.y);
            s.pressure.push(r.pressure);
            s.size.push(r.size);
            s.touch_major.push(r.touch_major);
            s.touch_minor.push(r.touch_minor);
            s.tool_major.push(r.tool_major);
            s.tool_minor.push(r.tool_minor);
            s.orientation.push(r.orientation);
            s.tool_type.push(r.tool_type);
            s.historical.push(r.historical);
            s.event.push(
                if r.historical {
                    "move"
                } else {
                    event.event_name()
                }
                .into(),
            );
        }
    }

    pub fn touch_phase(&mut self, pointer: i32, phase: &str) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let ms = a.clock;
        if let Some(o) = a.open_mut(pointer) {
            o.g.phases.push(PhaseEvent {
                ms,
                phase: phase.into(),
            });
        }
    }

    /// Decide the outcome before the release (rollover, a menu closed by
    /// another key); the release keeps it.
    pub fn touch_outcome(&mut self, pointer: i32, outcome: Outcome) {
        if let Some(o) = self.a.as_mut().and_then(|a| a.open_mut(pointer)) {
            o.outcome.get_or_insert(outcome);
        }
    }

    pub fn touch_up(&mut self, pointer: i32, x: f32, y: f32, key: Option<u32>, outcome: Outcome) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let ms = a.clock;
        if let Some(o) = a.open_mut(pointer) {
            o.g.up = Some(Release { ms, x, y, key });
        }
        a.close(pointer, outcome, true);
    }

    /// Every open gesture ends untyped (cancel_all).
    pub fn touch_cancel_all(&mut self) {
        let Some(a) = self.a.as_mut() else { return };
        let pointers: Vec<i32> = a.open.iter().map(|o| o.pointer).collect();
        for p in pointers {
            let popup = a.open_mut(p).is_some_and(|o| o.g.popup.is_some());
            a.close(
                p,
                if popup {
                    Outcome::PopupClosed
                } else {
                    Outcome::Cancelled
                },
                false,
            );
        }
    }

    pub fn popup_opened(&mut self, pointer: Option<i32>, trace: PopupTrace) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        if let Some(o) = pointer.and_then(|p| a.open_mut(p)) {
            o.g.popup = Some(trace);
        }
    }

    pub fn popup_selected(&mut self, pointer: i32, index: Option<usize>) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let ms = a.clock;
        if let Some(p) = a.open_mut(pointer).and_then(|o| o.g.popup.as_mut())
            && p.selections.len() < MAX_SELECTIONS
        {
            p.selections.push(Selection { ms, index });
        }
    }

    pub fn popup_committed(&mut self, pointer: i32, index: Option<usize>) {
        if let Some(p) = self
            .a
            .as_mut()
            .and_then(|a| a.open_mut(pointer))
            .and_then(|o| o.g.popup.as_mut())
        {
            p.committed = index;
        }
    }

    pub fn touch_repeat(&mut self, pointer: i32) {
        if let Some(o) = self.a.as_mut().and_then(|a| a.open_mut(pointer)) {
            o.g.repeats += 1;
        }
    }

    // ---- causes ----------------------------------------------------------------

    /// Edits until [`Recorder::end_cause`] were caused by this pointer's
    /// gesture performing `action`.
    pub fn begin_touch_cause(&mut self, pointer: i32, action: String, via: Via) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let ms = a.clock;
        let id = a.open_mut(pointer).map(|o| {
            if o.g.actions.len() < MAX_ACTIONS {
                o.g.actions.push(ActionEvent { ms, action, via });
            } else {
                o.g.actions_truncated = o.g.actions_truncated.saturating_add(1);
            }
            o.g.gesture
        });
        a.cause = id;
    }

    /// A non-touch activation (accessibility, toolbar): recorded at once;
    /// edits until [`Recorder::end_cause`] are its.
    pub fn begin_activation(
        &mut self,
        source: Source,
        kind: &str,
        key: Option<KeyRef>,
        geometry_id: Option<String>,
        layer: Option<String>,
        action: Option<String>,
    ) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let id = a.new_gesture();
        let ms = a.clock;
        let via = if source == Source::Toolbar {
            Via::Toolbar
        } else {
            Via::Accessibility
        };
        let g = Gesture {
            gesture: id,
            source,
            kind: kind.into(),
            field: a.field,
            geometry_id,
            layer,
            key,
            concurrent: a.open.len() as u32,
            outcome: Outcome::Activated,
            actions: action
                .into_iter()
                .map(|action| ActionEvent { ms, action, via })
                .collect(),
            ..Gesture::default()
        };
        a.stage(Body::Gesture(Box::new(g)));
        a.cause = Some(id);
    }

    /// The open gesture of `pointer`, for a cause that comes after its
    /// release (see [`Recorder::begin_gesture_cause`]).
    pub fn gesture_ref(&self, pointer: i32) -> Option<GestureRef> {
        let a = self.a.as_ref().filter(|a| a.allowed)?;
        a.open
            .iter()
            .find(|o| o.pointer == pointer)
            .map(|o| GestureRef {
                span: a.span,
                id: o.g.gesture,
            })
    }

    /// Attribute edits until [`Recorder::end_cause`] to the released gesture.
    /// False if it belongs to a previous span (pause, stop, clear).
    pub fn begin_gesture_cause(&mut self, g: GestureRef) -> bool {
        if let Some(a) = self.a.as_mut().filter(|a| a.allowed && a.span == g.span) {
            a.cause = Some(g.id);
            return true;
        }
        false
    }

    pub fn end_cause(&mut self) {
        if let Some(a) = &mut self.a {
            a.cause = None;
            a.release_if_idle();
        }
    }

    // ---- words and edits -------------------------------------------------------

    /// The composing word edits belong to, opening one if needed.
    pub fn word(&mut self, adopted: bool) -> Option<u64> {
        let a = self.a.as_mut().filter(|a| a.allowed)?;
        Some(match a.word {
            Some(w) => w.id,
            None => a.open_word(adopted),
        })
    }

    /// The open word as an edit transaction keeps it.
    pub fn open_word(&self) -> Option<WordRef> {
        let a = self.a.as_ref().filter(|a| a.allowed)?;
        a.word.map(|w| WordRef {
            span: a.span,
            id: w.id,
            redacted: w.adopted,
        })
    }

    /// A transaction's word, if it was recorded in the current span.
    pub fn resolve(&self, w: Option<WordRef>) -> Option<Resolved> {
        let a = self.a.as_ref().filter(|a| a.allowed)?;
        w.filter(|w| w.span == a.span).map(|w| Resolved {
            id: w.id,
            redacted: w.redacted,
        })
    }

    /// A revision rewrites the previous word and this one in a single
    /// transaction. If part of it is private, neither the commit nor any
    /// reversal may restate the combined text.
    pub fn revising(&mut self, prefix: &str) {
        if !self.own_suffix(prefix)
            && let Some(a) = self.a.as_mut().filter(|a| a.allowed)
        {
            if let Some(word) = &mut a.word {
                word.adopted = true;
            } else {
                a.open_word(true);
            }
        }
    }

    /// The open word includes text that was not recorded.
    pub fn word_redacted(&self) -> bool {
        self.a
            .as_ref()
            .and_then(|a| a.word)
            .is_some_and(|w| w.adopted)
    }

    pub fn edit(&mut self, word: Option<u64>, op: EditOp) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        if matches!(&op, EditOp::Compose { appended: Some(s), .. } if s.is_empty())
            && !a.staged.is_empty()
        {
            let gestures = a
                .open
                .iter()
                .filter(|o| !o.g.actions.is_empty())
                .map(|o| o.g.gesture)
                .collect();
            a.conversion = Some((a.staged.len(), gestures));
        }
        a.own_apply(&op);
        let body = Body::Edit(Edit {
            cause: a.cause,
            field: a.field,
            word,
            op,
        });
        a.stage(body);
        a.release_if_idle();
    }

    /// Word `id` was committed as `word`, text recorded.
    pub fn note_commit(&mut self, id: Option<u64>, word: Option<&str>) {
        if let Some(a) = &mut self.a {
            a.last_commit = id.zip(word).map(|(i, w)| (i, w.to_string()));
        }
    }

    /// The word committed last, when its text was recorded.
    pub fn last_committed(&self) -> Option<u64> {
        self.a
            .as_ref()
            .and_then(|a| a.last_commit.as_ref())
            .map(|(id, _)| *id)
    }

    /// The word being adopted from the editor is exactly the one committed
    /// last (its text is already recorded): that word's id.
    pub fn resumable(&self, word: &str) -> Option<u64> {
        self.a
            .as_ref()
            .and_then(|a| a.last_commit.as_ref())
            .filter(|(_, w)| w == word)
            .map(|(id, _)| *id)
    }

    /// `t` is exactly the text just before the cursor that this keyboard
    /// typed and recorded in this span (so restating it reveals nothing
    /// new). Empty text is never ours.
    pub fn own_suffix(&self, t: &str) -> bool {
        !t.is_empty()
            && self
                .a
                .as_ref()
                .filter(|a| a.allowed)
                .is_some_and(|a| a.own.ends_with(t))
    }

    /// The current span, while recording: text recorded now can be marked
    /// with it.
    pub fn recorded_here(&self) -> Option<Recorded> {
        let a = self.a.as_ref().filter(|a| a.allowed)?;
        Some(Recorded { span: a.span })
    }

    /// `r` was recorded in the span still current.
    pub fn still_here(&self, r: Option<Recorded>) -> bool {
        r.is_some_and(|r| self.recorded_here() == Some(r))
    }

    /// The open word reached its final form (or was erased).
    pub fn close_word(&mut self) {
        if let Some(a) = &mut self.a {
            a.word = None;
            a.release_if_idle();
        }
    }

    /// The open word (if any) can no longer be associated with what follows.
    pub fn invalidate(&mut self, reason: &str) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        let words: Vec<u64> = a.word.take().map(|w| w.id).into_iter().collect();
        a.last_strip = None;
        a.last_commit = None;
        a.own.clear();
        let body = Body::Invalidate(Invalidate {
            field: a.field,
            words,
            reason: reason.into(),
        });
        a.stage(body);
        a.release_if_idle();
    }

    pub fn candidates(
        &mut self,
        strip: u64,
        items: Option<Vec<CandidateRecord>>,
        autocorrect: Option<usize>,
    ) {
        let Some(a) = self.a.as_mut().filter(|a| a.allowed) else {
            return;
        };
        if a.last_strip == Some(strip) {
            return;
        }
        a.last_strip = Some(strip);
        let word = a.word.map(|w| w.id);
        let redacted = items.is_none();
        let body = Body::Candidates(Candidates {
            strip,
            field: a.field,
            word,
            items,
            autocorrect,
            redacted,
        });
        a.stage(body);
        a.release_if_idle();
    }
}
