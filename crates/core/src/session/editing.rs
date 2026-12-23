//! The editing pipeline. Every change the keyboard makes to the document —
//! typing, auto-correction, candidate picks, voice, clipboard, emoji,
//! undo — goes through here and is recorded as a
//! transaction that keyboard-owned undo can reverse *only* if the editor
//! still shows exactly what we inserted.

use super::{Composing, EditorKind, Expected, MAX_EXPECTED, Session, TimerPurpose};
use crate::action::{Modifier, NamedKey};
use crate::config::WritingStyle;
use crate::effect::{CandidateItem, Effect};
use crate::predict::dictionary::Dictionary;
use crate::predict::personal::VocabOp;
use crate::predict::{Kind, LangMode, Prediction, policy};
use crate::text::{self, Utf16};
use crate::typing::NOT_A_COORDINATE;
use crate::typing::adaptive::{End, FastTaps};
use std::sync::Arc;

/// Bound on the mirrored text before the cursor (our own insertions extend
/// the 64-unit context read from the app).
const MIRROR_UTF16: u32 = 4096;
const MAX_UNDO: usize = 50;
const MAX_SHOWN: usize = 5;
const PERSIST_DELAY_MS: u32 = 2000;
const DOUBLE_SPACE_MS: u64 = 950;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Typing,
    Correction,
    Shortcut,
    Candidate,
    Voice,
    Clipboard,
    Gif,
    Emoji,
    Delete,
}

/// A copy of keyboard-owned undo/redo (see `EditState::history`).
#[derive(Clone, Debug)]
pub(super) struct History {
    undo: Vec<Txn>,
    redo: Vec<Txn>,
}

#[derive(PartialEq, Eq)]
enum Replay {
    Undo,
    Redo,
    RevertCorrection,
}

#[derive(Clone, Debug)]
struct PartialPick {
    code: &'static str,
    /// Physical keys for the whole reading. Redo reopens just the tail.
    raw: String,
    split: usize,
}

#[derive(Clone, Debug)]
struct Txn {
    instance: u64,
    /// Cursor position right after the transaction.
    at_end: Utf16,
    inserted: String,
    /// Text that replaces `inserted` when undone.
    restore: String,
    origin: Origin,
    partial: Option<Box<PartialPick>>,
    /// For auto-corrections: the word the user typed.
    typed: Option<String>,
    /// Passive evidence belongs to this commit; undo cancels it.
    observed: Option<String>,
    speed: f32,
    /// The dataset word this transaction committed (see `dataset`).
    word: Option<crate::dataset::WordRef>,
    /// `restore` is text this keyboard typed and the dataset recorded, in
    /// this recording span: it may be restated when undone in that span
    /// only. None when it may be the app's or was never recorded.
    restore_recorded: Option<crate::dataset::Recorded>,
}

impl Txn {
    fn new(instance: u64, at_end: Utf16, inserted: String, restore: String, origin: Origin) -> Txn {
        Txn {
            instance,
            at_end,
            inserted,
            restore,
            origin,
            partial: None,
            typed: None,
            observed: None,
            speed: 0.0,
            word: None,
            restore_recorded: None,
        }
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) enum SentenceShift {
    #[default]
    Off,
    /// Only a swipe supplies a space here. Taps still type example.com.
    AfterMark,
    Ready,
    /// Shift was tapped to start the sentence at this offset in lowercase.
    Dismissed(Utf16),
}

#[derive(Default)]
pub(super) struct EditState {
    undo: Vec<Txn>,
    redo: Vec<Txn>,
    pending_suggest: Option<(u64, String)>,
    /// What the pending request knows besides the typed word (captured when
    /// it was made: context, touches, keyboard, shift).
    pending_context: Option<SuggestContext>,
    /// Where the shown next-word predictions apply: the cursor and the text
    /// before it when they were requested. A pick inserts only there.
    shown_anchor: Option<(Utf16, String)>,
    /// The pending request's token is code-like: no auto-correct offered.
    pending_protected: bool,
    prediction: Option<Prediction>,
    /// The word the last space finished, for the next word's request: the
    /// typing core may revise it or join it to that word (the worker
    /// checks that the text before the next word is still what the space
    /// left).
    finished: Option<std::sync::Arc<crate::typing::query::Finished>>,
    shown: Vec<CandidateItem>,
    shown_autocorrect: Option<usize>,
    conversion_keys_visible: bool,
    pub(super) sentence_shift: SentenceShift,
    /// The last strip laid out from a result (the steady strip keeps its
    /// words in their slots for the same word).
    laid_out: Vec<CandidateItem>,
    /// Id of the shown list (changes with it); picks name the strip they saw.
    strip: u64,
    /// Corrections the user reverted (lowercase typed words), this session.
    rejected: Vec<String>,
    persist_scheduled: bool,
    /// A host which rejected region adoption is not retried in this field.
    resume_blocked: bool,
    /// Pre-edit selection of the guarded edit in flight (see `apply_txn`).
    pub(super) guard: Option<Guard>,
    /// When the space key last typed a space, and the cursor after it.
    pub(super) last_space: Option<(u64, Utf16)>,
    last_tap: Option<u64>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Guard {
    pub(super) sel: (Utf16, Utf16),
    resume: bool,
}

impl EditState {
    /// Only preserve a suggestion's slot while the user keeps the same priorities.
    pub(super) fn reset_suggestion_order(&mut self) {
        self.laid_out.clear();
    }

    /// New field: history, predictions and per-field rejections reset. The
    /// caller must also clear the host's candidate strip (see `clear_strip`).
    pub(super) fn reset_field(&mut self) {
        self.clear_history();
        self.reset_language();
        self.shown.clear();
        self.rejected.clear();
        self.laid_out.clear();
        self.resume_blocked = false;
        self.guard = None;
    }

    /// The new model may read the context, but must not revise the old keyboard's last word.
    pub(super) fn reset_language(&mut self) {
        self.invalidate_prediction();
        self.finished = None;
        self.last_space = None;
    }

    pub(super) fn clear_history(&mut self) {
        self.last_tap = None;
        self.undo.clear();
        self.redo.clear();
    }

    /// Undo and redo as they are now, to put back if an edit never applied.
    pub(super) fn history(&self) -> History {
        History {
            undo: self.undo.clone(),
            redo: self.redo.clone(),
        }
    }

    pub(super) fn restore_history(&mut self, h: History) {
        self.undo = h.undo;
        self.redo = h.redo;
    }

    pub(super) fn invalidate_prediction(&mut self) {
        self.pending_suggest = None;
        self.pending_context = None;
        self.prediction = None;
    }
}

/// Parameters for a worker-thread prediction (see `Session::suggestion_query`).
#[derive(Clone, Debug)]
pub struct SuggestQuery {
    pub dictionary: Option<Arc<Dictionary>>,
    /// The composing word; empty: next-word predictions.
    pub typed: String,
    pub word_packs: Vec<String>,
    pub mode: LangMode,
    pub allow_autocorrect: bool,
    pub rejected: Vec<String>,
    pub extra: SuggestContext,
}

/// The typing core's inputs beyond the typed word, from the editor text
/// before the word (bounded, as read from the app and mirrored since).
#[derive(Clone, Debug, Default)]
pub struct SuggestContext {
    /// Keys behind the displayed kana or Pinyin. Only for conversion fields.
    pub(crate) conversion_keys: Option<crate::typing::conversion::Input>,
    /// Per code point of the typed word; empty when unknown.
    pub touches: Vec<(i32, i32)>,
    pub fast: FastTaps,
    /// Next-word predictions: the cursor and the text before it they were
    /// requested for (a result or pick for another position is stale).
    pub anchor: Option<(Utf16, String)>,
    /// Next words take a capital (a sentence's start, or shift).
    pub capitalize: bool,
    /// A prefix containing digits cannot reliably convey Caps Lock.
    pub(crate) caps_locked: bool,
    /// The text before the word (before the cursor for next words), as
    /// mirrored; `None` when unknown.
    pub before: Option<String>,
    /// The letter keys the touches were made on.
    pub grid: Option<std::sync::Arc<crate::typing::KeyGrid>>,
    /// `grid` with adaptive touch's centres, once they are in use.
    pub personal: Option<std::sync::Arc<crate::typing::KeyGrid>>,
    /// The word the last space finished (see `EditState::finished`).
    pub previous: Option<std::sync::Arc<crate::typing::query::Finished>>,
}

pub(super) fn trim_front(s: &mut String) {
    let excess = Utf16::of(s).0.saturating_sub(MIRROR_UTF16);
    if excess > 0 {
        let mut n = 0;
        let cut = s.char_indices().find(|(_, c)| {
            n += c.len_utf16() as u32;
            n > excess
        });
        if let Some((i, _)) = cut {
            *s = s[i..].to_string();
        }
    }
}

/// Bound on the keyboard-typed tail kept while the app gives no context.
const MAX_TAIL_CHARS: usize = 256;

impl super::Editor {
    /// Opening quotes and spaces can change without moving the sentence
    /// boundary. A newline, including one removed by Backspace, moves it.
    pub(super) fn sentence_anchor(&self) -> Option<Utf16> {
        if self.sel_start != self.sel_end || self.composing.is_some() {
            return None;
        }
        let before = self.before.as_deref()?;
        let base = before
            .trim_end_matches(|c: char| OPENERS.contains(&c) || (c.is_whitespace() && c != '\n'));
        Some(
            self.sel_start
                .saturating_sub(Utf16::of(&before[base.len()..])),
        )
    }

    /// `t` went in at the cursor: the mirrored text before it, or the tail.
    pub(super) fn append(&mut self, t: &str) {
        match &mut self.before {
            Some(b) => {
                b.push_str(t);
                trim_front(b);
            }
            None => push_tail(&mut self.tail, t),
        }
    }

    /// `gone` before the cursor (`typed` in the tail) became `text`.
    fn replace_end(&mut self, gone: &str, typed: &str, text: &str) {
        if let Some(b) = &mut self.before {
            if b.ends_with(gone) {
                b.truncate(b.len() - gone.len());
                b.push_str(text);
                trim_front(b);
            }
        } else {
            if self.tail.ends_with(typed) {
                let n = self.tail.len() - typed.len();
                self.tail.truncate(n);
            }
            push_tail(&mut self.tail, text);
        }
    }
}

pub(super) fn push_tail(tail: &mut String, t: &str) {
    tail.push_str(t);
    let n = tail.chars().count();
    if n > MAX_TAIL_CHARS {
        let cut = tail
            .char_indices()
            .nth(n - MAX_TAIL_CHARS)
            .map_or(0, |(i, _)| i);
        tail.drain(..cut);
    }
}

/// Separators that end a prose word and may trigger auto-correct. Others
/// (`/`, `@`, `=`, `-`, …) usually continue a path, address or expression.
fn corrects_on(sep: &str) -> bool {
    sep.is_empty()
        || sep
            .chars()
            .all(|c| c.is_whitespace() || ",.;:!?)]}\"'”’»›…".contains(c))
}

/// Characters that may open a prose word without making it code-like.
const OPENERS: &[char] = &['(', '[', '{', '"', '\'', '“', '‘', '«', '‹', '¿', '¡'];

impl Session {
    /// The whole whitespace-delimited token the composing word belongs to
    /// (e.g. `/cta` or `example.se/hyvel`), from the mirrored text before
    /// the cursor, which already ends with the composing text. The policy
    /// applies to this token, not only to the composing fragment.
    ///
    /// Without app context the keyboard-typed tail is used; if it holds no
    /// word boundary, what precedes the word is unknown (it could be `/`),
    /// so protection cannot be established and the word is treated as
    /// protected (no auto-correct, no learning; suggestions still shown).
    fn composing_token_protected(&self, typed: &str) -> bool {
        if self.conversion_field()
            || policy::is_protected_with_caps(typed, self.mod_locked(Modifier::Shift))
        {
            return true;
        }
        let Some(ed) = self.editor.as_ref() else {
            return false;
        };
        let known = match ed.before.as_deref() {
            // A bounded mirror that does not reach the document start (the app
            // gave at most 64 characters, or it was trimmed) says nothing about
            // what precedes its first character: with no whitespace before the
            // word inside it, the token's start is unknown.
            Some(b)
                if Utf16::of(b) != ed.sel_start
                    && !b
                        .strip_suffix(typed)
                        .unwrap_or(b)
                        .contains(char::is_whitespace) =>
            {
                return true;
            }
            Some(b) => b,
            None if ed.tail.ends_with(typed)
                && ed.tail[..ed.tail.len() - typed.len()].contains(char::is_whitespace) =>
            {
                ed.tail.as_str()
            }
            None => return true,
        };
        let token = Some(known)
            .filter(|b| b.ends_with(typed))
            .and_then(|b| b.rsplit(char::is_whitespace).next())
            .unwrap_or(typed)
            .trim_start_matches(OPENERS);
        token != typed && policy::is_protected_with_caps(token, self.mod_locked(Modifier::Shift))
    }

