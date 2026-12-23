//! Pointer interaction: the one owner of every gesture on the key surface.
//!
//! Each pointer carries a [`Phase`]. Ordinary keys fire on release (or when
//! another key goes down: rollover). Space drags the cursor sideways and
//! types itself otherwise. Repeating keys fire on press
//! and repeat; Delete fires on release, repeats held still (characters, then
//! whole words) and slid left selects whole words to delete (hex's). Keys
//! with a hold menu wait `alt delay`; releasing earlier
//! types the key, holding longer opens the menu, and then movement selects
//! and release commits exactly one entry (none if the finger slid away).
//!
//! Rules that keep gestures from competing:
//! - A second key going down resolves waiting keys (including keys whose
//!   menu has not opened) as taps.
//! - A second key going down while a menu is open closes the menu without
//!   typing anything, then acts normally.
//! - Cancellation (`ACTION_CANCEL`, hide, resize, new editor, new
//!   configuration) closes a menu and types nothing.
//! - Menu picks name the menu (`popup id`); a pick for a menu that has since
//!   closed or been replaced is ignored.
//! - Keys with a hold menu never drag, repeat or modify (the built-in
//!   layouts), so menu and repeat timers never run on the same key.

use crate::action::{Action, Modifier};
use crate::dataset::{MotionAction, MotionInput, Outcome, PopupTrace, Via};
use crate::effect::{Effect, HapticKind};
use crate::layout::{self, PopupGeom, Rect};

use super::editing::SentenceShift;
use super::{Latch, Session, TimerPurpose, single_ascii_alnum};

/// A repeating key (Delete, the arrows) starts this long after the hold
/// delay (the setting; a menu opens at the hold delay).
const REPEAT_AFTER_HOLD_MS: u32 = 100;
const REPEAT_INTERVAL_MS: u32 = 60;
/// A second Shift tap this soon locks it.
const DOUBLE_TAP_MS: u32 = 300;
const RELEASE_TICK_MS: u64 = 200;
// Delete, as hex's (KeyboardLayout.kt, DeleteSlide.kt; Gboard's numbers):
// a slide left selects the word before the cursor after 53 dp, one more
// every 36 dp; a press that moved 32 dp left types no delete; held within
// 8 dp it repeats characters.
const DELETE_START_DP: f32 = 53.0;
const DELETE_STEP_DP: f32 = 36.0;
const DELETE_CANCEL_DP: f32 = 32.0;
const DELETE_STILL_DP: f32 = 8.0;
/// The space bar's cursor drag (hex's KeyboardLayout.kt, Gboard's numbers).
const SCRUB_START_DP: f32 = 17.0;
const SCRUB_STEP_DP: f32 = 12.6;
const SCRUB_QUICK_MS: u64 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Ordinary key; fires on release (or when another key goes down).
    Pending,
    /// 0 is the centre, 1..=4 the directions, None cancels.
    Flick(Option<usize>),
    Repeating {
        timer: u64,
    },
    ModifierHeld(Modifier),
    /// Key with a hold menu, before the menu opens.
    AltPending {
        timer: u64,
    },
    /// This pointer owns the open hold menu.
    AltOpen,
    /// A `hold = "cursor"` key (space) before any sideways drag: releases
    /// as its tap.
    CursorPending,
    /// Dragging the cursor: `steps` Left/Right moves done so far (signed,
    /// relative to the press); nothing is typed on release.
    Scrubbing {
        steps: i32,
    },
    /// A letter key slid across the letters (see `swipe.rs`): the path is
    /// decoded on release; nothing is typed until then.
    Swiping,
    /// A layer switch (?123, ABC) switches on press. Sliding to a
    /// different text key on the new layer types it and returns to `from`.
    LayerHeld {
        from: usize,
    },
    /// Delete before it types: on lift, unless it slid or held.
    Deleting {
        /// The repeat (or next word) timer; none once the finger moved.
        timer: Option<u64>,
        /// Farthest travel left of the press (px).
        farthest: i32,
        /// Holding deleted: the lift types nothing more.
        repeated: bool,
        /// Repeat by word after the first eligible boundary.
        by_word: bool,
        /// Words a slide selects; `None` before it starts.
        words: Option<usize>,
    },
    Done,
}

#[derive(Clone, Debug)]
pub(super) struct Pointer {
    pub(super) id: i32,
    pub(super) key_id: u32,
    pub(super) layer: usize,
    pub(super) row: usize,
    pub(super) col: usize,
    pub(super) phase: Phase,
    /// Where the finger went down (an opening menu's "not moved" anchor).
    pub(super) down: (f32, f32),
    pub(super) down_ms: u64,
}

/// One entry of an open hold menu, resolved when the menu opened (shift
/// state included), so what is shown is what is typed.
#[derive(Clone, Debug)]
pub(super) struct PopupItem {
    pub(super) action: Action,
    pub(super) label: String,
    pub(super) spoken: String,
    /// Commands without a label of their own show their icon (copy, undo…).
    pub(super) icon: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub(super) struct Popup {
    /// Interaction token; stale picks name an older one.
    pub(super) id: u64,
    /// Owning pointer; `None` when opened by an accessibility action.
    pub(super) pointer: Option<i32>,
    pub(super) key_id: u32,
    pub(super) key_rect: Rect,
    pub(super) items: Vec<PopupItem>,
    pub(super) geom: PopupGeom,
    pub(super) selected: Option<usize>,
    /// Until the finger moves half a cell from here, the default stays
    /// selected (it need not lie under the finger: other row, edge clamp).
    pub(super) anchor: Option<(f32, f32)>,
}

impl Session {
    // ---- pointers -------------------------------------------------------

