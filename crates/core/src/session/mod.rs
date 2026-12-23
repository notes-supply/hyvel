//! The input session reducer. Every platform observation enters through a
//! method here and leaves as a list of [`Effect`]s; there is no other path to
//! the editor. The app remains the document authority: the mirrored context
//! is bounded, may be missing, and is replaced by each observation.
//!
//! Split by concern: `editing` (the transaction pipeline, composition,
//! suggestions, auto-correct, undo), `voice`, `clipboard` and
//! `input` (the one owner of
//! pointer gestures: taps, holds, repeats, modifiers and hold menus).

mod clipboard;
mod dataset;
mod editing;
mod input;
mod learn;
mod swipe;
mod voice;

use std::collections::{HashMap, VecDeque};

use crate::action::{Action, Modifier, NamedKey};
use crate::config::{Config, WideLayout};
use crate::effect::{Effect, HapticKind, Status};
use crate::layout::{self, Bounds, KeyGeom, Layer, Mode, Rows, Screen};
use crate::predict::LangMode;
use crate::predict::personal::VocabOp;
use crate::text::Utf16;

pub use clipboard::{ClipHistory, ClipPaste};
pub use dataset::{HOLD_MS, config_id};
pub use editing::{Origin, SuggestQuery};
pub use voice::{Observed, VoiceOutcome};

const MAX_EXPECTED: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKind {
    Text,
    /// Password or other sensitive field: no composition.
    Password,
    /// `TYPE_NULL`, typically terminals: key events for editing keys.
    Raw,
    /// The keyboard's own direct-text editor (dictation review): real
    /// context, no composing, suggestions or correction.
    Uri,
    Number,
    /// A filter or no-suggestions field: words are composed and suggested
    /// but never corrected, learned or recorded.
    Address,
    /// An e-mail address field: an address whose comma key types @.
    Email,
    /// A URL field: an address whose comma key types /.
    Url,
    /// Local emoji query. The key deletes in the app, the header in the query.
    EmojiSearch,
}

impl EditorKind {
    /// Words are composed and suggested here.
    pub fn composes(self) -> bool {
        matches!(
            self,
            EditorKind::Text | EditorKind::Address | EditorKind::Email | EditorKind::Url
        )
    }

    pub fn from_code(code: i32) -> EditorKind {
        match code {
            1 => EditorKind::Password,
            2 => EditorKind::Raw,
            3 => EditorKind::Uri,
            4 => EditorKind::Number,
            5 => EditorKind::Address,
            6 => EditorKind::Email,
            7 => EditorKind::Url,
            8 => EditorKind::EmojiSearch,
            _ => EditorKind::Text,
        }
    }