    /// Sentence case changes letter keys only. Keep it separate from Shift
    /// so the number row, editing shortcuts and app key events stay literal.
    fn sentence_context(&self) -> Option<&str> {
        if self.cfg.writing_style != WritingStyle::Sentences
            || matches!(self.language.layout(), "ar" | "ko" | "ja" | "zh")
            || !self.field_corrects()
        {
            return None;
        }
        let ed = self.editor.as_ref()?;
        if ed.sel_start != ed.sel_end || ed.composing.is_some() {
            return None;
        }
        ed.before
            .as_deref()
            .filter(|s| !s.is_empty() || ed.sel_start == Utf16(0))
            .map(|s| s.trim_end_matches(OPENERS))
    }

    pub(super) fn sync_sentence_shift(&mut self, fx: &mut Vec<Effect>) {
        let next = if let Some(before) = self.sentence_context()
            && crate::typing::word::sentence_break(before, Some(&self.language))
        {
            if before.is_empty() || before.ends_with(char::is_whitespace) {
                SentenceShift::Ready
            } else {
                SentenceShift::AfterMark
            }
        } else {
            SentenceShift::Off
        };
        if (next == SentenceShift::Ready) != (self.edit.sentence_shift == SentenceShift::Ready) {
            fx.push(Effect::Redraw { layout: true });
        }
        self.edit.sentence_shift = next;
    }

    pub(super) fn push_expected(&mut self, fx: &mut Vec<Effect>) {
        let Some(ed) = &mut self.editor else { return };
        ed.cursor_relocated = false;
        ed.key_edit_pending = false;
        let composing = ed
            .composing
            .as_ref()
            .map(|c| (c.start, c.start + Utf16::of(&c.text)));
        ed.expected.push_back(Expected {
            sel_start: ed.sel_start,
            sel_end: ed.sel_end,
            composing,
        });
        while ed.expected.len() > MAX_EXPECTED {
            ed.expected.pop_front();
        }
        self.refresh_sentence_shift(fx);
    }

    /// An edit or a language change in the same field can leave a manual
    /// choice in force. A new field or external cursor move always resets it.
    pub(super) fn refresh_sentence_shift(&mut self, fx: &mut Vec<Effect>) {
        if let SentenceShift::Dismissed(at) = self.edit.sentence_shift
            && self.cfg.writing_style == WritingStyle::Sentences
            && self
                .editor
                .as_ref()
                .and_then(super::Editor::sentence_anchor)
                == Some(at)
        {
            return;
        }
        self.sync_sentence_shift(fx);
    }