    /// `bounds_gen` is the geometry generation the host drew and hit-tested
    /// against; touches against stale geometry are dropped.
    pub fn pointer_down(
        &mut self,
        id: i32,
        x: f32,
        y: f32,
        bounds_gen: u32,
        now_ms: u64,
    ) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset.set_clock(now_ms);
        if bounds_gen != self.bounds_gen {
            self.stats.dropped_touches += 1;
            self.ds_touch_rejected(id, x, y, Outcome::StaleGeometry);
            return fx;
        }
        // While one finger swipes, others type nothing.
        if self.swipe.track.is_some() {
            self.ds_touch_rejected(id, x, y, Outcome::Cancelled);
            return fx;
        }
        // A menu that is open when another key goes down closes untyped.
        if self.popup.is_some() {
            self.close_popup(&mut fx);
        }
        // Another key going down commits rolled-over ordinary keys (and
        // keys whose menu has not opened yet), in press order.
        let ids: Vec<i32> = self.pointers.iter().map(|p| p.id).collect();
        for pid in ids {
            let Some(p) = self.pointers.iter().find(|p| p.id == pid).cloned() else {
                continue;
            };
            match p.phase {
                Phase::LayerHeld { .. } => self.set_phase(pid, Phase::Done),
                Phase::Deleting { .. } => {
                    self.set_phase(pid, Phase::Done);
                    let outcome = self.delete_lift(&p, Via::Rollover, now_ms, &mut fx);
                    self.dataset.touch_outcome(pid, outcome);
                }
                Phase::Flick(choice) => {
                    self.set_phase(pid, Phase::Done);
                    let outcome = self.finish_flick(&p, choice, Via::Rollover, now_ms, &mut fx);
                    self.dataset.touch_outcome(pid, outcome);
                }
                Phase::Pending | Phase::CursorPending | Phase::AltPending { .. } => {
                    if let Phase::AltPending { timer } = p.phase {
                        self.cancel_timer(timer, &mut fx);
                    }
                    self.set_phase(pid, Phase::Done);
                    self.dataset.touch_outcome(pid, Outcome::RolloverTap);
                    let action = self.tap_action(&self.layers[p.layer].rows[p.row][p.col]);
                    self.perform_at(
                        pid,
                        Via::Rollover,
                        &action,
                        p.key_id,
                        p.down,
                        now_ms,
                        &mut fx,
                    );
                }
                _ => {}
            }
        }
        // Resolving a held ABC or かな may have replaced the keys the
        // second finger saw. Do not hit-test that press on the new layout.
        if bounds_gen != self.bounds_gen {
            self.stats.dropped_touches += 1;
            self.ds_touch_rejected(id, x, y, Outcome::StaleGeometry);
            return fx;
        }
        let Some(g) = self.key_at(x, y).cloned() else {
            self.stats.dropped_touches += 1;
            self.ds_touch_rejected(id, x, y, Outcome::NoKey);
            return fx;
        };
        let layer = self.geom_layer;
        let key = &self.layers[layer].rows[g.row][g.col];
        let flick = self.is_flick_key(&g);
        let phase_name = if flick {
            "flick"
        } else if key.hold == Some(Action::Cursor) {
            "cursor_pending"
        } else if !key.alts.is_empty() {
            "alt_pending"
        } else if matches!(key.tap, Action::Modifier(_)) {
            "modifier_held"
        } else if key.tap == Action::Backspace {
            "deleting"
        } else if matches!(key.tap, Action::Layer(_)) {
            "layer_held"
        } else if key.tap.repeats() {
            "repeating"
        } else {
            "pending"
        };
        self.ds_touch_down(id, x, y, &g, phase_name);
        self.swipe_pointer_down(id, now_ms);
        let key = &self.layers[layer].rows[g.row][g.col];
        let phase = if flick {
            fx.push(Effect::Redraw { layout: true });
            Phase::Flick(Some(0))
        } else if key.hold == Some(Action::Cursor) {
            Phase::CursorPending
        } else if !key.alts.is_empty() {
            let timer = self.schedule(TimerPurpose::Popup(id), self.cfg.hold_ms, &mut fx);
            Phase::AltPending { timer }
        } else if let Action::Modifier(m) = key.tap {
            let st = &mut self.mods[m.index()];
            st.prior = st.latch;
            st.held_by = Some(id);
            st.used_while_held = false;
            // Labels change (e.g. uppercase while shift is held).
            fx.push(Effect::Redraw { layout: true });
            Phase::ModifierHeld(m)
        } else if matches!(key.tap, Action::Layer(_)) {
            // ?123 switches as it goes down, as Gboard's and hex's.
            let from = self.latched_layer;
            let layer_action = key.tap.clone();
            self.ds_cause(id, &layer_action, Via::Tap);
            self.perform(&layer_action, now_ms, &mut fx);
            self.dataset.end_cause();
            Phase::LayerHeld { from }
        } else if key.tap == Action::Backspace {
            let delay = self.cfg.hold_ms + REPEAT_AFTER_HOLD_MS;
            let timer = self.schedule(TimerPurpose::Repeat(id), delay, &mut fx);
            Phase::Deleting {
                timer: Some(timer),
                farthest: 0,
                repeated: false,
                by_word: false,
                words: None,
            }
        } else if key.tap.repeats() {
            let action = self.tap_action(key);
            self.ds_cause(id, &action, Via::Tap);
            self.perform(&action, now_ms, &mut fx);
            self.dataset.end_cause();
            let delay = self.cfg.hold_ms + REPEAT_AFTER_HOLD_MS;
            let timer = self.schedule(TimerPurpose::Repeat(id), delay, &mut fx);
            Phase::Repeating { timer }
        } else {
            Phase::Pending
        };
        self.pointers.push(Pointer {
            id,
            key_id: g.id,
            layer,
            row: g.row,
            col: g.col,
            phase,
            down: (x, y),
            down_ms: now_ms,
        });
        fx.extend(self.haptic(HapticKind::Press));
        fx.push(Effect::Redraw { layout: false });
        fx
    }

