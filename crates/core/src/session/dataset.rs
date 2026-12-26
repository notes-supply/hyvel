//! The session side of the personal dataset recorder ([`crate::dataset`]):
//! when recording is allowed, the geometry touches were hit-tested
//! against, and small hooks the gesture owner (`input.rs`) and the editing
//! pipeline (`editing.rs`) call where they decide something. Hooks only
//! describe decisions already made; none changes typing behaviour.

use crate::action::Action;
use crate::dataset::{
    self, CandidateRecord, ContextInfo, EditOp, Envelope, Geometry, KeyRecord, KeyRef, Outcome,
    Recorded, Source, Via,
};
use crate::effect::CandidateItem;
use crate::layout::{self, KeyGeom, Mode};

use super::editing::Origin;
use super::{EditorKind, Session};

/// Stable configuration id: the canonical settings' content id.
pub fn config_id(cfg: &crate::config::Config) -> String {
    dataset::content_id(cfg.to_json().as_bytes())
}

/// The settings `config_id` names, as the dataset shows them: dictation's
/// endpoint (it may name a private server) and its prompt (free text) left
/// out.
fn settings(cfg: &crate::config::Config) -> serde_json::Value {
    let mut v = serde_json::to_value(cfg).unwrap_or_default();
    if let Some(voice) = v
        .get_mut("voice")
        .and_then(serde_json::Value::as_object_mut)
    {
        voice.remove("endpoint");
        voice.remove("cleanup_prompt");
    }
    v
}

fn origin_name(o: Origin) -> &'static str {
    match o {
        Origin::Typing => "typing",
        Origin::Correction => "correction",
        Origin::Shortcut => "shortcut",
        Origin::Candidate => "candidate",
        Origin::Voice => "voice",
        Origin::Clipboard => "clipboard",
        Origin::Gif => "gif",
        Origin::Emoji => "emoji",
        Origin::Delete => "delete",
    }
}

/// How long holding the record mark pauses recording.
pub const HOLD_MS: u64 = 15 * 60_000;

fn rect(r: &layout::Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}

impl Session {
    // ---- host API ------------------------------------------------------------

    /// Start (`Some(run)`: a fresh id per recording lifetime) or stop
    /// recording in this session. Stopping drops everything not yet taken.
    pub fn dataset_configure(&mut self, run: Option<String>) -> Vec<crate::effect::Effect> {
        let id = if run.is_some() {
            config_id(&self.cfg)
        } else {
            String::new()
        };
        if run.is_none() {
            self.ds_held_until = None;
        }
        self.dataset.configure(run, id);
        self.ds_policy();
        let mut fx = Vec::new();
        self.push_status(&mut fx);
        fx
    }

    /// The log was cleared, so what this session recorded is gone as well.
    /// [`Session::dataset_configure`] follows.
    pub fn dataset_clear(&mut self) {
        self.dataset.clear();
    }

    /// Records released since the last call, for storage. The host calls
    /// this after every session call; it also ends that call's time.
    pub fn take_dataset_records(&mut self) -> Vec<Envelope> {
        self.dataset.take_released()
    }

    /// The time of a call whose signature carries none (candidate picks).
    pub fn dataset_clock(&mut self, now_ms: u64) {
        self.dataset.set_clock(now_ms);
    }

    /// Hold on the record mark (`hold`): pause recording for [`HOLD_MS`]
    /// through the same path as a private field (everything not yet
    /// released is discarded, one `pause` record). A tap on the held mark
    /// (`!hold`) resumes at once.
    pub fn dataset_hold(&mut self, hold: bool, now_ms: u64) -> Vec<crate::effect::Effect> {
        let mut fx = Vec::new();
        if !self.dataset.on() {
            return fx;
        }
        self.dataset.set_clock(now_ms);
        if hold {
            self.ds_held_until = Some(now_ms + HOLD_MS);
            self.schedule(super::TimerPurpose::DatasetHold, HOLD_MS as u32, &mut fx);
            fx.push(crate::effect::Effect::Notice {
                text: "Typing log paused for 15 minutes. Tap its mark to resume".into(),
            });
            self.ds_policy();
            self.push_status(&mut fx);
        } else {
            self.ds_hold_expired(u64::MAX, &mut fx);
        }
        fx
    }