    fn record(&mut self, txn: Txn) {
        self.edit.redo.clear();
        self.edit.undo.push(txn);
        if self.edit.undo.len() > MAX_UNDO {
            self.edit.undo.remove(0);
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.edit.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.edit.redo.is_empty()
    }

    /// Conversion stays local, including in private mode. Email, URI, raw,
    /// password and the keyboard's own query fields keep literal keys.
    pub(crate) fn conversion_field(&self) -> bool {
        !self.kana_abc
            && matches!(self.language.layout(), "ja" | "zh")
            && self
                .editor
                .as_ref()
                .is_some_and(|e| matches!(e.profile.kind, EditorKind::Text | EditorKind::Address))
    }

    pub(crate) fn converting(&self) -> bool {
        self.conversion_field() && self.editor.as_ref().is_some_and(|e| e.composing.is_some())
    }

    fn sync_conversion_keys(&mut self, fx: &mut Vec<Effect>) {
        let active = self.converting();
        if active != self.edit.conversion_keys_visible {
            self.edit.conversion_keys_visible = active;
            fx.push(Effect::Redraw { layout: true });
        }
    }

    /// Space accepts the first choice. If the tap beat the worker, use the
    /// same bounded lookup on the already published dictionaries.
    pub(super) fn convert(&mut self, fx: &mut Vec<Effect>) {
        if let Some((request, typed)) = &self.edit.pending_suggest
            && let Some(raw) = self
                .edit
                .pending_context
                .as_ref()
                .and_then(|c| c.conversion_keys.as_ref())
            && let Some(evidence) = &self.language_evidence
        {
            let prediction = evidence
                .conversions()
                .predict(self.language.layout(), typed, raw);
            fx.extend(self.suggestion_result(*request, prediction));
        }
        if self
            .edit
            .shown
            .first()
            .is_some_and(|c| matches!(c.kind, "conversion" | "segment"))
        {
            fx.extend(self.pick_candidate(0));
        } else {
            self.finalize_composition(fx);
        }
    }

    // ---- typing ------------------------------------------------------------

    pub(super) fn fast_taps_allowed(&self) -> bool {
        self.cfg.fast_taps && self.cfg.autocorrect && self.field_corrects() && !self.is_private()
    }

    pub(super) fn reset_speed(&mut self) {
        self.edit.last_tap = None;
        self.edit.finished = None;
        if let Some(c) = self.editor.as_mut().and_then(|e| e.composing.as_mut()) {
            c.fast = FastTaps::default();
        }
    }

    pub(super) fn type_text(&mut self, t: &str, now_ms: u64, fx: &mut Vec<Effect>) {
        let touch = self
            .touch_at
            .map(|(x, y)| (x.round() as i32, y.round() as i32));
        let fast = touch.is_some() && self.fast_taps_allowed();
        let gap = if fast {
            self.edit
                .last_tap
                .replace(now_ms)
                .and_then(|t| now_ms.checked_sub(t))
        } else {
            None
        };
        let gain = if fast { self.learning().gain() } else { 0.0 };
        let code = self.language.layout();
        let conversion = self.conversion_field();
        let compose_keys = conversion || matches!(code, "ko" | "el" | "cs" | "sk");
        let kana_modifier = conversion && code == "ja" && t == "゛";
        if kana_modifier
            && !self.editor.as_ref().is_some_and(|ed| {
                ed.sel_start == ed.sel_end
                    && ed
                        .composing
                        .as_ref()
                        .filter(|c| c.raw.is_some())
                        .and_then(|c| c.text.chars().next_back())
                        .and_then(crate::typing::orthography::next_kana)
                        .is_some()
            })
        {
            return;
        }
        // Bound recomposition of runs without a separator.
        if compose_keys
            && self
                .editor
                .as_ref()
                .and_then(|e| e.composing.as_ref())
                .and_then(|c| c.raw.as_ref())
                .is_some_and(|s| s.chars().count() >= 128)
        {
            if kana_modifier {
                return;
            }
            self.finalize_composition(fx);
        }
        let shortcut_mark = matches!(t, "." | "-")
            && self
                .shortcut_start()
                .is_some_and(|(dictionary, typed)| dictionary.continues(&self.language, typed, t));
        // A paired closing quote can finish a shortcut. An unpaired
        // apostrophe still belongs to the word, as in "omw's".
        let close_quote = matches!(t, "'" | "’")
            && self.edit.prediction.as_ref().is_some_and(|p| {
                p.is_shortcut()
                    && self
                        .text_before_composing(&p.typed)
                        .is_some_and(|s| s.ends_with(if t == "'" { '\'' } else { '‘' }))
            });
        let compose_selection = compose_keys
            || (self
                .editor
                .as_ref()
                .is_some_and(|ed| ed.sel_start != ed.sel_end)
                && self.android_words().is_some());
        let direct = self.cfg.android_dictionary && !self.is_private();
        let share = self.sharing_allowed();
        let Some(ed) = &mut self.editor else {
            fx.push(Effect::CommitText {
                text: t.to_string(),
            });
            return;
        };
        ed.cursor_relocated = false;
        ed.key_edit_pending = false;
        let composes = ed.profile.kind.composes();
        // An apostrophe after a letter normally continues the word.
        let inner_apostrophe = (t == "'" || t == "’")
            && !close_quote
            && ed
                .composing
                .as_ref()
                .and_then(|c| c.text.chars().last())
                .is_some_and(char::is_alphabetic);
        // Digits and underscores compose in identifiers but end kana and Pinyin.
        let word = (text::is_word_text(t) && (!conversion || t.chars().all(char::is_alphabetic)))
            || inner_apostrophe
            || shortcut_mark
            || (compose_keys && crate::typing::orthography::accepts(code, t));
        if composes && word && (ed.sel_start == ed.sel_end || compose_selection) {
            let replaced = ed.sel_start != ed.sel_end;
            if replaced {
                self.edit.clear_history();
                ed.tail.clear();
                ed.sel_start = ed.sel_start.min(ed.sel_end);
            }
            let comp = ed.composing.get_or_insert_with(|| Composing {
                direct,
                share,
                raw: compose_keys.then(String::new),
                text: String::new(),
                original: None,
                start: ed.sel_start,
                touches: Vec::new(),
                fast: FastTaps::default(),
            });
            let aligned = comp.touches.len() == comp.text.chars().count();
            let adopted = comp.original.is_some();
            let previous = if let Some(raw) = &mut comp.raw {
                raw.push_str(t);
                Some(std::mem::replace(
                    &mut comp.text,
                    crate::typing::orthography::compose(code, raw),
                ))
            } else {
                comp.text.push_str(t);
                None
            };
            if aligned && previous.is_none() {
                let none = (NOT_A_COORDINATE, NOT_A_COORDINATE);
                for (i, _) in t.chars().enumerate() {
                    if self.cfg.fast_taps {
                        comp.fast
                            .set(comp.touches.len(), gap.filter(|_| i == 0), gain);
                    }
                    comp.touches
                        .push(if i == 0 { touch.unwrap_or(none) } else { none });
                }
            }
            let comp_text = comp.text.clone();
            if let Some(previous) = previous {
                ed.sel_start = comp.start + Utf16::of(&comp_text);
                ed.replace_end(&previous, &previous, &comp_text);
            } else {
                ed.append(t);
                ed.sel_start = ed.sel_start + Utf16::of(t);
            }
            ed.sel_end = ed.sel_start;
            self.push_expected(fx);
            fx.push(Effect::SetComposing {
                text: comp_text.clone(),
            });
            self.ds_compose(t, &comp_text, touch, adopted, None);
            self.request_suggestions(&comp_text, fx);
            if replaced {
                self.push_status(fx);
            }
        } else if self.editor.as_ref().is_some_and(|e| e.composing.is_some()) {
            // A separator ends the word: auto-correct may apply here.
            self.commit_composed(t, true, fx);
        } else if self.mark_takes_space(t) {
            self.replace_before_cursor(" ", t, fx);
        } else {
            self.insert(t, Origin::Typing, fx);
            if t.ends_with(char::is_whitespace) {
                self.request_predictions(fx);
            }
        }
    }

    // ---- where spaces go (hex's SpaceRules.kt, MIT) -------------------------

    /// The space key: two spaces within 950 ms after a letter or digit
    /// become ". " (Gboard: 0.87 s did, 1.07 s didn't). True when it did.
    pub(super) fn space_period(&mut self, now_ms: u64, fx: &mut Vec<Effect>) -> bool {
        let Some((ms, at)) = self.edit.last_space.take() else {
            return false;
        };
        if self.cfg.writing_style == WritingStyle::Casual {
            return false;
        }
        let fits = self.editor.as_ref().is_some_and(|ed| {
            ed.profile.kind == EditorKind::Text
                && ed.composing.is_none()
                && (ed.sel_start, ed.sel_end) == (at, at)
                && ed.before.as_deref().is_some_and(|b| {
                    let mut end = b.chars().rev();
                    end.next() == Some(' ') && end.next().is_some_and(char::is_alphanumeric)
                })
        });
        if !fits || now_ms.saturating_sub(ms) > DOUBLE_SPACE_MS {
            return false;
        }
        self.replace_before_cursor(" ", ". ", fx);
        self.request_predictions(fx);
        true
    }

    /// A clause mark typed right after a picked word's or a correction's
    /// space takes that space ("Hello" picked, then "," gives "Hello,").
    fn mark_takes_space(&self, t: &str) -> bool {
        let n = self.edit.undo.len();
        t.chars().count() == 1
            && ",.!?;:)".contains(t)
            && self.edit.undo.last().is_some_and(|x| {
                matches!(
                    x.origin,
                    Origin::Candidate | Origin::Correction | Origin::Shortcut
                ) && x.inserted.ends_with(' ')
            })
            && self.applicable(self.edit.undo.get(n - 1))
    }

    /// Replace `gone`, just before the cursor (the mirror shows it), by
    /// `put`: one guarded edit, undone as one step.
    fn replace_before_cursor(&mut self, gone: &str, put: &str, fx: &mut Vec<Effect>) {
        self.retire_predictions(fx);
        let Some(ed) = &mut self.editor else { return };
        let Some(b) = ed.before.as_mut().filter(|b| b.ends_with(gone)) else {
            return;
        };
        b.truncate(b.len() - gone.len());
        b.push_str(put);
        trim_front(b);
        self.edit.guard = Some(Guard {
            sel: (ed.sel_start, ed.sel_end),
            resume: false,
        });
        ed.sel_start = ed.sel_start.saturating_sub(Utf16::of(gone)) + Utf16::of(put);
        ed.sel_end = ed.sel_start;
        let (instance, at_end) = (ed.instance, ed.sel_start);
        fx.push(Effect::ReplaceBefore {
            expect: gone.into(),
            text: put.into(),
        });
        self.ds_delete(gone, Utf16::of(gone).0);
        self.ds_insert(put, Origin::Typing);
        self.push_expected(fx);
        self.edit.finished = None;
        self.record(Txn::new(
            instance,
            at_end,
            put.into(),
            gone.into(),
            Origin::Typing,
        ));
        self.push_status(fx);
    }

    /// Commit the composing word followed by `sep`, applying the typing
    /// core's fix (if allowed) and the configured suffix. The fix may also
    /// change the word committed just before ("its fine" -> "it's fine") or
    /// join the two; either way it is one transaction, which one backspace
    /// or undo restores.
    #[expect(
        clippy::expect_used,
        reason = "Editor and composition are established above and not removed before these borrows"
    )]
    fn commit_composed(&mut self, sep: &str, allow_autocorrect: bool, fx: &mut Vec<Effect>) {
        let Some(comp) = self.editor.as_ref().and_then(|e| e.composing.as_ref()) else {
            return;
        };
        let typed = comp.text.clone();
        let protected = self.composing_token_protected(&typed);
        let word_before = self.text_before_composing(&typed);
        let ed = self.editor.as_mut().expect("checked");
        let comp = ed.composing.take().expect("checked");
        let untouched = comp.original.as_deref() == Some(typed.as_str());
        let fresh = comp.original.is_none();
        let prediction = self.edit.prediction.take().filter(|p| p.typed == typed);
        let shortcut = prediction.as_ref().is_some_and(Prediction::is_shortcut);
        self.edit.pending_suggest = None;
        // The word the last space finished has had its turn either way.
        self.edit.finished = None;
        self.edit.laid_out.clear();
        // A space or closing mark may change the text; Enter, a cursor key
        // or another field never does (the word leaves as typed).
        let corrects = allow_autocorrect
            && !untouched
            && (shortcut || (!protected && self.cfg.autocorrect))
            && corrects_on(sep)
            && self.field_corrects();
        let fix = prediction
            .as_ref()
            .filter(|_| corrects)
            .and_then(|p| p.fix.clone())
            // An abbreviation's period never corrects ("etc.").
            .filter(|_| {
                shortcut || !(sep.starts_with('.') && crate::typing::is_abbreviation(&typed))
            })
            .filter(|f| {
                let had = f.original.to_lowercase();
                !f.replacement.split(' ').any(|w| {
                    self.is_suppressed(w) && !had.split(' ').any(|o| o == w.to_lowercase())
                })
            })
            // The words it replaces are still the ones before the cursor
            // (a fix of this word alone needs no more than the word).
            .filter(|f| {
                f.original == typed
                    || (f.original.ends_with(&typed)
                        && word_before
                            .as_deref()
                            .is_some_and(|b| format!("{b}{typed}").ends_with(&f.original)))
            });
        // Text committed before this word that the fix also replaces
        // ("its " of "its fine", "deli " of the join "deli ate").
        let prefix = fix
            .as_ref()
            .map(|f| f.original[..f.original.len() - typed.len()].to_string())
            .filter(|p| !p.is_empty());
        let replacement = fix.as_ref().map(|f| f.replacement.clone());
        // The word this commit ends with, and the word before as revised
        // (`None` for a join: it became part of this one).
        let (word, revised_word) = match (&replacement, &prefix) {
            (Some(r), Some(_)) => match r.rsplit_once(' ') {
                Some((before, last)) => (last.to_string(), Some(before.to_string())),
                None => (r.clone(), None),
            },
            (Some(r), None) => (r.clone(), None),
            _ => (typed.clone(), None),
        };
        let put = replacement.clone().unwrap_or_else(|| typed.clone());
        let text = format!("{put}{sep}");
        let gone = format!("{}{typed}", prefix.as_deref().unwrap_or(""));
        let ed = self.editor.as_mut().expect("checked");
        ed.replace_end(&gone, &typed, &text);
        let start = comp
            .start
            .saturating_sub(Utf16::of(prefix.as_deref().unwrap_or("")));
        ed.sel_start = start + Utf16::of(&text);
        ed.sel_end = ed.sel_start;
        let instance = ed.instance;
        let at_end = ed.sel_start;
        let restore = match &prefix {
            // The word and its separator go in as typed, then the guarded
            // replacement of both words: if the app's text is not what the
            // keyboard typed, nothing beyond this word changes.
            Some(prefix) => {
                let typed_sep = format!("{typed}{sep}");
                fx.push(Effect::CommitText {
                    text: typed_sep.clone(),
                });
                let committed = comp.start + Utf16::of(&typed_sep);
                self.edit.guard = Some(Guard {
                    sel: (committed, committed),
                    resume: false,
                });
                let expect = format!("{prefix}{typed_sep}");
                fx.push(Effect::ReplaceBefore {
                    expect: expect.clone(),
                    text: text.clone(),
                });
                expect
            }
            None => {
                if text == typed {
                    // Nothing to change: keep app-side spans intact.
                    fx.push(Effect::FinishComposing);
                } else {
                    fx.push(Effect::CommitText { text: text.clone() });
                }
                if fix.is_some() {
                    format!("{typed}{sep}")
                } else {
                    comp.original.clone().unwrap_or_default()
                }
            }
        };
        self.push_expected(fx);
        let origin = if shortcut && fix.is_some() {
            Origin::Shortcut
        } else if fix.is_some() {
            Origin::Correction
        } else {
            Origin::Typing
        };
        if let Some(previous) = &prefix {
            self.dataset.revising(previous);
        }
        let word_id = self.dataset.open_word();
        let restore_recorded = self.ds_word_recorded();
        self.ds_commit(
            &typed,
            &word,
            &text,
            sep,
            (origin, untouched, protected),
            prefix.as_deref().map(|p| (p, revised_word.as_deref())),
            prediction.as_ref().and_then(|p| p.decoded.clone()),
        );
        if !untouched || !sep.is_empty() {
            self.record(Txn {
                instance,
                at_end,
                inserted: text,
                restore,
                partial: None,
                origin,
                typed: fix.as_ref().map(|f| f.original.clone()),
                speed: if self.cfg.fast_taps && fix.is_some() && prefix.is_none() {
                    comp.fast.mean(comp.touches.len())
                } else {
                    0.0
                },
                observed: None,
                word: word_id,
                restore_recorded,
            });
        }
        let learns = !shortcut && !untouched && !protected && corrects_on(sep);
        let end = learns.then_some(match &fix {
            Some(f) => End::Corrected {
                revised: f.original != typed,
            },
            // A typo left in place teaches nothing: only a word a
            // dictionary knows (hex b8f4b543).
            None => End::Typed {
                known: prediction.as_ref().is_some_and(|p| p.typed_known),
            },
        });
        self.word_ended(&typed, &comp.touches, end, word_before.as_deref(), fx);
        if !shortcut && let Some(f) = &fix {
            let learnable = f.original == typed
                && prediction.as_ref().is_some_and(|p| !p.typed_known)
                && policy::is_wordlike(&typed)
                && typed.ends_with(char::is_alphabetic)
                && typed.chars().count() >= 2;
            self.correction_made(
                &typed,
                learns && learnable,
                word_before.as_deref(),
                comp.share,
            );
        }
        if fix.is_some() {
            if !shortcut && !protected {
                self.forget_passive(&typed, fx);
            }
        } else if !untouched && !protected && corrects_on(sep) && !typed.ends_with(['\'', '’']) {
            // A word ended by `/`, `@`, `=`… is a path/address/expression
            // component, not prose, and one ending in an apostrophe is a
            // possessive or a quote: never learned.
            if fresh
                && prediction.as_ref().is_some_and(|p| !p.typed_known)
                && self.learn_observe_unknown(&typed, fx)
                && let Some(t) = self.edit.undo.last_mut()
            {
                t.observed = Some(typed.clone());
            }
        }
        if learns {
            self.update_language_estimate(&word);
        }
        // A space keeps the word it finished (as typed, with its taps and
        // the space's) for the next word, which may revise or join it.
        if sep == " "
            && corrects
            && !shortcut
            && let Some(before) = word_before
        {
            let taps = if comp.touches.len() == typed.chars().count() {
                comp.touches.clone()
            } else {
                Vec::new()
            };
            self.edit.finished = Some(std::sync::Arc::new(crate::typing::query::Finished {
                before,
                typed: typed.clone(),
                taps,
                fast: comp.fast,
                grid: self.typing_grid.clone(),
                fix: fix.clone(),
                space: self
                    .touch_at
                    .map(|(x, y)| (x.round() as i32, y.round() as i32)),
            }));
        }
        self.set_candidates(Vec::new(), None, fx);
        if sep.ends_with(char::is_whitespace) {
            self.request_predictions(fx);
        }
        self.push_status(fx);
    }

    /// Whether a space or closing mark may change text in this field: a
    /// prose field that is not a search box (addresses and filters are
    /// `EditorKind::Address`), and the text after the cursor doesn't carry
    /// the word on.
    fn field_corrects(&self) -> bool {
        self.editor.as_ref().is_some_and(|ed| {
            ed.profile.kind == EditorKind::Text
                && !ed.profile.search
                && ed
                    .after
                    .as_deref()
                    .and_then(|a| a.chars().next())
                    .is_none_or(|c| !c.is_alphanumeric() && !"'’_/@#".contains(c))
        })
    }

