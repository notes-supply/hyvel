//! Swipe typing: one finger sliding across the letter keys types a word.
//!
//! - **Start.** A press on a letter key of an ordinary text field becomes a
//!   swipe once the finger is half a key from where it went down, while it
//!   is the only finger and before the key's menu opened (a held key still
//!   opens its menu; a short slide is still a tap). Off in passwords, raw
//!   terminals and other non-text fields, with Ctrl or Alt held, and when
//!   `typing.swipe` is off.
//! - **While swiping.** The path is kept (bounded); each time it grows by
//!   most of a key a live decode is requested, and its best word is shown by
//!   the trail. Other fingers going down meanwhile type nothing.
//! - **Release.** The whole path is decoded on the swipe worker
//!   ([`Session::swipe_query`] / [`Session::swipe_result`], like
//!   suggestions). The word is typed as the composing word, after a space
//!   when it follows a word or punctuation, in the shift state of the
//!   release; the strip offers the other words the path may be. Picking one
//!   replaces it; typing continues it; one backspace removes it (and the
//!   space the swipe added).
//! - **Stale.** A result for a superseded request, another field, or a
//!   cursor or word that changed since the release types nothing.

use std::sync::Arc;

use crate::action::{Action, Modifier};
use crate::dataset::{GestureRef, Outcome, Via};
use crate::effect::{CandidateItem, Effect};
use crate::text::Utf16;
use crate::typing::KeyGrid;
use crate::typing::swipe::SwipeQuery;

use super::input::{Phase, Pointer};
use super::{Composing, EditorKind, Session};

/// A press becomes a swipe this far (key pitches) from where it went down …
const START_KEYS: f32 = 0.5;
/// … or this far when it went down soon after a tap: fast typing rolls a
/// finger into the next key without meaning to swipe.
const START_KEYS_AFTER_TAP: f32 = 1.0;
const AFTER_TAP_MS: u64 = 350;
/// A point joins the path once this far (key pitches) from the last one.
const STEP_KEYS: f32 = 0.05;
/// Path points kept; a longer path keeps every other point.
const MAX_POINTS: usize = 512;
/// A live decode is requested each time the path grows this much (key pitches).
const LIVE_STEP_KEYS: f32 = 0.7;
/// Words the decoder is asked for, and the strip offers.
const CHOICES: usize = 5;

pub(super) struct Track {
    pointer: i32,
    points: Vec<(f32, f32)>,
    /// When each point was reached (session clock, milliseconds).
    times: Vec<f64>,
    /// Path length so far and at the last live request (pixels).
    length: f32,
    live_at: f32,
    grid: Arc<KeyGrid>,
}

#[derive(Clone, Debug)]
struct Pending {
    request: u64,
    query: SwipeQuery,
    /// The editor when the request was made: a result for another field,
    /// cursor or composing word is stale.
    at: (u64, Utf16, Option<String>),
    gesture: Option<GestureRef>,
    shift: bool,
    caps: bool,
}

/// The composing word a swipe typed (valid while the composition is
/// exactly it).
#[derive(Clone, Debug)]
struct Swiped {
    instance: u64,
    start: Utf16,
    text: String,
    choices: Vec<String>,
    /// The swipe typed a space before the word.
    space: bool,
}

#[derive(Default)]
pub(super) struct SwipeState {
    pub(super) track: Option<Track>,
    pending: Option<Pending>,
    word: Option<Swiped>,
    /// When the last tap was released, and the pointer that went down
    /// soon after it (which needs the longer start distance).
    pub(super) last_tap_ms: Option<u64>,
    pub(super) after_tap: Option<i32>,
    /// When the point being handled was sampled (session clock, ms): the
    /// motion event's time, or a batched sample's.
    pub(super) clock_ms: f64,
    /// The pointer that went down last and when.
    down_ms: Option<(i32, f64)>,
    /// Letter keys of (bounds generation, layer).
    grid: Option<(u32, usize, Arc<KeyGrid>)>,
}