    /// Ends a hold whose time has come.
    pub(super) fn ds_hold_expired(&mut self, now_ms: u64, fx: &mut Vec<crate::effect::Effect>) {
        if self.ds_held_until.is_some_and(|t| now_ms >= t) {
            self.ds_held_until = None;
            self.ds_policy();
            fx.push(crate::effect::Effect::Notice {
                text: "Typing log recording again".into(),
            });
            self.push_status(fx);
        }
    }

    /// off | paused | held | recording (shown by the host while not off).
    pub fn dataset_state(&self) -> &'static str {
        if !self.dataset.on() {
            "off"
        } else if self.ds_held_until.is_some() {
            "held"
        } else if self.dataset.recording() {
            "recording"
        } else {
            "paused"
        }
    }

    // ---- policy --------------------------------------------------------------

    /// Ordinary text fields only, never while the user holds it paused,
    /// never private (manual private mode, the app's no-personalized-learning
    /// request, password fields). Terminals,
    /// URI/e-mail/no-suggestion fields and number fields are not recorded:
    /// they routinely carry secrets the field type does not announce.
    fn ds_allowed(&self) -> bool {
        self.dataset.on()
            && self.ds_held_until.is_none()
            && !self.is_private()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| e.profile.kind == EditorKind::Text && !e.profile.private)
    }

    /// Re-evaluate after anything that can change the policy or the
    /// context (editor, configuration, private toggle, window or content
    /// profile, language); a `context` is written only when it changed.
    pub(super) fn ds_policy(&mut self) {
        if !self.dataset.on() {
            return;
        }
        let allowed = self.ds_allowed();
        let field = self.editor.as_ref().map(|e| e.instance);
        let composing = self.editor.as_ref().is_some_and(|e| e.composing.is_some());
        let ctx = allowed.then(|| self.ds_context());
        self.dataset.set_allowed(allowed, field, ctx, composing);
    }

    fn ds_context(&self) -> ContextInfo {
        let ed = self.editor.as_ref();
        ContextInfo {
            field: ed.map_or(0, |e| e.instance),
            editor_kind: "text".into(),
            multiline: ed.is_some_and(|e| e.profile.multiline),
            enter_action: ed.is_some_and(|e| e.profile.enter_action != super::EnterAction::None),
            language: self.lang_mode().name().into(),
            content_profile: self.content_profile().into(),
            window_profile: self.window_profile().into(),
            config_id: self.dataset.config_id().unwrap_or_default().into(),
            settings: Some(settings(&self.cfg)),
            adaptive: self.typing_plane.as_ref().map(|plane| {
                let (in_use, labelled, fields) = self.learning().touch.summary(plane);
                dataset::Adaptive {
                    on: self.cfg.learn_touch,
                    in_use: in_use && self.cfg.learn_touch,
                    labelled,
                    fields,
                }
            }),
        }
    }

    /// After `set_config`: a new configuration id and a fresh context.
    pub(super) fn ds_config_changed(&mut self) {
        if self.dataset.on() {
            let redacted = self.dataset.word_redacted();
            self.dataset.set_config_id(config_id(&self.cfg));
            self.ds_transition("config_changed");
            // A settings reload retires the word ID, but the editor can
            // still hold the same unrecorded text in its composing span.
            if redacted && self.editor.as_ref().is_some_and(|e| e.composing.is_some()) {
                self.dataset.word(true);
            }
        }
    }

    /// A new editor was reported (after the profile is in place, before
    /// anything else is emitted for it).
    pub(super) fn ds_field_started(&mut self) {
        self.ds_transition("field_changed");
    }

    /// The context changed. Order matters: when the new context is not
    /// allowed, the open word is discarded with everything staged (an
    /// invalidation first would release it).
    fn ds_transition(&mut self, reason: &str) {
        if !self.dataset.on() {
            return;
        }
        if self.ds_allowed() {
            self.ds_invalidate(reason, false);
        }
        self.ds_policy();
    }

    /// After a cancellation outside a privacy transition (hide, resize,
    /// ACTION_CANCEL): what it closed may leave.
    pub(super) fn ds_release_idle(&mut self) {
        self.dataset.release_idle();
    }

    // ---- geometry ------------------------------------------------------------

    /// The id of the geometry now being hit-tested, describing it first if
    /// it is new to this run.
    fn ds_geometry(&mut self) -> Option<String> {
        let key = (self.bounds_gen, self.geom_layer, self.geom.len());
        if self.dataset.geometry_stale(key) {
            let g = self.ds_build_geometry();
            self.dataset.set_geometry(key, g);
        }
        self.dataset.geometry_id()
    }

    fn ds_build_geometry(&self) -> Option<Geometry> {
        let b = self.bounds?;
        let mode = self.mode()?;
        let layer = self.layers.get(self.geom_layer)?;
        let (gap_x, gap_y) = self.key_gaps_px();
        let keys = self
            .geom
            .iter()
            .filter_map(|g| {
                let k = layer.rows.get(g.row)?.get(g.col)?;
                Some(KeyRecord {
                    id: g.id,
                    row: g.row,
                    col: g.col,
                    src_row: layer.source_row(g.row),
                    src_col: g.col,
                    action: k.tap.token(),
                    shifted: k.tap_shifted.clone(),
                    hold: k.hold.as_ref().map(Action::token),
                    label: k.label.clone(),
                    alts: k.alts.iter().map(Action::token).collect(),
                    width_units: k.width,
                    rect: rect(&g.rect),
                    hit: rect(&g.hit),
                })
            })
            .collect();
        let mut g = Geometry {
            geometry_id: String::new(),
            bounds_gen: 0,
            width_px: b.width_px,
            height_px: b.height_px,
            density: b.density,
            mode: match mode {
                Mode::Compact => "compact",
                Mode::Split => "split",
            }
            .into(),
            layer_index: self.geom_layer,
            layer_id: layer.id.clone(),
            overlay_above_px: self.overlay_above,
            key_gap_x_px: gap_x,
            key_gap_y_px: gap_y,
            hit_y_max_px: b.height_px as f32,
            config_id: String::new(),
            keys,
        };
        // Identity of what was drawn and hit-tested, not of when.
        g.geometry_id = dataset::content_id(&serde_json::to_vec(&g).unwrap_or_default());
        g.bounds_gen = self.bounds_gen;
        g.config_id = self.dataset.config_id().unwrap_or_default().into();
        Some(g)
    }

    // ---- gestures --------------------------------------------------------------

    fn ds_key_ref(&self, g: &KeyGeom) -> Option<KeyRef> {
        let k = self
            .layers
            .get(self.geom_layer)?
            .rows
            .get(g.row)?
            .get(g.col)?;
        Some(KeyRef {
            id: g.id,
            row: g.row,
            col: g.col,
            action: self.tap_action(k).token(),
        })
    }

    fn ds_touch_start(
        &mut self,
        pointer: i32,
        x: f32,
        y: f32,
        key: Option<&KeyGeom>,
        phase: &'static str,
    ) -> dataset::TouchStart {
        let geometry_id = self.ds_geometry();
        dataset::TouchStart {
            pointer,
            x,
            y,
            key: key.and_then(|g| self.ds_key_ref(g)),
            layer: self.layers.get(self.geom_layer).map(|l| l.id.clone()),
            geometry_id,
            concurrent: self.pointers.len() as u32,
            phase,
        }
    }

    pub(super) fn ds_touch_down(
        &mut self,
        pointer: i32,
        x: f32,
        y: f32,
        g: &KeyGeom,
        phase: &'static str,
    ) {
        if self.dataset.recording() {
            let t = self.ds_touch_start(pointer, x, y, Some(g), phase);
            self.dataset.touch_down(t);
        }
    }

    /// A touch that never became a gesture: no key under it, or hit-tested
    /// against stale geometry. It types nothing, but is followed to its
    /// release like any other (samples, release point): misses are layout
    /// evidence.
    pub(super) fn ds_touch_rejected(&mut self, pointer: i32, x: f32, y: f32, outcome: Outcome) {
        if self.dataset.recording() {
            let mut t = self.ds_touch_start(pointer, x, y, None, "rejected");
            if outcome == Outcome::StaleGeometry {
                // Hit-tested by the host against geometry no longer current.
                t.geometry_id = None;
            }
            self.dataset.touch_down(t);
            self.dataset.touch_outcome(pointer, outcome);
        }
    }

    pub(super) fn ds_cause(&mut self, pointer: i32, action: &Action, via: Via) {
        if self.dataset.recording() {
            self.dataset.begin_touch_cause(pointer, action.token(), via);
        }
    }

    /// A non-touch activation of a key (accessibility).
    pub(super) fn ds_activation(
        &mut self,
        kind: &str,
        key_id: Option<u32>,
        action: Option<&Action>,
    ) {
        if !self.dataset.recording() {
            return;
        }
        let geometry = self.ds_geometry();
        let key = key_id
            .and_then(|id| self.geom.iter().find(|g| g.id == id).cloned())
            .and_then(|g| self.ds_key_ref(&g));
        let layer = self.layers.get(self.geom_layer).map(|l| l.id.clone());
        self.dataset.begin_activation(
            Source::Accessibility,
            kind,
            key,
            geometry,
            layer,
            action.map(Action::token),
        );
    }

    pub(super) fn ds_toolbar(&mut self, action: &Action) {
        if self.dataset.recording() {
            self.dataset.begin_activation(
                Source::Toolbar,
                "toolbar",
                None,
                None,
                None,
                Some(action.token()),
            );
        }
    }

    // ---- edits -----------------------------------------------------------------

    /// A keystroke appended to the composing word.
    pub(super) fn ds_compose(
        &mut self,
        appended: &str,
        composing: &str,
        touch: Option<(i32, i32)>,
        adopted: bool,
        decoded: Option<dataset::Decoded>,
    ) {
        if !self.dataset.recording() {
            return;
        }
        let word = self.dataset.word(adopted);
        let redact = self.dataset.word_redacted();
        self.dataset.edit(
            word,
            EditOp::Compose {
                appended: Some(appended.into()),
                composing: (!redact).then(|| composing.into()),
                len: composing.chars().count(),
                engine_touch: touch
                    .filter(|t| t.0 != crate::typing::NOT_A_COORDINATE)
                    .map(|(x, y)| [x, y]),
                decoded: decoded.filter(|_| !redact),
            },
        );
    }

    /// `text` (the editor word before the cursor) is recorded only when
    /// this keyboard typed it: the word it committed last, or the end of
    /// the text it typed and recorded there (backspacing into a mistake).
    pub(super) fn ds_adopt(&mut self, text: &str) {
        if self.dataset.recording() {
            let resumes = self.dataset.resumable(text);
            let own = resumes.is_some() || self.dataset.own_suffix(text);
            self.dataset.close_word();
            self.dataset.note_commit(None, None);
            let word = self.dataset.word(!own);
            self.dataset.edit(
                word,
                EditOp::Adopt {
                    len: text.chars().count(),
                    resumes,
                    text: own.then(|| text.into()),
                },
            );
        }
    }

    pub(super) fn ds_compose_delete(&mut self, removed: Option<&str>, composing: &str) {
        if !self.dataset.recording() {
            return;
        }
        let word = self.dataset.word(false);
        let redact = self.dataset.word_redacted();
        self.dataset.edit(
            word,
            EditOp::ComposeDelete {
                removed: removed.filter(|_| !redact).map(Into::into),
                composing: (!redact).then(|| composing.into()),
                len: composing.chars().count(),
            },
        );
        if composing.is_empty() {
            self.dataset.close_word();
        }
    }

    /// `revised`: the auto-correction also replaced `removed`, the text
    /// committed before this word, and the word there became `result`
    /// (`None`: joined into this one).
    #[expect(
        clippy::too_many_arguments,
        reason = "One commit's facts as the editing pipeline decided them"
    )]
    pub(super) fn ds_commit(
        &mut self,
        typed: &str,
        word: &str,
        text: &str,
        separator: &str,
        (origin, untouched, protected): (Origin, bool, bool),
        revised: Option<(&str, Option<&str>)>,
        decoded: Option<dataset::Decoded>,
    ) {
        if !self.dataset.recording() {
            return;
        }
        let id = self.dataset.word(false);
        // A settings change may have closed the recorder word while the
        // editor retained its composition. Always check the actual edit.
        let keep = origin != Origin::Shortcut && !self.dataset.word_redacted();
        // The text before is restated only when this keyboard typed and
        // recorded it in this span; the word's new form only with it.
        let revised = revised.map(|(removed, result)| {
            let named = keep && self.dataset.own_suffix(removed);
            crate::dataset::Revised {
                word: self.dataset.last_committed(),
                removed: named.then(|| removed.into()),
                result: result.filter(|_| named).map(Into::into),
            }
        });
        self.dataset.edit(
            id,
            EditOp::Commit {
                typed: keep.then(|| typed.into()),
                committed: keep.then(|| word.into()),
                text: keep.then(|| text.into()),
                separator: separator.into(),
                autocorrected: matches!(origin, Origin::Correction | Origin::Shortcut),
                untouched,
                protected,
                finalized: separator.is_empty(),
                revised,
                decoded: decoded.filter(|_| keep),
            },
        );
        self.dataset.note_commit(id, keep.then_some(word));
        self.dataset.close_word();
    }

    /// Releasing the same reading before a guarded replacement finalizes
    /// its span. The transaction that follows records the user's action.
    pub(super) fn ds_release_reading(&mut self, text: &str) {
        self.ds_commit(
            text,
            text,
            text,
            "",
            (Origin::Typing, true, true),
            None,
            None,
        );
        // Replay immediately replaces this span. It cannot be resumed.
        self.dataset.note_commit(None, None);
    }

    pub(super) fn ds_pick(
        &mut self,
        typed: &str,
        picked: &CandidateItem,
        index: usize,
        strip: u64,
        text: &str,
    ) {
        if !self.dataset.recording() {
            return;
        }
        let id = self.dataset.word(false);
        let keep = picked.kind != "shortcut" && !self.dataset.word_redacted();
        self.dataset.edit(
            id,
            EditOp::Pick {
                typed: keep.then(|| typed.into()),
                picked: keep.then(|| picked.text.clone()),
                kind: picked.kind.into(),
                index,
                strip,
                text: keep.then(|| text.into()),
            },
        );
        self.dataset
            .note_commit(id, keep.then_some(picked.text.as_str()));
        self.dataset.close_word();
    }

    pub(super) fn ds_prediction_pick(
        &mut self,
        picked: &str,
        index: usize,
        strip: u64,
        text: &str,
    ) {
        if self.dataset.recording() {
            self.dataset.edit(
                None,
                EditOp::PredictionPick {
                    picked: picked.into(),
                    index,
                    strip,
                    text: text.into(),
                },
            );
        }
    }

    /// Insertions outside a composing word. Only text this keyboard typed
    /// (keys, emoji) is kept; clipboard and dictation never.
    pub(super) fn ds_insert(&mut self, text: &str, origin: Origin) {
        if !self.dataset.recording() || origin == Origin::Candidate {
            return; // candidates are recorded as their pick
        }
        let keep = matches!(origin, Origin::Typing | Origin::Emoji);
        self.dataset.edit(
            None,
            EditOp::Insert {
                origin: origin_name(origin).into(),
                text: keep.then(|| text.into()),
                redacted: !keep,
            },
        );
    }

    pub(super) fn ds_edit(&mut self, op: EditOp) {
        if self.dataset.recording() {
            self.dataset.edit(None, op);
        }
    }

    /// Backspace deleted `deleted` (one grapheme) before the cursor; it is
    /// named only when this keyboard typed and recorded it. If so, the
    /// span it is recorded in (an undo may restate it only there).
    pub(super) fn ds_delete(&mut self, deleted: &str, utf16: u32) -> Option<Recorded> {
        let own = self
            .dataset
            .recorded_here()
            .filter(|_| self.dataset.own_suffix(deleted));
        self.ds_edit(EditOp::Delete {
            utf16,
            removed: own.map(|_| deleted.into()),
        });
        own
    }

    /// What a transaction replacing `inserted` (just before the cursor) by
    /// `restore` may state: `inserted` only when it is text this keyboard
    /// recorded there; `restore` only when it is empty or was recorded in
    /// the span still current (`restore_recorded`; never across a pause,
    /// stop, clear or restart). Null otherwise; whether `inserted` was named.
    fn ds_replacement(
        &self,
        inserted: &str,
        restore: &str,
        restore_recorded: Option<Recorded>,
    ) -> (Option<String>, Option<String>, bool) {
        let removed = if inserted.is_empty() {
            Some(String::new())
        } else {
            self.dataset
                .own_suffix(inserted)
                .then(|| inserted.to_string())
        };
        let named = removed.is_some();
        let put = (restore.is_empty() || self.dataset.still_here(restore_recorded))
            .then(|| restore.to_string());
        (removed, put, named)
    }

    /// `target`: the transaction's word. Its text is restated only when it
    /// was recorded in this span (never a word from before a pause or a
    /// clear) and recorded in full (never a word that was redacted: begun
    /// while private, adopted from the app, or past the staging bound).
    pub(super) fn ds_revert(
        &mut self,
        target: Option<crate::dataset::WordRef>,
        restored: &str,
        (inserted, restore, restore_recorded): (&str, &str, Option<Recorded>),
    ) {
        let target = self.dataset.resolve(target);
        let recorded = target.is_some_and(|t| !t.redacted);
        let (removed, inserted, _) =
            self.ds_replacement(inserted, restore, restore_recorded.filter(|_| recorded));
        self.ds_edit(EditOp::RevertAutocorrect {
            target_word: target.map(|t| t.id),
            restored: recorded.then(|| restored.into()),
            removed,
            inserted,
        });
    }

    /// If the text the transaction removes was named, the span it was
    /// recorded in (its inverse may restate it there).
    pub(super) fn ds_undo(
        &mut self,
        origin: Origin,
        target: Option<crate::dataset::WordRef>,
        redo: bool,
        (inserted, restore, restore_recorded): (&str, &str, Option<Recorded>),
    ) -> Option<Recorded> {
        if !self.dataset.recording() {
            return None;
        }
        let target_word = self.dataset.resolve(target).map(|t| t.id);
        let origin = origin_name(origin).into();
        let (removed, inserted, named) = self.ds_replacement(inserted, restore, restore_recorded);
        self.ds_edit(if redo {
            EditOp::Redo {
                origin,
                target_word,
                removed,
                inserted,
            }
        } else {
            EditOp::Undo {
                origin,
                target_word,
                removed,
                inserted,
            }
        });
        self.dataset.recorded_here().filter(|_| named)
    }

    /// Undo discarded the composing word (`composing`), putting back what
    /// it replaced (`original`: the editor word it began from, if any): it
    /// never reached a final form.
    pub(super) fn ds_undo_composing(&mut self, composing: &str, original: &str) {
        if self.dataset.recording() {
            let open = self.dataset.resolve(self.dataset.open_word());
            let word = open.map(|t| t.id);
            // A resumed word's original is this keyboard's recorded text;
            // an adopted one's is the app's.
            let recorded = open.is_some_and(|t| !t.redacted);
            self.dataset.edit(
                word,
                EditOp::Undo {
                    origin: "composing".into(),
                    target_word: word,
                    removed: recorded.then(|| composing.into()),
                    inserted: (original.is_empty() || recorded).then(|| original.into()),
                },
            );
            self.dataset.close_word();
        }
    }

    /// The span the open word's text is recorded in, if it is (a
    /// transaction restoring it may restate it there).
    pub(super) fn ds_word_recorded(&self) -> Option<Recorded> {
        self.dataset.recorded_here().filter(|_| {
            self.dataset
                .resolve(self.dataset.open_word())
                .is_some_and(|t| !t.redacted)
        })
    }

    /// The open word's association ends here. `boundary`: also record it
    /// when no word is open (the typing sequence itself is interrupted).
    pub(super) fn ds_invalidate(&mut self, reason: &str, boundary: bool) {
        if self.dataset.recording() && (boundary || self.dataset.open_word().is_some()) {
            self.dataset.invalidate(reason);
        }
    }

    pub(super) fn ds_candidates(
        &mut self,
        strip: u64,
        items: &[CandidateItem],
        autocorrect: Option<usize>,
    ) {
        if !self.dataset.recording() || items.is_empty() {
            return;
        }
        // A shortcut may be only a prefix of a longer ordinary word.
        // Hide this strip without changing the open word's provenance.
        let redact = self.dataset.word_redacted() || items.iter().any(|c| c.kind == "shortcut");
        let items = (!redact).then(|| {
            items
                .iter()
                .map(|c| CandidateRecord {
                    text: Some(c.text.clone()),
                    kind: c.kind.into(),
                })
                .collect()
        });
        self.dataset.candidates(strip, items, autocorrect);
    }
}