    /// Finger movement: a swipe (see `swipe.rs`), the cursor drag, or an
    /// open hold menu's selection following the finger (effects only when
    /// it changes).
    pub fn pointer_move(&mut self, id: i32, x: f32, y: f32) -> Vec<Effect> {
        let mut fx = Vec::new();
        if let Some(p) = self.pointers.iter().find(|p| p.id == id).cloned() {
            if let Phase::Flick(previous) = p.phase {
                let choice = self.flick_choice(&p, x, y);
                if choice != previous {
                    self.set_phase(id, Phase::Flick(choice));
                    fx.push(Effect::Redraw { layout: true });
                }
                return fx;
            }
            if p.phase == Phase::Swiping {
                self.swipe_extend(x, y, &mut fx);
                return fx;
            }
            if self.swipe_may_start(&p, x, y) {
                self.swipe_begin(&p, x, y, &mut fx);
                return fx;
            }
            if matches!(p.phase, Phase::Deleting { .. }) {
                self.delete_track(&p, x, &mut fx);
                return fx;
            }
        }
        if self.pointers.iter().any(|p| {
            p.id == id && matches!(p.phase, Phase::CursorPending | Phase::Scrubbing { .. })
        }) {
            if let Some(p) = self.pointers.iter().find(|p| p.id == id).cloned() {
                self.scrub_to(&p, x, self.swipe.clock_ms, &mut fx);
            }
            return fx;
        }
        self.popup_track(id, x, y, &mut fx);
        fx
    }

    /// `x`, `y`: where the finger left the screen (the final selection of an
    /// open hold menu).
    pub fn pointer_up(&mut self, id: i32, x: f32, y: f32, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset.set_clock(now_ms);
        let Some(pos) = self.pointers.iter().position(|p| p.id == id) else {
            // A touch that typed nothing (no key, stale geometry): its release.
            if self.dataset.recording() {
                let under = self.key_at(x, y).map(|g| g.id);
                self.dataset.touch_up(id, x, y, under, Outcome::Cancelled);
            }
            return fx;
        };
        if self.popup.as_ref().is_some_and(|p| p.pointer == Some(id)) {
            self.popup_track(id, x, y, &mut fx);
        }
        let under = self
            .dataset
            .recording()
            .then(|| self.key_at(x, y).map(|g| g.id))
            .flatten();
        let p = self.pointers.remove(pos);
        let outcome = match p.phase {
            Phase::Flick(_) => {
                self.finish_flick(&p, self.flick_choice(&p, x, y), Via::Tap, now_ms, &mut fx)
            }
            Phase::Pending | Phase::AltPending { .. } => {
                if let Phase::AltPending { timer } = p.phase {
                    self.cancel_timer(timer, &mut fx);
                }
                let action = self.tap_action(&self.layers[p.layer].rows[p.row][p.col]);
                self.perform_at(id, Via::Tap, &action, p.key_id, p.down, now_ms, &mut fx);
                Outcome::Tap
            }
            Phase::AltOpen => {
                if self.commit_popup(now_ms, &mut fx) {
                    Outcome::PopupPick
                } else {
                    Outcome::PopupDismissed
                }
            }
            // The release position is part of the drag; a drag types nothing.
            Phase::CursorPending => {
                self.scrub_to(&p, x, now_ms as f64, &mut fx);
                if self.scrub_steps(&p, x, now_ms as f64).is_none() {
                    let action = self.tap_action(&self.layers[p.layer].rows[p.row][p.col]);
                    self.ds_cause(id, &action, Via::Tap);
                    self.perform(&action, now_ms, &mut fx);
                    self.dataset.end_cause();
                    Outcome::Tap
                } else {
                    Outcome::Scrub
                }
            }
            Phase::Scrubbing { .. } => {
                self.scrub_to(&p, x, now_ms as f64, &mut fx);
                Outcome::Scrub
            }
            Phase::Swiping => {
                self.swipe_finish(id, x, y, &mut fx);
                Outcome::Swipe
            }
            Phase::Deleting { .. } => self.delete_lift(&p, Via::Tap, now_ms, &mut fx),
            Phase::LayerHeld { from } => {
                if let Some((key_id, action)) = self.slid_onto(&p, x, y) {
                    self.perform_at(id, Via::Tap, &action, key_id, (x, y), now_ms, &mut fx);
                    self.latched_layer = from;
                }
                Outcome::Tap
            }
            Phase::Repeating { timer } => {
                self.cancel_timer(timer, &mut fx);
                Outcome::Repeat
            }
            Phase::ModifierHeld(m) => {
                // Slid from Shift onto a key: it types it shifted, and the
                // case goes back to what it was.
                if m == Modifier::Shift
                    && !self.mods[m.index()].used_while_held
                    && let Some((key_id, action)) = self.slid_onto(&p, x, y)
                {
                    self.perform_at(id, Via::Tap, &action, key_id, (x, y), now_ms, &mut fx);
                }
                self.ds_cause(id, &Action::Modifier(m), Via::Tap);
                self.release_modifier(m, now_ms, &mut fx);
                self.dataset.end_cause();
                Outcome::Modifier
            }
            Phase::Done => Outcome::Cancelled,
        };
        if outcome == Outcome::Tap {
            self.swipe.last_tap_ms = Some(now_ms);
        }
        // Gboard's second, lighter tick for a key held a while (none at
        // 190 ms, one at 200 ms: hex's `KeyCap.typedOnLift`).
        if matches!(outcome, Outcome::Tap | Outcome::PopupPick)
            && now_ms.saturating_sub(p.down_ms) >= RELEASE_TICK_MS
        {
            fx.extend(self.haptic(HapticKind::Release));
        }
        self.dataset.touch_up(id, x, y, under, outcome);
        self.set_layer_state(&mut fx);
        fx.push(Effect::Redraw { layout: false });
        fx
    }