    /// What the letters' comma key types here (hex's `KeyboardLayout`).
    fn comma(self) -> Option<&'static str> {
        match self {
            EditorKind::Email => Some("@"),
            EditorKind::Url => Some("/"),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnterAction {
    #[default]
    None,
    Standard,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorProfile {
    pub kind: EditorKind,
    pub multiline: bool,
    /// What Enter does, independent of how the field handles suggestions.
    pub enter_action: EnterAction,
    /// App asked for no personalised learning (incognito).
    pub private: bool,
    /// The field's action is a search (`IME_ACTION_SEARCH`): words are
    /// suggested but never corrected.
    pub search: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Composing {
    text: String,
    /// Only keystrokes begun in an ordinary field can trigger a system
    /// shortcut. Never expand text adopted from the app or a swipe.
    direct: bool,
    /// Sharing must already be on when the first key goes in.
    share: bool,
    /// Physical input for scripts where a new key can revise a prior letter.
    raw: Option<String>,
    /// Text adopted from the editor, restored by undo. Merely reopening a
    /// token never makes it eligible for correction or suffix insertion.
    original: Option<String>,
    start: Utf16,
    /// Where each code point of `text` was touched (pixels of the current
    /// bounds; `NOT_A_COORDINATE` when typed another way). Kept only while
    /// it matches `text` code point for code point.
    touches: Vec<(i32, i32)>,
    fast: crate::typing::adaptive::FastTaps,
}

/// Editor state we expect to observe after our own edits. Observations that
/// match are acknowledgements; anything else is an external change.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Expected {
    sel_start: Utf16,
    sel_end: Utf16,
    composing: Option<(Utf16, Utf16)>,
}

#[derive(Debug)]
struct Editor {
    profile: EditorProfile,
    /// Increments per editor (field) session; async results are bound to it.
    instance: u64,
    sel_start: Utf16,
    sel_end: Utf16,
    before: Option<String>,
    after: Option<String>,
    composing: Option<Composing>,
    expected: VecDeque<Expected>,
    /// A collapsed cursor relocated since the last keyboard edit. Own edit
    /// acknowledgements and a freshly opened field do not arm Shift+Space.
    cursor_relocated: bool,
    /// Key edits have no document mirror; their next observation is not a
    /// cursor gesture. Navigation key observations are eligible instead.
    key_edit_pending: bool,
    /// Text the keyboard itself typed while `before` is unknown (the app
    /// gave no context). Lets the token policy see a keyboard-typed word
    /// boundary; without one, protection cannot be established.
    tail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Latch {
    Off,
    OneShot,
    Locked,
}

#[derive(Clone, Copy, Debug)]
struct ModState {
    latch: Latch,
    held_by: Option<i32>,
    used_while_held: bool,
    prior: Latch,
    last_tap_ms: Option<u64>,
}

impl ModState {
    const OFF: ModState = ModState {
        latch: Latch::Off,
        held_by: None,
        used_while_held: false,
        prior: Latch::Off,
        last_tap_ms: None,
    };

    fn active(&self) -> bool {
        self.held_by.is_some() || self.latch != Latch::Off
    }
}

#[derive(Clone, Debug, PartialEq)]
enum TimerPurpose {
    Repeat(i32),
    /// Open the hold menu of this pointer's key.
    Popup(i32),
    PersistVocab,
    /// A dictation request's deadline (its ticket).
    Voice(u64),
    /// The end of a pause the user asked for (`dataset_hold`).
    DatasetHold,
    /// The end of the just-copied chip of this clip.
    Copied(u64),
}

/// Counters exposed for tests and diagnostics (no text content).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub external_selection_changes: u32,
    pub dropped_touches: u32,
    pub stale_suggestions: u32,
    pub stale_popup_picks: u32,
    /// Swiped words typed.
    pub swipes: u32,
}

pub struct Session {
    cfg: Config,
    layers: Vec<Layer>,
    /// Whose arrangement `layers` are (see `sync_mode_layers`).
    layers_mode: Mode,
    bounds: Option<Bounds>,
    /// Android's smallest width and orientation; unknown: the width's.
    screen: Option<Screen>,
    bounds_gen: u32,
    geom: Vec<KeyGeom>,
    geom_layer: usize,
    latched_layer: usize,
    /// A temporary switch to literal Latin letters within Japanese.
    kana_abc: bool,
    mods: [ModState; 3],
    pointers: Vec<input::Pointer>,
    /// The open hold menu, if any (owned by one pointer or by accessibility).
    popup: Option<input::Popup>,
    /// A delete slide's start: the cursor, the text before it, and where
    /// each word before it starts (`text::word_starts`).
    delete_slide: Option<(Utf16, String, Vec<usize>)>,
    /// Pixels above the key surface a hold menu may overlay (the host's
    /// strips); never changes the keyboard's size.
    overlay_above: u32,
    timers: HashMap<u64, TimerPurpose>,
    next_token: u64,
    editor: Option<Editor>,
    instances: u64,
    // Session overrides (not persisted).
    language: LangMode,
    private_override: bool,
    /// Set by `reset_from`: the host re-reports its editor after a reset,
    /// which must not end private mode the user switched on (erring
    /// private if it really is another field).
    keep_private_once: bool,
    // Editing pipeline state (see editing.rs).
    edit: editing::EditState,
    dictionary: Option<std::sync::Arc<crate::predict::dictionary::Dictionary>>,
    never_correct: std::sync::Arc<std::collections::BTreeSet<String>>,
    voice: voice::VoiceState,
    swipe: swipe::SwipeState,
    clips: ClipHistory,
    /// Personal-vocabulary operations for the host to apply to the shared
    /// predictor after this call.
    vocab_ops: Vec<VocabOp>,
    /// Where the key being performed was touched (set around a key tap).
    touch_at: Option<(f32, f32)>,
    /// The base layer's keys as the typing core reads taps against them,
    /// one per character (rebuilt with the layout).
    typing_keys: Option<std::sync::Arc<Vec<crate::typing::Key>>>,
    /// The letter keys of `typing_keys`.
    typing_grid: Option<std::sync::Arc<crate::typing::KeyGrid>>,
    /// The letters layer as adaptive touch reads taps on it.
    typing_plane: Option<std::sync::Arc<crate::typing::adaptive::Plane>>,
    /// What typing teaches (see `learn`): the host's shared store, or this
    /// session's own until it is given one.
    learning: std::sync::Arc<std::sync::Mutex<crate::typing::adaptive::Learning>>,
    /// The last correction's typed word, when it may be learned.
    fix_learnable: Option<learn::Spelling>,
    /// A word an undone correction put back, and the end of the text before
    /// the cursor right after: learned when the next word ends after it.
    kept: Option<(learn::Spelling, String)>,
    /// Immutable typing-model evidence published by the load worker.
    language_evidence: Option<std::sync::Arc<crate::predict::language::LanguageEvidence>>,
    last_status: Option<Status>,
    /// Suppressed words (lowercase): the personal vocabulary's, pushed by the
    /// host, plus suppressions made in this session. Governs every source
    /// shown in the strip.
    /// Effective suppressed words: the last published snapshot plus this
    /// session's own suppression edits not yet acknowledged by it.
    suppressed: std::collections::HashSet<String>,
    /// The host's last published suppressed set (see `apply_suppression_snapshot`).
    suppressed_published: std::collections::HashSet<String>,
    /// This session's suppression vocabulary edits, in order, with
    /// the host's queue sequence number once queued (None: not yet taken).
    suppression_unacked: Vec<(Option<u64>, VocabOp)>,
    /// Opt-in personal dataset recorder (off unless the host configures it).
    dataset: crate::dataset::Recorder,
    /// Recording paused by the user until this session-clock time.
    ds_held_until: Option<u64>,
    pub stats: Stats,
}

/// Vocabulary edits that change the suppressed set (as `Personal::apply` does).
fn affects_suppression(op: &VocabOp) -> bool {
    matches!(
        op,
        VocabOp::Suppress { .. } | VocabOp::Unsuppress { .. } | VocabOp::Clear
    )
}

fn apply_suppression(set: &mut std::collections::HashSet<String>, op: &VocabOp) {
    let key = |w: &str| w.trim().to_lowercase();
    match op {
        VocabOp::Suppress { word } if !word.trim().is_empty() => {
            set.insert(key(word));
        }
        VocabOp::Unsuppress { word } => {
            set.remove(&key(word));
        }
        VocabOp::Clear => set.clear(),
        _ => {}
    }
}

impl Session {
    pub fn new(cfg: Config) -> Session {
        // Before any bounds: compact.
        let language = LangMode::initial(&cfg);
        let layers = crate::layouts::configured_for(&cfg, false, language.layout());
        Session {
            cfg,
            layers,
            layers_mode: Mode::Compact,
            bounds: None,
            screen: None,
            bounds_gen: 0,
            geom: Vec::new(),
            geom_layer: 0,
            latched_layer: 0,
            kana_abc: false,
            mods: [ModState::OFF; 3],
            pointers: Vec::new(),
            popup: None,
            delete_slide: None,
            overlay_above: 0,
            timers: HashMap::new(),
            next_token: 1,
            editor: None,
            instances: 0,
            language,
            private_override: false,
            keep_private_once: false,
            edit: editing::EditState::default(),
            dictionary: None,
            never_correct: Default::default(),
            voice: voice::VoiceState::default(),
            swipe: swipe::SwipeState::default(),
            clips: ClipHistory::default(),
            vocab_ops: Vec::new(),
            touch_at: None,
            typing_keys: None,
            typing_grid: None,
            typing_plane: None,
            learning: std::sync::Arc::default(),
            fix_learnable: None,
            kept: None,
            language_evidence: None,
            last_status: None,
            suppressed: std::collections::HashSet::new(),
            suppressed_published: std::collections::HashSet::new(),
            suppression_unacked: Vec::new(),
            dataset: crate::dataset::Recorder::default(),
            ds_held_until: None,
            stats: Stats::default(),
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// A fresh session replacing this one after an internal error: nothing
    /// carries over except the validated configuration and the token
    /// counter, which continues so timers and async results issued by the
    /// old session can never match the new one's.
    pub fn reset_from(&self) -> Session {
        let mut s = Session::new(self.cfg.clone());
        s.screen = self.screen;
        s.next_token = self.next_token.saturating_add(1_000);
        s.overlay_above = self.overlay_above;
        s.private_override = self.private_override;
        s.keep_private_once = self.private_override;
        s.language_evidence = self.language_evidence.clone();
        s.dictionary = self.dictionary.clone();
        s.learning = self.learning.clone();
        // Recording continues under a new run id: nothing staged or in
        // progress before the reset joins anything after it.
        s.dataset = self.dataset.reincarnate();
        // The host drops the old timers: the first timer after the time
        // ends the pause (a tap on the mark ends it at once).
        s.ds_held_until = self.ds_held_until;
        // Clipboard history is the user's data, not session state.
        s.clips = self.clips.reincarnate();
        s
    }

    /// Swap in a new validated configuration. Pointers are cancelled because
    /// their keys may no longer exist.
    pub fn set_config(&mut self, cfg: Config) -> Vec<Effect> {
        let mut fx = self.cancel_all();
        self.bounds_gen = self.bounds_gen.wrapping_add(1);
        let was_private = self.is_private();
        let languages_changed =
            cfg.language != self.cfg.language || cfg.languages != self.cfg.languages;
        let keyboard_changed = cfg.kana_flick != self.cfg.kana_flick;
        if languages_changed
            || cfg.share_dictionary != self.cfg.share_dictionary
            || cfg.android_dictionary != self.cfg.android_dictionary
            || cfg.learn_words != self.cfg.learn_words
        {
            self.cancel_sharing();
        }
        if languages_changed || (keyboard_changed && self.language.layout() == "ja") {
            self.finalize_composition(&mut fx);
            self.kana_abc = false;
        }
        if languages_changed {
            self.language = LangMode::initial(&cfg);
            self.edit.reset_language();
        }
        let style_changed = self.cfg.writing_style != cfg.writing_style;
        let packs_changed = cfg.word_packs != self.cfg.word_packs;
        if packs_changed {
            self.edit.reset_suggestion_order();
        }
        let correction_changed = self.cfg.arrangement != cfg.arrangement
            || style_changed
            || languages_changed
            || packs_changed
            || cfg.android_dictionary != self.cfg.android_dictionary
            || cfg.autocorrect != self.cfg.autocorrect
            || cfg.fast_taps != self.cfg.fast_taps;
        if correction_changed {
            self.reset_speed();
        }
        if cfg.voice.engine != self.cfg.voice.engine {
            self.voice_cancel_internal(&mut fx);
        }
        if languages_changed
            || keyboard_changed
            || self.cfg.arrangement != cfg.arrangement
            || self.cfg.number_row != cfg.number_row
            || self.cfg.shortcuts != cfg.shortcuts
        {
            let code = self.language.layout();
            self.layers =
                crate::layouts::configured_for(&cfg, self.layers_mode == Mode::Split, code);
            self.latched_layer = 0;
        }
        if !cfg.android_dictionary {
            self.dictionary = None;
            self.stop_shortcuts();
        }
        self.clipboard_config(&cfg, &mut fx);
        self.cfg = cfg;
        if style_changed || languages_changed {
            self.edit.last_space = None;
            self.refresh_sentence_shift(&mut fx);
        }
        self.privacy_transition(was_private, &mut fx);
        if !self.cfg.voice.enabled {
            self.voice_forget(&mut fx);
        }

        self.relayout(&mut fx);
        if correction_changed {
            self.refresh_suggestions(&mut fx);
        }
        self.ds_config_changed();
        fx.push(Effect::Redraw { layout: true });
        self.push_status(&mut fx);
        fx
    }

    // ---- content -----------------------------------------------------------

    /// Code (web addresses, terminals, filters): no auto-correct and no
    /// learning; prose everywhere else. Field metadata is only a hint.
    pub fn content_profile(&self) -> &'static str {
        match self.editor.as_ref().map(|e| e.profile.kind) {
            Some(
                EditorKind::Uri
                | EditorKind::Raw
                | EditorKind::Address
                | EditorKind::Email
                | EditorKind::Url,
            ) => "code",
            _ => "prose",
        }
    }

    /// The window as the dataset describes it: narrow below the split width.
    fn window_profile(&self) -> &'static str {
        match self.bounds {
            Some(b) if b.width_px as f32 / b.density.max(0.1) >= layout::SPLIT_WIDTH_DP => "wide",
            _ => "narrow",
        }
    }

    /// A local "never correct" rule also vetoes an Android shortcut.
    pub fn set_never_correct(
        &mut self,
        rules: std::sync::Arc<std::collections::BTreeSet<String>>,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.never_correct != rules {
            self.never_correct = rules;
            if self.android_words().is_some() {
                self.refresh_dictionary(&mut fx);
            }
        }
        fx
    }

    /// The personal vocabulary's suppressed words as published by the host,
    /// after it applied every queued edit up to `applied_seq`. This
    /// session's own edits queued later (or not yet queued) stay applied on
    /// top: a publication never erases a newer local suppression. When the
    /// effective set changes, shown and pending candidates are retired.
    pub fn apply_suppression_snapshot(
        &mut self,
        words: impl IntoIterator<Item = String>,
        applied_seq: u64,
    ) -> Vec<Effect> {
        self.suppressed_published = words.into_iter().map(|w| w.to_lowercase()).collect();
        self.suppression_unacked
            .retain(|(seq, _)| seq.is_none_or(|s| s > applied_seq));
        let mut fx = Vec::new();
        if self.recompute_suppressed() {
            self.retire_suppressed(&mut fx);
        }
        fx
    }

    /// The host queued the ops returned by `take_vocab_ops`, in order, with
    /// these sequence numbers.
    pub fn vocab_ops_queued(&mut self, queued: &[(u64, VocabOp)]) {
        let mut seqs = queued
            .iter()
            .filter(|(_, op)| affects_suppression(op))
            .map(|(s, _)| *s);
        for (seq, _) in self
            .suppression_unacked
            .iter_mut()
            .filter(|(s, _)| s.is_none())
        {
            match seqs.next() {
                Some(s) => *seq = Some(s),
                None => break,
            }
        }
    }

    pub(super) fn push_vocab_op(&mut self, op: VocabOp) {
        if affects_suppression(&op) {
            apply_suppression(&mut self.suppressed, &op);
            self.suppression_unacked.push((None, op.clone()));
        }
        self.vocab_ops.push(op);
    }

    /// Published set + unacknowledged local edits; true if it changed.
    fn recompute_suppressed(&mut self) -> bool {
        let mut s = self.suppressed_published.clone();
        for (_, op) in &self.suppression_unacked {
            apply_suppression(&mut s, op);
        }
        let changed = s != self.suppressed;
        self.suppressed = s;
        changed
    }

    /// Suppressed under either apostrophe: entries keep the apostrophe
    /// they were saved with (`don’t`), the engine offers `don't`.
    pub(super) fn is_suppressed(&self, text: &str) -> bool {
        !self.suppressed.is_empty()
            && text.split(' ').any(|word| {
                let w = word.to_lowercase();
                self.suppressed.contains(&w)
                    || self.suppressed.contains(&w.replace('’', "'"))
                    || self.suppressed.contains(&w.replace('\'', "’"))
            })
    }

    pub fn take_vocab_ops(&mut self) -> Vec<VocabOp> {
        std::mem::take(&mut self.vocab_ops)
    }

    // ---- effective settings ------------------------------------------------

    fn switch_language(&mut self, next: LangMode, fx: &mut Vec<Effect>) {
        if self.language.name() == next.name() {
            return;
        }
        self.cancel_sharing();
        fx.extend(self.cancel_all());
        let layout_changed = self.language.layout() != next.layout();
        if layout_changed {
            self.finalize_composition(fx);
            self.bounds_gen = self.bounds_gen.wrapping_add(1);
            self.layers = crate::layouts::configured_for(
                &self.cfg,
                self.layers_mode == Mode::Split,
                next.layout(),
            );
        }
        // Choosing a keyboard also leaves symbols and navigation.
        self.latched_layer = 0;
        self.kana_abc = false;
        self.language = next;
        self.refresh_sentence_shift(fx);
        if layout_changed {
            self.relayout(fx);
        }
        self.edit.reset_language();
        self.refresh_suggestions(fx);
        self.ds_policy();
        fx.push(Effect::Redraw { layout: true });
        self.push_status(fx);
    }

    pub fn lang_mode(&self) -> LangMode {
        self.language.clone()
    }

    /// Private: manual mode, app incognito request, or a password field.
    pub fn is_private(&self) -> bool {
        self.private_override
            || self
                .editor
                .as_ref()
                .is_some_and(|e| e.profile.private || e.profile.kind == EditorKind::Password)
    }

    fn haptic(&self, kind: HapticKind) -> Option<Effect> {
        let percent = match kind {
            HapticKind::Release if !self.cfg.release_tick => return None,
            HapticKind::Hold | HapticKind::Tick if !self.cfg.gesture_ticks => return None,
            _ if self.cfg.vibration_style == crate::config::Vibration::Off => 0,
            _ => self.cfg.haptics,
        };
        let sound = self.cfg.key_sound && kind == HapticKind::Press;
        (percent != 0 || sound).then_some(Effect::Haptic {
            kind,
            strength: percent,
            style: self.cfg.vibration_style,
            sound,
        })
    }

    fn gifs_available(&self) -> bool {
        self.cfg.gif_search
            && !self.is_private()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.profile.kind == EditorKind::Text)
    }

    fn status(&self) -> Status {
        let language = self.language.name();
        let private = self.is_private();
        Status {
            language,
            private,
            voice: self.voice.state_name(),
            voice_available: self.cfg.voice.enabled && !private,
            content_profile: self.content_profile(),
            split: self.layers_mode == Mode::Split,
            toolbar: crate::toolbar::ToolState {
                language,
                multiple_languages: self.cfg.languages.len() > 1,
                private,
                gifs: self.gifs_available(),
                can_undo: self.can_undo(),
                can_redo: self.can_redo(),
                text_edit: self.layers[self.active_layer()].id == "nav",
            },
            dataset: self.dataset_state(),
            dataset_until: self.ds_held_until,
            copied: self.copied(),
        }
    }

    /// Only when something visible changed; `start_input` forces a resend
    /// because the host may have recreated its views.
    fn push_status(&mut self, fx: &mut Vec<Effect>) {
        let status = self.status();
        if self.last_status.as_ref() != Some(&status) {
            self.last_status = Some(status.clone());
            fx.push(Effect::Status { status });
        }
    }

    /// Called after anything that can change the effective privacy policy
    /// (editor profile, configuration, the private toggle). Becoming private
    /// stops disclosure paths before anything else happens: voice (recording,
    /// queued or in-flight upload, review) is cancelled.
    fn privacy_transition(&mut self, was_private: bool, fx: &mut Vec<Effect>) {
        if self.is_private() != was_private {
            self.cancel_sharing();
            self.stop_shortcuts();
            self.reset_speed();
        }
        if self.is_private() && !was_private {
            self.voice_cancel_internal(fx);
        }
    }

    // ---- geometry -------------------------------------------------------

    pub(crate) fn kana_flick(&self) -> bool {
        self.cfg.kana_flick && self.language.layout() == "ja" && self.conversion_field()
    }

    pub fn active_layer(&self) -> usize {
        if self.latched_layer == 0 && self.cfg.kana_flick {
            if self.kana_abc {
                return self.layer_index("abc").unwrap_or(0);
            }
            if self.kana_flick() {
                return self.layer_index("kana").unwrap_or(0);
            }
        }
        self.latched_layer
    }

    pub(crate) fn enter_searches(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|ed| ed.profile.search && ed.profile.enter_action == EnterAction::Standard)
            && self.meta() == 0
    }

    pub(crate) fn emoji_search(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|ed| ed.profile.kind == EditorKind::EmojiSearch)
    }

