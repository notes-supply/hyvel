//! Version 6 of the personal typing dataset's record stream (one JSON object
//! per line).
//!
//! Coordinates are pixels in the key surface's own coordinate space (the
//! space the core hit-tests in). Times are the session clock (Android
//! `elapsedRealtime`, milliseconds); `ms` is null when the call that
//! produced a record carried no time. `seq` numbers records within a run in
//! the order they left the session (content is held back until its word is
//! complete); a gap in it is a storage loss. Gesture, word, strip and field
//! ids are likewise numbered densely as records leave: nothing unrecorded
//! consumes one.

use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "hyvel.personal-dataset";
/// 2: deletions, undo, redo and reverts state the text they removed and
/// inserted when this keyboard typed it; recording ends with a `stop`.
/// 3: swipe typing: a gesture whose outcome is `swipe` (its samples are the
/// path; its action `swipe` via `swipe`), and the word it produced as edits
/// whose cause is that gesture, made when the decoder answered (after the
/// release).
/// 4: a commit may also change the word committed just before it (a
/// retroactive fix, "its fine" -> "it's fine", or a join, "deli ate" ->
/// "delicate"): its `revised` names that word and the text taken out.
/// 5: Delete's slide and held repeats.
/// 6: what the keyboard was set to (`settings`, `adaptive` on `context`)
/// and what the decoders read (`decoded` on a `commit` and on a swiped
/// word's `compose`).
/// Readers accept 1 to 5 (fields a version lacks are absent).
pub const SCHEMA_VERSION: u32 = 6;

/// The fields every recorder line shares, plus its typed body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// One recording lifetime of one keyboard session. Ids (gesture, word,
    /// field, strip) are unique only within a run: never join across runs.
    pub run: String,
    pub seq: Option<u64>,
    pub ms: Option<u64>,
    #[serde(flatten)]
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Body {
    Run(RunInfo),
    Context(ContextInfo),
    Pause(Pause),
    Geometry(Geometry),
    Gesture(Box<Gesture>),
    Edit(Edit),
    Candidates(Candidates),
    Invalidate(Invalidate),
    Loss(Loss),
    Stop(Stop),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunInfo {
    pub schema: String,
    pub schema_version: u32,
    /// `configured` (recording started for this session) or
    /// `session_reset` (the session was replaced after an internal error;
    /// nothing in flight before it continues into this run).
    pub reason: String,
    pub config_id: String,
}

/// Recording (re)started in a field: everything until the next `context`
/// or `pause` belongs to this field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContextInfo {
    pub field: u64,
    /// `text` (the only recorded editor kind in version 1).
    pub editor_kind: String,
    pub multiline: bool,
    pub enter_action: bool,
    /// auto | en | sv
    pub language: String,
    /// prose | code
    pub content_profile: String,
    /// narrow | wide
    pub window_profile: String,
    pub config_id: String,
    /// Version 6: the settings `config_id` names, without dictation's
    /// endpoint and prompt (free text).
    #[serde(default)]
    pub settings: Option<serde_json::Value>,
    /// Version 6: adaptive touch for the letters shown when this context
    /// began.
    #[serde(default)]
    pub adaptive: Option<Adaptive>,
}

/// Adaptive touch's state for the letter keys in use (counts only).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Adaptive {
    /// Settings › Learn from my typing.
    pub on: bool,
    /// Taps are read on your own key centres now.
    pub in_use: bool,
    /// Labelled taps learned for these keys, and the fields they came from.
    pub labelled: u32,
    pub fields: u32,
}

/// One decoder reading: its text and cost in nats (lower is likelier).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scored {
    pub text: String,
    pub cost: f32,
}

/// What the typing core read (version 6): its likeliest readings (at most
/// four, cheapest first) and, for a tapped word, the spelling as typed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Decoded {
    pub readings: Vec<Scored>,
    /// The spelling as typed: its cost, and whether a dictionary (a
    /// model's or yours) has it. Null for a swipe.
    pub typed_cost: Option<f32>,
    pub typed_known: Option<bool>,
    /// The languages whose models know the typed word.
    #[serde(default)]
    pub known_in: Vec<String>,
    /// How long the decoder took, in microseconds, when measured.
    pub decode_us: Option<u64>,
}

/// Recording stopped being allowed (private, password or unsupported field,
/// no editor). Deliberately carries no reason and no count of what was
/// discarded: either could describe the excluded context.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pause {}