fn capitalised(w: &str) -> String {
    let mut c = w.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

impl Session {
    /// The letter keys of the shown layer, including both copies on a
    /// split layer, or `None` when it has fewer than two rows of letters
    /// (symbols, numbers).
    fn swipe_grid(&mut self) -> Option<Arc<KeyGrid>> {
        if let Some((g, l, k)) = &self.swipe.grid
            && *g == self.bounds_gen
            && *l == self.geom_layer
        {
            return Some(k.clone());
        }
        let keys: Vec<crate::typing::Key> = self
            .geom
            .iter()
            .filter_map(|g| match &self.resolved_key(g).tap {
                Action::Text(t) if t.chars().count() == 1 && t.chars().all(char::is_alphabetic) => {
                    let c = t.chars().next()?;
                    Some(crate::typing::Key {
                        code: c.to_lowercase().next().unwrap_or(c) as i32,
                        x: g.rect.x.round() as i32,
                        y: g.rect.y.round() as i32,
                        w: g.rect.w.round() as i32,
                        h: g.rect.h.round() as i32,
                    })
                }
                _ => None,
            })
            .collect();
        let grid = Arc::new(KeyGrid::from_keys(&keys)?);
        self.swipe.grid = Some((self.bounds_gen, self.geom_layer, grid.clone()));
        Some(grid)
    }

    fn swipe_allowed(&self) -> bool {
        self.cfg.swipe
            && crate::typing::profiles::model(self.language.layout()).is_some()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.profile.kind == EditorKind::Text)
            && !self.mod_active(Modifier::Ctrl)
            && !self.mod_active(Modifier::Alt)
            && self.popup.is_none()
    }

    /// Whether `p`, now at (`x`, `y`), becomes a swipe.
    pub(super) fn swipe_may_start(&mut self, p: &Pointer, x: f32, y: f32) -> bool {
        if !matches!(p.phase, Phase::Pending | Phase::AltPending { .. })
            || self.pointers.len() != 1
            || p.layer != self.geom_layer
            || !self.swipe_allowed()
        {
            return false;
        }
        let key = &self.layers[p.layer].rows[p.row][p.col];
        let letter = matches!(&key.tap, Action::Text(t)
            if t.chars().count() == 1 && t.chars().all(char::is_alphabetic));
        if !letter {
            return false;
        }
        let Some(grid) = self.swipe_grid() else {
            return false;
        };
        let (ux, uy) = (grid.pitch_x as f32, grid.pitch_y as f32);
        let start = if self.swipe.after_tap == Some(p.id) {
            START_KEYS_AFTER_TAP
        } else {
            START_KEYS
        };
        ((x - p.down.0) / ux).hypot((y - p.down.1) / uy) >= start
    }

    /// A pointer went down at `now_ms`: soon after a tap it needs the
    /// longer start distance to become a swipe.
    pub(super) fn swipe_pointer_down(&mut self, id: i32, now_ms: u64) {
        let soon = self
            .swipe
            .last_tap_ms
            .is_some_and(|t| now_ms.saturating_sub(t) < AFTER_TAP_MS);
        self.swipe.after_tap = soon.then_some(id);
        self.swipe.clock_ms = now_ms as f64;
        self.swipe.down_ms = Some((id, now_ms as f64));
    }

    pub(super) fn swipe_begin(&mut self, p: &Pointer, x: f32, y: f32, fx: &mut Vec<Effect>) {
        let Some(grid) = self.swipe_grid() else {
            return;
        };
        if let Phase::AltPending { timer } = p.phase {
            self.cancel_timer(timer, fx);
        }
        if let Some(q) = self.pointers.iter_mut().find(|q| q.id == p.id) {
            q.phase = Phase::Swiping;
        }
        self.copied_edited(self.swipe.clock_ms as u64, fx);
        self.dataset.touch_phase(p.id, "swiping");
        let down_ms = self
            .swipe
            .down_ms
            .filter(|d| d.0 == p.id)
            .map_or(self.swipe.clock_ms, |d| d.1);
        self.swipe.track = Some(Track {
            pointer: p.id,
            points: vec![p.down],
            times: vec![down_ms],
            length: 0.0,
            live_at: 0.0,
            grid,
        });
        fx.push(Effect::SwipeTrail {
            active: true,
            preview: None,
        });
        fx.push(Effect::Redraw { layout: false });
        self.swipe_extend(x, y, fx);
    }

    /// The swiping finger moved to (`x`, `y`).
    pub(super) fn swipe_extend(&mut self, x: f32, y: f32, fx: &mut Vec<Effect>) {
        let Some(t) = &mut self.swipe.track else {
            return;
        };
        let ux = t.grid.pitch_x as f32;
        let last = t.points.last().copied().unwrap_or((x, y));
        let step = (x - last.0).hypot(y - last.1);
        if step < STEP_KEYS * ux {
            return;
        }
        t.points.push((x, y));
        t.times.push(self.swipe.clock_ms);
        t.length += step;
        if t.points.len() > MAX_POINTS {
            let end = (t.points.pop(), t.times.pop());
            t.points = t.points.iter().copied().step_by(2).collect();
            t.times = t.times.iter().copied().step_by(2).collect();
            t.points.extend(end.0);
            t.times.extend(end.1);
        }
        if t.length - t.live_at >= LIVE_STEP_KEYS * ux {
            t.live_at = t.length;
            let (path, times) = (t.points.clone(), t.times.clone());
            self.swipe_request(path, times, true, None, fx);
        }
    }

    fn swipe_request(
        &mut self,
        path: Vec<(f32, f32)>,
        times: Vec<f64>,
        live: bool,
        gesture: Option<GestureRef>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(grid) = self.swipe.track.as_ref().map(|t| t.grid.clone()) else {
            return;
        };
        let Some(ed) = self.editor.as_ref() else {
            return;
        };
        let at = (
            ed.instance,
            ed.sel_start,
            ed.composing.as_ref().map(|c| c.text.clone()),
        );
        let before = ed.before.clone().unwrap_or_else(|| ed.tail.clone());
        let request = self.next_id();
        self.swipe.pending = Some(Pending {
            request,
            query: SwipeQuery {
                dictionary: self.android_words().cloned(),
                path,
                times,
                grid,
                before,
                mode: self.lang_mode(),
                live,
            },
            at,
            gesture,
            shift: self.shift_letters()
                || (self.edit.sentence_shift == super::editing::SentenceShift::AfterMark
                    && self.swipe_needs_space()),
            caps: self.mod_locked(Modifier::Shift),
        });
        fx.push(Effect::Swipe { request });
    }

    /// The swiping finger lifted at (`x`, `y`): decode the whole path. The
    /// dataset records the gesture as a swipe; the word, once decoded, is
    /// its edit.
    pub(super) fn swipe_finish(&mut self, pid: i32, x: f32, y: f32, fx: &mut Vec<Effect>) {
        self.swipe_extend(x, y, fx);
        let Some(t) = self.swipe.track.take_if(|t| t.pointer == pid) else {
            return;
        };
        self.swipe.track = Some(Track {
            points: Vec::new(),
            times: Vec::new(),
            ..t
        });
        let gesture = if self.dataset.recording() {
            self.dataset.touch_outcome(pid, Outcome::Swipe);
            self.dataset
                .begin_touch_cause(pid, "swipe".into(), Via::Swipe);
            self.dataset.end_cause();
            self.dataset.gesture_ref(pid)
        } else {
            None
        };
        let (mut path, mut times) = (t.points, t.times);
        if path.last() != Some(&(x, y)) {
            path.push((x, y));
            times.push(self.swipe.clock_ms);
        }
        self.swipe_request(path, times, false, gesture, fx);
        self.swipe.track = None;
        fx.push(Effect::SwipeTrail {
            active: false,
            preview: None,
        });
    }

    /// Cancellation (`ACTION_CANCEL`, hide, resize, editor change): the
    /// swipe types nothing.
    pub(super) fn swipe_cancel(&mut self, fx: &mut Vec<Effect>) {
        // The finger may already be up while a final decode is pending.
        self.swipe.pending = None;
        if self.swipe.track.take().is_some() {
            fx.push(Effect::SwipeTrail {
                active: false,
                preview: None,
            });
        }
    }

    /// A dictionary change invalidates a read, not the gesture. Keep the
    /// original editor anchor and shift state on a new request. An active
    /// finger will supply its next preview or final read on its own.
    pub(super) fn swipe_dictionary_changed(&mut self, fx: &mut Vec<Effect>) {
        let Some(mut pending) = self.swipe.pending.take() else {
            return;
        };
        if pending.query.live {
            fx.push(Effect::SwipeTrail {
                active: true,
                preview: None,
            });
            return;
        }
        let request = self.next_id();
        pending.request = request;
        pending.query.dictionary = self.android_words().cloned();
        self.swipe.pending = Some(pending);
        fx.push(Effect::Swipe { request });
    }

    /// The newest swipe request, for the worker (`None` once superseded).
    pub fn swipe_query(&self, request: u64) -> Option<SwipeQuery> {
        self.swipe
            .pending
            .as_ref()
            .filter(|p| p.request == request)
            .map(|p| p.query.clone())
    }

    /// The worker decoded request `request` as `words` (best first).
    pub fn swipe_result(
        &mut self,
        request: u64,
        read: impl Into<crate::typing::swipe::Read>,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        let read = read.into();
        let words = read.words;
        // Superseded (a live preview overtaken by the path, or the release
        // by a newer swipe): nothing to do.
        let Some(p) = self.swipe.pending.as_ref().filter(|p| p.request == request) else {
            return fx;
        };
        let cased = |w: &String| {
            if p.caps {
                w.to_uppercase()
            } else if p.shift {
                capitalised(w)
            } else {
                w.clone()
            }
        };
        let raw = words;
        let mut words: Vec<String> = raw
            .iter()
            .filter(|w| !self.is_suppressed(w))
            .map(cased)
            .collect();
        let mut seen = std::collections::HashSet::new();
        words.retain(|w| seen.insert(w.clone()));
        if p.query.live {
            if self.swipe.track.is_some() {
                fx.push(Effect::SwipeTrail {
                    active: true,
                    preview: words.first().cloned(),
                });
            }
            return fx;
        }
        let p = self
            .swipe
            .pending
            .take()
            .unwrap_or_else(|| unreachable!("checked"));
        let current = self.editor.as_ref().map(|ed| {
            (
                ed.instance,
                ed.sel_start,
                ed.composing.as_ref().map(|c| c.text.clone()),
            )
        });
        if current.as_ref() != Some(&p.at) || words.is_empty() {
            return fx;
        }
        self.stats.swipes += 1;
        let decoded = (!read.costs.is_empty()).then(|| crate::dataset::Decoded {
            readings: (raw.iter().zip(&read.costs).take(4))
                .map(|(w, &c)| crate::dataset::Scored {
                    text: w.clone(),
                    cost: c as f32,
                })
                .collect(),
            decode_us: read.decode_us,
            ..Default::default()
        });
        self.swipe_type(words, p.gesture, p.shift && !p.caps, decoded, &mut fx);
        fx
    }

    /// Whether a swiped word after the text before the cursor needs a space.
    fn swipe_needs_space(&self) -> bool {
        let Some(ed) = self.editor.as_ref() else {
            return false;
        };
        let before = ed.before.as_deref().unwrap_or(&ed.tail);
        before
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || ".,;:!?)]}\"”’»›…".contains(c))
    }

    fn swipe_type(
        &mut self,
        words: Vec<String>,
        gesture: Option<GestureRef>,
        one_shot: bool,
        decoded: Option<crate::dataset::Decoded>,
        fx: &mut Vec<Effect>,
    ) {
        let Some(word) = words.first().cloned() else {
            return;
        };
        // A word typed before the swipe ends as typed.
        self.finalize_composition(fx);
        let recorded = gesture.is_some_and(|g| self.dataset.begin_gesture_cause(g));
        let space = self.swipe_needs_space();
        if space {
            self.insert(" ", super::editing::Origin::Typing, fx);
        }
        let Some(ed) = &mut self.editor else {
            self.dataset.end_cause();
            return;
        };
        ed.cursor_relocated = false;
        ed.key_edit_pending = false;
        let start = ed.sel_start;
        ed.composing = Some(Composing {
            direct: false,
            share: false,
            raw: None,
            text: word.clone(),
            original: None,
            start,
            touches: Vec::new(),
            fast: Default::default(),
        });
        ed.append(&word);
        ed.sel_start = start + Utf16::of(&word);
        ed.sel_end = ed.sel_start;
        let instance = ed.instance;
        self.push_expected(fx);
        fx.push(Effect::SetComposing { text: word.clone() });
        if recorded {
            self.ds_compose(&word, &word, None, false, decoded);
        } else {
            // A decode or dictionary retry can outlast a recording pause.
            // As when resuming mid-word, keep editing but redact the word.
            self.dataset.word(true);
        }
        self.dataset.end_cause();
        // Shift applied to the word (caps lock stays on).
        if one_shot {
            self.consume_modifiers(fx);
        }
        self.edit.invalidate_prediction();
        self.swipe.word = Some(Swiped {
            instance,
            start,
            text: word,
            choices: words,
            space,
        });
        self.show_swipe_choices(fx);
        fx.push(Effect::Redraw { layout: true });
    }

    /// The swiped word, if it is still exactly the composition.
    fn swiped(&self) -> Option<&Swiped> {
        let w = self.swipe.word.as_ref()?;
        let ed = self.editor.as_ref()?;
        let c = ed.composing.as_ref()?;
        (ed.instance == w.instance && c.start == w.start && c.text == w.text).then_some(w)
    }

    fn show_swipe_choices(&mut self, fx: &mut Vec<Effect>) {
        let Some(w) = self.swiped() else {
            return;
        };
        let items = w
            .choices
            .iter()
            .take(CHOICES)
            .enumerate()
            .map(|(i, c)| CandidateItem {
                text: c.clone(),
                kind: if i == 0 { "typed" } else { "swipe" },
            })
            .collect();
        self.set_candidates(items, None, fx);
    }

    /// Backspace right after a swipe removes the whole word, and the space
    /// the swipe typed before it. False when the composition is not a
    /// swiped word (ordinary backspace applies).
    pub(super) fn swipe_backspace(&mut self, fx: &mut Vec<Effect>) -> bool {
        let Some(w) = self.swiped().cloned() else {
            self.swipe.word = None;
            return false;
        };
        self.swipe.word = None;
        let Some(ed) = &mut self.editor else {
            return false;
        };
        if ed.sel_start != ed.sel_end {
            return false;
        }
        ed.composing = None;
        if let Some(b) = &mut ed.before {
            if b.ends_with(&w.text) {
                b.truncate(b.len() - w.text.len());
            }
        } else if ed.tail.ends_with(&w.text) {
            let n = ed.tail.len() - w.text.len();
            ed.tail.truncate(n);
        }
        ed.sel_start = w.start;
        ed.sel_end = w.start;
        fx.push(Effect::CommitText {
            text: String::new(),
        });
        self.push_expected(fx);
        self.ds_compose_delete(Some(&w.text), "");
        self.edit.invalidate_prediction();
        self.set_candidates(Vec::new(), None, fx);
        let before_space = self
            .editor
            .as_ref()
            .is_some_and(|ed| ed.before.as_deref().unwrap_or(&ed.tail).ends_with(' '));
        if w.space && before_space {
            self.backspace(0, fx);
        } else {
            self.request_predictions(fx);
        }
        true
    }
}