    pub fn desired_height(&self, density: f32) -> u32 {
        self.height_for_width(self.bounds.map_or(0, |b| b.width_px), density)
    }

    /// Measure for the incoming width, before Android supplies the new bounds.
    /// Both arrangements have the same number of rows on each layer.
    pub fn height_for_width(&self, width_px: u32, density: f32) -> u32 {
        let rows = self.rows_for(self.split_at(width_px, density));
        // Size for the tallest layer so switching layers never resizes the window.
        self.layers
            .iter()
            .map(|l| (rows.height_dp(l) * density).round() as u32)
            .max()
            .unwrap_or(0)
    }

    /// Android's smallest screen width and orientation, which choose the rows.
    pub fn set_screen(&mut self, screen: Screen) {
        self.screen = Some(screen);
    }

    /// The rows for this screen, size, number row and arrangement.
    fn rows(&self) -> Rows {
        self.rows_for(self.layers_mode == Mode::Split)
    }

    fn rows_for(&self, split: bool) -> Rows {
        let screen = self.screen.unwrap_or(Screen {
            smallest_width_dp: self
                .bounds
                .map_or(411.0, |b| b.width_px as f32 / b.density.max(0.1)),
            landscape: false,
        });
        Rows::new(screen, self.cfg.keyboard_height, self.cfg.number_row, split)
    }