    /// Ordinary finalization (cursor keys, enter, editor switch): commit the
    /// composing word as typed, with the suffix, without auto-correct.
    pub(super) fn finalize_composition(&mut self, fx: &mut Vec<Effect>) {
        if self.editor.as_ref().is_some_and(|e| e.composing.is_some()) {
            self.commit_composed("", false, fx);
        }
    }

    /// Insert text at the cursor as one transaction (replaces a selection).
    pub(super) fn insert(&mut self, t: &str, origin: Origin, fx: &mut Vec<Effect>) {
        self.finalize_composition(fx);
        self.retire_predictions(fx);
        let Some(ed) = &mut self.editor else {
            fx.push(Effect::CommitText {
                text: t.to_string(),
            });
            return;
        };
        ed.cursor_relocated = false;
        ed.key_edit_pending = false;
        if ed.profile.kind == EditorKind::Raw {
            // A terminal consumes and clears its IME buffer. Commit exactly
            // once, without inventing absolute document offsets or undo.
            self.forget_mirror_text();
            fx.push(Effect::CommitText {
                text: t.to_string(),
            });
            self.push_status(fx);
            return;
        }
        let had_selection = ed.sel_start != ed.sel_end;
        let start = ed.sel_start.min(ed.sel_end);
        if ed.before.is_none() && had_selection {
            ed.tail.clear(); // what the selection replaced is unknown
        } else {
            ed.append(t);
        }
        ed.sel_start = start + Utf16::of(t);
        ed.sel_end = ed.sel_start;
        let (instance, at_end) = (ed.instance, ed.sel_start);
        fx.push(Effect::CommitText {
            text: t.to_string(),
        });
        self.ds_insert(t, origin);
        self.push_expected(fx);
        if had_selection {
            // We do not know the replaced text, so this cannot be undone safely.
            self.edit.clear_history();
        } else {
            self.record(Txn::new(
                instance,
                at_end,
                t.to_string(),
                String::new(),
                origin,
            ));
        }
        self.push_status(fx);
    }

    /// The host found different text than a guarded edit expected and
    /// changed nothing. The mirror is rolled back to the pre-edit selection
    /// and refreshed; keyboard history is dropped (it no longer describes
    /// the document).
    pub fn guarded_edit_rejected(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(g) = self.edit.guard.take() else {
            return fx;
        };
        if g.resume {
            self.edit.resume_blocked = true;
        }
        self.ds_invalidate("guarded_rejection", true);
        self.edit.invalidate_prediction();
        self.edit.clear_history();
        if let Some(ed) = &mut self.editor {
            ed.sel_start = g.sel.0;
            ed.sel_end = g.sel.1;
            ed.before = None;
            ed.tail.clear();
            ed.after = None;
            ed.expected.clear();
            ed.composing = None;
            if ed.profile.kind != EditorKind::Password {
                fx.push(Effect::ReadContext);
            }
        }
        self.sync_sentence_shift(&mut fx);
        self.clear_strip(&mut fx);
        if !g.resume {
            fx.push(Effect::Notice {
                text: "Not changed: the text is different from what the keyboard edited".into(),
            });
        }
        self.push_status(&mut fx);
        fx
    }

    /// Insert from a panel (emoji, clipboard, voice) through the pipeline.
    pub fn insert_text(&mut self, t: &str, origin: Origin) -> Vec<Effect> {
        let mut fx = Vec::new();
        if !t.is_empty()
            && (origin != Origin::Gif || self.gifs_available())
            && (origin != Origin::Clipboard || !self.clips_locked())
        {
            self.insert(t, origin, &mut fx);
        }
        fx
    }