    /// One whole motion event from the host: the gesture logic sees what
    /// `pointer_down`/`pointer_move`/`pointer_up` always saw (the event's own
    /// position of the pointer that changed, and every pointer's position
    /// when moving); while recording, every pointer's samples, batched
    /// history included, are kept with their gestures.
    pub fn motion(&mut self, m: &MotionInput) -> Vec<Effect> {
        let mut fx = Vec::new();
        let Some(actor) = m.pointers.get(m.action_index) else {
            return fx;
        };
        self.dataset.set_clock(m.time_ms);
        self.dataset.set_device(m.device);
        self.swipe.clock_ms = m.time_ms as f64;
        let samples = |s: &mut Session, p: &crate::dataset::PointerTrack, event| {
            s.dataset
                .touch_samples(p.id, event, m.time_ms, &p.samples, m.history_dropped);
        };
        let others = |s: &mut Session, event: MotionAction| {
            for (i, p) in m.pointers.iter().enumerate() {
                if i != m.action_index {
                    samples(s, p, event);
                }
            }
        };
        match m.action {
            MotionAction::Down | MotionAction::PointerDown => {
                others(self, MotionAction::Move);
                // The rollover event can carry the first movement of an
                // already held finger. Resolve its direction before typing.
                if m.action == MotionAction::PointerDown && m.bounds_gen == self.bounds_gen {
                    for p in &m.pointers {
                        if let Some(c) = p.current()
                            && matches!(self.phase_of(p.id), Some(Phase::Flick(_)))
                        {
                            fx.extend(self.pointer_move(p.id, c.x, c.y));
                        }
                    }
                }
                if let Some(c) = actor.current() {
                    fx.extend(self.pointer_down(actor.id, c.x, c.y, m.bounds_gen, m.time_ms));
                }
                samples(self, actor, m.action);
            }
            MotionAction::Move => {
                for p in &m.pointers {
                    samples(self, p, MotionAction::Move);
                    // A swipe's path includes the batched history.
                    if self.swipe.track.is_some() && self.phase_of(p.id) == Some(Phase::Swiping) {
                        for s in &p.samples[..p.samples.len().saturating_sub(1)] {
                            self.swipe.clock_ms = m.time_ms as f64 + f64::from(s.dt_ms);
                            self.swipe_extend(s.x, s.y, &mut fx);
                        }
                        self.swipe.clock_ms = m.time_ms as f64;
                    }
                    if let Some(c) = p.current() {
                        fx.extend(self.pointer_move(p.id, c.x, c.y));
                    }
                }
            }
            MotionAction::Up | MotionAction::PointerUp => {
                others(self, MotionAction::Move);
                samples(self, actor, m.action);
                if let Some(c) = actor.current() {
                    fx = self.pointer_up(actor.id, c.x, c.y, m.time_ms);
                }
            }
            MotionAction::Cancel => {
                for p in &m.pointers {
                    samples(self, p, MotionAction::Cancel);
                }
                // A delete slide's selection goes back to the cursor.
                self.delete_slide_end(false, &mut fx);
                fx.extend(self.cancel_all());
                self.ds_release_idle();
            }
            MotionAction::Other => {}
        }
        fx
    }

    /// Cancel every active pointer (and any open hold menu) without
    /// performing anything: used for `ACTION_CANCEL`, window hide, resize,
    /// editor and configuration changes.
    pub fn cancel_all(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.swipe_cancel(&mut fx);
        self.dataset.touch_cancel_all();
        let had_pointers = !self.pointers.is_empty();
        for p in std::mem::take(&mut self.pointers) {
            if let Phase::Repeating { timer }
            | Phase::AltPending { timer }
            | Phase::Deleting {
                timer: Some(timer), ..
            } = p.phase
            {
                self.cancel_timer(timer, &mut fx)
            }
        }
        self.delete_slide = None;
        for m in &mut self.mods {
            if m.held_by.take().is_some() {
                m.latch = m.prior;
            }
        }
        let had_popup = self.popup.take().is_some();
        self.set_layer_state(&mut fx);
        if had_pointers || had_popup {
            fx.push(Effect::Redraw { layout: true });
        }
        fx
    }

    /// The key a finger slid onto from ?123 or Shift and lifted on, and what
    /// it types there: only a key that types text (hex's `slideOver`).
    fn slid_onto(&self, p: &Pointer, x: f32, y: f32) -> Option<(u32, Action)> {
        let g = self.key_at(x, y)?;
        // Compare both points on the new layer. A tap on 123 uncovers
        // the keypad's * under the finger without sliding onto it.
        if g.hit.contains(p.down.0, p.down.1) {
            return None;
        }
        let action = self.tap_action(&self.layers[self.geom_layer].rows[g.row][g.col]);
        matches!(action, Action::Text(_)).then_some((g.id, action))
    }