    pub fn set_bounds(&mut self, bounds: Bounds) -> Vec<Effect> {
        // Resizing (rotation, fold/unfold, split-screen) mid-gesture must not
        // leave keys held against geometry that no longer exists.
        let mut fx = self.cancel_all();
        self.bounds = Some(bounds);
        self.bounds_gen = self.bounds_gen.wrapping_add(1);
        self.relayout(&mut fx);
        self.ds_release_idle();
        self.ds_policy(); // the window may have changed
        self.push_status(&mut fx);
        fx.push(Effect::Redraw { layout: true });
        fx
    }

    /// Space above the key surface (the strips) a hold menu may overlay.
    pub fn set_overlay_above(&mut self, px: u32) {
        self.overlay_above = px;
    }

    pub fn bounds_generation(&self) -> u32 {
        self.bounds_gen
    }

    pub fn mode(&self) -> Option<Mode> {
        self.bounds.map(|_| self.layers_mode)
    }

    fn split_at(&self, width_px: u32, density: f32) -> bool {
        self.cfg.wide_layout == WideLayout::Split
            && layout::can_split(width_px as f32 / density, self.screen)
    }

    fn relayout(&mut self, fx: &mut Vec<Effect>) {
        self.sync_mode_layers(fx);
        self.typing_keys = self.build_typing_keys();
        self.typing_grid = self
            .typing_keys
            .as_deref()
            .and_then(|k| crate::typing::KeyGrid::from_keys(k))
            .map(std::sync::Arc::new);
        self.update_plane();
        let layer = self.active_layer();
        self.geom_layer = layer;
        self.geom = match (&self.bounds, self.mode()) {
            (Some(b), Some(mode)) => {
                layout::layout_layer(layer, &self.layers[layer], b, &self.rows(), mode)
            }
            _ => Vec::new(),
        };
    }