    #[expect(
        clippy::unwrap_used,
        clippy::expect_used,
        reason = "The correction branch checks a nonempty undo stack and applicable current editor before mutation"
    )]
    pub(super) fn backspace(&mut self, meta: u32, fx: &mut Vec<Effect>) {
        let code = self.language.layout();
        let Some(ed) = &mut self.editor else {
            fx.push(Effect::key(NamedKey::Del, meta));
            return;
        };
        if meta == 0 && ed.sel_start == ed.sel_end && self.swipe_backspace(fx) {
            return;
        }
        let Some(ed) = &mut self.editor else { return };
        if meta & Modifier::Ctrl.bit() == 0
            && ed.sel_start == ed.sel_end
            && let Some(comp) = &mut ed.composing
        {
            let (removed, previous) = if let Some(raw) = &mut comp.raw {
                let key = raw.pop().map(|c| c.to_string());
                let rendered = crate::typing::orthography::compose(code, raw);
                (key, Some(std::mem::replace(&mut comp.text, rendered)))
            } else {
                let removed = text::last_grapheme(&comp.text).map(str::to_string);
                text::pop_grapheme(&mut comp.text);
                (removed, None)
            };
            let n = comp.text.chars().count();
            let erased = comp.touches.get(n).copied();
            if comp.touches.len() > n {
                comp.touches.truncate(n);
            }
            let remaining = comp.text.clone();
            let original = comp.original.clone();
            ed.sel_start = comp.start + Utf16::of(&remaining);
            ed.sel_end = ed.sel_start;
            if let Some(previous) = previous {
                ed.replace_end(&previous, &previous, &remaining);
            } else if let Some(b) = &mut ed.before {
                text::pop_grapheme(b);
            } else {
                text::pop_grapheme(&mut ed.tail);
            }
            let restore_recorded = self.ds_word_recorded();
            self.ds_compose_delete(removed.as_deref(), &remaining);
            self.letter_erased(n, removed.as_deref(), erased);
            let Some(ed) = &mut self.editor else { return };
            if remaining.is_empty() {
                let (instance, at_end) = (ed.instance, ed.sel_start);
                ed.composing = None;
                if let Some(original) = original {
                    self.record(Txn {
                        restore_recorded,
                        ..Txn::new(instance, at_end, String::new(), original, Origin::Delete)
                    });
                }
                // Committing empty text removes the region and ends composition.
                fx.push(Effect::CommitText {
                    text: String::new(),
                });
                self.push_expected(fx);
                self.edit.invalidate_prediction();
                self.set_candidates(Vec::new(), None, fx);
                self.request_predictions(fx);
            } else {
                self.push_expected(fx);
                fx.push(Effect::SetComposing {
                    text: remaining.clone(),
                });
                self.request_suggestions(&remaining, fx);
            }
            return;
        }
        let raw = ed.profile.kind == EditorKind::Raw;
        if raw || meta != 0 {
            // Terminals need real key events; Ctrl+Backspace is an app chord.
            self.key_event(NamedKey::Del, meta, fx);
            return;
        }
        self.retire_predictions(fx);
        // Backspace right after an auto-correction restores what was typed.
        if self
            .edit
            .undo
            .last()
            .is_some_and(|t| matches!(t.origin, Origin::Correction | Origin::Shortcut))
            && self.applicable(self.edit.undo.last())
        {
            let mut t = self.edit.undo.pop().unwrap();
            let typed = t.typed.take().unwrap_or_default();
            // A revision restores the word before too; the word this
            // correction committed is the last one.
            self.ds_revert(
                t.word,
                typed.rsplit(' ').next().unwrap_or(&typed),
                (&t.inserted, &t.restore, t.restore_recorded),
            );
            self.apply_txn(&mut t, Replay::RevertCorrection, fx);
            if t.origin == Origin::Correction {
                self.correction_undone(&typed, &t.restore, t.speed);
                self.edit.rejected.push(typed.to_lowercase());
            }
            // Reverting a correction is session rejection, not a new committed use.
            self.push_status(fx);
            self.request_predictions(fx);
            return;
        }
        let ed = self.editor.as_mut().expect("checked");
        if ed.sel_start != ed.sel_end {
            fx.push(Effect::CommitText {
                text: String::new(),
            });
            self.ds_edit(crate::dataset::EditOp::DeleteSelection);
            let Some(ed) = &mut self.editor else { return };
            let start = ed.sel_start.min(ed.sel_end);
            ed.sel_start = start;
            ed.sel_end = start;
            // Deleting a selection leaves its known prefix in place.
            if start == Utf16(0) && ed.profile.kind.composes() {
                ed.before = Some(String::new());
            }
            ed.tail.clear();
            ed.expected.clear();
            self.edit.clear_history();
        } else if let Some(g) = ed.before.as_deref().and_then(text::last_grapheme) {
            let g = g.to_string();
            self.delete_before_cursor(&g, fx);
        } else {
            // No context (unsupported or truncated editor): fall back to a
            // key event and let the editor decide. The keyboard-known tail
            // loses its last grapheme; once empty, what precedes is unknown.
            let mut gone = None;
            if let Some(ed) = &mut self.editor {
                gone = text::last_grapheme(&ed.tail).map(str::to_string);
                text::pop_grapheme(&mut ed.tail);
            }
            let removed = gone.filter(|g| self.dataset.own_suffix(g));
            self.key_event_removing(NamedKey::Del, 0, removed, fx);
        }
        // Back at a word boundary: predictions for the new position.
        self.request_predictions(fx);
        self.push_status(fx);
    }

    /// Delete `deleted`, committed text just before the cursor that the
    /// mirror shows; consecutive deletions form one undo step.
    fn delete_before_cursor(&mut self, deleted: &str, fx: &mut Vec<Effect>) {
        // A word an undo put back is no longer kept as it was, and the
        // words in hand no longer show where letters were meant.
        self.kept = None;
        self.learning().touch.forget();
        let Some(ed) = &mut self.editor else { return };
        let Some(b) = ed.before.as_mut().filter(|b| b.ends_with(deleted)) else {
            return;
        };
        b.truncate(b.len() - deleted.len());
        let n = Utf16::of(deleted);
        ed.sel_start = ed.sel_start.saturating_sub(n);
        ed.sel_end = ed.sel_start;
        let (instance, at_end) = (ed.instance, ed.sel_start);
        fx.push(Effect::DeleteBefore { utf16: n });
        let own = self.ds_delete(deleted, n.0);
        self.push_expected(fx);
        match self.edit.undo.last_mut() {
            Some(t)
                if t.origin == Origin::Delete
                    && t.instance == instance
                    && t.at_end == at_end + n =>
            {
                t.restore.insert_str(0, deleted);
                t.at_end = at_end;
                if own.is_none() || t.restore_recorded != own {
                    t.restore_recorded = None;
                }
            }
            _ => self.record(Txn {
                restore_recorded: own,
                ..Txn::new(
                    instance,
                    at_end,
                    String::new(),
                    deleted.into(),
                    Origin::Delete,
                )
            }),
        }
    }

    /// The text before the cursor, where words can be read and deleted
    /// whole: a mirror, no selection, no word being composed, no terminal.
    fn word_context(&self) -> Option<&str> {
        let ed = self.editor.as_ref()?;
        (ed.composing.is_none() && ed.sel_start == ed.sel_end && ed.profile.kind != EditorKind::Raw)
            .then_some(ed.before.as_deref())
            .flatten()
    }

    /// Only switch to whole words at a known boundary outside composition.
    pub(super) fn at_word_boundary(&self) -> bool {
        self.word_context()
            .is_some_and(|b| text::last_grapheme(b).is_none_or(|g| !text::is_word_grapheme(g)))
    }

    pub(super) fn ends_in_word(&self) -> bool {
        self.editor
            .as_ref()
            .and_then(|ed| {
                ed.composing
                    .as_ref()
                    .map_or(ed.before.as_deref(), |c| Some(c.text.as_str()))
            })
            .and_then(text::last_grapheme)
            .is_some_and(text::is_word_grapheme)
    }

    /// A held delete removes the word before the cursor (what a delete
    /// slide selects first; hex's `HeldDeleteWords`): whether one was
    /// deleted; `None` where words can't be read.
    pub(super) fn delete_word(&mut self, fx: &mut Vec<Effect>) -> Option<bool> {
        let b = self.word_context()?;
        let Some(cut) = text::word_offsets(b).next() else {
            return Some(false); // nothing before the cursor
        };
        let word = b[b.len() - cut..].to_string();
        self.retire_predictions(fx);
        self.delete_before_cursor(&word, fx);
        self.request_predictions(fx);
        self.push_status(fx);
        Some(true)
    }

    /// A delete slide starts (hex's `DeleteSlide`): the word being typed is
    /// left as it is and the words before the cursor are read. False where
    /// they can't be.
    pub(super) fn delete_slide_start(&mut self, fx: &mut Vec<Effect>) -> bool {
        self.finalize_composition(fx);
        self.retire_predictions(fx);
        let Some(b) = self.word_context().map(str::to_string) else {
            return false;
        };
        let cursor = self.editor.as_ref().map_or(Utf16(0), |e| e.sel_start);
        let starts = text::word_starts(&b);
        self.delete_slide = Some((cursor, b, starts));
        true
    }

    /// Select `words` whole words back from where the slide began; returns
    /// how many are selected.
    pub(super) fn delete_slide_select(&mut self, words: usize, fx: &mut Vec<Effect>) -> usize {
        let (Some((cursor, before, starts)), Some(ed)) = (&self.delete_slide, &mut self.editor)
        else {
            return 0;
        };
        let words = words.min(starts.len());
        let cut = if words == 0 { 0 } else { starts[words - 1] };
        let kept = &before[..before.len() - cut];
        let start = cursor.saturating_sub(Utf16::of(&before[kept.len()..]));
        if (ed.sel_start, ed.sel_end) != (start, *cursor) {
            ed.sel_start = start;
            ed.sel_end = *cursor;
            ed.before = Some(kept.to_string());
            fx.push(Effect::SetSelection {
                start,
                end: *cursor,
            });
            self.push_expected(fx);
        }
        words
    }

    /// The slide ended: with `delete`, the selected words go (one undo
    /// step); otherwise the cursor goes back where it was.
    pub(super) fn delete_slide_end(&mut self, delete: bool, fx: &mut Vec<Effect>) {
        let Some((cursor, before, _)) = self.delete_slide.take() else {
            return;
        };
        let Some(ed) = &mut self.editor else { return };
        if (ed.sel_start, ed.sel_end) == (cursor, cursor) {
            return;
        }
        let gone = before[ed.before.as_deref().map_or(0, str::len)..].to_string();
        ed.sel_start = cursor;
        ed.sel_end = cursor;
        ed.before = Some(before);
        fx.push(Effect::SetSelection {
            start: cursor,
            end: cursor,
        });
        self.push_expected(fx);
        if delete {
            self.delete_before_cursor(&gone, fx);
            self.request_predictions(fx);
            self.push_status(fx);
        }
    }

    pub(super) fn enter(&mut self, meta: u32, fx: &mut Vec<Effect>) {
        if meta == 0 && self.converting() {
            self.finalize_composition(fx);
            return;
        }
        // Finish the word as typed before the app can search, send or move focus.
        self.commit_composed("", false, fx);
        let Some(ed) = &self.editor else {
            fx.push(Effect::key(NamedKey::Enter, meta));
            return;
        };
        // A field may wrap and still request an Enter action. Android has
        // already excluded actions marked NO_ENTER_ACTION.
        if ed.profile.enter_action != super::EnterAction::None && meta == 0 {
            fx.push(Effect::EditorAction);
            self.ds_edit(crate::dataset::EditOp::EditorAction);
            self.after_key(false);
            self.push_status(fx);
        } else if !ed.profile.multiline
            || ed.profile.kind == EditorKind::Raw
            || meta != 0
            || ed.before.is_none()
        {
            self.key_event(NamedKey::Enter, meta, fx);
        } else {
            self.insert("\n", Origin::Typing, fx);
            self.request_predictions(fx);
        }
    }

    pub(super) fn select_word(&mut self, fx: &mut Vec<Effect>) {
        self.finalize_composition(fx);
        let Some(ed) = &mut self.editor else { return };
        ed.cursor_relocated = false;
        let (Some(before), Some(after)) = (&ed.before, &ed.after) else {
            fx.push(Effect::Notice {
                text: "Select word: this editor does not expose surrounding text".into(),
            });
            return;
        };
        let cursor = ed.sel_start.min(ed.sel_end);
        match text::word_around(before, after) {
            Some((left, right)) => {
                let start = cursor.saturating_sub(left);
                let end = cursor + right;
                fx.push(Effect::SetSelection { start, end });
                ed.sel_start = start;
                ed.sel_end = end;
                ed.before = None;
                ed.tail.clear();
                ed.after = None;
                self.push_expected(fx);
                self.edit.clear_history();
                self.ds_edit(crate::dataset::EditOp::SelectWord);
            }
            None => fx.push(Effect::Notice {
                text: "No word at cursor".into(),
            }),
        }
    }

    // ---- undo ----------------------------------------------------------------

    /// Whether `t` is what the editor shows just before the cursor.
    fn applicable(&self, t: Option<&Txn>) -> bool {
        let (Some(ed), Some(t)) = (&self.editor, t) else {
            return false;
        };
        ed.instance == t.instance
            && ed.composing.is_none()
            && ed.sel_start == ed.sel_end
            && ed.sel_start == t.at_end
            && (t.inserted.is_empty()
                || ed.before.as_ref().is_some_and(|b| b.ends_with(&t.inserted)))
    }

    /// Replace `t.inserted` (just before the cursor) by `t.restore` and
    /// reverse the transaction in place. Its restore now holds the removed text.
    ///
    /// Removing text is guarded: the mirror cannot see an app replacing our
    /// text with different text of the same length at the same cursor, so
    /// the host checks the editor's current text before deleting
    /// (`ReplaceBefore`) and reports a mismatch (`guarded_edit_rejected`).
    #[expect(
        clippy::expect_used,
        reason = "Undo/redo callers first verify that the transaction belongs to the current editor"
    )]
    fn apply_txn(&mut self, t: &mut Txn, replay: Replay, fx: &mut Vec<Effect>) {
        self.retire_predictions(fx);
        let reading = t
            .partial
            .as_ref()
            .filter(|p| self.conversion_field() && self.language.layout() == p.code)
            .and_then(|p| {
                let raw = if replay == Replay::Redo {
                    &p.raw[p.split..]
                } else {
                    &p.raw
                };
                let text = crate::typing::orthography::compose(p.code, raw);
                t.restore.ends_with(&text).then_some((raw.to_owned(), text))
            });
        let committed = reading
            .as_ref()
            .and_then(|(_, s)| t.restore.strip_suffix(s))
            .unwrap_or(&t.restore);
        let source = t.restore_recorded;
        if replay != Replay::RevertCorrection {
            t.restore_recorded = self.ds_undo(
                t.origin,
                t.word,
                replay == Replay::Redo,
                (&t.inserted, committed, source),
            );
        }
        let ed = self.editor.as_mut().expect("checked by caller");
        let del = Utf16::of(&t.inserted);
        if del.0 > 0 {
            self.edit.guard = Some(Guard {
                sel: (ed.sel_start, ed.sel_end),
                resume: false,
            });
        }
        if reading.is_some() {
            // Guard the entire pick before changing either part. A refused
            // region stops the host from applying the following edits.
            fx.push(Effect::ResumeComposing {
                start: t.at_end.saturating_sub(del),
                end: t.at_end,
                expect: t.inserted.clone(),
            });
            if !committed.is_empty() {
                fx.push(Effect::CommitText {
                    text: committed.to_owned(),
                });
            }
        } else if del.0 > 0 {
            fx.push(Effect::ReplaceBefore {
                expect: t.inserted.clone(),
                text: t.restore.clone(),
            });
        } else if !t.restore.is_empty() {
            fx.push(Effect::CommitText {
                text: t.restore.clone(),
            });
        }
        if let Some(b) = &mut ed.before {
            b.truncate(b.len() - t.inserted.len());
            b.push_str(&t.restore);
        }
        ed.sel_start = t.at_end.saturating_sub(del) + Utf16::of(&t.restore);
        ed.sel_end = ed.sel_start;
        t.at_end = ed.sel_start;
        std::mem::swap(&mut t.inserted, &mut t.restore);
        t.observed = None;
        if let Some((raw, text)) = reading {
            self.reopen_reading(raw, text, source, fx);
        } else {
            self.push_expected(fx);
        }
    }

    /// A partial pick changes only a prefix. The remaining reading is
    /// already in the mirror and predates the pick, even on Redo.
    fn reopen_reading(
        &mut self,
        raw: String,
        text: String,
        source: Option<crate::dataset::Recorded>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        ed.composing = Some(Composing {
            direct: false,
            share: false,
            start: ed.sel_start.saturating_sub(Utf16::of(&text)),
            raw: Some(raw),
            original: Some(text.clone()),
            text: text.clone(),
            touches: Vec::new(),
            fast: FastTaps::default(),
        });
        // No key was appended. Keep this reading staged until it is
        // committed. Only a recording that saw the keys can name it.
        self.ds_compose("", &text, None, !self.dataset.still_here(source), None);
        self.push_expected(fx);
        fx.push(Effect::SetComposing { text });
    }

    #[expect(
        clippy::unwrap_used,
        reason = "The nonempty undo stack is checked before applicability, which does not mutate it"
    )]
    pub(super) fn undo(&mut self, fx: &mut Vec<Effect>) {
        self.kept = None;
        // Only newly typed text is discarded; adopted editor text survives.
        if let Some(ed) = &mut self.editor
            && let Some(comp) = ed.composing.take()
        {
            let original = comp.original.unwrap_or_default();
            if let Some(b) = &mut ed.before
                && b.ends_with(&comp.text)
            {
                b.truncate(b.len() - comp.text.len());
                b.push_str(&original);
            }
            ed.sel_start = comp.start + Utf16::of(&original);
            ed.sel_end = ed.sel_start;
            let unchanged = original == comp.text;
            if unchanged && comp.raw.is_some() {
                self.ds_release_reading(&comp.text);
            } else {
                self.ds_undo_composing(&comp.text, &original);
            }
            if unchanged {
                fx.push(Effect::FinishComposing);
            } else {
                fx.push(Effect::CommitText { text: original });
            }
            self.push_expected(fx);
            self.edit.invalidate_prediction();
            self.set_candidates(Vec::new(), None, fx);
            if !unchanged {
                self.request_predictions(fx);
                return;
            }
        }
        if self.edit.undo.is_empty() {
            // Nothing keyboard-owned: offer the standard chord to the app.
            fx.push(Effect::key(NamedKey::Char('z'), Modifier::Ctrl.bit()));
            return;
        }
        if !self.applicable(self.edit.undo.last()) {
            self.edit.clear_history();
            fx.push(Effect::Notice {
                text: "Undo skipped: the text changed since the keyboard edited it".into(),
            });
            self.push_status(fx);
            return;
        }
        let mut t = self.edit.undo.pop().unwrap();
        if let Some(word) = &t.observed {
            self.push_vocab_op(VocabOp::Unobserve { word: word.clone() });
            self.schedule_persist(fx);
        }
        self.apply_txn(&mut t, Replay::Undo, fx);
        if t.origin == Origin::Correction
            && let Some(typed) = &t.typed
        {
            self.correction_undone(typed, &t.restore, t.speed);
            t.speed = 0.0;
            self.edit.rejected.push(typed.to_lowercase());
        }
        self.edit.redo.push(t);
        self.refresh_suggestions(fx);
        self.push_status(fx);
    }

    #[expect(
        clippy::unwrap_used,
        reason = "The nonempty redo stack is checked before applicability"
    )]
    pub(super) fn redo(&mut self, fx: &mut Vec<Effect>) {
        // Undo may have reopened the restored editor word for suggestions.
        // That unchanged region is not an intervening edit; release it before
        // checking the original redo transaction. A modified word still blocks.
        if let Some(comp) = self.editor.as_mut().and_then(|e| {
            e.composing
                .take_if(|c| c.original.as_deref() == Some(c.text.as_str()))
        }) {
            if comp.raw.is_some() {
                self.ds_release_reading(&comp.text);
            }
            fx.push(Effect::FinishComposing);
            self.push_expected(fx);
            self.edit.invalidate_prediction();
            self.clear_strip(fx);
        }
        if self.edit.redo.is_empty() {
            fx.push(Effect::key(
                NamedKey::Char('z'),
                Modifier::Ctrl.bit() | Modifier::Shift.bit(),
            ));
            return;
        }
        if !self.applicable(self.edit.redo.last()) {
            self.edit.clear_history();
            fx.push(Effect::Notice {
                text: "Redo skipped: the text changed".into(),
            });
            self.push_status(fx);
            return;
        }
        let mut t = self.edit.redo.pop().unwrap();
        self.apply_txn(&mut t, Replay::Redo, fx);
        self.edit.undo.push(t);
        self.refresh_suggestions(fx);
        self.push_status(fx);
    }

    // ---- suggestions -----------------------------------------------------

    pub(super) fn request_suggestions(&mut self, typed: &str, fx: &mut Vec<Effect>) {
        self.request_suggestions_with(typed, false, fx);
    }

    /// Adopt only a complete bounded prose token ending at the cursor. The
    /// host checks text and cursor; entry alone never corrects or learns it.
    #[expect(
        clippy::unwrap_used,
        reason = "An eligible editor is borrowed above; nothing removes it before installing the composition"
    )]
    fn resume_editor_word(&mut self, fx: &mut Vec<Effect>) {
        if self.edit.resume_blocked
            || crate::typing::profiles::model(self.language.layout()).is_none()
        {
            return;
        }
        // A larger initial context read must settle before region adoption;
        // provide_context otherwise cannot replace an active composition.
        if fx.contains(&Effect::ReadContext) {
            return;
        }
        // Settle preceding guarded edits before adopting another region;
        // never replace their rollback guard in the same effect batch.
        if fx.iter().any(Effect::is_edit) {
            if !fx.contains(&Effect::ReadContext) {
                fx.push(Effect::ReadContext);
            }
            return;
        }
        let Some(ed) = self.editor.as_ref() else {
            return;
        };
        let (Some(before), Some(after)) = (&ed.before, &ed.after) else {
            return;
        };
        if ed.composing.is_some()
            || ed.sel_start != ed.sel_end
            || after
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || matches!(c, '\'' | '’' | '_'))
        {
            return;
        }
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_alphabetic() || matches!(c, '\'' | '’')))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let word = &before[start..];
        // The predictive layouts use Latin letters. When switching from
        // another script, never reopen that just-finished word as Latin.
        if word.is_empty()
            || word.chars().count() > 48
            || word
                .chars()
                .any(|c| c.is_alphabetic() && c > 'ɏ' && !('Ḁ'..='ỿ').contains(&c))
            || !word.chars().next().is_some_and(char::is_alphabetic)
            || !word.chars().last().is_some_and(char::is_alphabetic)
            || (start == 0 && self.before_is_cut())
            || before[..start]
                .chars()
                .last()
                .is_some_and(|c| !c.is_whitespace() && !OPENERS.contains(&c))
            || policy::is_protected(word)
        {
            return;
        }
        let word = word.to_string();
        let end = ed.sel_start;
        let start = end.saturating_sub(Utf16::of(&word));
        self.edit.guard = Some(Guard {
            sel: (end, end),
            resume: true,
        });
        // An adopted word reads as if each letter were tapped on its key.
        let touches = word
            .chars()
            .map(|c| {
                let lower = c.to_lowercase().next().unwrap_or(c) as i32;
                self.typing_keys
                    .as_deref()
                    .and_then(|keys| keys.iter().find(|k| k.code == lower))
                    .map_or((NOT_A_COORDINATE, NOT_A_COORDINATE), |k| {
                        (k.x + k.w / 2, k.y + k.h / 2)
                    })
            })
            .collect();
        self.editor.as_mut().unwrap().composing = Some(Composing {
            direct: false,
            share: false,
            raw: None,
            text: word.clone(),
            original: Some(word.clone()),
            start,
            touches,
            fast: FastTaps::default(),
        });
        self.ds_adopt(&word);
        self.push_expected(fx);
        fx.push(Effect::ResumeComposing {
            start,
            end,
            expect: word.clone(),
        });
        self.request_suggestions(&word, fx);
    }

    pub(super) fn stop_shortcuts(&mut self) {
        if let Some(c) = self.editor.as_mut().and_then(|e| e.composing.as_mut()) {
            c.direct = false;
        }
    }

    fn shortcut_start(&self) -> Option<(&Dictionary, &str)> {
        let dictionary = self.android_words()?;
        let ed = self.editor.as_ref()?;
        let c = ed.composing.as_ref()?;
        if !c.direct || !self.field_corrects() || c.text.len() > 192 {
            return None;
        }
        // The short no-context tail cannot guarantee guarded Undo.
        let before = ed.before.as_deref()?.strip_suffix(&c.text)?;
        let boundary = match before.chars().next_back() {
            None => c.start.0 == 0,
            Some(ch) => ch.is_whitespace() || ch == ',' || OPENERS.contains(&ch),
        };
        boundary.then_some((dictionary, &c.text))
    }

    /// Exact lookup stays on the input path: even fast Space can see it.
    fn shortcut_prediction(&self) -> Option<Prediction> {
        let (dictionary, typed) = self.shortcut_start()?;
        let text = dictionary.shortcut(&self.language, typed)?;
        let lower = typed.to_lowercase();
        if self.is_suppressed(&text)
            || self.is_suppressed(typed)
            || self.never_correct.contains(&lower)
        {
            return None;
        }
        let mut p = Prediction::typed_only(typed);
        p.typed_known = true;
        p.autocorrect = Some(1);
        p.fix = Some(crate::typing::Correction {
            original: typed.into(),
            replacement: text.clone(),
        });
        p.candidates.push(crate::predict::Candidate {
            text,
            kind: Kind::Shortcut,
            cost: 0.0,
            score: 0.0,
        });
        Some(p)
    }

    pub(super) fn android_words(&self) -> Option<&Arc<Dictionary>> {
        let d = self.dictionary.as_ref()?;
        (self.cfg.android_dictionary
            && !self.is_private()
            && !self.conversion_field()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.profile.kind == EditorKind::Text && !e.profile.search)
            && d.applies(&self.language))
        .then_some(d)
    }

    /// Publish an immutable provider snapshot. Retire results that still
    /// refer to older spellings without adopting or rewriting editor text.
    pub fn set_dictionary(&mut self, words: Option<Arc<Dictionary>>) -> Vec<Effect> {
        let before = self.android_words().is_some();
        self.dictionary = words.filter(|_| self.cfg.android_dictionary);
        let mut fx = Vec::new();
        if before || self.android_words().is_some() {
            self.swipe_dictionary_changed(&mut fx);
            self.refresh_dictionary(&mut fx);
        }
        fx
    }

    pub(super) fn refresh_dictionary(&mut self, fx: &mut Vec<Effect>) {
        self.edit.laid_out.clear();
        if self.editor.as_ref().is_some_and(|e| e.composing.is_some()) && !self.converting() {
            self.refresh_suggestions(fx);
        }
    }

    /// Suggestions for the current composing word or, at a word boundary,
    /// next words, requested again (the language or a setting changed).
    pub(super) fn refresh_suggestions(&mut self, fx: &mut Vec<Effect>) {
        let composing = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .map(|c| c.text.clone());
        match composing {
            Some(t) => self.request_suggestions(&t, fx),
            None if self.editor.is_some() => self.request_predictions(fx),
            None => {}
        }
    }

    /// The text before the cursor was cut at its start (the host reads a
    /// bounded window): its first piece may be part of a word.
    pub(super) fn before_is_cut(&self) -> bool {
        self.editor.as_ref().is_some_and(|ed| {
            ed.before
                .as_deref()
                .is_some_and(|b| Utf16::of(b).0 < ed.sel_start.0)
        })
    }

    /// `keep`: the current result stays in force (and shown) until the new
    /// one arrives (see `refresh_suggestions`).
    pub(super) fn request_suggestions_with(
        &mut self,
        typed: &str,
        keep: bool,
        fx: &mut Vec<Effect>,
    ) {
        let allowed = self
            .editor
            .as_ref()
            .is_some_and(|e| e.profile.kind.composes());
        if !keep {
            self.edit.invalidate_prediction();
            // A current typed token is a useful pending slate; the old
            // request's choices must stop being pickable immediately.
            self.clear_strip(fx);
            if allowed && !typed.is_empty() {
                self.set_candidates(
                    vec![CandidateItem {
                        text: typed.to_string(),
                        kind: "typed",
                    }],
                    None,
                    fx,
                );
            }
        }
        if allowed
            && self.converting()
            && let Some(keys) = self
                .editor
                .as_ref()
                .and_then(|e| e.composing.as_ref())
                .and_then(|c| c.raw.as_ref())
        {
            self.edit.pending_context = Some(SuggestContext {
                conversion_keys: Some(crate::typing::conversion::Input {
                    raw: keys.clone(),
                    preceding: self
                        .editor
                        .as_ref()
                        .and_then(|e| e.before.as_deref().unwrap_or(&e.tail).strip_suffix(typed))
                        .and_then(|text| text.chars().next_back())
                        .filter(|c| ('一'..='鿿').contains(c)),
                }),
                ..Default::default()
            });
            self.edit.pending_protected = true;
            let request = self.next_id();
            self.edit.pending_suggest = Some((request, typed.to_owned()));
            fx.push(Effect::Suggest { request });
            return;
        }
        if allowed && let Some(p) = self.shortcut_prediction() {
            self.edit.pending_suggest = None;
            self.edit.prediction = Some(p);
            self.render_candidates(fx);
            return;
        }
        if !allowed
            || typed.chars().count() > 48
            || (crate::typing::profiles::model(self.language.layout()).is_none()
                && self.android_words().is_none()
                && self.cfg.word_packs.is_empty())
        {
            self.edit.pending_suggest = None;
            return;
        }
        let request = self.next_id();
        self.edit.pending_suggest = Some((request, typed.to_string()));
        self.edit.pending_protected = self.composing_token_protected(typed);
        let (touches, fast) = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .filter(|c| c.text == typed && c.touches.len() == typed.chars().count())
            .map(|c| (c.touches.clone(), c.fast))
            .unwrap_or_default();
        let before = self.text_before_composing(typed);
        self.edit.pending_context = Some(SuggestContext {
            touches,
            fast,
            caps_locked: self.mod_locked(Modifier::Shift),
            before,
            grid: self.typing_grid.clone(),
            personal: self.personal_grid(),
            previous: self.edit.finished.clone(),
            ..Default::default()
        });
        fx.push(Effect::Suggest { request });
    }

    /// Next-word predictions at the cursor: after a word and a space, at a
    /// sentence start or on an empty line. Only where the text before the
    /// cursor is known and ends a word (never inside a word), in text
    /// fields with suggestions on. The strip shows them when they arrive;
    /// nothing is inserted until one is picked.
    pub(super) fn request_predictions(&mut self, fx: &mut Vec<Effect>) {
        // Predictions shown for an earlier position never stay on screen.
        self.edit.invalidate_prediction();
        self.clear_strip(fx);
        if crate::typing::profiles::model(self.language.layout()).is_none() {
            return;
        }
        let allowed = self.editor.as_ref().is_some_and(|e| {
            e.profile.kind == EditorKind::Text && e.composing.is_none() && e.sel_start == e.sel_end
        });
        let Some(before) = self
            .editor
            .as_ref()
            .and_then(|e| e.before.clone())
            .filter(|_| allowed)
        else {
            return;
        };
        if !(before.is_empty() || before.ends_with(char::is_whitespace)) {
            self.resume_editor_word(fx);
            return;
        }
        // A word pick uses letter casing even while symbols are visible.
        let capitalize = self.mod_active(Modifier::Shift)
            || self.edit.sentence_shift == SentenceShift::Ready
            || (self.cfg.writing_style == WritingStyle::Standard
                && crate::typing::word::starts_sentence(&before));
        let request = self.next_id();
        self.edit.pending_suggest = Some((request, String::new()));
        self.edit.pending_protected = false;
        let sel = self
            .editor
            .as_ref()
            .map(|e| e.sel_start)
            .unwrap_or_default();
        self.edit.pending_context = Some(SuggestContext {
            anchor: Some((sel, before.clone())),
            capitalize,
            before: Some(before),
            ..Default::default()
        });
        fx.push(Effect::Suggest { request });
    }

    /// The text before the cursor changed here (deletion, insertion, undo):
    /// next-word predictions for the old position, shown or in flight, no
    /// longer apply.
    pub(super) fn retire_predictions(&mut self, fx: &mut Vec<Effect>) {
        if self
            .edit
            .pending_suggest
            .as_ref()
            .is_some_and(|(_, t)| t.is_empty())
        {
            self.edit.invalidate_prediction();
        }
        self.edit.shown_anchor = None;
        if self.edit.shown.iter().any(|c| c.kind == "prediction") {
            self.set_candidates(Vec::new(), None, fx);
        }
    }

    /// The cursor and the text before it, as next-word predictions are
    /// anchored.
    fn prediction_anchor(&self) -> Option<(Utf16, String)> {
        let ed = self.editor.as_ref()?;
        Some((ed.sel_start, ed.before.clone()?))
    }

    /// The mirrored text before the composing word `typed`.
    fn text_before_composing(&self, typed: &str) -> Option<String> {
        let before = self.editor.as_ref()?.before.as_deref()?;
        before.strip_suffix(typed).map(str::to_string)
    }

    /// For the worker thread: what to predict for `request`, if still wanted.
    pub fn suggestion_query(&self, request: u64) -> Option<SuggestQuery> {
        let (r, typed) = self.edit.pending_suggest.as_ref()?;
        (*r == request).then(|| SuggestQuery {
            dictionary: self.android_words().cloned(),
            typed: typed.clone(),
            word_packs: self.cfg.word_packs.clone(),
            mode: self.lang_mode(),
            allow_autocorrect: self.cfg.autocorrect
                && !self.edit.pending_protected
                && self.field_corrects()
                && !self
                    .editor
                    .as_ref()
                    .and_then(|e| e.composing.as_ref())
                    .is_some_and(|c| c.original.as_deref() == Some(c.text.as_str())),
            rejected: self.edit.rejected.clone(),
            extra: self.edit.pending_context.clone().unwrap_or_default(),
        })
    }

    /// Worker result. Applied only if it is for the current composing word.
    pub fn suggestion_result(&mut self, request: u64, prediction: Prediction) -> Vec<Effect> {
        let mut fx = Vec::new();
        let current = self
            .edit
            .pending_suggest
            .as_ref()
            .is_some_and(|(r, t)| *r == request && *t == prediction.typed);
        let composing = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .map(|c| c.text.clone());
        // Predictions (nothing typed) apply only while nothing is composed.
        let anchor = self
            .edit
            .pending_context
            .as_ref()
            .and_then(|c| c.anchor.clone());
        let applies = if prediction.typed.is_empty() {
            composing.is_none() && anchor.is_some() && anchor == self.prediction_anchor()
        } else {
            composing.as_deref() == Some(prediction.typed.as_str())
        };
        if !current || !applies {
            self.stats.stale_suggestions += 1;
            return fx;
        }
        self.edit.pending_suggest = None;
        self.edit.shown_anchor = if prediction.typed.is_empty() {
            anchor
        } else {
            None
        };
        let mut prediction = prediction;
        if prediction
            .fix
            .as_ref()
            .is_some_and(|f| self.fix_blocked(&f.original, &f.replacement))
        {
            // Undone twice: still offered in the strip, never put in.
            (prediction.fix, prediction.autocorrect) = (None, None);
        }
        self.edit.prediction = Some(prediction);
        self.render_candidates(&mut fx);
        fx
    }

    /// Candidate strip = engine candidates.
    pub(super) fn render_candidates(&mut self, fx: &mut Vec<Effect>) {
        let mut items: Vec<CandidateItem> = Vec::new();
        let mut autocorrect = None;
        let mut groups = [0; MAX_SHOWN];
        let converting = self.converting();
        let max = if converting {
            crate::typing::conversion::LIMIT + 1
        } else {
            MAX_SHOWN
        };
        if let Some(p) = self.edit.prediction.as_ref() {
            let spelling = p.apostrophe_choice();
            for (i, c) in p.candidates.iter().enumerate().take(max) {
                // A result computed before a suppression may arrive after it.
                if c.kind != Kind::Typed && self.is_suppressed(&c.text) {
                    continue;
                }
                if p.autocorrect == Some(i) {
                    autocorrect = Some(items.len());
                }
                // Only equal-ranked choices may trade places. Keep ordinary
                // suggestions before and after the packs in separate groups.
                let at = items.len();
                if !converting && at > 0 {
                    let previous = groups[at - 1];
                    groups[at] = match c.kind {
                        _ if spelling == Some(i) => at,
                        Kind::Pack => at,
                        Kind::PackTie => previous,
                        _ if previous != 0 => MAX_SHOWN,
                        _ => 0,
                    };
                }
                let kind = match c.kind {
                    Kind::Typed => "typed",
                    Kind::Shortcut => "shortcut",
                    Kind::Correction => "correction",
                    Kind::Completion | Kind::Pack | Kind::PackTie => "completion",
                    Kind::Prediction => "prediction",
                    Kind::Conversion(n) if n < p.typed.len() => "segment",
                    Kind::Conversion(_) => "conversion",
                    Kind::Script => "script",
                };
                items.push(CandidateItem {
                    text: c.text.clone(),
                    kind,
                });
            }
        }
        if converting {
            self.set_candidates(items, None, fx);
            return;
        }
        let (items, autocorrect) = steady(&self.edit.laid_out, items, autocorrect, &groups);
        self.edit.laid_out = items.clone();
        self.set_candidates(items, autocorrect, fx);
    }

    pub(super) fn set_candidates(
        &mut self,
        items: Vec<CandidateItem>,
        autocorrect: Option<usize>,
        fx: &mut Vec<Effect>,
    ) {
        self.sync_conversion_keys(fx);
        if items != self.edit.shown || autocorrect != self.edit.shown_autocorrect {
            self.emit_strip(items, autocorrect, fx);
        }
    }

    /// Shows `items`; a changed list gets a new strip id (see `pick_shown`).
    fn emit_strip(
        &mut self,
        items: Vec<CandidateItem>,
        autocorrect: Option<usize>,
        fx: &mut Vec<Effect>,
    ) {
        if items != self.edit.shown {
            self.edit.strip += 1;
        }
        self.edit.shown = items.clone();
        self.edit.shown_autocorrect = autocorrect;
        self.ds_candidates(self.edit.strip, &items, autocorrect);
        fx.push(Effect::Candidates {
            items,
            autocorrect,
            strip: self.edit.strip,
        });
    }

    /// A tap on the host's strip `strip`, at `index`. A strip that has since
    /// changed (e.g. a suppression retired an item) is not picked from: the
    /// index could name another candidate. The current strip is shown again.
    pub fn pick_shown(&mut self, index: usize, strip: u64) -> Vec<Effect> {
        if strip != self.edit.strip {
            return vec![Effect::Candidates {
                items: self.edit.shown.clone(),
                autocorrect: self.edit.shown_autocorrect,
                strip: self.edit.strip,
            }];
        }
        self.pick_candidate(index)
    }

    /// The word menu is bound to the exact visible slate; it never persists
    /// field text from a private context.
    pub fn shown_word(&self, index: usize, strip: u64) -> Option<&str> {
        if self.is_private() || self.editor.is_none() || strip != self.edit.strip {
            return None;
        }
        self.edit
            .shown
            .get(index)
            .filter(|c| crate::predict::personal::Personal::valid_word(&c.text))
            .map(|c| c.text.as_str())
    }

    /// Apply the existing publication and retire this menu's strip even
    /// when its words are unchanged (its personal-action state has changed).
    pub fn word_action_applied(
        &mut self,
        words: impl IntoIterator<Item = String>,
        seq: u64,
    ) -> Vec<Effect> {
        let mut fx = self.apply_suppression_snapshot(words, seq);
        self.edit.strip += 1;
        if fx.is_empty() {
            self.retire_suppressed(&mut fx);
        } else {
            for e in &mut fx {
                if let Effect::Candidates { strip, .. } = e {
                    *strip = self.edit.strip;
                }
            }
        }
        fx
    }

    pub fn candidates(&self) -> Vec<String> {
        self.edit.shown.iter().map(|c| c.text.clone()).collect()
    }

    pub fn pick_candidate(&mut self, index: usize) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(c) = self.edit.shown.get(index).cloned() else {
            return fx;
        };
        if c.kind != "typed" && self.is_suppressed(&c.text) {
            let mut items = self.edit.shown.clone();
            items.retain(|i| i.kind == "typed" || !self.is_suppressed(&i.text));
            self.emit_strip(items, None, &mut fx);
            return fx;
        }
        if c.kind == "prediction" {
            self.pick_prediction(&c.text, index, &mut fx);
            return fx;
        }
        let text_kind = self
            .editor
            .as_ref()
            .is_some_and(|e| e.profile.kind.composes());
        let converting = self.converting();
        let space = if text_kind && !converting { " " } else { "" };
        let text = format!("{}{space}", c.text);
        let code = self.language.layout();
        let suffix = if c.kind == "segment" {
            // Conversion cells have unique spellings. Only the exact active
            // prediction can grant permission to commit a partial reading.
            let Some(p) = self.edit.prediction.as_ref().filter(|_| converting) else {
                return fx;
            };
            let Some(Kind::Conversion(n)) = p
                .candidates
                .iter()
                .find(|x| x.text == c.text)
                .map(|x| x.kind)
            else {
                return fx;
            };
            let Some(comp) = self
                .editor
                .as_ref()
                .and_then(|e| e.composing.as_ref())
                .filter(|comp| comp.text == p.typed && comp.text.is_char_boundary(n))
            else {
                return fx;
            };
            let Some(tail) = comp
                .raw
                .as_deref()
                .and_then(|raw| crate::typing::conversion::suffix(code, raw, n))
            else {
                return fx;
            };
            Some((tail.to_owned(), p.typed[n..].to_owned()))
        } else {
            None
        };
        let protected = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .is_some_and(|comp| self.composing_token_protected(&comp.text));
        let over_correction = c.kind == "typed" && self.edit.shown_autocorrect.is_some();
        let shortcut = self
            .edit
            .prediction
            .as_ref()
            .is_some_and(Prediction::is_shortcut);
        let word_before = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .and_then(|comp| self.text_before_composing(&comp.text));
        let Some(ed) = &mut self.editor else {
            return fx;
        };
        let Some(comp) = ed.composing.take() else {
            return fx;
        };
        let typed = comp.text.clone();
        let fresh = comp.original.is_none();
        fx.push(Effect::CommitText { text: text.clone() });
        let committed = text.len();
        let mut inserted = text;
        let partial = suffix.as_ref().and_then(|(tail, remaining)| {
            inserted.push_str(remaining);
            comp.raw.map(|raw| {
                Box::new(PartialPick {
                    code,
                    split: raw.len() - tail.len(),
                    raw,
                })
            })
        });
        ed.replace_end(&typed, &typed, &inserted);
        ed.sel_start = comp.start + Utf16::of(&inserted);
        ed.sel_end = ed.sel_start;
        let (instance, at_end) = (ed.instance, ed.sel_start);
        let word_id = self.dataset.open_word();
        let restore_recorded = self.ds_word_recorded();
        self.ds_pick(&typed, &c, index, self.edit.strip, &inserted[..committed]);
        if suffix.is_none() {
            self.push_expected(&mut fx);
        }
        let restore = if c.kind == "typed" {
            comp.original.unwrap_or_default()
        } else {
            typed.clone()
        };
        self.record(Txn {
            typed: Some(typed.clone()),
            word: word_id,
            restore_recorded,
            partial,
            ..Txn::new(instance, at_end, inserted, restore, Origin::Candidate)
        });
        let end = (!shortcut && !protected && fresh).then_some(End::Picked {
            text: &c.text,
            over_correction,
        });
        if end.is_some() && self.fast_taps_allowed() {
            let mut l = self.learning();
            if l.tune(&typed, &c.text, comp.fast.mean(comp.touches.len())) {
                l.save();
            }
        }
        self.word_ended(&typed, &comp.touches, end, word_before.as_deref(), &mut fx);
        if c.kind == "typed" && !converting && !shortcut {
            self.edit.rejected.push(typed.to_lowercase());
            if over_correction
                && comp.share
                && !protected
                && fresh
                && self
                    .edit
                    .prediction
                    .as_ref()
                    .is_some_and(|p| !p.typed_known)
            {
                self.share_pick(&typed, word_before.as_deref(), &mut fx);
            }
            if !protected
                && fresh
                && self.learn_observe_unknown(&typed, &mut fx)
                && let Some(t) = self.edit.undo.last_mut()
            {
                t.observed = Some(typed.clone());
            }
        }
        if c.text.to_lowercase().replace('’', "'") != typed.to_lowercase().replace('’', "'")
            && !protected
            && !shortcut
        {
            self.forget_passive(&typed, &mut fx);
        }
        self.edit.prediction = None;
        self.edit.laid_out.clear();
        if !protected && !shortcut {
            self.update_language_estimate(&c.text);
        }
        self.edit.pending_suggest = None;
        self.set_candidates(Vec::new(), None, &mut fx);
        if let Some((raw, remaining)) = suffix {
            self.reopen_reading(raw, remaining, restore_recorded, &mut fx);
            self.refresh_suggestions(&mut fx);
        }
        if !space.is_empty() {
            self.request_predictions(&mut fx);
        }
        self.push_status(&mut fx);
        fx
    }

    /// A next-word prediction picked: inserted at the cursor (with a space
    /// when `space_after_pick`), undoable as one step, and the next
    /// predictions follow.
    fn pick_prediction(&mut self, word: &str, index: usize, fx: &mut Vec<Effect>) {
        let Some(ed) = self.editor.as_ref() else {
            return;
        };
        if ed.composing.is_some() || ed.sel_start != ed.sel_end {
            return;
        }
        if self.edit.shown_anchor.is_none() || self.edit.shown_anchor != self.prediction_anchor() {
            // Shown for another position: nothing is inserted there.
            self.retire_predictions(fx);
            return;
        }
        let Some(ed) = self.editor.as_ref() else {
            return;
        };
        let text_kind = ed.profile.kind == EditorKind::Text;
        let space = if text_kind { " " } else { "" };
        let text = format!("{word}{space}");
        let strip = self.edit.strip;
        self.insert(&text, Origin::Candidate, fx);
        if self.cfg.writing_style != WritingStyle::Standard && self.mod_active(Modifier::Shift) {
            self.consume_modifiers(fx);
        }
        self.ds_prediction_pick(word, index, strip, &text);
        self.edit.pending_suggest = None;
        self.edit.prediction = None;
        self.set_candidates(Vec::new(), None, fx);
        if !space.is_empty() {
            self.request_predictions(fx);
        }
    }

    // ---- learning ------------------------------------------------------------

    pub(super) fn learning_allowed(&self) -> bool {
        !self.is_private()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.profile.kind == EditorKind::Text)
    }

    fn learn_observe_unknown(&mut self, word: &str, fx: &mut Vec<Effect>) -> bool {
        if !self.learning_allowed()
            || !self.cfg.learn_words
            || self
                .android_words()
                .is_some_and(|d| d.owns(&self.language, word))
            || policy::is_protected_with_caps(word, self.mod_locked(Modifier::Shift))
            || !policy::is_wordlike(word)
        {
            return false;
        }
        self.push_vocab_op(VocabOp::Observe {
            word: word.to_string(),
        });
        self.schedule_persist(fx);
        true
    }

    fn forget_passive(&mut self, word: &str, fx: &mut Vec<Effect>) {
        if !self.learning_allowed() {
            return;
        }
        self.push_vocab_op(VocabOp::ForgetLearning {
            word: word.to_string(),
        });
        self.schedule_persist(fx);
    }

    /// Always tell the host to clear its strip (field changes).
    pub(super) fn clear_strip(&mut self, fx: &mut Vec<Effect>) {
        self.sync_conversion_keys(fx);
        self.edit.strip += 1;
        self.edit.shown.clear();
        self.edit.shown_autocorrect = None;
        fx.push(Effect::Candidates {
            items: Vec::new(),
            autocorrect: None,
            strip: self.edit.strip,
        });
    }

    /// Settings/candidate-strip vocabulary edits (always allowed: explicit).
    ///
    /// A cached or in-flight prediction was computed with the old
    /// vocabulary (e.g. the correction the user just suppressed): it is
    /// dropped and the composing word is predicted again, so neither the
    /// strip nor auto-correct can use it.
    pub fn vocab_edit(&mut self, op: VocabOp) -> Vec<Effect> {
        // Applied to this session's suppressed set at once (the shared
        // predictor may be busy; see `apply_suppression_snapshot`).
        self.push_vocab_op(op);
        let mut fx = Vec::new();
        self.retire_suppressed(&mut fx);
        fx.push(Effect::PersistVocab);
        fx
    }

    /// The vocabulary changed: a cached or in-flight prediction was computed
    /// with the old one and is dropped; the strip keeps (and pick accepts)
    /// nothing suppressed and offers no auto-correction until the composing
    /// word is predicted again. The strip gets a new id, so a pick from the
    /// old strip cannot select a shifted candidate.
    pub(super) fn retire_suppressed(&mut self, fx: &mut Vec<Effect>) {
        self.edit.invalidate_prediction();
        let composing = self
            .editor
            .as_ref()
            .and_then(|e| e.composing.as_ref())
            .map(|c| c.text.clone());
        match composing {
            Some(t) => {
                let mut items = self.edit.shown.clone();
                // A pack completion can show only a phrase suffix. A blocked
                // word may be in the hidden prefix, so recheck on the worker.
                items.retain(|c| {
                    c.kind == "typed"
                        || (c.kind != "shortcut"
                            && !self.converting()
                            && self.cfg.word_packs.is_empty()
                            && !self.is_suppressed(&c.text))
                });
                self.emit_strip(items, None, fx);
                // Prediction was invalidated above. Keep the filtered slate
                // and its new ID while requesting a replacement.
                self.request_suggestions_with(&t, true, fx);
            }
            None => self.set_candidates(Vec::new(), None, fx),
        }
    }

    /// Debounced: one write per burst of learning, never on the typing path.
    pub(super) fn schedule_persist(&mut self, fx: &mut Vec<Effect>) {
        if !self.edit.persist_scheduled {
            self.edit.persist_scheduled = true;
            self.schedule(TimerPurpose::PersistVocab, PERSIST_DELAY_MS, fx);
        }
    }

    pub(super) fn persist_timer_fired(&mut self) {
        self.edit.persist_scheduled = false;
    }

    /// Install once per typing-model load, independently of the
    /// predictor's lock. Late availability can refresh the current slate,
    /// never text.
    pub fn set_language_evidence(
        &mut self,
        evidence: Option<std::sync::Arc<crate::predict::language::LanguageEvidence>>,
    ) -> Vec<Effect> {
        let unchanged = match (&self.language_evidence, &evidence) {
            (Some(old), Some(new)) => std::sync::Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if unchanged {
            return Vec::new();
        }
        self.language_evidence = evidence;
        self.seed_language_context();
        let mut fx = Vec::new();
        // Publication precedes a host event, possibly a field switch. Only
        // refresh an owned composition; never adopt text from the old field
        // or issue editor mutations while installing a model snapshot.
        if let Some(typed) = self
            .editor
            .as_ref()
            .and_then(|ed| ed.composing.as_ref())
            .map(|c| c.text.clone())
        {
            self.request_suggestions(&typed, &mut fx);
        }
        fx
    }

    /// Reopened/moved editor context is independent of prediction timing.
    /// Replay at most eight completed tokens, oldest first, using exactly
    /// the commit estimator. Sentence punctuation does not reset language.
    pub(super) fn seed_language_context(&mut self) {
        self.language.reset_evidence();
        let Some(evidence) = &self.language_evidence else {
            return;
        };
        if !matches!(self.language, LangMode::Auto(_)) {
            return;
        }
        let Some(ed) = self
            .editor
            .as_ref()
            .filter(|ed| ed.profile.kind == EditorKind::Text)
        else {
            return;
        };
        let Some(before) = ed.before.as_deref() else {
            return;
        };
        let mut context = before;
        if let Some(comp) = &ed.composing {
            context = context.strip_suffix(&comp.text).unwrap_or("");
        } else if !context.ends_with(char::is_whitespace) {
            // The final token may be an untouched draft about to be adopted.
            context = context
                .rfind(char::is_whitespace)
                .map_or("", |at| &context[..at]);
        }
        if ed.sel_start > Utf16::of(before) {
            // The bounded host read may start in the middle of a word.
            context = context
                .find(char::is_whitespace)
                .map_or("", |at| &context[at..]);
        }
        for word in
            crate::predict::language::context_words(context, self.mod_locked(Modifier::Shift))
        {
            self.language.observe(&evidence.known_in(word));
        }
    }

    fn update_language_estimate(&mut self, word: &str) {
        if policy::is_protected_with_caps(word, self.mod_locked(Modifier::Shift))
            || !policy::is_wordlike(word)
        {
            return;
        }
        if matches!(self.language, LangMode::Auto(_))
            && let Some(evidence) = &self.language_evidence
        {
            self.language.observe(&evidence.known_in(word));
        }
    }
}