/// Recording was turned off here, explicitly. Everything recorded before
/// it is stored, including a word still being typed in an ordinary field:
/// `unfinished` names it (its keystrokes are the records before; it was
/// never committed). `discarded`: something held was not recorded — a
/// touch still down (and anything it did), or a word whose text was not
/// recordable (begun while private, adopted from the app, past the staging
/// bound). While paused nothing is held and nothing is said.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub discarded: bool,
    #[serde(default)]
    pub unfinished: Option<u64>,
}

/// The exact key geometry the core drew, hit-tested and exposed to
/// accessibility while this geometry was current.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Geometry {
    /// Content hash of everything below: the same layout at the same size
    /// has the same id in every run.
    pub geometry_id: String,
    pub bounds_gen: u32,
    pub width_px: u32,
    pub height_px: u32,
    pub density: f32,
    /// compact | split
    pub mode: String,
    pub layer_index: usize,
    pub layer_id: String,
    /// Space above the keys a hold menu may overlay (negative y).
    pub overlay_above_px: u32,
    /// Drawn keycap gaps; decorative only (touches use `hit`).
    pub key_gap_x_px: f32,
    pub key_gap_y_px: f32,
    /// Touches at or below this y hit no key (the lifted bottom margin).
    pub hit_y_max_px: f32,
    pub config_id: String,
    pub keys: Vec<KeyRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyRecord {
    pub id: u32,
    pub row: usize,
    pub col: usize,
    /// Built-in layout row (null: the number row).
    pub src_row: Option<usize>,
    pub src_col: usize,
    /// Tap action token (see `Action::token`).
    pub action: String,
    /// Text typed with manual Shift, when the key defines it.
    pub shifted: Option<String>,
    pub hold: Option<String>,
    pub label: Option<String>,
    pub alts: Vec<String>,
    pub width_units: f32,
    /// Drawn cell [x, y, w, h].
    pub rect: [f32; 4],
    /// Touch rectangle [x, y, w, h] (the cell extended over edge padding).
    pub hit: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Touch,
    Accessibility,
    Toolbar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Released as the key's tap.
    Tap,
    /// Committed as a tap because another key went down first.
    RolloverTap,
    /// Tap-hold key resolved as hold (timer or another key going down).
    Hold,
    /// Repeating key: fired on press and `repeats` more times.
    Repeat,
    /// Modifier pressed and released.
    Modifier,
    /// Hold menu entry committed.
    PopupPick,
    /// Hold menu opened and released off it: nothing typed.
    PopupDismissed,
    /// Hold menu closed untyped by another key, cancellation or a layer change.
    PopupClosed,
    /// Cursor drag on a `hold = "cursor"` key.
    Scrub,
    /// Cancelled (ACTION_CANCEL, resize, editor/configuration change, hide).
    #[default]
    Cancelled,
    /// Touched no key.
    NoKey,
    /// Hit-tested against geometry that was no longer current: dropped.
    StaleGeometry,
    /// Accessibility or toolbar activation.
    Activated,
    /// A swipe over the letter keys: the word is typed when the decoder
    /// answers, by edits whose cause is this gesture (none when nothing
    /// was decoded or the field changed first).
    Swipe,
    /// A slide left from Delete selected whole words; the lift deleted
    /// them (or nothing, slid back to none).
    DeleteSlide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    Tap,
    Hold,
    Rollover,
    Repeat,
    Popup,
    Scrub,
    Accessibility,
    Toolbar,
    Swipe,
    /// A delete slide's selected words.
    Slide,
    /// A held delete removing a whole word.
    WordRepeat,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeyRef {
    pub id: u32,
    pub row: usize,
    pub col: usize,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub ms: Option<u64>,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub ms: Option<u64>,
    pub x: f32,
    pub y: f32,
    /// The key under the release point (the tap still belongs to the down key).
    pub key: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhaseEvent {
    pub ms: Option<u64>,
    pub phase: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionEvent {
    pub ms: Option<u64>,
    pub action: String,
    pub via: Via,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PopupTrace {
    pub popup: u64,
    pub opened_ms: Option<u64>,
    /// Entry cells [x, y, w, h] (may extend above the keys: negative y).
    pub cells: Vec<[f32; 4]>,
    /// Entry action tokens, in the shift state shown.
    pub items: Vec<String>,
    pub default: Option<usize>,
    /// Selection changes while the finger moved (null: off the menu).
    pub selections: Vec<Selection>,
    pub committed: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub ms: Option<u64>,
    pub index: Option<usize>,
}

/// Raw pointer samples, column-wise. Null: the device does not report the
/// axis (never a substituted value).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Samples {
    /// Relative to the gesture's down time (ms; may be negative for
    /// history batched into the first event).
    pub t_ms: Vec<f32>,
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    /// Normalized pressure as the device reports it.
    pub pressure: Vec<Option<f32>>,
    /// Normalized contact size.
    pub size: Vec<Option<f32>>,
    /// Contact ellipse axes (px).
    pub touch_major: Vec<Option<f32>>,
    pub touch_minor: Vec<Option<f32>>,
    /// Tool ellipse axes (px).
    pub tool_major: Vec<Option<f32>>,
    pub tool_minor: Vec<Option<f32>>,
    /// Radians, as the device reports it.
    pub orientation: Vec<Option<f32>>,
    /// Android `MotionEvent.TOOL_TYPE_*`.
    pub tool_type: Vec<Option<u8>>,
    /// Batched (historical) sample rather than the event's own.
    pub historical: Vec<bool>,
    /// down | move | up | cancel | other: the event the sample came with.
    pub event: Vec<String>,
}

impl Samples {
    pub fn len(&self) -> usize {
        self.t_ms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.t_ms.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gesture {
    pub gesture: u64,
    pub source: Source,
    /// pointer | activate_key | activate_hold | open_alternatives |
    /// pick_alternative | toolbar
    pub kind: String,
    pub field: Option<u64>,
    pub pointer: Option<i32>,
    pub device: Option<i32>,
    pub geometry_id: Option<String>,
    pub layer: Option<String>,
    pub key: Option<KeyRef>,
    pub down: Option<Point>,
    pub up: Option<Release>,
    /// Other pointers down when this one went down.
    pub concurrent: u32,
    pub outcome: Outcome,
    pub phases: Vec<PhaseEvent>,
    pub actions: Vec<ActionEvent>,
    /// Actions beyond the per-gesture bound that were not kept (a long
    /// repeat or scrub; `repeats` still counts every repetition).
    #[serde(default)]
    pub actions_truncated: u32,
    pub repeats: u32,
    pub popup: Option<PopupTrace>,
    pub samples: Samples,
    /// Samples not kept: beyond the per-gesture bound, or batched history
    /// the host could not pack.
    pub samples_truncated: u32,
}

impl KeyRecord {
    /// Whether the key's touch area holds the point.
    pub fn hits(&self, x: f32, y: f32) -> bool {
        let [kx, ky, w, h] = self.hit;
        x >= kx && x < kx + w && y >= ky && y < ky + h
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    /// The gesture whose action made this edit (null: not a gesture, e.g. a
    /// lifecycle finalization or a panel insertion).
    pub cause: Option<u64>,
    pub field: Option<u64>,
    /// The composing word this edit belongs to.
    pub word: Option<u64>,
    #[serde(flatten)]
    pub op: EditOp,
}

/// The word before a commit, changed by its auto-correction (version 4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Revised {
    /// That word's id, when it was recorded in this run.
    pub word: Option<u64>,
    /// The committed text taken out before the word being committed (that
    /// word and what followed it), when this keyboard typed and recorded it;
    /// null otherwise.
    pub removed: Option<String>,
    /// What that word became; null when it was joined into this one or its
    /// text was not recorded.
    pub result: Option<String>,
}

/// Text fields are null when the text came from the editor rather than
/// from this keyboard (an adopted word) or from a source not collected
/// (clipboard, dictation, deleted document text).
///
/// `removed` and `inserted` (version 2) state what an edit took out of and
/// put into the committed text just before the cursor. They are given only
/// for text this keyboard typed and recorded in the same recording span
/// with nothing unseen since; null otherwise (the app's text, or unknown).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EditOp {
    /// Typed into the composing word.
    Compose {
        appended: Option<String>,
        composing: Option<String>,
        /// Code points in the composing word after this edit.
        len: usize,
        /// The point the typing core received for it (mapped onto the first
        /// key of a duplicated letter).
        engine_touch: Option<[i32; 2]>,
        /// Version 6: a swiped word's readings (`appended` is the first).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decoded: Option<Decoded>,
    },
    /// Backspace inside the composing word.
    ComposeDelete {
        removed: Option<String>,
        composing: Option<String>,
        len: usize,
    },
    /// A word already in the editor became the composing word (backspacing
    /// into it). Its text is not recorded unless this keyboard typed it:
    /// `resumes` names the word when it is exactly the one committed last
    /// in this field with nothing external since; `text` (version 2) is
    /// given whenever it is text this keyboard typed and recorded there.
    Adopt {
        len: usize,
        resumes: Option<u64>,
        #[serde(default)]
        text: Option<String>,
    },
    /// The composing word was committed.
    Commit {
        typed: Option<String>,
        /// The word that was committed (auto-correction applied), without
        /// suffix or separator.
        committed: Option<String>,
        /// Everything committed, suffix and separator included.
        text: Option<String>,
        separator: String,
        autocorrected: bool,
        /// Committed unchanged from an adopted word.
        untouched: bool,
        /// Code-like token: never corrected or learned.
        protected: bool,
        /// Version 2: ended without a separator joined to it. The keyboard
        /// finished the word as it stood because something else ended it:
        /// the field closing, a cursor key, enter, another editor.
        #[serde(default)]
        finalized: bool,
        /// Version 4: the auto-correction also changed the word committed
        /// just before this one; `text` replaced `revised.removed` and this
        /// word.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revised: Option<Revised>,
        /// Version 6: what the typing core read for `typed`, when its
        /// reading of exactly this word arrived before the commit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decoded: Option<Decoded>,
    },
    /// A suggestion strip entry replaced the composing word.
    Pick {
        typed: Option<String>,
        picked: Option<String>,
        kind: String,
        index: usize,
        strip: u64,
        text: Option<String>,
    },
    /// A next-word prediction was inserted.
    PredictionPick {
        picked: String,
        index: usize,
        strip: u64,
        text: String,
    },
    /// Text inserted at the cursor outside a composing word.
    Insert {
        /// typing | candidate | emoji | clipboard | voice
        origin: String,
        text: Option<String>,
        redacted: bool,
    },
    /// Committed text before the cursor was deleted.
    Delete {
        utf16: u32,
        #[serde(default)]
        removed: Option<String>,
    },
    /// A selection was deleted.
    DeleteSelection,
    /// Backspace right after an auto-correction restored the typed word.
    RevertAutocorrect {
        target_word: Option<u64>,
        restored: Option<String>,
        #[serde(default)]
        removed: Option<String>,
        #[serde(default)]
        inserted: Option<String>,
    },
    /// `origin`: what the undone transaction was (typing, correction,
    /// candidate, delete, insertion origins; `composing`: the word being
    /// typed was discarded, `removed` is its composing text).
    Undo {
        origin: String,
        target_word: Option<u64>,
        #[serde(default)]
        removed: Option<String>,
        #[serde(default)]
        inserted: Option<String>,
    },
    Redo {
        origin: String,
        target_word: Option<u64>,
        #[serde(default)]
        removed: Option<String>,
        #[serde(default)]
        inserted: Option<String>,
    },
    /// A key event sent to the editor (navigation, chords, terminals, and
    /// backspace where the app gives no text: `removed` as for `delete`).
    Key {
        key: String,
        meta: u32,
        #[serde(default)]
        removed: Option<String>,
    },
    /// select_all | cut | copy | paste (content never recorded).
    Context {
        action: String,
    },
    SelectWord,
    EditorAction,
}

/// `text` may be null in exports from older builds (their extension items).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CandidateRecord {
    pub text: Option<String>,
    pub kind: String,
}

/// A suggestion strip as shown. `items` is null when it showed an adopted
/// editor word (the app's text).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidates {
    pub strip: u64,
    pub field: Option<u64>,
    pub word: Option<u64>,
    pub items: Option<Vec<CandidateRecord>>,
    pub autocorrect: Option<usize>,
    pub redacted: bool,
}

/// Associations that can no longer be trusted from this point: the editor
/// changed outside the keyboard, the field or configuration changed, or an
/// edit could not be verified.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Invalidate {
    pub field: Option<u64>,
    /// The open word (if any) never reached a known final form.
    pub words: Vec<u64>,
    /// external_change | guarded_rejection | field_changed | finish_input |
    /// layout_changed | config_changed | undo_composing
    pub reason: String,
}

/// Records lost before they reached storage. `seq` ranges are the dropped
/// records' own sequence numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Loss {
    /// outbox: the bounded queue to storage was full (`seq` range given);
    /// staging: an open word's held-back records exceeded the staging bound
    /// and were discarded (never released, so no `seq`); the word continues
    /// redacted.
    pub stage: String,
    pub records: u64,
    pub gestures: u64,
    pub edits: u64,
    pub other: u64,
    pub first_seq: Option<u64>,
    pub last_seq: Option<u64>,
}

impl Loss {
    /// Counts `e` as lost.
    pub fn count(&mut self, e: &Envelope) {
        self.records += 1;
        match e.body {
            Body::Gesture(_) => self.gestures += 1,
            Body::Edit(_) => self.edits += 1,
            _ => self.other += 1,
        }
    }
}