    /// The display mode's arrangement: when the effective mode changed
    /// (resize across the split width, or the split setting) its layers
    /// replace the old ones.
    /// Keys still held, hold menus and layer holds belong to the old
    /// arrangement and are cancelled untyped; the latched layer is kept by
    /// its id when the new arrangement has it; touch points recorded on
    /// the old keys and results computed with them are dropped.
    fn sync_mode_layers(&mut self, fx: &mut Vec<Effect>) {
        let mode = if self
            .bounds
            .is_some_and(|b| self.split_at(b.width_px, b.density))
        {
            Mode::Split
        } else {
            Mode::Compact
        };
        if mode == self.layers_mode {
            return;
        }
        // The new arrangement first, so that the cancellation below (which
        // lays out again) finds the mode current and does not re-enter this
        // transition.
        let latched_id = self.layers.get(self.latched_layer).map(|l| l.id.clone());
        self.layers =
            crate::layouts::configured_for(&self.cfg, mode == Mode::Split, self.language.layout());
        self.layers_mode = mode;
        self.latched_layer = latched_id
            .and_then(|id| self.layers.iter().position(|l| l.id == id))
            .unwrap_or(0);
        self.geom_layer = self.latched_layer.min(self.layers.len().saturating_sub(1));
        // Held keys, held layers and an open hold menu belong to the old
        // arrangement: released untyped; their timer cancellations and
        // redraws go to the host.
        fx.extend(self.cancel_all());
        if let Some(c) = self.editor.as_mut().and_then(|e| e.composing.as_mut()) {
            c.touches.clear();
            c.fast = Default::default();
        }
        // Suggestions shown or computed for the old keys: the strip is
        // retired (a new, empty one reaches the host), pending results are
        // dropped, and the composing word is predicted again.
        self.edit.invalidate_prediction();
        self.clear_strip(fx);
        if let Some(t) = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .map(|c| c.text.clone())
        {
            self.request_suggestions(&t, fx);
        }
    }

    fn set_layer_state(&mut self, fx: &mut Vec<Effect>) {
        if self.active_layer() != self.geom_layer {
            // A menu belongs to a key of the layer it opened on (another
            // finger released or latched a layer): closed untyped.
            self.close_popup(fx);
            self.relayout(fx);
            fx.push(Effect::Redraw { layout: true });
        }
    }

    pub fn geometry(&self) -> &[KeyGeom] {
        &self.geom
    }