    /// Perform a key's tap as touched at `at` (where the finger went down):
    /// a typed character keeps that point for the engine's spatial model.
    #[expect(
        clippy::too_many_arguments,
        reason = "The tap, its pointer (for the dataset's cause) and its engine touch point"
    )]
    fn perform_at(
        &mut self,
        pointer: i32,
        via: Via,
        action: &Action,
        key_id: u32,
        at: (f32, f32),
        now_ms: u64,
        fx: &mut Vec<Effect>,
    ) {
        self.ds_cause(pointer, action, via);
        self.touch_at = Some(self.typing_touch(key_id, at));
        self.perform(action, now_ms, fx);
        self.touch_at = None;
        self.dataset.end_cause();
    }

    /// Activate a key by id without touch, e.g. from an accessibility
    /// service. Uses the same action path as a tap.
    pub fn activate_key(&mut self, key_id: u32, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.dataset.set_clock(now_ms);
        if self.popup.is_some() {
            self.close_popup(&mut fx);
        }
        let Some(g) = self.geom.iter().find(|g| g.id == key_id).cloned() else {
            return fx;
        };
        let action = self.tap_action(&self.layers[self.geom_layer].rows[g.row][g.col]);
        self.ds_activation("activate_key", Some(key_id), Some(&action));
        if let Action::Modifier(m) = action {
            let st = &mut self.mods[m.index()];
            st.prior = st.latch;
            self.release_modifier(m, now_ms, &mut fx);
        } else {
            self.perform(&action, now_ms, &mut fx);
        }
        self.dataset.end_cause();
        // Same configured feedback as a touch (the host never adds its own).
        fx.extend(self.haptic(HapticKind::Press));
        self.set_layer_state(&mut fx);
        fx.push(Effect::Redraw { layout: true });
        fx
    }

    /// The accessible equivalent of space's drag (no gesture): the
    /// text-editing keys.
    pub fn activate_hold(&mut self, key_id: u32, now_ms: u64) -> Vec<Effect> {
        let mut fx = self.cancel_all();
        self.dataset.set_clock(now_ms);
        let Some(g) = self.geom.iter().find(|g| g.id == key_id).cloned() else {
            return fx;
        };
        if self.layers[self.geom_layer].rows[g.row][g.col].hold != Some(Action::Cursor) {
            return fx;
        }
        let action = Action::TextEdit;
        self.ds_activation("activate_hold", Some(key_id), Some(&action));
        self.perform(&action, now_ms, &mut fx);
        self.dataset.end_cause();
        fx.extend(self.haptic(HapticKind::Hold));
        self.set_layer_state(&mut fx);
        fx.push(Effect::Redraw { layout: true });
        fx
    }

    /// Open a key's hold menu without a gesture (accessibility): its entries
    /// become focusable and are picked with [`Session::pick_alternative`].
    pub fn open_alternatives(&mut self, key_id: u32) -> Vec<Effect> {
        let mut fx = self.cancel_all();
        let Some(g) = self.geom.iter().find(|g| g.id == key_id).cloned() else {
            return fx;
        };
        if self.open_popup(None, &g) {
            self.ds_activation("open_alternatives", Some(key_id), None);
            self.dataset.end_cause();
            fx.push(Effect::Redraw { layout: true });
        }
        fx
    }

    /// Pick entry `index` of menu `popup_id` (accessibility, or a host that
    /// offers the menu as buttons). Stale menus are ignored.
    pub fn pick_alternative(&mut self, popup_id: u64, index: usize, now_ms: u64) -> Vec<Effect> {
        let mut fx = Vec::new();
        let valid = self
            .popup
            .as_ref()
            .is_some_and(|p| p.id == popup_id && index < p.items.len() && p.pointer.is_none());
        if !valid {
            self.stats.stale_popup_picks += 1;
            return fx;
        }
        self.dataset.set_clock(now_ms);
        let (key, item) = self.popup.as_ref().map_or((None, None), |p| {
            (Some(p.key_id), p.items.get(index).map(|i| i.action.clone()))
        });
        self.ds_activation("pick_alternative", key, item.as_ref());
        if let Some(p) = &mut self.popup {
            p.selected = Some(index);
        }
        self.commit_popup(now_ms, &mut fx);
        self.dataset.end_cause();
        fx.extend(self.haptic(HapticKind::Press));
        self.set_layer_state(&mut fx);
        fx.push(Effect::Redraw { layout: true });
        fx
    }

    /// Close a menu opened for accessibility without typing.
    pub fn close_alternatives(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        if self.popup.is_some() {
            self.close_popup(&mut fx);
        }
        fx
    }

    // ---- timers ---------------------------------------------------------

    pub(super) fn input_timer(
        &mut self,
        purpose: TimerPurpose,
        token: u64,
        now_ms: u64,
        fx: &mut Vec<Effect>,
    ) {
        match purpose {
            TimerPurpose::Popup(pid) => {
                if let Some(p) = self.pointers.iter().find(|p| p.id == pid).cloned()
                    && p.phase == (Phase::AltPending { timer: token })
                    && let Some(g) = self.geom.iter().find(|g| g.id == p.key_id).cloned()
                    && self.geom_layer == p.layer
                    && self.open_popup(Some(pid), &g)
                {
                    self.set_phase(pid, Phase::AltOpen);
                    self.ds_popup_opened(pid);
                    fx.extend(self.haptic(HapticKind::Hold));
                    fx.push(Effect::Redraw { layout: true });
                }
            }
            TimerPurpose::Repeat(pid) => {
                if let Some(p) = self.pointers.iter().find(|p| p.id == pid).cloned()
                    && matches!(p.phase, Phase::Deleting { timer: Some(t), .. } if t == token)
                {
                    self.delete_repeat(&p, now_ms, fx);
                } else if let Some(p) = self.pointers.iter().find(|p| p.id == pid).cloned()
                    && p.phase == (Phase::Repeating { timer: token })
                {
                    let action = self.tap_action(&self.layers[p.layer].rows[p.row][p.col]);
                    self.dataset.touch_repeat(pid);
                    self.ds_cause(pid, &action, Via::Repeat);
                    self.perform(&action, now_ms, fx);
                    self.dataset.end_cause();
                    let timer = self.schedule(TimerPurpose::Repeat(pid), REPEAT_INTERVAL_MS, fx);
                    self.set_phase(pid, Phase::Repeating { timer });
                }
            }
            _ => unreachable!("not an input timer"),
        }
    }

    // ---- hold menus -----------------------------------------------------

    /// Build the menu for key `g` (entries in the current shift state).
    fn open_popup(&mut self, pointer: Option<i32>, g: &layout::KeyGeom) -> bool {
        let key = &self.layers[self.geom_layer].rows[g.row][g.col];
        if key.alts.is_empty() {
            return false;
        }
        let shift = self.shift_letters();
        let items: Vec<PopupItem> =
            key.alts
                .iter()
                .map(|a| {
                    let action = match (a, shift) {
                        (Action::Text(t), true) => Action::Text(
                            crate::typing::orthography::shifted(self.lang_mode().layout(), t),
                        ),
                        (other, _) => other.clone(),
                    };
                    let label = action.label();
                    let spoken = match &action {
                        Action::Text(t) => t.clone(),
                        other => other.spoken(),
                    };
                    let icon = match &action {
                        Action::Text(_) => None,
                        other => other.icon(),
                    };
                    PopupItem {
                        action,
                        label,
                        spoken,
                        icon,
                    }
                })
                .collect();
        let Some(b) = self.bounds else {
            return false;
        };
        let unit = g.rect.w / key.width.max(0.25);
        let (min_x, max_x) = self.geom.iter().fold((f32::MAX, f32::MIN), |(a, z), k| {
            (a.min(k.rect.x), z.max(k.rect.x + k.rect.w))
        });
        let geom = layout::popup_geometry(
            &g.rect,
            unit,
            items.len(),
            key.alt_columns,
            min_x.max(0.0),
            max_x.min(b.width_px as f32),
            -(self.overlay_above as f32),
            b.height_px as f32,
        );
        let id = self.next_id();
        let anchor = pointer
            .and_then(|pid| self.pointers.iter().find(|p| p.id == pid))
            .map(|p| p.down);
        self.popup = Some(Popup {
            id,
            pointer,
            anchor,
            key_id: g.id,
            key_rect: g.rect,
            selected: Some(0),
            items,
            geom,
        });
        true
    }

    fn popup_track(&mut self, id: i32, x: f32, y: f32, fx: &mut Vec<Effect>) {
        let Some(p) = &mut self.popup else { return };
        if p.pointer != Some(id) {
            return;
        }
        if let Some((ax, ay)) = p.anchor {
            let slop = p.geom.cells.first().map_or(0.0, |c| c.w * 0.5);
            if (x - ax).hypot(y - ay) < slop {
                return;
            }
            p.anchor = None;
        }
        let sel = layout::popup_select(&p.geom, &p.key_rect, x, y);
        if sel != p.selected {
            p.selected = sel;
            self.dataset.popup_selected(id, sel);
            if sel.is_some() {
                fx.extend(self.haptic(HapticKind::Tick));
            }
            fx.push(Effect::Redraw { layout: true });
        }
    }

    /// Type the selected entry (if any) through the normal action path and
    /// close the menu.
    /// True if an entry was typed.
    fn commit_popup(&mut self, now_ms: u64, fx: &mut Vec<Effect>) -> bool {
        let Some(p) = self.popup.take() else {
            return false;
        };
        fx.push(Effect::Redraw { layout: true });
        if let Some(pid) = p.pointer {
            self.dataset.popup_committed(pid, p.selected);
        }
        let Some(item) = p.selected.and_then(|i| p.items.get(i)).cloned() else {
            return false; // slid away: cancelled
        };
        if let Some(pid) = p.pointer {
            self.ds_cause(pid, &item.action, Via::Popup);
        }
        match &item.action {
            Action::Text(t) => {
                // Already in the shift state shown; ctrl/alt chords as keys.
                let meta = self.meta();
                if !self.copied_action(&item.action, meta, now_ms, fx) {
                    if p.pointer.is_some() {
                        self.dataset.end_cause();
                    }
                    return false;
                }
                let ctrl_or_alt = meta & (Modifier::Ctrl.bit() | Modifier::Alt.bit()) != 0;
                if let Some(c) = single_ascii_alnum(t).filter(|_| ctrl_or_alt) {
                    self.finalize_composition(fx);
                    self.key_event(crate::action::NamedKey::Char(c), meta, fx);
                } else {
                    self.type_text(t, now_ms, fx);
                }
                self.consume_modifiers(fx);
            }
            other => self.perform(other, now_ms, fx),
        }
        if p.pointer.is_some() {
            self.dataset.end_cause();
        }
        true
    }

    pub(super) fn close_popup(&mut self, fx: &mut Vec<Effect>) {
        if let Some(p) = self.popup.take() {
            if let Some(pid) = p.pointer {
                self.set_phase(pid, Phase::Done);
                self.dataset.touch_outcome(pid, Outcome::PopupClosed);
            }
            fx.push(Effect::Redraw { layout: true });
        }
    }

    /// A finger's hold menu opened: its cells and entries join the gesture.
    fn ds_popup_opened(&mut self, pid: i32) {
        if !self.dataset.recording() {
            return;
        }
        self.dataset.touch_phase(pid, "alt_open");
        if let Some(p) = &self.popup {
            let trace = PopupTrace {
                popup: p.id,
                opened_ms: None,
                cells: p.geom.cells.iter().map(|c| [c.x, c.y, c.w, c.h]).collect(),
                items: p.items.iter().map(|i| i.action.token()).collect(),
                default: p.selected,
                selections: Vec::new(),
                committed: None,
            };
            self.dataset.popup_opened(Some(pid), trace);
        }
    }

    pub(crate) fn is_flick_key(&self, g: &layout::KeyGeom) -> bool {
        self.layers[self.geom_layer].flick_key(g.row, g.col)
    }

    /// The displacement from the press selects a kana, even at a key edge
    /// or when the OS delivers only the down and up events.
    fn flick_choice(&self, p: &Pointer, x: f32, y: f32) -> Option<usize> {
        let (dx, dy) = (x - p.down.0, y - p.down.1);
        let distance = dx.abs().max(dy.abs()) / self.density();
        if distance > 140.0 {
            None
        } else if distance < 15.0 {
            Some(0)
        } else if dx.abs() > dy.abs() {
            Some(if dx < 0.0 { 1 } else { 3 })
        } else {
            Some(if dy < 0.0 { 2 } else { 4 })
        }
    }

    fn finish_flick(
        &mut self,
        p: &Pointer,
        choice: Option<usize>,
        via: Via,
        now_ms: u64,
        fx: &mut Vec<Effect>,
    ) -> Outcome {
        fx.push(Effect::Redraw { layout: true });
        let Some(choice) = choice else {
            return Outcome::Cancelled;
        };
        let key = &self.layers[p.layer].rows[p.row][p.col];
        let action = if choice == 0 {
            &key.tap
        } else {
            &key.alts[choice - 1]
        }
        .clone();
        self.perform_at(p.id, via, &action, p.key_id, p.down, now_ms, fx);
        if via == Via::Rollover {
            Outcome::RolloverTap
        } else {
            Outcome::Tap
        }
    }

    /// A preview above the finger. Only a hold menu opened through an
    /// accessibility action accepts direct cell picks.
    fn flick_guide(&self) -> Option<crate::snapshot::PopupSnapshot> {
        let (p, choice) = self.pointers.iter().find_map(|p| match p.phase {
            Phase::Flick(choice) => Some((p, choice)),
            _ => None,
        })?;
        let key = &self.layers[p.layer].rows[p.row][p.col];
        let rect = self.geom.iter().find(|g| g.id == p.key_id)?.rect;
        let b = self.bounds?;
        let inset = 5.0 * b.density;
        let top = inset - self.overlay_above as f32;
        let size = (39.0 * b.density)
            .min((b.width_px as f32 - 2.0 * inset) / 3.0)
            .min((b.height_px as f32 - inset - top) / 3.0)
            .max(0.0);
        let left = (rect.x + rect.w * 0.5 - size * 1.5)
            .min(b.width_px as f32 - inset - size * 3.0)
            .max(inset);
        let above = (rect.y - inset - size * 3.0).max(top);
        let cells = [(1., 1.), (0., 1.), (1., 0.), (2., 1.), (1., 2.)]
            .into_iter()
            .zip(std::iter::once(&key.tap).chain(&key.alts))
            .map(|((dx, dy), a)| crate::snapshot::CellSnapshot {
                x: left + dx * size,
                y: above + dy * size,
                w: size,
                h: size,
                label: a.label(),
                icon: None,
                a11y: a.spoken(),
            })
            .collect();
        Some(crate::snapshot::PopupSnapshot {
            id: u64::from(p.key_id),
            key: p.key_id,
            accessible: false,
            preview: true,
            selected: choice.map_or(-1, |i| i as i32),
            cells,
        })
    }

    /// The open hold menu or directional guide as the host draws it.
    pub fn popup_view(&self) -> Option<crate::snapshot::PopupSnapshot> {
        let Some(p) = self.popup.as_ref() else {
            return self.flick_guide();
        };
        Some(crate::snapshot::PopupSnapshot {
            id: p.id,
            key: p.key_id,
            accessible: p.pointer.is_none(),
            preview: false,
            selected: p.selected.map_or(-1, |i| i as i32),
            cells: p
                .items
                .iter()
                .zip(&p.geom.cells)
                .map(|(i, r)| crate::snapshot::CellSnapshot {
                    x: r.x,
                    y: r.y,
                    w: r.w,
                    h: r.h,
                    label: i.label.clone(),
                    icon: i.icon,
                    a11y: i.spoken.clone(),
                })
                .collect(),
        })
    }

    // ---- phases, holds and modifiers ------------------------------------

    fn phase_of(&self, pid: i32) -> Option<Phase> {
        self.pointers.iter().find(|p| p.id == pid).map(|p| p.phase)
    }

    fn set_phase(&mut self, pid: i32, phase: Phase) {
        if let Some(p) = self.pointers.iter_mut().find(|p| p.id == pid) {
            p.phase = phase;
        }
    }

    // ---- delete: slide and hold (hex's DeleteSlide.kt, MIT) ----------------

    fn density(&self) -> f32 {
        self.bounds.map_or(1.0, |b| b.density)
    }

    /// The finger on Delete moved: past 53 dp left a slide selects whole
    /// words (one more each 36 dp, fewer sliding back); a finger that moves
    /// stops repeating.
    fn delete_track(&mut self, p: &Pointer, x: f32, fx: &mut Vec<Effect>) {
        let Phase::Deleting {
            mut timer,
            farthest,
            repeated,
            by_word,
            mut words,
        } = p.phase
        else {
            return;
        };
        let d = self.density();
        let left = p.down.0 - x;
        if left.abs() >= DELETE_STILL_DP * d
            && let Some(t) = timer.take()
        {
            self.cancel_timer(t, fx);
        }
        let want = if left < DELETE_START_DP * d {
            0
        } else {
            ((left - DELETE_START_DP * d) / (DELETE_STEP_DP * d)) as usize + 1
        };
        if words.is_none()
            && want > 0
            && !repeated
            && !self.emoji_search()
            && self.delete_slide_start(fx)
        {
            self.dataset.touch_phase(p.id, "delete_slide");
            words = Some(0);
        }
        if let Some(had) = words {
            let now = self.delete_slide_select(want, fx);
            if now != had {
                fx.extend(self.haptic(HapticKind::Tick));
            }
            words = Some(now);
        }
        self.set_phase(
            p.id,
            Phase::Deleting {
                timer,
                farthest: farthest.max(left.round() as i32),
                repeated,
                by_word,
                words,
            },
        );
    }

    /// Keep deleting letters until a word ends after the configured delay.
    /// Only that boundary gets the extra pause, so a short word never stalls a hold.
    fn delete_repeat(&mut self, p: &Pointer, now_ms: u64, fx: &mut Vec<Effect>) {
        let Phase::Deleting {
            mut by_word,
            farthest,
            words,
            ..
        } = p.phase
        else {
            return;
        };
        self.dataset.touch_repeat(p.id);
        let mut delay = 1000 / self.cfg.word_delete_rate.max(1);
        if by_word {
            self.ds_cause(p.id, &Action::Backspace, Via::WordRepeat);
            match self.delete_word(fx) {
                Some(true) => fx.extend(self.haptic(HapticKind::Tick)),
                Some(false) => {}
                None => by_word = false,
            }
            self.dataset.end_cause();
        }
        if !by_word {
            let switch = self.cfg.word_delete_ms;
            let eligible = switch != 0
                && !self.emoji_search()
                && now_ms.saturating_sub(p.down_ms) >= u64::from(switch)
                && self.ends_in_word();
            self.ds_cause(p.id, &Action::Backspace, Via::Repeat);
            self.perform(&Action::Backspace, now_ms, fx);
            self.dataset.end_cause();
            by_word = eligible && self.at_word_boundary();
            delay = 1000 / self.cfg.delete_rate.max(1);
            if by_word {
                delay += self.cfg.word_pause_ms;
            }
        }
        let timer = self.schedule(TimerPurpose::Repeat(p.id), delay, fx);
        self.set_phase(
            p.id,
            Phase::Deleting {
                timer: Some(timer),
                farthest,
                repeated: true,
                by_word,
                words,
            },
        );
    }

    /// Delete lifted (or another key went down): a slide's words go; a
    /// press that neither held nor went 32 dp left types its delete.
    fn delete_lift(&mut self, p: &Pointer, via: Via, now_ms: u64, fx: &mut Vec<Effect>) -> Outcome {
        let Phase::Deleting {
            timer,
            farthest,
            repeated,
            words,
            ..
        } = p.phase
        else {
            return Outcome::Cancelled;
        };
        if let Some(t) = timer {
            self.cancel_timer(t, fx);
        }
        if words.is_some() {
            self.ds_cause(p.id, &Action::Backspace, Via::Slide);
            self.delete_slide_end(true, fx);
            self.dataset.end_cause();
            Outcome::DeleteSlide
        } else if repeated {
            Outcome::Repeat
        } else if (farthest as f32) < DELETE_CANCEL_DP * self.density() {
            self.ds_cause(p.id, &Action::Backspace, via);
            self.perform(&Action::Backspace, now_ms, fx);
            self.dataset.end_cause();
            if via == Via::Rollover {
                Outcome::RolloverTap
            } else {
                Outcome::Tap
            }
        } else {
            Outcome::Cancelled
        }
    }

    // ---- cursor drag (hold = "cursor") ------------------------------------

    /// Signed cursor steps for a finger at `x` at `now_ms` on a cursor key
    /// pressed at `p.down`, or `None` before an unstarted drag starts: 17 dp
    /// of travel after the first 180 ms, so a quick press always types its
    /// space (hex's `SpaceGesture`). One character on starting, one more
    /// each 12.6 dp; measured from the press, so moving back reverses.
    fn scrub_steps(&self, p: &Pointer, x: f32, now_ms: f64) -> Option<i32> {
        let d = self.density();
        let dx = x - p.down.0;
        let reach = dx.abs() >= SCRUB_START_DP * d;
        let started = matches!(p.phase, Phase::Scrubbing { .. });
        if !started && (!reach || now_ms < (p.down_ms + SCRUB_QUICK_MS) as f64) {
            return None;
        }
        let steps = if reach {
            let step = SCRUB_STEP_DP * d * 100.0 / self.cfg.cursor_speed as f32;
            ((dx.abs() - SCRUB_START_DP * d) / step) as i32 + 1
        } else {
            0
        };
        Some(steps * dx.signum() as i32)
    }

    /// Bring the cursor to the finger: one Left/Right key per step not yet
    /// made (through the ordinary action path: composition is settled
    /// first, and the editor moves by its own characters).
    fn scrub_to(&mut self, p: &Pointer, x: f32, now_ms: f64, fx: &mut Vec<Effect>) {
        let Some(target) = self.scrub_steps(p, x, now_ms) else {
            return;
        };
        let done = match p.phase {
            Phase::Scrubbing { steps } => steps,
            _ => {
                self.dataset.touch_phase(p.id, "scrubbing");
                0
            }
        };
        self.set_phase(p.id, Phase::Scrubbing { steps: target });
        if target != done {
            fx.extend(self.haptic(HapticKind::Tick));
        }
        let key = if target > done {
            crate::action::NamedKey::Right
        } else {
            crate::action::NamedKey::Left
        };
        for _ in 0..(target - done).unsigned_abs() {
            self.ds_cause(p.id, &Action::Key(key), Via::Scrub);
            self.perform(&Action::Key(key), now_ms as u64, fx);
            self.dataset.end_cause();
        }
    }

    pub(super) fn release_modifier(&mut self, m: Modifier, now_ms: u64, fx: &mut Vec<Effect>) {
        let double_tap = DOUBLE_TAP_MS as u64;
        let sentence = if m == Modifier::Shift {
            self.sentence_shift()
        } else {
            SentenceShift::Off
        };
        let st = &mut self.mods[m.index()];
        st.held_by = None;
        let tapped_shift = m == Modifier::Shift && !st.used_while_held;
        if st.used_while_held {
            st.latch = if st.prior == Latch::Locked {
                Latch::Locked
            } else {
                Latch::Off
            };
        } else {
            let quick = st
                .last_tap_ms
                .is_some_and(|t| now_ms.saturating_sub(t) <= double_tap);
            st.latch = match st.prior {
                Latch::Off if sentence == SentenceShift::Ready => Latch::Off,
                Latch::Off if quick && matches!(sentence, SentenceShift::Dismissed(_)) => {
                    Latch::Locked
                }
                Latch::Off => Latch::OneShot,
                Latch::OneShot if quick => Latch::Locked,
                Latch::OneShot | Latch::Locked => Latch::Off,
            };
            st.last_tap_ms = Some(now_ms);
        }
        st.used_while_held = false;
        if tapped_shift && self.cfg.writing_style != crate::config::WritingStyle::Standard {
            if sentence != SentenceShift::Off
                && st.latch == Latch::Off
                && let Some(at) = self
                    .editor
                    .as_ref()
                    .and_then(super::Editor::sentence_anchor)
            {
                self.edit.sentence_shift = SentenceShift::Dismissed(at);
            }
            if self.editor.as_ref().is_some_and(|ed| {
                ed.composing.is_none()
                    && ed
                        .before
                        .as_deref()
                        .is_some_and(|b| b.is_empty() || b.ends_with(char::is_whitespace))
            }) {
                self.request_predictions(fx);
            }
        }
        fx.push(Effect::Redraw { layout: true });
    }
}