/// The strip for the same word a letter later (or earlier): a word already
/// shown keeps its slot, so a finger on its way to it still lands on it
/// (Hex's steady strip). Keep the typed word first and preserve the order
/// between priority groups. Another word, or next words, lay out afresh.
fn steady(
    shown: &[CandidateItem],
    items: Vec<CandidateItem>,
    autocorrect: Option<usize>,
    groups: &[usize; MAX_SHOWN],
) -> (Vec<CandidateItem>, Option<usize>) {
    let typed = |list: &[CandidateItem]| {
        list.first()
            .filter(|c| c.kind == "typed")
            .map(|c| c.text.to_lowercase())
    };
    let same_word = match (typed(shown), typed(&items)) {
        (Some(a), Some(b)) => a.starts_with(&b) || b.starts_with(&a),
        _ => false,
    };
    if !same_word {
        return (items, autocorrect);
    }
    let fix = autocorrect.and_then(|i| items.get(i)).cloned();
    let mut slots: Vec<Option<CandidateItem>> = vec![None; items.len()];
    let mut rest = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if i == 0 {
            slots[0] = Some(item);
            continue;
        }
        let was = shown
            .iter()
            .position(|s| s.kind != "typed" && s.text.to_lowercase() == item.text.to_lowercase());
        match was {
            Some(w) if w > 0 && w < slots.len() && groups[i] == groups[w] && slots[w].is_none() => {
                slots[w] = Some(item)
            }
            _ => rest.push(item),
        }
    }
    let mut rest = rest.into_iter();
    let out: Vec<CandidateItem> = slots
        .into_iter()
        .filter_map(|s| s.or_else(|| rest.next()))
        .collect();
    let autocorrect = fix.and_then(|f| out.iter().position(|c| *c == f));
    (out, autocorrect)
}