    /// The base (letters) layer in the current mode as the typing core
    /// reads taps: a key typing one character has that (lowercase)
    /// character, space 32, other keys a negative code.
    #[expect(
        clippy::unwrap_used,
        reason = "Both branches first check that the text contains exactly one Unicode scalar"
    )]
    fn build_typing_keys(&self) -> Option<std::sync::Arc<Vec<crate::typing::Key>>> {
        let b = self.bounds.as_ref()?;
        let mode = self.mode()?;
        let base = self.layers.first()?;
        let geom = layout::layout_layer(0, base, b, &self.rows(), mode);
        // One key per character (the typing core keys a character to one
        // key): the first in the arrangement; touches on a duplicate are
        // mapped onto it (`typing_touch`).
        let mut seen = std::collections::HashSet::new();
        let keys = geom
            .iter()
            .filter_map(|g| {
                let code = match &base.rows[g.row][g.col].tap {
                    Action::Text(t) if t.chars().count() == 1 => {
                        let c = t.chars().next().unwrap();
                        let c = c.to_lowercase().next().unwrap_or(c);
                        if !seen.insert(c) {
                            return None;
                        }
                        c as i32
                    }
                    Action::Space => 32,
                    _ => -1,
                };
                Some(crate::typing::Key {
                    code,
                    x: g.rect.x.round() as i32,
                    y: g.rect.y.round() as i32,
                    w: g.rect.w.round() as i32,
                    h: g.rect.h.round() as i32,
                })
            })
            .collect();
        Some(std::sync::Arc::new(keys))
    }

    /// Where a tap at `at` on key `key_id` is for the typing core: on the
    /// letters layer, a key typing the same character as an earlier key of
    /// the arrangement (a duplicate G on the other split half) maps the
    /// point to the same relative position on that key, which the core's
    /// key grid knows; otherwise `at` itself.
    pub(super) fn typing_touch(&self, key_id: u32, at: (f32, f32)) -> (f32, f32) {
        let (Some(g), Some(keys)) = (
            self.geom.iter().find(|g| g.id == key_id),
            self.typing_keys.as_ref(),
        ) else {
            return at;
        };
        if self.geom_layer != 0 {
            return at;
        }
        let key = &self.layers[0].rows[g.row][g.col];
        let Action::Text(t) = &key.tap else {
            return at;
        };
        let mut cs = t.chars();
        let (Some(c), None) = (cs.next(), cs.next()) else {
            return at;
        };
        let code = c.to_lowercase().next().unwrap_or(c) as i32;
        let Some(k) = keys.iter().find(|k| k.code == code) else {
            return at;
        };
        let r = g.rect;
        if (k.x as f32 - r.x).abs() < 1.0 && (k.y as f32 - r.y).abs() < 1.0 {
            return at; // this is the key the typing core knows
        }
        let fx = if r.w > 0.0 { (at.0 - r.x) / r.w } else { 0.5 };
        let fy = if r.h > 0.0 { (at.1 - r.y) / r.h } else { 0.5 };
        (k.x as f32 + fx * k.w as f32, k.y as f32 + fy * k.h as f32)
    }

    /// Keycap gaps in px for the current geometry (drawing only), never
    /// more than half of the narrowest (shortest) cell.
    pub fn key_gaps_px(&self) -> (f32, f32) {
        let d = self.bounds.as_ref().map_or(1.0, |b| b.density);
        let min = |f: fn(&KeyGeom) -> f32| self.geom.iter().map(f).fold(f32::MAX, f32::min);
        (
            (layout::GAP_DP * d).min(min(|g| g.rect.w) / 2.0),
            (self.rows().gap * d).min(min(|g| g.rect.h) / 2.0),
        )
    }

    pub fn key_at(&self, x: f32, y: f32) -> Option<&KeyGeom> {
        let bounds = self.bounds.as_ref()?;
        if y < 0.0 || y >= bounds.height_px as f32 {
            return None;
        }
        layout::hit_test(&self.geom, x, y).map(|i| &self.geom[i])
    }

    /// The id of layer `i` of the arrangement in use.
    pub fn layer_id(&self, i: usize) -> Option<&str> {
        self.layers.get(i).map(|l| l.id.as_str())
    }

    pub fn resolved_key(&self, g: &KeyGeom) -> &layout::ResolvedKey {
        &self.layers[self.geom_layer].rows[g.row][g.col]
    }

    // ---- editor lifecycle ----------------------------------------------

    pub fn start_input(
        &mut self,
        profile: EditorProfile,
        sel_start: Utf16,
        sel_end: Utf16,
        before: Option<String>,
        after: Option<String>,
        restarting: bool,
    ) -> Vec<Effect> {
        let mut fx = self.cancel_all();
        let was_private = self.is_private();
        self.edit.invalidate_prediction();
        let same_field = restarting && self.editor.is_some();
        if !same_field || !matches!(profile.kind, EditorKind::Text | EditorKind::Address) {
            self.kana_abc = false;
        }
        if !same_field {
            self.instances += 1;
            self.edit.reset_field();
            self.learning().touch.begin_session();
            (self.kept, self.fix_learnable) = (None, None);
            if !std::mem::take(&mut self.keep_private_once) {
                self.private_override = false;
            }
        } else {
            self.edit.clear_history();
        }
        let before = if profile.kind == EditorKind::Password {
            None
        } else if before.is_none() && sel_start == Utf16(0) && sel_end == Utf16(0) {
            // Nothing can precede position 0.
            Some(String::new())
        } else {
            before
        };
        let after = if profile.kind == EditorKind::Password {
            None
        } else {
            after
        };
        self.editor = Some(Editor {
            profile,
            instance: self.instances,
            sel_start,
            sel_end,
            before,
            after,
            composing: None,
            expected: VecDeque::new(),
            cursor_relocated: false,
            key_edit_pending: false,
            tail: String::new(),
        });
        self.ds_field_started();
        self.sync_sentence_shift(&mut fx);
        // A sensitive or incognito editor never inherits voice work, even
        // work started for the previous (non-private) profile.
        if self.is_private() {
            self.voice_cancel_internal(&mut fx);
        } else {
            self.privacy_transition(was_private, &mut fx);
            if !same_field {
                self.voice_on_editor_gone(&mut fx);
            }
            // The draft follows the ordinary host. Interruption disables automatic
            // insertion; recovery may explicitly target a current safe field.
            self.voice_editor_changed(&mut fx);
        }
        if !restarting {
            self.latched_layer = 0;
            for m in &mut self.mods {
                if m.latch == Latch::OneShot {
                    m.latch = Latch::Off;
                }
            }
        }
        // Never leave the previous field's suggestions on screen; the host
        // may have recreated its views, so status is resent too.
        self.clear_strip(&mut fx);
        self.seed_language_context();
        // An empty field or a cursor after a word: next-word predictions.
        self.request_predictions(&mut fx);
        self.last_status = None;
        self.set_layer_state(&mut fx);
        fx.push(Effect::Redraw { layout: true });
        self.push_status(&mut fx);
        fx
    }

    /// The editor is going away. Ordinary finalization: a composing word is
    /// committed (with the configured suffix) while the connection is still
    /// usable. Recording stops and the microphone is released.
    pub fn finish_input(&mut self) -> Vec<Effect> {
        let mut fx = self.cancel_all();
        self.finalize_composition(&mut fx);
        self.learning().save_changed();
        self.ds_invalidate("finish_input", false);
        self.voice_on_editor_gone(&mut fx);
        self.edit.invalidate_prediction();
        self.editor = None;
        self.sync_sentence_shift(&mut fx);
        self.kana_abc = false;
        self.ds_policy();
        self.voice_editor_changed(&mut fx);
        self.clear_strip(&mut fx);
        fx
    }

    /// Keyboard window hidden: release the microphone and held keys.
    pub fn window_hidden(&mut self) -> Vec<Effect> {
        let mut fx = self.cancel_all();
        self.learning().save_changed();
        self.ds_release_idle();
        self.voice_on_editor_gone(&mut fx);
        fx
    }

    /// Selection/composition observation. Context is *not* read eagerly:
    /// acknowledgements of our own edits need nothing; external changes
    /// request one bounded read (`ReadContext`).
    pub fn update_selection(
        &mut self,
        sel_start: Utf16,
        sel_end: Utf16,
        composing: Option<(Utf16, Utf16)>,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(ed) = &mut self.editor else {
            return fx;
        };
        let observed = Expected {
            sel_start,
            sel_end,
            composing,
        };
        if let Some(pos) = ed.expected.iter().position(|e| *e == observed) {
            ed.expected.drain(..=pos);
            return fx;
        }
        if ed.sel_start == sel_start
            && ed.sel_end == sel_end
            && ed.composing.is_none()
            && composing.is_none()
            && ed.expected.is_empty()
        {
            return fx; // nothing changed from our point of view
        }
        self.stats.external_selection_changes += 1;
        self.language.reset_evidence();
        ed.cursor_relocated = (ed.sel_start != sel_start || ed.sel_end != sel_end)
            && sel_start == sel_end
            && !ed.key_edit_pending;
        ed.key_edit_pending = false;
        ed.expected.clear();
        ed.sel_start = sel_start;
        ed.sel_end = sel_end;
        let had_composing = ed.composing.take().is_some();
        let private = ed.profile.kind == EditorKind::Password;
        ed.before = None;
        ed.after = None;
        ed.tail.clear();
        self.sync_sentence_shift(&mut fx);
        if had_composing {
            // The user moved the cursor or the app changed the text: never
            // keep composing against a region we no longer own, and never
            // append the suffix to an abandoned composition.
            if composing.is_some() {
                fx.push(Effect::FinishComposing);
            }
            self.set_candidates(Vec::new(), None, &mut fx);
        }
        self.edit.invalidate_prediction();
        // The open word and the typing sequence end here (see dataset).
        self.ds_invalidate("external_change", true);
        // App-side edits invalidate keyboard-owned undo.
        self.edit.clear_history();
        if !private {
            fx.push(Effect::ReadContext);
        }
        self.push_status(&mut fx);
        fx
    }

    /// Result of `ReadContext`. Ignored if the selection moved meanwhile.
    pub fn provide_context(
        &mut self,
        sel_start: Utf16,
        sel_end: Utf16,
        before: Option<String>,
        after: Option<String>,
    ) -> Vec<Effect> {
        if let Some(ed) = &mut self.editor
            && ed.sel_start == sel_start
            && ed.sel_end == sel_end
            && ed.composing.is_none()
            && ed.profile.kind != EditorKind::Password
        {
            ed.before = before;
            ed.after = after;
            ed.tail.clear();
            // The cursor moved, the field was reopened or text was pasted:
            // predictions for the word at the new position.
            let mut fx = Vec::new();
            self.sync_sentence_shift(&mut fx);
            self.seed_language_context();
            self.request_predictions(&mut fx);
            return fx;
        }
        Vec::new()
    }

    /// Picker buttons delete in their target session without inheriting a
    /// keyboard chord. Alt+Backspace can delete an entire line in an app.
    pub fn toolbar_action(&mut self, name: &str, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset.set_clock(now_ms);
        if let Some(code) = name.strip_prefix("language:") {
            if let Some(next) = LangMode::select(&self.cfg, code)
                && next.name() != self.language.name()
            {
                self.ds_toolbar(&Action::Language);
                self.switch_language(next, &mut fx);
                self.dataset.end_cause();
                self.set_layer_state(&mut fx);
            }
            return fx;
        }
        match Action::parse(name) {
            Ok(a) => {
                self.ds_toolbar(&a);
                if a == Action::Backspace {
                    self.copied_edited(now_ms, &mut fx);
                    self.backspace(0, &mut fx);
                    self.consume_modifiers(&mut fx);
                } else {
                    self.perform(&a, now_ms, &mut fx);
                }
                self.dataset.end_cause();
            }
            Err(e) => fx.push(Effect::Notice { text: e }),
        }
        self.set_layer_state(&mut fx);
        fx.push(Effect::Redraw { layout: true });
        fx
    }

    pub fn timer(&mut self, token: u64, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset.set_clock(now_ms);
        self.ds_hold_expired(now_ms, &mut fx);
        let Some(purpose) = self.timers.remove(&token) else {
            return fx;
        };
        match purpose {
            p @ (TimerPurpose::Repeat(_) | TimerPurpose::Popup(_)) => {
                self.input_timer(p, token, now_ms, &mut fx)
            }
            TimerPurpose::PersistVocab => {
                self.persist_timer_fired();
                fx.push(Effect::PersistVocab);
            }
            TimerPurpose::Voice(ticket) => self.voice_deadline(ticket, &mut fx),
            TimerPurpose::DatasetHold => {} // ended above
            TimerPurpose::Copied(id) => self.copied_expired(id, &mut fx),
        }
        fx
    }

    fn layer_index(&self, name: &str) -> Option<usize> {
        self.layers.iter().position(|l| l.id == name)
    }

    fn schedule(&mut self, purpose: TimerPurpose, delay_ms: u32, fx: &mut Vec<Effect>) -> u64 {
        let token = self.next_token;
        self.next_token += 1;
        self.timers.insert(token, purpose);
        fx.push(Effect::ScheduleTimer { token, delay_ms });
        token
    }

    fn cancel_timer(&mut self, token: u64, fx: &mut Vec<Effect>) {
        if self.timers.remove(&token).is_some() {
            fx.push(Effect::CancelTimer { token });
        }
    }

    fn next_id(&mut self) -> u64 {
        let t = self.next_token;
        self.next_token += 1;
        t
    }

    // ---- modifiers ------------------------------------------------------

    fn mod_active(&self, m: Modifier) -> bool {
        self.mods[m.index()].active()
    }

    fn sentence_shift(&self) -> editing::SentenceShift {
        if self.edit.sentence_shift != editing::SentenceShift::Off
            && self.active_layer() == 0
            && !self.mod_active(Modifier::Ctrl)
            && !self.mod_active(Modifier::Alt)
        {
            self.edit.sentence_shift
        } else {
            editing::SentenceShift::Off
        }
    }

    pub(crate) fn shift_letters(&self) -> bool {
        self.mod_active(Modifier::Shift) || self.sentence_shift() == editing::SentenceShift::Ready
    }

    fn mod_locked(&self, m: Modifier) -> bool {
        self.mods[m.index()].latch == Latch::Locked
    }

    fn meta(&self) -> u32 {
        // Caps Lock changes letter casing, not editing chords (e.g. Shift+Del).
        // An explicitly held Shift still supplies Shift to app key events.
        let shift = &self.mods[Modifier::Shift.index()];
        Modifier::ALL
            .iter()
            .filter(|m| self.mod_active(**m))
            .filter(|m| {
                **m != Modifier::Shift || shift.latch != Latch::Locked || shift.held_by.is_some()
            })
            .map(|m| m.bit())
            .sum()
    }

    /// After a non-modifier action: one-shot modifiers clear, held ones are
    /// marked used so their release does not count as a tap.
    fn consume_modifiers(&mut self, fx: &mut Vec<Effect>) {
        let mut changed = false;
        for st in &mut self.mods {
            if st.held_by.is_some() {
                st.used_while_held = true;
            } else if st.latch == Latch::OneShot {
                st.latch = Latch::Off;
                changed = true;
            }
        }
        if changed {
            fx.push(Effect::Redraw { layout: true });
        }
    }

    pub fn modifier_state(&self, m: Modifier) -> u8 {
        let st = &self.mods[m.index()];
        match (st.latch, st.held_by) {
            (Latch::Locked, _) => 2,
            (_, Some(_)) | (Latch::OneShot, _) => 1,
            _ => 0,
        }
    }

    /// One tap owner for drawing, gestures and accessibility. Explicit manual
    /// Shift changes the number row; Caps Lock and Ctrl/Alt chords keep digits.
    pub fn tap_action(&self, key: &layout::ResolvedKey) -> Action {
        if self.modifier_state(Modifier::Shift) == 1
            && !self.mod_active(Modifier::Ctrl)
            && !self.mod_active(Modifier::Alt)
            && let Some(text) = &key.tap_shifted
        {
            return Action::Text(text.clone());
        }
        // The letters' comma key types the field's mark: @ in an e-mail
        // field, / in a URL field.
        if self.active_layer() == 0
            && key.alts.contains(&Action::Settings)
            && let Some(mark) = self.editor.as_ref().and_then(|e| e.profile.kind.comma())
        {
            return Action::Text(mark.into());
        }
        if let Action::Text(t) = &key.tap
            && matches!(t.as_str(), "," | "." | "!" | "?")
            && self.conversion_field()
            && matches!(
                self.layers[self.active_layer()].id.as_str(),
                "base" | "sym" | "sym2"
            )
        {
            return Action::Text(
                match t.as_str() {
                    "," if self.language.layout() == "ja" => "、",
                    "," => "，",
                    "." => "。",
                    "!" => "！",
                    _ => "？",
                }
                .into(),
            );
        }
        key.tap.clone()
    }

    /// Keys drawn pressed: under each finger, except one that is swiping.
    pub fn pressed_keys(&self) -> impl Iterator<Item = u32> + '_ {
        self.pointers
            .iter()
            .filter(|p| p.phase != input::Phase::Swiping)
            .map(|p| p.key_id)
    }

    // ---- actions --------------------------------------------------------

    fn perform(&mut self, action: &Action, now_ms: u64, fx: &mut Vec<Effect>) {
        match action {
            Action::Layer(name) => {
                if let Some(l) = self.layer_index(name) {
                    self.latched_layer = l;
                    self.set_layer_state(fx);
                }
                return;
            }
            Action::TextEdit => {
                // Toggle the text-editing layer (latched); every arrangement has it.
                if let Some(nav) = self.layer_index("nav") {
                    self.latched_layer = if self.latched_layer == nav { 0 } else { nav };
                    self.set_layer_state(fx);
                    self.push_status(fx);
                }
                return;
            }
            Action::Settings => {
                return fx.push(Effect::OpenSettings {
                    page: String::new(),
                });
            }
            Action::SwitchIme => return fx.push(Effect::SwitchIme),
            Action::Gif => {
                if self.gifs_available() {
                    fx.extend(self.cancel_all());
                    self.finalize_composition(fx);
                    fx.push(Effect::ShowPanel {
                        panel: "gif".into(),
                        clipboard: None,
                    });
                }
                return;
            }
            Action::Emoji => {
                return fx.push(Effect::ShowPanel {
                    panel: "emoji".into(),
                    clipboard: None,
                });
            }
            Action::Clipboard => {
                self.prune_clips(now_ms, fx);
                return fx.push(self.clipboard_view(now_ms));
            }
            Action::Voice => return self.voice_toggle(fx),
            Action::VoiceStop => return self.voice_stop_action(fx),
            Action::KanaToggle => {
                if self.latched_layer == 0 && (self.kana_abc || self.kana_flick()) {
                    fx.extend(self.cancel_all());
                    self.finalize_composition(fx);
                    self.kana_abc = !self.kana_abc;
                    self.bounds_gen = self.bounds_gen.wrapping_add(1);
                    self.edit.invalidate_prediction();
                    self.consume_modifiers(fx);
                    self.set_layer_state(fx);
                    self.refresh_suggestions(fx);
                    self.push_status(fx);
                }
                return;
            }
            Action::Language => {
                if self.cfg.languages.len() < 2 {
                    return fx.push(Effect::OpenSettings {
                        page: "languages".into(),
                    });
                }
                return self.switch_language(self.language.next(&self.cfg), fx);
            }
            Action::Private => {
                let was_private = self.is_private();
                self.private_override = !self.private_override;
                self.privacy_transition(was_private, fx);
                self.ds_policy();
                self.swipe_cancel(fx);
                if self.dictionary.is_some() {
                    self.refresh_dictionary(fx);
                }
                fx.push(Effect::Notice {
                    text: if self.is_private() {
                        "Private mode on. Learning and dictation are off."
                    } else {
                        "Private mode off"
                    }
                    .into(),
                });
                return self.push_status(fx);
            }
            _ => {}
        }
        let meta = self.meta();
        if !self.copied_action(action, meta, now_ms, fx) {
            return;
        }
        let ctrl_or_alt = meta & (Modifier::Ctrl.bit() | Modifier::Alt.bit()) != 0;
        match action {
            Action::Text(t) => {
                if let Some(c) = single_ascii_alnum(t).filter(|_| ctrl_or_alt) {
                    self.finalize_composition(fx);
                    self.key_event(NamedKey::Char(c), meta, fx);
                } else {
                    let t = if self.shift_letters() {
                        crate::typing::orthography::shifted(self.language.layout(), t)
                    } else {
                        t.clone()
                    };
                    self.type_text(&t, now_ms, fx);
                }
            }
            Action::Space => {
                let shift = &self.mods[Modifier::Shift.index()];
                let select = !ctrl_or_alt
                    && shift.latch == Latch::OneShot
                    && shift.held_by.is_none()
                    && self
                        .editor
                        .as_ref()
                        .is_some_and(|ed| ed.cursor_relocated && ed.sel_start == ed.sel_end);
                if select {
                    self.select_word(fx);
                } else if ctrl_or_alt {
                    self.finalize_composition(fx);
                    self.insert(" ", Origin::Typing, fx);
                } else if self.converting() {
                    self.convert(fx);
                } else if !self.space_period(now_ms, fx) {
                    self.type_text(" ", now_ms, fx);
                    self.edit.last_space = self.editor.as_ref().map(|e| (now_ms, e.sel_start));
                }
            }
            Action::Backspace if self.emoji_search() => fx.push(Effect::AppBackspace),
            Action::Backspace => self.backspace(meta, fx),
            Action::Delete => {
                self.finalize_composition(fx);
                self.key_event(NamedKey::ForwardDel, meta, fx);
            }
            Action::Enter => self.enter(meta, fx),
            Action::Key(k) => {
                self.finalize_composition(fx);
                self.key_event(*k, meta, fx);
            }
            Action::WordLeft | Action::WordRight => {
                self.finalize_composition(fx);
                let k = if *action == Action::WordLeft {
                    NamedKey::Left
                } else {
                    NamedKey::Right
                };
                self.key_event(k, meta | Modifier::Ctrl.bit(), fx);
            }
            Action::SelectWord => self.select_word(fx),
            Action::Context(c) => {
                self.finalize_composition(fx);
                if let Some(ed) = &mut self.editor {
                    if *c != crate::action::ContextAction::Copy {
                        ed.cursor_relocated = false;
                        ed.key_edit_pending = true;
                    }
                    ed.expected.clear();
                }
                self.edit.clear_history();
                self.ds_edit(crate::dataset::EditOp::Context {
                    action: match c {
                        crate::action::ContextAction::SelectAll => "select_all",
                        crate::action::ContextAction::Cut => "cut",
                        crate::action::ContextAction::Copy => "copy",
                        crate::action::ContextAction::Paste => "paste",
                    }
                    .into(),
                });
                // The editor's own paste; only a raw editor (a terminal) has
                // none and needs the host's.
                let raw = self.editor.as_ref().map(|e| e.profile.kind) == Some(EditorKind::Raw);
                fx.push(if *c == crate::action::ContextAction::Paste && raw {
                    Effect::Paste
                } else {
                    Effect::Context { action: *c }
                });
            }
            Action::Undo => self.undo(fx),
            Action::Redo => self.redo(fx),
            _ => unreachable!("handled above"),
        }
        self.consume_modifiers(fx);
    }

    fn copied_action(
        &mut self,
        action: &Action,
        meta: u32,
        now_ms: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let paste = matches!(action, Action::Context(crate::action::ContextAction::Paste))
            || meta & Modifier::Ctrl.bit() != 0
                && matches!(action, Action::Text(t) if t.eq_ignore_ascii_case("v"));
        if paste && self.clips_locked() {
            self.consume_modifiers(fx);
            fx.push(Effect::Notice {
                text: "Unlock to paste.".into(),
            });
            return false;
        }
        if paste {
            self.copied_passed(fx);
        } else {
            self.copied_edited(now_ms, fx);
        }
        true
    }

    fn key_event(&mut self, key: NamedKey, meta: u32, fx: &mut Vec<Effect>) {
        self.key_event_removing(key, meta, None, fx);
    }

    /// `removed`: what a backspace key event deletes, when it is text this
    /// keyboard typed and recorded (see `dataset`).
    pub(super) fn key_event_removing(
        &mut self,
        key: NamedKey,
        meta: u32,
        removed: Option<String>,
        fx: &mut Vec<Effect>,
    ) {
        fx.push(Effect::key(key, meta));
        self.ds_edit(crate::dataset::EditOp::Key {
            key: key.wire_name(),
            meta,
            removed,
        });
        self.after_key(matches!(
            key,
            NamedKey::Left
                | NamedKey::Right
                | NamedKey::Up
                | NamedKey::Down
                | NamedKey::Home
                | NamedKey::End
                | NamedKey::PageUp
                | NamedKey::PageDown
        ));
    }

    fn after_key(&mut self, navigation: bool) {
        if let Some(ed) = &mut self.editor {
            ed.cursor_relocated = false;
            ed.key_edit_pending = !navigation;
            ed.expected.clear();
        }
        // Key events change the document in ways we do not mirror.
        self.edit.clear_history();
    }

    pub fn pending_timers(&self) -> usize {
        self.timers.len()
    }
}

fn single_ascii_alnum(t: &str) -> Option<char> {
    let mut chars = t.chars();
    let c = chars.next()?;
    (chars.next().is_none() && c.is_ascii_alphanumeric()).then(|| c.to_ascii_lowercase())
}
